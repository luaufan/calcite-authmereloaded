use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::Path;
use std::thread;

use rusqlite::{Connection, OptionalExtension, params};
use calcite_protocol::Component;
use sha2::{Digest, Sha256};

use super::Game;
use super::chat::epoch_millis;
use super::play::PlayListener;
use super::text::Text;
use super::Listener;
use crate::log;
use crate::messages::{AuthOutcome, ConnectionId};
use crate::properties::{AuthHash, ServerProperties};

const AUTH_THREAD: &str = "User Authenticator #";
const TABLE: &str = "authme";

// The AuthMe column names, as the plugin's default configuration names them. Existing databases keep
// whatever columns they have; the missing ones are added below exactly like AuthMe's own setup does.
const COLUMNS: [(&str, &str); 16] = [
    ("realname", "VARCHAR(255) NOT NULL DEFAULT 'Player'"),
    ("password", "VARCHAR(255) NOT NULL DEFAULT ''"),
    ("ip", "VARCHAR(40)"),
    ("lastlogin", "TIMESTAMP"),
    ("regip", "VARCHAR(40)"),
    ("regdate", "TIMESTAMP NOT NULL DEFAULT '0'"),
    ("x", "DOUBLE NOT NULL DEFAULT '0.0'"),
    ("y", "DOUBLE NOT NULL DEFAULT '0.0'"),
    ("z", "DOUBLE NOT NULL DEFAULT '0.0'"),
    ("world", "VARCHAR(255) NOT NULL DEFAULT 'world'"),
    ("yaw", "FLOAT"),
    ("pitch", "FLOAT"),
    ("email", "VARCHAR(255)"),
    ("isLogged", "INT NOT NULL DEFAULT '0'"),
    ("hasSession", "INT NOT NULL DEFAULT '0'"),
    ("premiumUUID", "VARCHAR(36)"),
];

pub struct Account {
    pub hash: String,
    pub lastlogin: Option<i64>,
    pub has_session: bool,
}

/// A live `authme.db`, laid out exactly like AuthMeReloaded's SQLite database so the file can be
/// copied back and forth between a Bukkit server running AuthMe and Calcite.
pub struct AuthStore {
    connection: Connection,
}

impl AuthStore {
    pub fn open(path: &Path) -> Result<AuthStore, String> {
        let connection = Connection::open(path)
            .map_err(|error| format!("Couldn't connect to the AuthMe database {}: {error}", path.display()))?;
        let store = AuthStore { connection };
        store
            .setup()
            .map_err(|error| format!("Couldn't set up the AuthMe database {}: {error}", path.display()))?;
        // A restart never leaves players logged in, like AuthMe's own cleanup.
        let _ = store
            .connection
            .execute(&format!("UPDATE {TABLE} SET \"isLogged\" = 0"), ());
        Ok(store)
    }

    fn setup(&self) -> rusqlite::Result<()> {
        self.connection.execute(
            &format!(
                "CREATE TABLE IF NOT EXISTS {TABLE} (id INTEGER AUTO_INCREMENT, username VARCHAR(255) NOT NULL UNIQUE, CONSTRAINT table_const_prim PRIMARY KEY (id))"
            ),
            (),
        )?;
        let present: Vec<String> = self
            .connection
            .prepare(&format!("PRAGMA table_info({TABLE})"))?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        for (column, kind) in COLUMNS {
            if !present.iter().any(|known| known == column) {
                self.connection
                    .execute(&format!("ALTER TABLE {TABLE} ADD COLUMN {column} {kind}"), ())?;
            }
        }
        Ok(())
    }

    fn account(&self, name: &str) -> Option<Account> {
        self.connection
            .query_row(
                &format!("SELECT password, lastlogin, \"hasSession\" FROM {TABLE} WHERE username = ?1"),
                params![name.to_lowercase()],
                |row| {
                    Ok(Account {
                        hash: row.get(0)?,
                        lastlogin: row.get(1)?,
                        has_session: row.get::<_, i64>(2)? != 0,
                    })
                },
            )
            .optional()
            .unwrap_or(None)
    }

