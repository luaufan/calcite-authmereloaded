use calcite_data::{BlockState, Direction};
use calcite_loot::loot_table;
use calcite_items::ItemStack;
use calcite_java::{hash_map_order, uuid_hash};
use calcite_loot::{EntityParams, LootParams, roll};
use calcite_random::RandomSource;

use super::Level;
use super::block_entities::{Data, Vault};
use super::blocks::{Pos, UPDATE_ALL, sound_event};
use super::drops::center;
use super::explorer_maps::Exploring;
use super::interaction::{is_true, value, with};

const STATE: &str = "vault_state";
const OMINOUS: &str = "ominous";
const INACTIVE: &str = "inactive";
const ACTIVE: &str = "active";
const UNLOCKING: &str = "unlocking";
const EJECTING: &str = "ejecting";
const DISPLAY_PERIOD: i64 = 20;
const STATE_DELAY: i64 = 20;
const UNLOCKING_DELAY: i64 = 14;
const FAIL_SOUND_BUFFER: i64 = 15;
const MAX_REWARDED: usize = 128;
const ACTIVATE_EVENT: i32 = 3015;
const DEACTIVATE_EVENT: i32 = 3016;
const EJECT_EVENT: i32 = 3017;
const EJECT_HEIGHT: f64 = 1.2;
const EJECT_ACCURACY: f64 = 2.0;
const INSERT_ITEM: &str = "minecraft:block.vault.insert_item";
const INSERT_FAIL: &str = "minecraft:block.vault.insert_item_fail";
const REJECT_REWARDED: &str = "minecraft:block.vault.reject_rewarded_player";
const OPEN_SHUTTER: &str = "minecraft:block.vault.open_shutter";
const CLOSE_SHUTTER: &str = "minecraft:block.vault.close_shutter";
const EJECT_ITEM: &str = "minecraft:block.vault.eject_item";

fn can_eject(vault: &Vault, state: &str) -> bool {
    !vault.config.key_item.is_empty() && state != INACTIVE
}

impl Level {
    fn vault_mut(&mut self, pos: Pos) -> Option<&mut Vault> {
        match &mut self.block_entity_mut(pos)?.data {
            Data::Vault(vault) => Some(vault),
            _ => None,
        }
    }

    pub(in crate::world) fn tick_vault(&mut self, pos: Pos) {
        let state = self.block(pos);
        let current = value(state, STATE).unwrap_or(INACTIVE);
        let game_time = self.game_time();
        if game_time % DISPLAY_PERIOD == 0 && current == ACTIVE {
            self.cycle_vault_display(pos, current);
        }
        if self.vault_mut(pos).is_some_and(|vault| game_time >= vault.server.resumes_at) {
            let to = self.next_vault_state(pos, current, game_time);
            let next = with(state, STATE, to);
            if next != state {
                self.set_vault_state(pos, state, next);
            }
        }
        let Some(vault) = self.vault_mut(pos) else {
            return;
        };
        let (server, shared) = (vault.server.dirty, vault.shared.dirty);
        vault.server.dirty = false;
        vault.shared.dirty = false;
        if server || shared {
            self.block_entity_changed(pos);
            if shared {
                self.send_block_updated(pos);
            }
        }
    }

    fn next_vault_state(&mut self, pos: Pos, current: &'static str, game_time: i64) -> &'static str {
        let Some(vault) = self.vault_mut(pos) else {
            return current;
        };
        let (activation, deactivation) = (vault.config.activation_range, vault.config.deactivation_range);
        match current {
            INACTIVE => self.vault_state_for_players(pos, activation, game_time),
            ACTIVE => self.vault_state_for_players(pos, deactivation, game_time),
            UNLOCKING => {
                pause_vault(vault, game_time + STATE_DELAY);
                EJECTING
            }
            _ if vault.server.items_to_eject.is_empty() => {
                vault.server.total_ejections = 0;
                vault.server.dirty = true;
                self.vault_state_for_players(pos, deactivation, game_time)
            }
            _ => {
                let progress = ejection_progress(vault);
                let item = vault.server.items_to_eject.pop();
                vault.server.dirty = true;
                let next = vault.server.items_to_eject.last().cloned();
                set_display(vault, next);
                pause_vault(vault, game_time + STATE_DELAY);
                if let Some(item) = item {
                    self.eject_vault_item(pos, item, progress);
                }
                EJECTING
            }
        }
    }

    fn vault_state_for_players(&mut self, pos: Pos, range: f64, game_time: i64) -> &'static str {
        self.connect_vault_players(pos, range);
        let Some(vault) = self.vault_mut(pos) else {
            return INACTIVE;
        };
        pause_vault(vault, game_time + STATE_DELAY);
        if vault.shared.connected_players.is_empty() { INACTIVE } else { ACTIVE }
    }

