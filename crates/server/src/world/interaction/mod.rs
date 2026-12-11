mod composter;
mod context;
mod decorated_pot;
mod openable;
mod placed_by;
mod placement;
mod records;
mod pots;
mod redstone_use;
mod rules;
mod scaffolding;
mod shulker_box;
mod slots;
mod sign_placement;
mod anchor;
pub(in crate::world) use anchor::{MAX_ANCHOR_CHARGES, anchor_charges, with_anchor_charges};
mod beehive;
mod berries;
mod bookshelf;
mod cake;
mod campfire;
mod cauldron;
mod mud;
mod technical_use;
mod two_part;
mod using;

use calcite_data::{BlockState, Direction};
use calcite_physics::Aabb;
use calcite_random::RandomSource;
use calcite_world::WorldBorder;

use super::Level;
use super::beacon::BeaconEvent;
use super::crafter::Crafted;
use super::drops::ItemDrop;
use super::falling::Fall;
use super::blocks::Pos;
use super::tnt::Primed;
use super::dispensing::DispenseRequest;

const BORDER_MARGIN: f32 = 1.0e-5;

pub(in crate::world) use composter::{BONE_MEAL, COMPOSTABLE, FULL, READY, fill_level};
pub use berries::use_cave_vines;
pub use campfire::is_lit_campfire;
pub use cauldron::{is_water_potion, water_bottle};
pub use context::{Looking, PlaceContext};
pub use openable::{open_event, toggle};
pub use placement::{chest_from_copper_block, copper_weather_state, roll_for_placement, solidified_powder, state_for_placement, unobstructed, update_block_state_from_item};
pub use rules::{can_be_replaced, can_light, can_survive};
pub use slots::selectable_slot;
pub use scaffolding::{Extended, extend_scaffolding};
pub use sign_placement::{can_hang, data_2d, degrees_of_segment, segment_of_direction};
pub use placed_by::{Placer, set_placed_by};
pub use redstone_use::light_ore;
pub use two_part::{Breaker, will_destroy};
pub use using::{BlockUse, FillRule, Hand, Outcome, attack, use_item_on, use_without_item};

pub const SOUND_SOURCE_BLOCKS: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotPorted;

pub enum Effect {
    Event { kind: i32, pos: Pos, data: i32, from_actor: bool },
    Sound { event: calcite_data::SoundEvent, position: [f64; 3], volume: f32, pitch: f32, seed: i64, from_actor: bool },
    Beacon(BeaconEvent),
    Crafted(Crafted),
    Fall(Fall),
    Particle(ParticleEffect),
    AlternativeParticle(ParticleEffect),
    Vibration(VibrationParticle),
    Trail(super::eyeblossom::TrailParticle),
    Global { kind: i32, pos: Pos, data: i32 },
    Experience(Experience),
    Drop(ItemDrop),
    Primed(Primed),
    Dispense(Box<DispenseRequest>),
    Shriek(Pos, u128),
    Respond(Pos, BlockState, i32),
    AvoidVibration(u128),
    CatalystKill(crate::world::game_events::CatalystKill),
    Geyser(crate::world::potent_sulfur::Geyser),
    Bell(crate::world::bell::BellCall),
    PushUp(Box<calcite_physics::VoxelShape>),
    Template(Box<crate::world::templates::TemplateEffect>),
    Infest(Pos),
    BlockExperience(Pos, i32),
    Hatch(Box<crate::world::hatching::Hatchling>),
    PortalSpawn(Pos),
    Golem(Box<crate::world::golem_building::BuiltGolem>),
    ReleaseGolem(Box<crate::world::golem_building::ReleasedGolem>),
    ReleaseHive(Box<crate::world::block_entities::HiveRelease>),
    AngerBees(Pos),
    Posted(crate::world::game_events::Posted),
    Protector(crate::world::creaking_heart::ProtectorRemoval),
}

impl Effect {
    pub fn reaches_entities(&self) -> bool {
        !matches!(
            self,
            Effect::Event { .. }
                | Effect::Sound { .. }
                | Effect::Particle(_)
                | Effect::AlternativeParticle(_)
                | Effect::Vibration(_)
                | Effect::Trail(_)
                | Effect::Global { .. }
                | Effect::Posted(_)
        )
    }

    pub fn reads_cargo(&self) -> bool {
        matches!(self, Effect::Template(_))
    }
}

pub struct Experience {
    pub position: [f64; 3],
    pub count: i32,
    pub experience: f32,
}

pub struct VibrationParticle {
    pub position: [f64; 3],
    pub destination: Destination,
    pub ticks: i32,
    pub reload: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Destination {
    Block(Pos),
    Entity { id: i32, y_offset: f32 },
}

pub struct ParticleEffect {
    pub kind: i32,
    pub position: [f64; 3],
    pub spread: [f32; 3],
    pub speed: f32,
    pub count: i32,
}

impl Level {
    pub fn sound_effect(&self, event: impl Into<calcite_data::SoundEvent>, pos: Pos, volume: f32, pitch: f32) -> Effect {
        let seed = self.sound_seeds.borrow_mut().next_long();
        Effect::Sound {
            event: event.into(),
            position: block_center(pos),
            volume,
            pitch,
            seed,
            from_actor: true,
        }
    }

