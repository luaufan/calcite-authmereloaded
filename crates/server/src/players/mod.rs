mod changes;
mod entries;
mod old_users;
mod stored;
mod user_cache;

use std::net::{IpAddr, SocketAddr};
use std::path::Path;

use calcite_java::date::{JavaDate, ban_date};
use calcite_java::uuid::uuid_to_string;
use calcite_protocol::Component;

use crate::log;
use crate::management::Notifier;
use crate::messages::Profile;
use crate::properties::ServerProperties;
use entries::{IpBan, Op, UserBan, name_and_id};
use stored::{Entry, LoadError, StoredList};

pub use entries::BanDetails;
pub use old_users::{OldUsers, mob_owner, old_lists_removed};
pub use user_cache::{Cached, UserCache};

pub const USER_CACHE: &str = "usercache.json";
const BANNED_PLAYERS: &str = "banned-players.json";
const BANNED_IPS: &str = "banned-ips.json";
const OPS: &str = "ops.json";
const WHITELIST: &str = "whitelist.json";
const EXPIRED_USER_BAN: &str = "java.lang.NullPointerException: Cannot invoke \"net.minecraft.server.players.UserBanListEntry.getReasonMessage()\" because \"ban\" is null";
const EXPIRED_IP_BAN: &str = "java.lang.NullPointerException: Cannot invoke \"net.minecraft.server.players.IpBanListEntry.getReasonMessage()\" because \"ban\" is null";

pub struct PlayerLists {
    max_players: i32,
    hosted: Option<Hosted>,
    notifier: Notifier,
    bans: StoredList<UserBan>,
    ip_bans: StoredList<IpBan>,
    ops: StoredList<Op>,
    whitelist: StoredList<Profile>,
}

impl PlayerLists {
    pub fn load(properties: &ServerProperties) -> Result<PlayerLists, String> {
        let now = JavaDate::now();
        let bans = load_ban_list(BANNED_PLAYERS, "user banlist", |object| {
            UserBan::parse(object, now)
        })?;
        save(&bans, "user banlist");
        let ip_bans = load_ban_list(BANNED_IPS, "ip banlist", |object| IpBan::parse(object, now))?;
        save(&ip_bans, "ip banlist");
        let ops = load_list(OPS, "operators list", Op::parse);
        let whitelist = load_whitelist();
        save(&ops, "operators list");
        if !Path::new(WHITELIST).exists() {
            save(&whitelist, "white-list");
        }
        Ok(PlayerLists {
            max_players: properties.max_players,
            hosted: None,
            notifier: Notifier::default(),
            bans,
            ip_bans,
            ops,
            whitelist,
        })
    }

    pub fn unloaded(max_players: i32) -> PlayerLists {
        PlayerLists {
            max_players,
            hosted: None,
            notifier: Notifier::default(),
            bans: StoredList::new(Path::new(BANNED_PLAYERS)),
            ip_bans: StoredList::new(Path::new(BANNED_IPS)),
            ops: StoredList::new(Path::new(OPS)),
            whitelist: StoredList::new(Path::new(WHITELIST)),
        }
    }

    pub fn can_login(
        &mut self,
        address: SocketAddr,
        profile: &Profile,
        in_game: &[u128],
        white_list: bool,
    ) -> Result<Option<Component>, &'static str> {
        if self.is_owner(profile.id) && in_game.contains(&profile.id) {
            return Ok(Some(Component::translatable("multiplayer.disconnect.name_taken", Vec::new())));
        }
        let now = JavaDate::now();
        let key = uuid_to_string(profile.id);
        if self.bans.contains(&key) {
            self.bans.remove_expired(|ban| ban.details.expired(now));
            let ban = self.bans.get(&key).ok_or(EXPIRED_USER_BAN)?;
            return Ok(Some(banned(
                "multiplayer.disconnect.banned.reason",
                "multiplayer.disconnect.banned.expiration",
                &ban.details,
            )));
        }
        if white_list && !self.ops.contains(&key) && !self.whitelist.contains(&key) {
            return Ok(Some(Component::translatable(
                "multiplayer.disconnect.not_whitelisted",
                Vec::new(),
            )));
        }
        let ip = ip_key(address);
        if self.ip_bans.contains(&ip) {
            self.ip_bans.remove_expired(|ban| ban.details.expired(now));
            let ban = self.ip_bans.get(&ip).ok_or(EXPIRED_IP_BAN)?;
            return Ok(Some(banned(
                "multiplayer.disconnect.banned_ip.reason",
                "multiplayer.disconnect.banned_ip.expiration",
                &ban.details,
            )));
        }
        let bypasses = self
            .ops
            .get(&key)
            .is_some_and(|op| op.bypasses_player_limit);
        let full =
            i64::try_from(in_game.len()).unwrap_or(i64::MAX) >= i64::from(self.max_players);
        Ok((full && !bypasses)
            .then(|| Component::translatable("multiplayer.disconnect.server_full", Vec::new())))
    }
}

impl PlayerLists {
    pub fn host(&mut self, hosted: Hosted) {
        self.hosted = Some(hosted);
    }