    pub(in crate::world) fn connect_vault_players(&mut self, pos: Pos, range: f64) {
        let near: Vec<u128> = self
            .block_entity_rules
            .players
            .iter()
            .filter(|player| closer_than(player.position.map(|axis| axis.floor() as i32), pos, range))
            .map(|player| player.uuid)
            .collect();
        let Some(vault) = self.vault_mut(pos) else {
            return;
        };
        let mut connected: Vec<u128> = Vec::new();
        for uuid in near.into_iter().filter(|uuid| !vault.server.rewarded_players.contains(uuid)) {
            if !connected.contains(&uuid) {
                connected.push(uuid);
            }
        }
        let hashes: Vec<i32> = connected.iter().map(|&uuid| uuid_hash(uuid)).collect();
        let ordered: Vec<u128> = hash_map_order(&hashes).into_iter().map(|index| connected[index]).collect();
        let same = ordered.len() == vault.shared.connected_players.len() && ordered.iter().all(|uuid| vault.shared.connected_players.contains(uuid));
        if !same {
            vault.shared.connected_players = ordered;
            vault.shared.dirty = true;
        }
    }

    fn set_vault_state(&mut self, pos: Pos, from: BlockState, to: BlockState) {
        self.set_block(pos, to, UPDATE_ALL);
        let ominous = is_true(to, OMINOUS);
        if value(from, STATE) == Some(EJECTING) {
            self.play_sound(sound_event(CLOSE_SHUTTER), pos, 1.0, 1.0);
        }
        match value(to, STATE).unwrap_or(INACTIVE) {
            INACTIVE => {
                if let Some(vault) = self.vault_mut(pos) {
                    set_display(vault, None);
                }
                self.level_event(DEACTIVATE_EVENT, pos, i32::from(ominous));
            }
            ACTIVE => {
                if self.vault_mut(pos).is_some_and(|vault| vault.shared.display_item.is_none()) {
                    self.cycle_vault_display(pos, ACTIVE);
                }
                self.level_event(ACTIVATE_EVENT, pos, i32::from(ominous));
            }
            UNLOCKING => self.play_sound(sound_event(INSERT_ITEM), pos, 1.0, 1.0),
            _ => self.play_sound(sound_event(OPEN_SHUTTER), pos, 1.0, 1.0),
        }
    }

    fn cycle_vault_display(&mut self, pos: Pos, state: &str) {
        let Some(vault) = self.vault_mut(pos) else {
            return;
        };
        if !can_eject(vault, state) {
            set_display(vault, None);
            return;
        }
        let table = vault.config.display_table.clone().unwrap_or_else(|| vault.config.loot_table.clone());
        let shown = self.random_display_item(pos, &table);
        if let Some(vault) = self.vault_mut(pos) {
            set_display(vault, shown);
        }
    }

    fn random_display_item(&mut self, pos: Pos, table: &str) -> Option<ItemStack> {
        let table = loot_table(table)?;
        let mut random = self.random.clone();
        let mut results = {
            let exploring = Exploring::new(self);
            let params = LootParams {
                state: None,
                origin: center(pos),
                tool: None,
                breaker: false,
                block_entity: None,
                explosion_radius: None,
                entity: None,
                level: &exploring,
                dynamic: &[],
                container: None,
                additional_cost: false,
                enchantment: None,
            };
            crate::uncaught::uncaught(roll(&table, &params, &mut random))
        };
        self.random = random;
        if results.is_empty() {
            return None;
        }
        let index = self.random.next_int_bounded(results.len() as i32) as usize;
        Some(results.swap_remove(index))
    }

    fn eject_vault_item(&mut self, pos: Pos, item: ItemStack, progress: f32) {
        let [x, y, z] = pos.map(f64::from);
        self.spawn_item_from([x + 0.5, y + EJECT_HEIGHT, z + 0.5], Direction::Up, EJECT_ACCURACY, item);
        self.level_event(EJECT_EVENT, pos, 0);
        self.play_sound(sound_event(EJECT_ITEM), pos, 1.0, 0.8 + 0.4 * progress);
    }

    pub fn has_vault(&mut self, pos: Pos) -> bool {
        self.vault_mut(pos).is_some()
    }