    fn register(&self, name: &str, realname: &str, hash: &str, ip: &str, at: i64) -> rusqlite::Result<()> {
        self.connection.execute(
            &format!(
                "INSERT INTO {TABLE} (username, realname, password, regdate, regip) VALUES (?1, ?2, ?3, ?4, ?5)"
            ),
            params![name.to_lowercase(), realname, hash, at, ip],
        )?;
        Ok(())
    }

    fn set_password(&self, name: &str, hash: &str) -> rusqlite::Result<usize> {
        self.connection.execute(
            &format!("UPDATE {TABLE} SET password = ?1 WHERE username = ?2"),
            params![hash, name.to_lowercase()],
        )
    }

    fn remove(&self, name: &str) -> rusqlite::Result<usize> {
        self.connection.execute(
            &format!("DELETE FROM {TABLE} WHERE username = ?1"),
            params![name.to_lowercase()],
        )
    }

    fn logged_in(&self, name: &str, ip: &str, at: i64, session: bool) {
        let _ = self.connection.execute(
            &format!(
                "UPDATE {TABLE} SET lastlogin = ?1, ip = ?2, \"isLogged\" = 1, \"hasSession\" = ?3 WHERE username = ?4"
            ),
            params![at, ip, i64::from(session), name.to_lowercase()],
        );
    }

    fn logged_out(&self, name: &str, session: bool) {
        let _ = self.connection.execute(
            &format!("UPDATE {TABLE} SET \"isLogged\" = 0, \"hasSession\" = ?1 WHERE username = ?2"),
            params![i64::from(session), name.to_lowercase()],
        );
    }
}

// AuthMe's own password formats. `$SHA$salt$hash` is its default; bcrypt and Argon2 are the recommended
// upgrades, and plain MD5 hashes come from very old databases. Unsalted legacy hashes are ambiguous
// (MD5 and double-MD5 look the same), so both are accepted.
pub fn hash_password(password: &str, algorithm: AuthHash) -> String {
    match algorithm {
        AuthHash::Sha256 => {
            let salt = hex_salt(16);
            format!("$SHA${salt}${}", sha256(&format!("{}{salt}", sha256(password))))
        }
        AuthHash::Bcrypt => bcrypt::hash(password, 10).unwrap_or_default(),
        AuthHash::Argon2Id => {
            use argon2::password_hash::PasswordHasher;
            argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, argon2::Params::default())
                .hash_password(password.as_bytes())
                .map_or_else(|_| String::new(), |hash| hash.to_string())
        }
    }
}

pub fn verify_password(password: &str, stored: &str) -> bool {
    if let Some((salt, hash)) = stored
        .strip_prefix("$SHA$")
        .and_then(|rest| rest.split_once('$'))
        && !hash.is_empty()
    {
        return sha256(&format!("{}{salt}", sha256(password))) == hash;
    }
    if stored.starts_with("$2") && stored.len() == 60 {
        return bcrypt::verify(password, &stored.replacen("$2y$", "$2b$", 1)).unwrap_or(false);
    }
    if stored.starts_with("$argon2") {
        use argon2::password_hash::{PasswordVerifier, phc::PasswordHash};
        return match PasswordHash::new(stored) {
            Ok(parsed) => argon2::Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok(),
            Err(_) => false,
        };
    }
    if stored.len() == 32 && stored.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return md5(password) == stored || md5(&md5(password)) == stored;
    }
    false
}

