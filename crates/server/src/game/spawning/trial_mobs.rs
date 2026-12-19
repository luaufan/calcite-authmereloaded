use calcite_data::GameEvent;
use calcite_items::ItemStack;
use calcite_loot::{LootParams, loot_table, roll};
use calcite_nbt::Compound;
use calcite_random::RandomSource;

use super::natural::{no_collision_among, spawn_box};
use super::rules::{RuleContext, check_spawn_rules};
use super::spawners::{lit_within, spawn_spot, unconfigured};
use crate::game::entities::load_codecs::entity_kind;
use crate::game::entities::mob::{self, SpawnReason};
use crate::game::entities::{Behavior, ENTITY_TYPE_LOGGER, load_tree_reporting, read_kind, report_problems, vibration_source};
use crate::game::value_input::Input;
use crate::game::{Game, Problems};
use crate::world::block_entities::{LightLimits, TrialSpawnerConfig};
use crate::world::explorer_maps::Exploring;
use crate::world::game_events::Context;
use crate::world::interaction::block_center;

type Pos = [i32; 3];

const ENTITY: &str = "entity";
const EQUIPMENT: &str = "equipment";
const ID: &str = "id";
const CUSTOM_SPAWN_RULES: &str = "custom_spawn_rules";
const PEACEFUL: u8 = 0;
const FULL_TURN: f32 = 360.0;
const SPAWNED_AT_SPAWNER: i32 = 3011;
const SPAWNED_AT_MOB: i32 = 3012;
const NORMAL_FLAME: i32 = 0;
const OMINOUS_FLAME: i32 = 1;
const ENTITY_PLACE: &str = "minecraft:entity_place";
const LOGGER: &str = "net.minecraft.world.level.block.entity.trialspawner.TrialSpawner";

fn reporter_name([x, y, z]: Pos) -> String {
    format!("spawner@BlockPos{{x={x}, y={y}, z={z}}}")
}

impl Game {
    pub(super) fn show_trial_mob(&mut self, level: usize, pos: Pos, ominous: bool) -> bool {
        if self.shared.world.levels[level].trial_spawner(pos).is_some_and(|spawner| spawner.displayed) {
            return true;
        }
        let Some(data) = self.shared.world.levels[level].trial_next_spawn_data(pos, ominous) else {
            return false;
        };
        let Some(entity) = data.compound(ENTITY).filter(|entity| entity.string(ID).is_some()) else {
            return false;
        };
        let mut problems = Problems::new("");
        let shared = &mut self.shared;
        let shown = read_kind(&mut Input::new(entity, &mut problems))
            .and_then(|kind| load_tree_reporting(kind, entity, (None, &mut *shared), &mut problems, None))
            .is_some();
        report_problems(ENTITY_TYPE_LOGGER, &problems);
        if shown && let Some(spawner) = self.shared.world.levels[level].trial_spawner_mut(pos) {
            spawner.displayed = true;
        }
        shown
    }

    pub(super) fn spawn_trial_mob(&mut self, level: usize, pos: Pos, ominous: bool, config: &TrialSpawnerConfig) -> Option<u128> {
        let data = self.shared.world.levels[level].trial_next_spawn_data(pos, ominous)?;
        let mut problems = Problems::new(&reporter_name(pos));
        let spawned = self.spawn_trial_mob_reporting(level, (pos, ominous), &data, config, &mut problems);
        report_problems(LOGGER, &problems);
        spawned
    }

    fn spawn_trial_mob_reporting(&mut self, level: usize, (pos, ominous): (Pos, bool), data: &Compound, config: &TrialSpawnerConfig, problems: &mut Problems) -> Option<u128> {
        let empty = Compound::new();
        let entity_tag = data.compound(ENTITY).unwrap_or(&empty);
        let kind = Input::new(entity_tag, problems).read(ID, entity_kind)?;
        let peaceful = self.shared.difficulty() == PEACEFUL;
        let here = &mut self.shared.world.levels[level];
        let at = spawn_spot(entity_tag, pos, config.spawn_range(), &mut here.random);
        if !no_collision_among(here, &self.entities[level], spawn_box(kind, at)) || !here.trial_line_of_sight(block_center(pos), at) {
            return None;
        }
        let block = at.map(|axis| axis.floor() as i32);
        let players = self.spawn_players(level);
        let here = &mut self.shared.world.levels[level];
        let mut context = RuleContext { level: here, players: &players, peaceful, reason: SpawnReason::TrialSpawner };
        if check_spawn_rules(&mut context, kind, block) != Some(true) {
            return None;
        }
        if data.compound(CUSTOM_SPAWN_RULES).map(LightLimits::read).is_some_and(|limits| !lit_within(&limits, here, block)) {
            return None;
        }
        let difficulty = self.shared.difficulty();
        let shared = &mut self.shared;
        let mut tree = load_tree_reporting(kind, entity_tag, (Some(at), &mut *shared), problems, Some(difficulty))?;
        for entity in tree.iter_mut() {
            let yaw = self.shared.world.levels[level].random.next_float() * FULL_TURN;
            entity.body.rotation = [yaw, 0.0];
        }
        if matches!(&tree[0].behavior, Behavior::Mob(mob) if mob.kind.is_mob()) {
            if !self.fits_spawner_spot(level, &tree[0], false, &players) {
                return None;
            }
            if unconfigured(entity_tag) {
                self.finalize_from_spawner(level, &mut tree, SpawnReason::TrialSpawner);
            }
            if let Some(state) = mob::state_mut(&mut tree[0]) {
                state.persistence_required = true;
            }
            if let Some(equipment) = data.compound(EQUIPMENT) {
                self.equip_from_table(level, &mut tree[0], equipment);
            }
        }
        if tree.iter().any(|entity| self.entities[level].has_uuid(entity.uuid)) {
            return None;
        }
        let (uuid, source) = (tree[0].uuid, vibration_source(&tree[0]));
        for entity in tree {
            self.spawn_entity(level, entity);
        }
        let flame = if ominous { OMINOUS_FLAME } else { NORMAL_FLAME };
        let here = &mut self.shared.world.levels[level];
        here.level_event(SPAWNED_AT_SPAWNER, pos, flame);
        here.level_event(SPAWNED_AT_MOB, block, flame);
        self.send_level_events(level);
        self.shared.world.levels[level].game_event(GameEvent::named(ENTITY_PLACE), block_center(block), Context::of(Some(source), None));
        Some(uuid)
    }

    pub(super) fn eject_trial_reward(&mut self, level: usize, pos: Pos, table: &str) {
        let drops = self.roll_trial_reward(level, pos, table);
        self.shared.world.levels[level].eject_trial_reward(pos, drops);
    }

    fn roll_trial_reward(&mut self, level: usize, pos: Pos, table: &str) -> Vec<ItemStack> {
        let Some(table) = loot_table(table) else {
            return Vec::new();
        };
        let world = &mut self.shared.world;
        let seed = world.seed;
        let sequences = world.random_sequences.clone();
        let mut random = world.levels[level].random.clone();
        let drops = {
            let exploring = Exploring::new(&mut world.levels[level]);
            let params = LootParams {
                state: None,
                origin: block_center(pos),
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
            match &table.random_sequence {
                Some(sequence) => crate::uncaught::uncaught(roll(&table, &params, &mut sequences.lock().get(sequence, seed))),
                None => crate::uncaught::uncaught(roll(&table, &params, &mut random)),
            }
        };
        if table.random_sequence.is_none() {
            world.levels[level].random = random;
        }
        self.apply_cargo_unpacks(level);
        drops
    }
}