    pub fn drain_events(&mut self, effects: &mut Vec<Effect>) {
        effects.extend(self.release());
    }
}

pub fn block_center(pos: Pos) -> [f64; 3] {
    pos.map(|axis| f64::from(axis) + 0.5)
}

pub fn within_border(border: &WorldBorder, [x, _, z]: Pos) -> bool {
    within_bounds(border, f64::from(x), f64::from(z))
}

pub fn within_bounds(border: &WorldBorder, x: f64, z: f64) -> bool {
    within_edges(border.edges(), x, z)
}

pub fn within_edges(([min_x, max_x], [min_z, max_z]): ([f64; 2], [f64; 2]), x: f64, z: f64) -> bool {
    x >= min_x && x < max_x && z >= min_z && z < max_z
}

pub fn close_to_border(border: &WorldBorder, [x, _, z]: [f64; 3], area: &Aabb) -> bool {
    let ([min_x, max_x], [min_z, max_z]) = border.edges();
    let reach = (area.max[0] - area.min[0]).abs().max((area.max[2] - area.min[2]).abs()).max(1.0);
    let distance = (x - min_x).min(max_x - x).min(z - min_z).min(max_z - z);
    distance < reach * 2.0 && x >= min_x - reach && x < max_x + reach && z >= min_z - reach && z < max_z + reach
}

pub fn hits_border(border: &WorldBorder, position: [f64; 3], area: &Aabb) -> bool {
    let ([min_x, max_x], [min_z, max_z]) = border.edges();
    close_to_border(border, position, area)
        && (area.min[0] < min_x.floor() || area.max[0] > max_x.ceil() || area.min[2] < min_z.floor() || area.max[2] > max_z.ceil())
}

pub fn border_shape(border: &WorldBorder) -> calcite_physics::VoxelShape {
    let ([min_x, max_x], [min_z, max_z]) = border.edges();
    let everything = calcite_physics::create([f64::NEG_INFINITY; 3], [f64::INFINITY; 3]);
    let inside = calcite_physics::create([min_x.floor(), f64::NEG_INFINITY, min_z.floor()], [max_x.ceil(), f64::INFINITY, max_z.ceil()]);
    calcite_physics::join(&everything, &inside, calcite_physics::BooleanOp::ONLY_FIRST)
}

pub fn box_within_bounds(border: &WorldBorder, area: &crate::physics::Aabb) -> bool {
    let margin = f64::from(BORDER_MARGIN);
    within_bounds(border, area.min[0], area.min[2]) && within_bounds(border, area.max[0] - margin, area.max[2] - margin)
}

pub fn clamp_to_bounds(border: &WorldBorder, [x, y, z]: [f64; 3]) -> [f64; 3] {
    let ([min_x, max_x], [min_z, max_z]) = border.edges();
    let margin = f64::from(BORDER_MARGIN);
    let clamp = |value: f64, low: f64, high: f64| if value < low { low } else { value.min(high) };
    [clamp(x, min_x, max_x - margin), y, clamp(z, min_z, max_z - margin)]
}

pub fn has_tag(state: BlockState, tag: &str) -> bool {
    state.is_in_tag(tag)
}

pub(crate) fn orientation_front(state: BlockState) -> Option<Direction> {
    value(state, "orientation").and_then(|orientation| orientation.split('_').next()).and_then(Direction::from_name)
}

pub(crate) fn value(state: BlockState, name: &str) -> Option<&'static str> {
    let property = state.block().property(name)?;
    property.values().get(state.value(property)?).copied()
}

pub(crate) fn with(state: BlockState, name: &str, value: &str) -> BlockState {
    state.with_named(name, value).unwrap_or(state)
}

pub(crate) fn with_bool(state: BlockState, name: &str, value: bool) -> BlockState {
    with(state, name, if value { "true" } else { "false" })
}

pub(crate) fn cycle(state: BlockState, name: &str) -> BlockState {
    let Some(property) = state.block().property(name) else {
        return state;
    };
    let values = property.values();
    let next = state.value(property).map_or(0, |index| (index + 1) % values.len());
    with(state, name, values[next])
}

pub(crate) fn is_true(state: BlockState, name: &str) -> bool {
    value(state, name) == Some("true")
}

pub(crate) fn facing(state: BlockState) -> Option<Direction> {
    value(state, "facing").and_then(Direction::from_name)
}

pub(crate) fn chest_connected_direction(state: BlockState) -> Option<Direction> {
    let facing = facing(state)?;
    Some(if value(state, "type") == Some("left") { facing.clockwise() } else { facing.counter_clockwise() })
}

pub(crate) fn has_neighbor_signal(level: &Level, pos: Pos) -> bool {
    level.has_neighbor_signal(pos)
}