    pub fn try_insert_vault_key(&mut self, pos: Pos, player: u128, stack: &ItemStack, opener: &EntityParams) -> Option<i32> {
        let state = self.block(pos);
        let current = value(state, STATE).unwrap_or(INACTIVE);
        let game_time = self.game_time();
        let vault = self.vault_mut(pos)?;
        if !can_eject(vault, current) {
            return None;
        }
        let key = &vault.config.key_item;
        if !stack.same_item_same_components(key) || stack.count < key.count {
            self.vault_fail_sound(pos, INSERT_FAIL, game_time);
            return None;
        }
        if vault.server.rewarded_players.contains(&player) {
            self.vault_fail_sound(pos, REJECT_REWARDED, game_time);
            return None;
        }
        let (key_count, table, deactivation) = (key.count, vault.config.loot_table.clone(), vault.config.deactivation_range);
        let items = self.vault_rewards(pos, &table, stack, opener);
        if items.is_empty() {
            return None;
        }
        self.unlock_vault(pos, state, items, game_time);
        if let Some(vault) = self.vault_mut(pos) {
            if vault.server.rewarded_players.contains(&player) {
                vault.server.rewarded_players.retain(|rewarded| *rewarded != player);
            }
            vault.server.rewarded_players.push(player);
            if vault.server.rewarded_players.len() > MAX_REWARDED {
                vault.server.rewarded_players.remove(0);
            }
            vault.server.dirty = true;
        }
        self.connect_vault_players(pos, deactivation);
        Some(key_count)
    }

    fn vault_fail_sound(&mut self, pos: Pos, sound: &str, game_time: i64) {
        let Some(vault) = self.vault_mut(pos) else {
            return;
        };
        if game_time >= vault.server.last_insert_fail + FAIL_SOUND_BUFFER {
            vault.server.last_insert_fail = game_time;
            self.play_sound(sound_event(sound), pos, 1.0, 1.0);
        }
    }

    fn vault_rewards(&mut self, pos: Pos, table: &str, key: &ItemStack, opener: &EntityParams) -> Vec<ItemStack> {
        let Some(table) = loot_table(table) else {
            return Vec::new();
        };
        let mut random = self.random.clone();
        let sequences = self.sequences.clone();
        let world_seed = self.world_seed;
        let items = {
            let exploring = Exploring::new(self);
            let params = LootParams {
                state: None,
                origin: center(pos),
                tool: Some(key),
                breaker: false,
                block_entity: None,
                explosion_radius: None,
                entity: Some(opener),
                level: &exploring,
                dynamic: &[],
                container: None,
                additional_cost: false,
                enchantment: None,
            };
            match &table.random_sequence {
                Some(sequence) => crate::uncaught::uncaught(roll(&table, &params, &mut sequences.lock().get(sequence, world_seed))),
                None => crate::uncaught::uncaught(roll(&table, &params, &mut random)),
            }
        };
        self.random = random;
        items
    }

    fn unlock_vault(&mut self, pos: Pos, state: BlockState, items: Vec<ItemStack>, game_time: i64) {
        let Some(vault) = self.vault_mut(pos) else {
            return;
        };
        vault.server.total_ejections = items.len() as i32;
        vault.server.items_to_eject = items;
        vault.server.dirty = true;
        let next = vault.server.items_to_eject.last().cloned();
        set_display(vault, next);
        pause_vault(vault, game_time + UNLOCKING_DELAY);
        self.set_vault_state(pos, state, with(state, STATE, UNLOCKING));
    }
}

fn pause_vault(vault: &mut Vault, until: i64) {
    vault.server.resumes_at = until;
    vault.server.dirty = true;
}

fn set_display(vault: &mut Vault, item: Option<ItemStack>) {
    let item = item.filter(|stack| !stack.is_empty());
    if vault.shared.display_item != item {
        vault.shared.display_item = item;
        vault.shared.dirty = true;
    }
}

fn ejection_progress(vault: &Vault) -> f32 {
    let total = vault.server.total_ejections;
    if total == 1 {
        return 1.0;
    }
    let remaining = vault.server.items_to_eject.len() as f32;
    1.0 - (remaining - 1.0) / (total as f32 - 1.0)
}

fn closer_than(from: Pos, to: Pos, range: f64) -> bool {
    let distance: i64 = (0..3).map(|axis| i64::from(from[axis] - to[axis]).pow(2)).sum();
    (distance as f64) < range * range
}
