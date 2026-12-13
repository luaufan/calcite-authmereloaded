use crate::outbox::Outbox;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use calcite_data::{BlockState, Direction, DropStrategy, TransformData, TransformParticle, block_transformer};
use calcite_java::json::parse_strict;
use calcite_registries::codecs::state_providers::BLOCK_STATE_PROVIDER;
use calcite_registries::decode_installed;
use calcite_worldgen::feature::defs::ProviderDef;
use calcite_worldgen::tables::features::Providers;
use calcite_loot::{Loot, LootTable, loot_table};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::BlockHit;


use super::PlayListener;
use super::block_item::Used;
use super::scores::Scores;
use super::wear::Wear;
use crate::game::Shared;
use crate::game::block_drops::interact_drops;
use crate::game::enchanted_blocks::Obstructed;
use crate::log;
use crate::physics::Aabb;
use crate::world::Level;
use crate::world::blocks::{Pos, UPDATE_ALL_IMMEDIATE};
use crate::world::game_events::{BLOCK_CHANGE, Context};
use crate::world::interaction::{Effect, chest_connected_direction, value};

const SCRAPE_EVENT: i32 = 3005;
pub const WAX_ON_EVENT: i32 = 3003;
const WAX_OFF_EVENT: i32 = 3004;

pub struct InteractDrop {
    pub table: Loot<LootTable>,
    pub state: BlockState,
    pub pos: Pos,
    pub face: Option<Direction>,
    pub tool: ItemStack,
    pub user: calcite_loot::EntityParams,
}

type Known = HashMap<usize, Option<&'static ProviderDef>>;

static PROVIDERS: OnceLock<Mutex<Known>> = OnceLock::new();

fn decoded(json: &str) -> Option<ProviderDef> {
    let element = parse_strict(json).ok()?;
    let (value, error) = decode_installed(&BLOCK_STATE_PROVIDER, &element);
    if let Some(message) = error {
        log::warn(&format!("A block transform never applies: {message}"));
        return None;
    }
    Some(Providers::installed().provider(&value?))
}

fn provider_of(data: &'static TransformData) -> Option<&'static ProviderDef> {
    let mut known = PROVIDERS.get_or_init(Mutex::default).lock().expect("decoding a provider never panics");
    *known.entry(std::ptr::from_ref(data) as usize).or_insert_with(|| decoded(data.block_state_provider).map(|decoded| &*Box::leak(Box::new(decoded))))
}

pub fn optional_state(data: &'static TransformData, level: &mut Level, pos: Pos, obstacles: &[Aabb]) -> Option<BlockState> {
    let provider = provider_of(data)?;
    let mut random = level.random.clone();
    let state = provider.optional_state(&mut Obstructed { level, obstacles }, &mut random, pos);
    level.random = random;
    state
}

pub fn particle_event(particle: TransformParticle) -> Option<i32> {
    match particle {
        TransformParticle::None => None,
        TransformParticle::Scrape => Some(SCRAPE_EVENT),
        TransformParticle::WaxOn => Some(WAX_ON_EVENT),
        TransformParticle::WaxOff => Some(WAX_OFF_EVENT),
    }
}

pub fn chest_partner(state: BlockState, pos: Pos) -> Option<Pos> {
    matches!(value(state, "type"), Some("left" | "right"))
        .then(|| chest_connected_direction(state).map(|direction| direction.relative(pos)))
        .flatten()
}

pub fn wax_event(kind: i32, pos: Pos) -> Effect {
    Effect::Event { kind, pos, data: 0, from_actor: true }
}

impl PlayListener {
    pub(super) fn transform_with(
        &mut self,
        stack: &mut ItemStack,
        hit: BlockHit,
        (slot, obstacles): (EquipmentSlot, &[Aabb]),
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> Used {
        match stack.block_transformer() {
            Some(transformer) => self.transform_block(transformer, stack, hit, (slot, obstacles), commands, shared, scores),
            None => Used::Pass,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn transform_block(
        &mut self,
        transformer: u32,
        stack: &mut ItemStack,
        hit: BlockHit,
        (slot, obstacles): (EquipmentSlot, &[Aabb]),
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> Used {
        let blocking = slot == EquipmentSlot::MainHand
            && self.offhand().is_some_and(ItemStack::blocks_attacks)
            && !self.entity_data.shift_key_down();
        if blocking {
            return Used::Pass;
        }
        let pos = hit.pos;
        for data in block_transformer(transformer) {
            if data.disallowed_faces.contains(&hit.direction) {
                continue;
            }
            let level = &mut shared.world.levels[self.level];
            let Some(state) = optional_state(data, level, pos, obstacles) else {
                continue;
            };
            let mut effects = Vec::new();
            let updated = if data.update_from_neighbors { level.update_from_neighbour_shapes_ticking(state, pos) } else { state };
            self.item_used_on_block(pos, stack, commands, shared, scores.board);
            let old = shared.world.levels[self.level].block(pos);
            if let Some(table) = data.loot.and_then(loot_table) {
                let face = (data.drop_strategy == DropStrategy::ClickedFace).then_some(hit.direction);
                let user = self.loot_user(shared);
                let drop = InteractDrop { table, state: old, pos, face, tool: stack.clone(), user };
                for entity in interact_drops(shared, self.level, &drop) {
                    self.spawn_dropped(entity, commands);
                }
            }
            if stack.is_stackable() {
                stack.consume(i32::from(data.consume_on_use), self.has_infinite_materials());
            } else {
                self.hurt_and_break(stack, data.item_damage_per_use, slot, &mut Wear { shared, commands, scores });
            }
            let level = &mut shared.world.levels[self.level];
            level.set_block(pos, updated, UPDATE_ALL_IMMEDIATE);
            level.drain_events(&mut effects);
            effects.extend(data.sound.map(|sound| level.sound_effect(sound, pos, 1.0, 1.0)));
            let particle = particle_event(data.particle);
            effects.extend(particle.map(|kind| wax_event(kind, pos)));
            let source = Some(self.vibration_source());
            level.block_game_event(BLOCK_CHANGE, pos, Context::of(source, Some(updated)));
            if let Some(partner) = chest_partner(old, pos).filter(|_| data.copper_chest) {
                let changed = level.block(partner);
                level.block_game_event(BLOCK_CHANGE, partner, Context::of(source, Some(changed)));
                effects.extend(particle.map(|kind| wax_event(kind, partner)));
            }
            self.apply_effects(commands, effects);
            return Used::Success { to_self: false };
        }
        Used::Pass
    }
}