    pub fn set_hosted_commands(&mut self, allow_commands: bool, guest_command_access: bool) {
        if let Some(hosted) = &mut self.hosted {
            hosted.allow_commands = allow_commands;
            hosted.guest_command_access = guest_command_access;
        }
    }

    pub fn is_owner(&self, id: u128) -> bool {
        self.hosted.as_ref().is_some_and(|hosted| hosted.owner == id)
    }

    pub fn is_op(&self, id: u128) -> bool {
        self.ops.contains(&uuid_to_string(id)) || self.hosted.as_ref().is_some_and(|hosted| hosted.owner == id && hosted.allow_commands)
    }

    pub fn op_level(&self, id: u128) -> u8 {
        match &self.hosted {
            Some(hosted) if hosted.owner == id && self.is_op(id) => return hosted.owner_level,
            Some(hosted) if hosted.owner != id && hosted.allow_commands => {
                return if hosted.guest_command_access { hosted.guest_level } else { 0 };
            }
            _ => {}
        }
        self.ops.get(&uuid_to_string(id)).map_or(0, Op::level)
    }

    pub fn op_names(&self) -> Vec<&str> {
        self.ops.entries().into_iter().map(|(_, op)| op.name()).collect()
    }

    pub fn is_banned(&self, id: u128) -> bool {
        self.bans.contains(&uuid_to_string(id))
    }

    pub fn is_ip_banned(&self, ip: &str) -> bool {
        self.ip_bans.contains(ip)
    }

    pub fn user_bans(&self) -> Vec<(&str, &BanDetails)> {
        self.bans
            .entries()
            .into_iter()
            .map(|(_, ban)| (ban.user.name.as_str(), &ban.details))
            .collect()
    }

    pub fn ip_bans(&self) -> Vec<(&str, &BanDetails)> {
        self.ip_bans
            .entries()
            .into_iter()
            .map(|(ip, ban)| (ip, &ban.details))
            .collect()
    }

    pub fn is_whitelisted(&self, id: u128) -> bool {
        self.whitelist.contains(&uuid_to_string(id))
    }

    pub fn whitelist_names(&self) -> Vec<String> {
        self.whitelist
            .entries()
            .into_iter()
            .map(|(_, user)| user.name.clone())
            .collect()
    }

    pub fn reload_whitelist(&mut self) {
        let error = stored::reload(&mut self.whitelist, parse_whitelisted);
        warn_unloaded("white-list", error);
    }
}

pub struct Hosted {
    pub owner: u128,
    pub owner_level: u8,
    pub guest_level: u8,
    pub allow_commands: bool,
    pub guest_command_access: bool,
}

pub(super) fn name_and_id_of(user: &Profile) -> Profile {
    Profile {
        id: user.id,
        name: user.name.clone(),
        properties: Vec::new(),
    }
}

fn load_whitelist() -> StoredList<Profile> {
    load_list(WHITELIST, "white-list", parse_whitelisted)
}

fn parse_whitelisted(object: &serde_json::Map<String, serde_json::Value>) -> Result<Option<(String, Profile)>, String> {
    Ok(name_and_id(object)?.map(|user| (uuid_to_string(user.id), user)))
}

fn load_ban_list<T>(
    path: &str,
    what: &str,
    parse: impl Fn(&serde_json::Map<String, serde_json::Value>) -> Result<Option<(String, T)>, String>,
) -> Result<StoredList<T>, String> {
    let (list, error) = stored::load(Path::new(path), parse);
    match error {
        None => Ok(list),
        Some(LoadError::Io(error)) => {
            log::warn(&format!("Failed to load {what}: \n{error}"));
            Ok(list)
        }
        Some(LoadError::Invalid(message)) => Err(message),
    }
}

fn load_list<T>(
    path: &str,
    what: &str,
    parse: impl Fn(&serde_json::Map<String, serde_json::Value>) -> Result<Option<(String, T)>, String>,
) -> StoredList<T> {
    let (list, error) = stored::load(Path::new(path), parse);
    warn_unloaded(what, error);
    list
}

fn warn_unloaded(what: &str, error: Option<LoadError>) {
    if let Some(error) = error {
        log::warn(&format!("Failed to load {what}: \n{}", error.describe()));
    }
}

fn save<T: Entry>(list: &StoredList<T>, what: &str) {
    if let Err(error) = list.save() {
        log::warn(&format!("Failed to save {what}: \n{error}"));
    }
}

fn banned(
    reason_key: &'static str,
    expiration_key: &'static str,
    details: &BanDetails,
) -> Component {
    let reason = details.reason.clone().map_or_else(
        || Component::translatable("multiplayer.disconnect.banned.reason.default", Vec::new()),
        Component::Text,
    );
    let extra = details
        .expires
        .map(|expires| {
            let date = ban_date(expires);
            Component::translatable(expiration_key, vec![Component::Text(date)])
        })
        .into_iter()
        .collect();
    Component::Translatable {
        key: reason_key,
        args: vec![reason],
        extra,
    }
}

fn ip_key(address: SocketAddr) -> String {
    match address.ip().to_canonical() {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => format!("[{:x}", ip.segments()[0]),
    }
}