fn sha256(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn md5(text: &str) -> String {
    let digest = md5::Md5::digest(text.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// AuthMe's own password rule: its default minimum length is 5.
fn password_length(password: &str) -> Result<(), String> {
    if password.chars().count() < 5 {
        Err("Your password must be at least 5 characters long!".to_owned())
    } else {
        Ok(())
    }
}

fn hex_salt(length: usize) -> String {
    let mut bytes = vec![0u8; length.div_ceil(2)];
    getrandom::fill(&mut bytes).expect("salt bytes");
    bytes
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 0xf])
        .map(|digit| char::from(b'0' + digit))
        .take(length)
        .collect()
}

/// The whole login state of the server: the AuthMe database plus every pending password check.
pub struct Auth {
    store: AuthStore,
    hash: AuthHash,
    session_seconds: i64,
    max_attempts: u32,
    pending: HashMap<u64, ConnectionId>,
    next_request: u64,
}

impl Auth {
    pub fn open(properties: &ServerProperties) -> Option<Auth> {
        let path = Path::new(&properties.auth_database);
        match AuthStore::open(path) {
            Ok(store) => Some(Auth {
                store,
                hash: properties.auth_hash,
                session_seconds: i64::from(properties.auth_session_seconds),
                max_attempts: properties.auth_max_login_attempts.max(1) as u32,
                pending: HashMap::new(),
                next_request: 0,
            }),
            Err(error) => {
                log::error(&error);
                log::error("AuthMe password login is disabled because its database could not be opened");
                None
            }
        }
    }
}

/// What a background password check was asked to do; the thread reports the outcome back.
#[derive(Clone)]
enum Requested {
    Login,
    Register,
    Change,
    Remove,
}

/// Per-player login state, kept on the play listener.
#[derive(Default)]
pub struct LoginState {
    pub authenticated: bool,
    attempts: u32,
    pending: Option<u64>,
}

impl LoginState {
    pub fn new(authenticated: bool) -> LoginState {
        LoginState {
            authenticated,
            ..Default::default()
        }
    }
}

impl PlayListener {
    pub fn authenticated(&self) -> bool {
        self.login.authenticated
    }

    pub fn gated(&self) -> bool {
        !self.login.authenticated
    }
}

fn ip_of(address: SocketAddr) -> String {
    log::host_address(address.ip())
}

/// A joining player's AuthMe state, so the right welcome message can be sent.
pub struct JoinAuth {
    pub authenticated: bool,
    pub registered: bool,
}

impl Game {
    /// Whether `id`'s packets must be held back until the player logs in.
    pub(super) fn auth_gates(&self, id: ConnectionId) -> bool {
        self.shared.properties.auth_enabled
            && self
                .peers
                .get(&id)
                .is_some_and(|peer| matches!(&peer.listener, Listener::Play(player) if player.gated()))
    }

    /// The state a joining player starts with: logged in through a still-valid session, or waiting.
    pub(super) fn auth_join(&mut self, name: &str, address: SocketAddr) -> JoinAuth {
        let Some(auth) = &self.auth else {
            return JoinAuth { authenticated: true, registered: false };
        };
        let now = epoch_millis() / 1000;
        let Some(account) = auth.store.account(name) else {
            return JoinAuth { authenticated: false, registered: false };
        };
        let session = account.has_session
            && auth.session_seconds > 0
            && account.lastlogin.is_some_and(|lastlogin| now - lastlogin <= auth.session_seconds);
        if session {
            auth.store.logged_in(name, &ip_of(address), now, true);
        }
        JoinAuth {
            authenticated: session,
            registered: true,
        }
    }

    pub(super) fn auth_left(&mut self, id: ConnectionId) {
        let Some(session_seconds) = self.auth.as_ref().map(|auth| auth.session_seconds) else {
            return;
        };
        let (name, authenticated) = match self.player(id) {
            Some(player) => (player.profile.name.clone(), player.authenticated()),
            None => return,
        };
        if let Some(auth) = &mut self.auth {
            auth.pending.retain(|_, pending| *pending != id);
            let session = authenticated && session_seconds > 0;
            auth.store.logged_out(&name, session);
        }
    }

    /// True when the player may run `command` (its first word) in their current login state.
    pub(super) fn auth_allows(&self, id: ConnectionId, command: &str) -> bool {
        if !self.auth_gates(id) {
            return true;
        }
        command
            .split(' ')
            .next()
            .is_some_and(|first| matches!(first, "login" | "l" | "register" | "reg"))
    }

    /// Runs the password work off the game thread and reports the outcome back as an event.
    fn spawn_check(
        &mut self,
        id: ConnectionId,
        stored: String,
        arguments: String,
        requested: Requested,
        algorithm: AuthHash,
    ) -> Option<u64> {
        let request = self.auth.as_mut().map(|auth| {
            let request = auth.next_request;
            auth.next_request += 1;
            auth.pending.insert(request, id);
            request
        })?;
        let events = self.shared.events.clone();
        let thread = thread::Builder::new()
            .name(format!("{AUTH_THREAD}{}", request + 1))
            .spawn(move || {
                let outcome = match requested {
                    Requested::Login | Requested::Remove => {
                        let password = arguments;
                        if verify_password(&password, &stored) {
                            match requested {
                                Requested::Login => AuthOutcome::LoggedIn,
                                _ => AuthOutcome::Removed,
                            }
                        } else {
                            AuthOutcome::Wrong
                        }
                    }
                    Requested::Register => {
                        let mut words = arguments.split(' ');
                        let hash = match (words.next(), words.next()) {
                            (Some(first), Some(second)) if first == second && password_length(first).is_ok() => {
                                hash_password(first, algorithm)
                            }
                            _ => String::new(),
                        };
                        AuthOutcome::Registered(hash)
                    }
                    Requested::Change => {
                        let mut words = arguments.split(' ');
                        match (words.next(), words.next(), words.next()) {
                            (Some(old), Some(first), Some(second)) if first == second => {
                                if password_length(first).is_err() {
                                    AuthOutcome::TooShort
                                } else if verify_password(old, &stored) {
                                    AuthOutcome::Changed(hash_password(first, algorithm))
                                } else {
                                    AuthOutcome::Wrong
                                }
                            }
                            _ => AuthOutcome::Wrong,
                        }
                    }
                };
                let _ = events.send(crate::messages::Event::AuthResolved { request, id, outcome });
            });
        if thread.is_err() {
            if let Some(auth) = &mut self.auth {
                auth.pending.remove(&request);
            }
            self.tell_player(id, &Text::literal("Could not check your password, please try again").into_tag());
            return None;
        }
        if let Some(player) = self.player_mut(id) {
            player.login.pending = Some(request);
        }
        Some(request)
    }

    pub(super) fn auth_login(&mut self, id: ConnectionId, password: &str) {
        if !self.gate(id, "login") {
            return;
        }
        if let Some(player) = self.player(id)
            && player.authenticated()
        {
            self.tell_player(id, &Text::literal("You are already logged in!").into_tag());
            return;
        }
        let (_, stored) = self.stored_hash(id, "login");
        let Some(stored) = stored else {
            return;
        };
        let algorithm = self.auth.as_ref().map_or(AuthHash::Sha256, |auth| auth.hash);
        self.spawn_check(id, stored, password.to_owned(), Requested::Login, algorithm);
    }

    pub(super) fn auth_register(&mut self, id: ConnectionId, arguments: &str) {
        if !self.gate(id, "register") {
            return;
        }
        let Some(player) = self.player(id) else {
            return;
        };
        let name = player.profile.name.clone();
        let Some(auth) = &self.auth else {
            return;
        };
        if auth.store.account(&name).is_some() {
            self.tell_player(id, &Text::literal("You are already registered!").into_tag());
            return;
        }
        let algorithm = auth.hash;
        self.spawn_check(id, String::new(), arguments.to_owned(), Requested::Register, algorithm);
    }

    pub(super) fn auth_change_password(&mut self, id: ConnectionId, arguments: &str) {
        if !self.gate(id, "changepassword") {
            return;
        }
        let (_, stored) = self.stored_hash(id, "changepassword");
        let Some(stored) = stored else {
            return;
        };
        let algorithm = self.auth.as_ref().map_or(AuthHash::Sha256, |auth| auth.hash);
        self.spawn_check(id, stored, arguments.to_owned(), Requested::Change, algorithm);
    }

    pub(super) fn auth_unregister(&mut self, id: ConnectionId, password: &str) {
        if !self.gate(id, "unregister") {
            return;
        }
        let (_, stored) = self.stored_hash(id, "unregister");
        let Some(stored) = stored else {
            return;
        };
        let algorithm = self.auth.as_ref().map_or(AuthHash::Sha256, |auth| auth.hash);
        self.spawn_check(id, stored, password.to_owned(), Requested::Remove, algorithm);
    }

    /// Checks the player is connected, in the right login state, and registered for `command`.
    /// Answers with the account's stored hash when the command needs it.
    fn stored_hash(&mut self, id: ConnectionId, command: &str) -> (String, Option<String>) {
        let Some(player) = self.player(id) else {
            return (String::new(), None);
        };
        let name = player.profile.name.clone();
        let Some(auth) = &self.auth else {
            return (String::new(), None);
        };
        let Some(account) = auth.store.account(&name) else {
            self.tell_player(
                id,
                &Text::literal(&format!("You are not registered! Please register with /register <password> <password> before using /{command}")).into_tag(),
            );
            return (name, None);
        };
        (name, Some(account.hash))
    }

    fn gate(&mut self, id: ConnectionId, command: &str) -> bool {
        if self.player(id).is_none() {
            return false;
        }
        if self.auth.is_none() {
            self.tell_player(id, &Text::literal("Password login is not enabled on this server").into_tag());
            return false;
        }
        if command != "login" && command != "l" && command != "register" && command != "reg" && !self.peers.get(&id).is_some_and(|peer| matches!(&peer.listener, Listener::Play(player) if player.authenticated()))
        {
            self.tell_player(id, &Text::literal("You have to log in before using this command!").into_tag());
            return false;
        }
        true
    }

    pub(super) fn auth_resolved(&mut self, request: u64, id: ConnectionId, outcome: AuthOutcome) {
        let Some((session_seconds, max_attempts)) =
            self.auth.as_ref().map(|auth| (auth.session_seconds, auth.max_attempts))
        else {
            return;
        };
        if !self
            .auth
            .as_mut()
            .is_some_and(|auth| auth.pending.remove(&request) == Some(id))
        {
            return;
        }
        let ip = self
            .peers
            .get(&id)
            .map(|peer| ip_of(peer.address))
            .unwrap_or_default();
        let now = epoch_millis() / 1000;
        // The state change on the player happens first, then the database and the messages, so no
        // borrow of the player is held while the store and the connection are used.
        let Some(player) = self.player_mut(id) else {
            return;
        };
        if player.login.pending != Some(request) {
            return;
        }
        player.login.pending = None;
        let name = player.profile.name.clone();
        enum After {
            LoggedIn,
            Registered(String),
            Changed(String),
            Removed,
            Failed(String),
            Wrong(u32),
        }
        let after = match outcome {
            AuthOutcome::LoggedIn => {
                player.login.authenticated = true;
                player.login.attempts = 0;
                After::LoggedIn
            }
            AuthOutcome::Registered(hash) => {
                if hash.is_empty() {
                    After::Failed("Please use /register <password> <password>, with both passwords the same and at least 5 characters long".to_owned())
                } else {
                    player.login.authenticated = true;
                    player.login.attempts = 0;
                    After::Registered(hash)
                }
            }
            AuthOutcome::Changed(hash) => After::Changed(hash),
            AuthOutcome::TooShort => After::Failed("Your new password must be at least 5 characters long!".to_owned()),
            AuthOutcome::Removed => {
                player.login.authenticated = false;
                player.login.attempts = 0;
                After::Removed
            }
            AuthOutcome::Wrong => {
                player.login.attempts += 1;
                After::Wrong(player.login.attempts)
            }
        };
        let _ = player;
        match after {
            After::LoggedIn => {
                if let Some(auth) = &self.auth {
                    auth.store.logged_in(&name, &ip, now, session_seconds > 0);
                }
                self.tell_player(id, &Text::literal("You are now logged in!").into_tag());
                self.resync_player(id);
            }
            After::Registered(hash) => {
                let stored = self.auth.as_ref().is_some_and(|auth| {
                    auth.store.register(&name, &name, &hash, &ip, now).is_ok()
                });
                if stored {
                    if let Some(auth) = &self.auth {
                        auth.store.logged_in(&name, &ip, now, false);
                    }
                    self.tell_player(id, &Text::literal("You are now registered and logged in!").into_tag());
                    self.resync_player(id);
                } else {
                    if let Some(player) = self.player_mut(id) {
                        player.login.authenticated = false;
                    }
                    self.tell_player(id, &Text::literal("Could not register you, please try again").into_tag());
                }
            }
            After::Changed(hash) => {
                let changed = self
                    .auth
                    .as_ref()
                    .map_or(0, |auth| auth.store.set_password(&name, &hash).unwrap_or(0))
                    > 0;
                self.tell_player(
                    id,
                    &Text::literal(if changed {
                        "Your password has been changed!"
                    } else {
                        "Could not change your password, please try again"
                    })
                    .into_tag(),
                );
            }
            After::Removed => {
                let removed = self.auth.as_ref().map_or(0, |auth| auth.store.remove(&name).unwrap_or(0)) > 0;
                self.tell_player(
                    id,
                    &Text::literal(if removed {
                        "Your account has been removed! Register again with /register <password> <password>"
                    } else {
                        "Could not remove your account, please try again"
                    })
                    .into_tag(),
                );
            }
            After::Failed(message) => {
                self.tell_player(id, &Text::literal(&message).into_tag());
            }
            After::Wrong(attempts) => {
                if attempts >= max_attempts {
                    self.disconnect(id, Component::Text("Too many wrong passwords!".to_owned()));
                    return;
                }
                self.tell_player(
                    id,
                    &Text::literal(&format!(
                        "Wrong password! {}/{} attempts left, use /login <password>",
                        max_attempts - attempts,
                        max_attempts
                    ))
                    .into_tag(),
                );
            }
        }
    }

    /// Moves the freshly logged-in player back to where the server last saw them, since their
    /// movement packets were held back while they were unauthenticated.
    fn resync_player(&mut self, id: ConnectionId) {
        let Some(peer) = self.peers.get_mut(&id) else {
            return;
        };
        let Listener::Play(player) = &mut peer.listener else {
            return;
        };
        player.resync_position(&self.shared, &peer.commands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // AuthMe's own hashing formats, checked against hashes the plugin produced.
    #[test]
    fn authme_sha256_hashes_round_trip() {
        let stored = "$SHA$0123456789abcdef$710eeee9d034081c0c89276572d3ca0f504eef8bd3184877c78e73f275f1bef6";
        assert!(verify_password("Password123", stored));
        assert!(!verify_password("Password124", stored));
        let hashed = hash_password("Password123", AuthHash::Sha256);
        assert!(hashed.starts_with("$SHA$"));
        assert!(verify_password("Password123", &hashed));
        assert!(!verify_password("Password124", &hashed));
    }

    #[test]
    fn bcrypt_hashes_round_trip() {
        let hashed = hash_password("Password123", AuthHash::Bcrypt);
        assert!(hashed.starts_with("$2"));
        assert_eq!(hashed.len(), 60);
        assert!(verify_password("Password123", &hashed));
        assert!(!verify_password("Password124", &hashed));
        // AuthMe's bcrypt and BCRYPT2Y variants verify as well
        let stored = bcrypt::hash("SharedSecret", 4).unwrap().replacen("$2b$", "$2a$", 1);
        assert!(verify_password("SharedSecret", &stored));
        assert!(verify_password("SharedSecret", &stored.replacen("$2a$", "$2y$", 1)));
    }

    #[test]
    fn argon2_hashes_round_trip() {
        let hashed = hash_password("Password123", AuthHash::Argon2Id);
        assert!(hashed.starts_with("$argon2id$"));
        assert!(verify_password("Password123", &hashed));
        assert!(!verify_password("Password124", &hashed));
    }

    #[test]
    fn legacy_md5_hashes_verify() {
        assert!(verify_password("Password123", "42f749ade7f9e195bf475f37a44cafcb"));
        assert!(verify_password("Password123", "fcab925c4b876e32e6bc8f72560bb86e"));
        assert!(!verify_password("Password124", "42f749ade7f9e195bf475f37a44cafcb"));
    }

    #[test]
    fn unknown_hashes_do_not_verify() {
        assert!(!verify_password("Password123", ""));
        assert!(!verify_password("Password123", "plaintext"));
        assert!(!verify_password("Password123", "$SHA$short"));
    }

    // The database layout AuthMeReloaded writes, read and written back the same way.
    #[test]
    fn authme_database_round_trips() {
        let dir = std::env::temp_dir().join(format!("calcite-authme-roundtrip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let store = AuthStore::open(&dir.join("authme.db")).expect("the database opens");
        let now = 1_700_000_000;
        store
            .register("Notch", "Notch", "$SHA$0123456789abcdef$710eeee9d034081c0c89276572d3ca0f504eef8bd3184877c78e73f275f1bef6", "10.0.0.1", now)
            .expect("registration stores");
        let account = store.account("notch").expect("accounts are found by lowercase name");
        assert_eq!(account.hash, "$SHA$0123456789abcdef$710eeee9d034081c0c89276572d3ca0f504eef8bd3184877c78e73f275f1bef6");
        assert!(!account.has_session);
        store.logged_in("Notch", "10.0.0.2", now + 1, true);
        let account = store.account("Notch").expect("the account is still there");
        assert_eq!(account.lastlogin, Some(now + 1));
        assert!(account.has_session);
        assert!(store.set_password("Notch", "$2a$10$usesomesillystringfore7hnb2uK0mydHg5i2SqfvsmmXJdGW.Krnn").expect("passwords update") > 0);
        store.logged_out("Notch", true);
        assert!(!store.account("Notch").expect("still there").hash.starts_with("$SHA$"));
        assert!(store.remove("Notch").expect("accounts delete") > 0);
        assert!(store.account("Notch").is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn authme_database_is_reopened_by_authme_rules() {
        let dir = std::env::temp_dir().join(format!("calcite-authme-existing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        // A database AuthMe made on an old version: it lacks the newer columns.
        let connection = Connection::open(dir.join("authme.db")).expect("sqlite opens");
        connection
            .execute(
                "CREATE TABLE authme (id INTEGER AUTO_INCREMENT, username VARCHAR(255) NOT NULL UNIQUE, CONSTRAINT table_const_prim PRIMARY KEY (id))",
                (),
            )
            .expect("the old database is set up");
        connection
            .execute("ALTER TABLE authme ADD COLUMN realname VARCHAR(255) NOT NULL DEFAULT 'Player'", ())
            .expect("the old columns are added");
        connection
            .execute("ALTER TABLE authme ADD COLUMN password VARCHAR(255) NOT NULL DEFAULT ''", ())
            .expect("the old columns are added");
        connection
            .execute(
                "INSERT INTO authme (username, realname, password) VALUES ('moved', 'Moved', '$SHA$0123456789abcdef$710eeee9d034081c0c89276572d3ca0f504eef8bd3184877c78e73f275f1bef6')",
                (),
            )
            .expect("the old account is stored");
        drop(connection);
        let store = AuthStore::open(&dir.join("authme.db")).expect("old databases open");
        assert!(store.account("Moved").is_some());
        // The columns AuthMe adds on its own startup appear here too, so the file keeps working
        // when it is copied back to a Bukkit server.
        let columns: Vec<String> = store
            .connection
            .prepare("PRAGMA table_info(authme)")
            .expect("pragma runs")
            .query_map([], |row| row.get::<_, String>(1))
            .expect("columns read")
            .collect::<Result<_, _>>()
            .expect("columns list");
        for column in ["regdate", "x", "y", "z", "world", "yaw", "pitch", "email", "isLogged", "hasSession"] {
            assert!(columns.iter().any(|known| known == column), "column {column} was added");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
