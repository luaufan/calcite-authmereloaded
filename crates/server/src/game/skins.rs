use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread;

use calcite_java::uuid::uuid_to_string;
use calcite_protocol::play::{player_info_add, player_info_remove};
use calcite_protocol::Property;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::Game;
use super::text::Text;
use crate::messages::{ConnectionId, Profile};
use crate::properties::ServerProperties;

const SKIN_FETCH_THREAD: &str = "SkinFetcher-";
const DATA_VERSION: i64 = 2;
const CACHE_DATA_VERSION: i64 = 1;

/// Which kind of saved selection a player has, mirroring SkinsRestorer's skin types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Player,
    Custom,
    Url,
}

impl Kind {
    fn parse(text: &str) -> Kind {
        match text {
            "CUSTOM" => Kind::Custom,
            "URL" => Kind::Url,
            _ => Kind::Player,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Player => "PLAYER",
            Kind::Custom => "CUSTOM",
            Kind::Url => "URL",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Variant {
    Classic,
    Slim,
}

impl Variant {
    fn parse(text: &str) -> Variant {
        if text == "SLIM" {
            Variant::Slim
        } else {
            Variant::Classic
        }
    }

    fn name(self) -> &'static str {
        match self {
            Variant::Classic => "CLASSIC",
            Variant::Slim => "SLIM",
        }
    }
}

/// A saved skin choice: which skin to show, not the textures themselves.
struct Selection {
    identifier: String,
    kind: Kind,
    variant: Variant,
}

/// The whole skin state: the SkinsRestorer data folder plus pending skin fetches.
pub struct Skins {
    dir: PathBuf,
    pending: HashMap<u64, ConnectionId>,
    next_request: u64,
}

impl Skins {
    pub fn open(properties: &ServerProperties) -> Skins {
        Skins {
            dir: PathBuf::from(&properties.skin_database),
            pending: HashMap::new(),
            next_request: 0,
        }
    }

    /// Drops every pending fetch of a player who has left.
    pub(in crate::game) fn forget(&mut self, id: ConnectionId) {
        self.pending.retain(|_, pending| *pending != id);
    }
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn write_json(path: &Path, value: &Value) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string(value) {
        let _ = std::fs::write(path, text);
    }
}

fn texture_property(value: &str, signature: Option<&str>) -> Property {
    Property {
        name: "textures".to_owned(),
        value: value.to_owned(),
        signature: signature.map(str::to_owned),
    }
}

fn textures_of(profile: &Profile) -> Option<Property> {
    profile.properties.iter().find(|property| property.name == "textures").cloned()
}

/// The skin variant encoded in a texture property, decoded from its base64 payload.
fn variant_of(property: &Property) -> Variant {
    let decoded = base64_decode(&property.value).unwrap_or_default();
    let model = serde_json::from_slice::<Value>(&decoded)
        .ok()
        .and_then(|value| {
            value
                .get("textures")
                .and_then(|textures| textures.get("SKIN"))
                .and_then(|skin| skin.get("metadata"))
                .and_then(|metadata| metadata.get("model"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    if model == "slim" {
        Variant::Slim
    } else {
        Variant::Classic
    }
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for byte in text.bytes().filter(|byte| !matches!(byte, b'\n' | b'\r')) {
        if byte == b'=' {
            break;
        }
        let value = ALPHABET.iter().position(|&known| known == byte)? as u32;
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
        }
    }
    Some(bytes)
}

/// The saved selection of a player, from any SkinsRestorer storage version.
fn selection(dir: &Path, profile: &Profile) -> Option<Selection> {
    let uuid = uuid_to_string(profile.id);
    // SkinsRestorer 15: the whole record hangs off the player's UUID.
    if let Some(record) = read_json(&dir.join("players").join(format!("{uuid}.player")))
        && let Some(identifier) = record.get("skinIdentifier").filter(|value| !value.is_null())
    {
        return Some(Selection {
            identifier: identifier.get("identifier")?.as_str()?.to_owned(),
            kind: Kind::parse(identifier.get("type").and_then(Value::as_str).unwrap_or("PLAYER")),
            variant: Variant::parse(identifier.get("skinVariant").and_then(Value::as_str).unwrap_or("CLASSIC")),
        });
    }
    let name = profile.name.to_lowercase();
    // SkinsRestorer 15 keeps 14.x records in its legacy folders after migrating them.
    if let Some(record) = read_json(&dir.join("legacy").join("players").join(format!("{name}.legacyplayer")))
        && let Some(skin) = record.get("skinName").and_then(Value::as_str)
    {
        return Some(Selection {
            identifier: skin.to_owned(),
            kind: Kind::Custom,
            variant: Variant::Classic,
        });
    }
    // SkinsRestorer 14 wrote the chosen skin name as the plain content of a file named after the player.
    if let Ok(skin) = std::fs::read_to_string(dir.join("Players").join(format!("{name}.player"))) {
        let skin = skin.trim().to_owned();
        if !skin.is_empty() {
            return Some(Selection {
                identifier: skin,
                kind: Kind::Custom,
                variant: Variant::Classic,
            });
        }
    }
    None
}

/// The cached textures of the player's saved skin, as SkinsRestorer 15 stores them.
fn cached(dir: &Path, profile: &Profile) -> Option<Property> {
    let uuid = uuid_to_string(profile.id);
    let record = read_json(&dir.join("skins").join(format!("{uuid}.playerskin")))?;
    Some(texture_property(record.get("value")?.as_str()?, record.get("signature").and_then(Value::as_str)))
}

/// A named server skin, from any SkinsRestorer storage version.
fn custom_skin(dir: &Path, name: &str) -> Option<Property> {
    for path in [
        dir.join("skins").join(format!("{name}.customskin")),
        dir.join("legacy").join("skins").join(format!("{name}.legacyskin")),
    ] {
        if let Some(record) = read_json(&path) {
            return Some(texture_property(
                record.get("value")?.as_str()?,
                record.get("signature").and_then(Value::as_str),
            ));
        }
    }
    // SkinsRestorer 14 kept the texture value on the first line of a text file and its signature on the second.
    let text = std::fs::read_to_string(dir.join("Skins").join(format!("{name}.skin"))).ok()?;
    let mut lines = text.lines();
    let value = lines.next()?.trim();
    if value.is_empty() {
        return None;
    }
    Some(texture_property(value, lines.next().map(str::trim)))
}

fn url_skin(dir: &Path, url: &str, variant: Variant) -> Option<Property> {
    let digest = Sha256::digest(url.as_bytes());
    let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let record = read_json(&dir.join("skins").join(format!("{hash}_{}.urlskin", variant.name())))?;
    Some(texture_property(
        record.get("value")?.as_str()?,
        record.get("signature").and_then(Value::as_str),
    ))
}

/// Saves the player's choice in SkinsRestorer 15's format, keeping the other record fields.
fn save_selection(dir: &Path, profile: &Profile, selection: &Selection) {
    let path = dir.join("players").join(format!("{}.player", uuid_to_string(profile.id)));
    let uuid = uuid_to_string(profile.id);
    let mut record = read_json(&path).unwrap_or_else(|| {
        serde_json::json!({
            "uniqueId": uuid,
            "offlineModeWarningDismissed": false,
            "dataVersion": DATA_VERSION,
        })
    });
    record["uniqueId"] = Value::String(uuid);
    record["skinIdentifier"] = serde_json::json!({
        "identifier": selection.identifier,
        "skinVariant": selection.variant.name(),
        "type": selection.kind.name(),
    });
    record["dataVersion"] = Value::from(DATA_VERSION);
    write_json(&path, &record);
}

fn save_cached(dir: &Path, profile: &Profile, property: &Property) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);
    let path = dir.join("skins").join(format!("{}.playerskin", uuid_to_string(profile.id)));
    write_json(
        &path,
        &serde_json::json!({
            "uniqueId": uuid_to_string(profile.id),
            "lastKnownName": profile.name,
            "value": property.value,
            "signature": property.signature.clone().unwrap_or_default(),
            "timestamp": now,
            "dataVersion": CACHE_DATA_VERSION,
        }),
    );
}

fn remove_saved(dir: &Path, profile: &Profile) {
    let uuid = uuid_to_string(profile.id);
    let _ = std::fs::remove_file(dir.join("players").join(format!("{uuid}.player")));
    let _ = std::fs::remove_file(dir.join("skins").join(format!("{uuid}.playerskin")));
}

impl Game {
    pub(in crate::game) fn skin_dir(&self) -> Option<PathBuf> {
        self.shared
            .properties
            .skin_enabled
            .then(|| self.skins.as_ref().map(|skins| skins.dir.clone()))
            .flatten()
    }

    /// The saved skin to show a joining player, plus the name whose account skin to fetch when the
    /// saved choice points at another player.
    pub(super) fn skins_join(&mut self, id: ConnectionId, profile: &Profile) -> (Option<Vec<Property>>, Option<String>) {
        let _ = id;
        let Some(dir) = self.skin_dir() else {
            return (None, None);
        };
        let Some(selection) = selection(&dir, profile) else {
            return (None, None);
        };
        if let Some(property) = cached(&dir, profile) {
            return (Some(vec![property]), None);
        }
        match selection.kind {
            Kind::Player => (None, Some(selection.identifier)),
            Kind::Custom => (custom_skin(&dir, &selection.identifier).map(|property| vec![property]), None),
            Kind::Url => (url_skin(&dir, &selection.identifier, selection.variant).map(|property| vec![property]), None),
        }
    }

    /// Applies a skin (or the account's own textures again) and tells every player about it.
    pub(super) fn set_skin(&mut self, id: ConnectionId, skin: Option<Vec<Property>>) {
        let (removed, added) = {
            let Some(player) = self.player_mut(id) else {
                return;
            };
            player.skin = skin;
            let uuid = player.profile.id;
            let entry = player.entry();
            (
                player_info_remove(&[uuid]),
                player_info_add(&[entry]).expect("player names are short"),
            )
        };
        let viewers: Vec<ConnectionId> = self.in_game().map(|(other, _)| other).collect();
        for viewer in viewers {
            if let Some(peer) = self.peers.get(&viewer) {
                super::send(&peer.commands, removed.clone());
                super::send(&peer.commands, added.clone());
            }
        }
    }

    /// Fetches another player's account skin on a background thread and reports it back.
    pub(super) fn skin_request(&mut self, id: ConnectionId, name: &str) {
        let Some(skins) = &mut self.skins else {
            return;
        };
        let request = skins.next_request;
        skins.next_request += 1;
        skins.pending.insert(request, id);
        let services = std::sync::Arc::clone(&self.shared.services);
        let events = self.shared.events.clone();
        let name = name.to_lowercase();
        let spawned = thread::Builder::new()
            .name(format!("{SKIN_FETCH_THREAD}{}", request + 1))
            .spawn(move || {
                let profile = services
                    .find_profile_by_name(&name)
                    .and_then(|found| services.fetch_profile(found.id));
                let _ = events.send(crate::messages::Event::SkinResolved { request, id, profile });
            })
            .is_ok();
        if !spawned {
            if let Some(skins) = &mut self.skins {
                skins.pending.remove(&request);
            }
            self.tell_player(id, &Text::literal("Could not fetch that skin, please try again").into_tag());
        }
    }

    pub(super) fn skins_resolved(&mut self, request: u64, id: ConnectionId, profile: Option<Profile>) {
        let dir = match self.skins.as_mut() {
            Some(skins) => {
                if skins.pending.remove(&request) != Some(id) {
                    return;
                }
                skins.dir.clone()
            }
            None => return,
        };
        let Some(property) = profile.as_ref().and_then(textures_of) else {
            self.tell_player(
                id,
                &Text::literal("Could not fetch that skin: no account with that name, or the skin service is unavailable").into_tag(),
            );
            return;
        };
        if let Some(player) = self.player(id) {
            save_cached(&dir, &player.profile, &property);
        }
        self.set_skin(id, Some(vec![property]));
        self.tell_player(id, &Text::literal("Your skin has been updated!").into_tag());
    }

    /// Saves a fetched account skin as the player's choice, once its fetch comes back.
    pub(super) fn skin_persist(&mut self, id: ConnectionId, name: &str) {
        let Some(dir) = self.skin_dir() else {
            return;
        };
        if let Some(player) = self.player(id) {
            let selection = Selection {
                identifier: name.to_lowercase(),
                kind: Kind::Player,
                variant: Variant::Classic,
            };
            save_selection(&dir, &player.profile, &selection);
        }
    }

    /// `/skin <name>`: a named server skin if one exists, otherwise another player's account skin.
    pub(super) fn skin_set(&mut self, id: ConnectionId, name: &str) {
        let Some(dir) = self.skin_dir() else {
            return;
        };
        if let Some(property) = custom_skin(&dir, name) {
            if let Some(player) = self.player(id) {
                let selection = Selection {
                    identifier: name.to_owned(),
                    kind: Kind::Custom,
                    variant: variant_of(&property),
                };
                save_selection(&dir, &player.profile, &selection);
                save_cached(&dir, &player.profile, &property);
            }
            self.set_skin(id, Some(vec![property]));
            self.tell_player(id, &Text::literal(&format!("Your skin has been set to {name}!")).into_tag());
            return;
        }
        self.skin_persist(id, name);
        self.skin_request(id, name);
    }

    /// `/skin update`: resolves the saved choice again to pick up skin changes.
    pub(super) fn skin_update(&mut self, id: ConnectionId) {
        let Some(dir) = self.skin_dir() else {
            return;
        };
        let Some(player) = self.player(id) else {
            return;
        };
        let Some(selection) = selection(&dir, &player.profile) else {
            self.tell_player(id, &Text::literal("You have no saved skin to update! Use /skin <name>").into_tag());
            return;
        };
        let _ = player;
        match selection.kind {
            Kind::Player => self.skin_request(id, &selection.identifier),
            Kind::Custom | Kind::Url => {
                let property = match selection.kind {
                    Kind::Custom => custom_skin(&dir, &selection.identifier),
                    _ => url_skin(&dir, &selection.identifier, selection.variant),
                };
                match property {
                    Some(property) => {
                        if let Some(player) = self.player(id) {
                            save_cached(&dir, &player.profile, &property);
                        }
                        self.set_skin(id, Some(vec![property]));
                        self.tell_player(id, &Text::literal("Your skin has been updated!").into_tag());
                    }
                    None => self.tell_player(id, &Text::literal("The skin you saved no longer exists").into_tag()),
                }
            }
        }
    }

    /// `/skin clear`: back to the account's own skin.
    pub(super) fn skin_clear(&mut self, id: ConnectionId) {
        let Some(dir) = self.skin_dir() else {
            return;
        };
        if let Some(player) = self.player(id) {
            remove_saved(&dir, &player.profile);
        }
        self.set_skin(id, None);
        self.tell_player(id, &Text::literal("Your skin has been cleared!").into_tag());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Profile {
        Profile::offline("PlayerOne".to_owned())
    }

    fn store(name: &str) -> (std::path::PathBuf, Profile) {
        let dir = std::env::temp_dir().join(format!("calcite-skins-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        (dir, profile())
    }

    fn json(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().expect("parent folder")).expect("folder");
        std::fs::write(path, body).expect("json file");
    }

    const VALUE: &str = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly9leGFtcGxlL3NraW4ucG5nIn19fQ==";
    const SIGNATURE: &str = "signed-by-mojang";

    #[test]
    fn selections_round_trip_in_skinsrestorer_15_format() {
        let (dir, profile) = store("selections");
        let chosen = Selection {
            identifier: "Notch".to_owned(),
            kind: Kind::Player,
            variant: Variant::Classic,
        };
        save_selection(&dir, &profile, &chosen);
        let loaded = selection(&dir, &profile).expect("the selection is saved");
        assert_eq!(loaded.identifier, "Notch");
        assert_eq!(loaded.kind, Kind::Player);
        assert_eq!(loaded.variant, Variant::Classic);
        // the record keeps the fields SkinsRestorer itself writes
        let record = read_json(&dir.join("players").join(format!("{}.player", uuid_to_string(profile.id)))).expect("record");
        assert_eq!(record["uniqueId"], uuid_to_string(profile.id));
        assert_eq!(record["dataVersion"], 2);
        assert!(record.get("offlineModeWarningDismissed").is_some());
        // a cached skin hides in the skins folder and is picked up before anything else
        json(
            &dir.join("skins").join(format!("{}.playerskin", uuid_to_string(profile.id))),
            &format!("{{\"uniqueId\":\"{}\",\"lastKnownName\":\"PlayerOne\",\"value\":\"{VALUE}\",\"signature\":\"{SIGNATURE}\",\"timestamp\":1,\"dataVersion\":1}}", uuid_to_string(profile.id)),
        );
        let cached_property = cached(&dir, &profile).expect("the cache is read");
        assert_eq!(cached_property.value, VALUE);
        assert_eq!(cached_property.signature.as_deref(), Some(SIGNATURE));
        save_cached(&dir, &profile, &cached_property);
        assert!(cached(&dir, &profile).is_some());
        remove_saved(&dir, &profile);
        assert!(selection(&dir, &profile).is_none());
        assert!(cached(&dir, &profile).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn custom_skins_load_from_every_storage_version() {
        let (dir, profile) = store("custom");
        // SkinsRestorer 15
        json(
            &dir.join("skins").join("hero.customskin"),
            &format!("{{\"skinName\":\"hero\",\"displayName\":null,\"value\":\"{VALUE}\",\"signature\":\"{SIGNATURE}\",\"dataVersion\":1}}"),
        );
        let property = custom_skin(&dir, "hero").expect("15 custom skins load");
        assert_eq!(property.value, VALUE);
        assert_eq!(property.signature.as_deref(), Some(SIGNATURE));
        std::fs::remove_dir_all(dir.join("skins")).expect("clean slate");

        // SkinsRestorer 15's legacy folder, where it files 14.x data after migrating it
        json(
            &dir.join("legacy").join("skins").join("hero.legacyskin"),
            &format!("{{\"skinName\":\"hero\",\"value\":\"{VALUE}\",\"signature\":\"{SIGNATURE}\",\"dataVersion\":1}}"),
        );
        let property = custom_skin(&dir, "hero").expect("migrated skins load");
        assert_eq!(property.value, VALUE);
        std::fs::remove_dir_all(dir.join("legacy")).expect("clean slate");

        // SkinsRestorer 14: value and signature on the first two lines of a text file
        json(&dir.join("Skins").join("hero.skin"), &format!("{VALUE}\n{SIGNATURE}\n"));
        let property = custom_skin(&dir, "hero").expect("14 skins load");
        assert_eq!(property.value, VALUE);
        assert_eq!(property.signature.as_deref(), Some(SIGNATURE));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn legacy_player_selections_load() {
        let (dir, profile) = store("legacy");
        // SkinsRestorer 15 keeps migrated 14.x player records under legacy/players
        json(
            &dir.join("legacy").join("players").join("playerone.legacyplayer"),
            "{\"playerName\":\"playerone\",\"skinName\":\"hero\",\"dataVersion\":1}",
        );
        let loaded = selection(&dir, &profile).expect("the legacy record is found");
        assert_eq!(loaded.identifier, "hero");
        assert_eq!(loaded.kind, Kind::Custom);
        std::fs::remove_dir_all(dir.join("legacy")).expect("clean slate");

        // SkinsRestorer 14: the chosen skin name is the whole content of a file named after the player
        json(&dir.join("Players").join("playerone.player"), "hero\n");
        let loaded = selection(&dir, &profile).expect("the 14 player record is found");
        assert_eq!(loaded.identifier, "hero");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn url_skins_load_from_their_hashed_files() {
        let (dir, profile) = store("url");
        let url = "https://example.com/skin.png";
        let digest = Sha256::digest(url.as_bytes());
        let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        json(
            &dir.join("skins").join(format!("{hash}_CLASSIC.urlskin")),
            &format!("{{\"url\":\"{url}\",\"mineSkinId\":\"123\",\"value\":\"{VALUE}\",\"signature\":\"{SIGNATURE}\",\"skinVariant\":\"CLASSIC\",\"dataVersion\":1}}"),
        );
        let property = url_skin(&dir, url, Variant::Classic).expect("url skins load");
        assert_eq!(property.value, VALUE);
        assert!(url_skin(&dir, url, Variant::Slim).is_none());
        std::fs::remove_dir_all(&dir).ok();
        let _ = profile;
    }

    #[test]
    fn skin_variants_come_from_the_texture_payload() {
        let classic = variant_of(&texture_property("eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6IngifX19", None));
        assert_eq!(classic, Variant::Classic);
        let slim = variant_of(&texture_property(
            "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6IngiLCJtZXRhZGF0YSI6eyJtb2RlbCI6InNsaW0ifX19fQ==",
            None,
        ));
        assert_eq!(slim, Variant::Slim);
    }
}
