mod command;
mod contacts;
mod dismount;
mod kinds;
mod new_rails;
mod new_track;
mod push;
mod tick;
mod track;
mod vector;

use calcite_math::JavaFloat;
use calcite_data::entity_data_ids::{ABSTRACT_MINECART_DATA_ID_CUSTOM_DISPLAY_BLOCK, ABSTRACT_MINECART_DATA_ID_DISPLAY_OFFSET};
use calcite_data::{BlockState, data_serializers, entity_is};
use calcite_nbt::Tag;
use calcite_protocol::play::EntityValue;

pub use contacts::{Contacts, boards_on_contact, cart_of, change_delta, push_and_pickup};
pub use command::{CartCommand, edit as edit_command, finish as finish_command};
pub use dismount::dismount_location;
pub use kinds::{Fuse, add_fuel, fuse_on_destroy, ignite_by_arrow, ignites_tnt};
pub use push::{Cart, cart_shove};
pub use new_rails::MinecartStep;
pub use new_track::snap_to_rails;
pub use tick::{CartAround, Resume, finish_tick, land, resume, tick};

use super::data::SynchedData;
use super::entity::{Behavior, Entity};
use super::mob::{Held, Interacted, Interactor, Swing};
use super::states::{block_state, encode_state};
use crate::game::value_input::Input;
use super::tick::Effect;
use crate::game::play::body::{Collider, Physique};
use crate::world::Level;
use crate::world::rails::{RailShape, is_rail};
use crate::world::block_entities::{BaseCommandBlock, Spawner};
use super::vehicle::Cargo;

const KNOWN_SPEED: f64 = 0.4;
const ABSTRACT_MINECART: &str = "AbstractMinecart";
const MINECART: &str = "Minecart";
const CHEST: &str = "MinecartChest";
const FURNACE: &str = "MinecartFurnace";
const HOPPER: &str = "MinecartHopper";
const TNT: &str = "MinecartTNT";
const SPAWNER: &str = "MinecartSpawner";
const COMMAND: &str = "MinecartCommandBlock";
const DISPLAY_BLOCK: u8 = ABSTRACT_MINECART_DATA_ID_CUSTOM_DISPLAY_BLOCK;
const DISPLAY_OFFSET: u8 = ABSTRACT_MINECART_DATA_ID_DISPLAY_OFFSET;
const CHEST_SIZE: usize = 27;
const HOPPER_SIZE: usize = 5;
const LAND_GRAVITY: f64 = 0.04;
const WATER_GRAVITY: f64 = 0.005;
const MOVEMENT_OFFSET: f32 = 0.500_001;
const PLAIN_DROP: &str = "minecraft:minecart";
const EXPERIMENT: &str = "minecraft:minecart_improvements";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CartKind {
    Ride,
    Chest,
    Furnace,
    Hopper,
    Tnt,
    Spawner,
    Command,
}

pub struct MinecartState {
    pub kind: CartKind,
    pub on_rails: bool,
    pub flipped: bool,
    pub cargo: Option<Box<Cargo>>,
    pub fuel: i32,
    pub push: [f64; 3],
    pub fuse: Fuse,
    pub enabled: bool,
    pub spawner: Option<Box<Spawner>>,
    pub command: Option<Box<BaseCommandBlock>>,
    pub last_activated: i32,
    pub lerp_steps: Vec<MinecartStep>,
    pub teleported: bool,
    pub step_stops: Vec<[f64; 3]>,
}

impl MinecartState {
    pub fn new(kind: CartKind) -> MinecartState {
        let cargo = match kind {
            CartKind::Chest => Some(Box::new(Cargo::new(CHEST_SIZE))),
            CartKind::Hopper => Some(Box::new(Cargo::new(HOPPER_SIZE))),
            _ => None,
        };
        let command = (kind == CartKind::Command).then(Box::default);
        let spawner = (kind == CartKind::Spawner).then(Box::default);
        MinecartState { kind, on_rails: false, flipped: false, cargo, fuel: 0, push: [0.0; 3], fuse: Fuse::new(), enabled: true, spawner, command, last_activated: 0, lerp_steps: Vec::new(), teleported: false, step_stops: Vec::new() }
    }

    pub fn rideable(&self) -> bool {
        self.kind == CartKind::Ride
    }

    pub fn furnace(&self) -> bool {
        self.kind == CartKind::Furnace
    }
}

pub fn is_minecart(kind: usize) -> bool {
    entity_is(kind, ABSTRACT_MINECART)
}

fn kind_of(kind: usize) -> CartKind {
    [(CHEST, CartKind::Chest), (FURNACE, CartKind::Furnace), (HOPPER, CartKind::Hopper), (TNT, CartKind::Tnt), (SPAWNER, CartKind::Spawner), (COMMAND, CartKind::Command), (MINECART, CartKind::Ride)]
        .into_iter()
        .find(|(class, _)| entity_is(kind, class))
        .map_or(CartKind::Ride, |(_, cart)| cart)
}

pub fn create(id: i32, kind: usize) -> Option<Entity> {
    let data = SynchedData::of_type(kind)?;
    Some(Entity::new(id, kind, Behavior::Minecart(Box::new(MinecartState::new(kind_of(kind)))), data))
}

pub fn state(entity: &Entity) -> Option<&MinecartState> {
    match &entity.behavior {
        Behavior::Minecart(cart) => Some(cart),
        _ => None,
    }
}

pub fn state_mut(entity: &mut Entity) -> Option<&mut MinecartState> {
    match &mut entity.behavior {
        Behavior::Minecart(cart) => Some(cart),
        _ => None,
    }
}

pub fn note_teleport(entity: &mut Entity) {
    if let Some(cart) = state_mut(entity) {
        cart.teleported = true;
    }
}

pub fn drop_item(entity: &Entity) -> &'static str {
    match state(entity).map(|cart| cart.kind) {
        Some(CartKind::Spawner | CartKind::Command) | None => PLAIN_DROP,
        Some(_) => entity.definition().name,
    }
}

pub fn known_movement(entity: &Entity) -> [f64; 3] {
    let delta = entity.body.delta;
    if state(entity).is_none() {
        return delta;
    }
    if delta.iter().any(|axis| axis.is_nan()) {
        return [0.0; 3];
    }
    let [x, y, z] = delta;
    [x.java_clamp(-KNOWN_SPEED, KNOWN_SPEED), y, z.java_clamp(-KNOWN_SPEED, KNOWN_SPEED)]
}

pub fn gravity(entity: &Entity) -> f64 {
    entity.gravity(if entity.in_water() { WATER_GRAVITY } else { LAND_GRAVITY })
}

pub fn physique(entity: &Entity, rails: [Option<[i32; 3]>; 2]) -> Physique {
    let collider = Collider { ignored: rails, ..entity.collider() };
    Physique::inert(gravity(entity), entity.no_physics, MOVEMENT_OFFSET).dragged(tick::AIR_DRAG).emitting_events().colliding(collider).rail_bound().railed(state(entity).is_some_and(|cart| cart.on_rails))
}

pub fn ignored_by_rails(entity: &Entity, level: &Level, experimental: bool) -> [Option<[i32; 3]>; 2] {
    if !experimental {
        return [None; 2];
    }
    let pos = new_track::rail_below(level, entity.body.position);
    let rail = level.block(pos);
    if !is_rail(rail) {
        return [None; 2];
    }
    let [x, y, z] = pos;
    let uphill = match RailShape::of(rail) {
        RailShape::AscendingEast => Some([x + 1, y, z]),
        RailShape::AscendingWest => Some([x - 1, y, z]),
        RailShape::AscendingNorth => Some([x, y, z - 1]),
        RailShape::AscendingSouth => Some([x, y, z + 1]),
        _ => None,
    };
    [Some([x, y - 1, z]), uphill]
}

pub fn load(entity: &mut Entity, input: &mut Input) {
    let display = input.read("DisplayState", block_state);
    entity.data.set(DISPLAY_BLOCK, display_value(display));
    let offset = input.int_or("DisplayOffset", default_offset(entity));
    entity.data.set(DISPLAY_OFFSET, EntityValue::Int(offset));
    let flipped = input.boolean_or("FlippedRotation", false);
    entity.first_tick = input.boolean_or("HasTicked", false);
    let tag = input.tag;
    let Some(cart) = state_mut(entity) else {
        return;
    };
    cart.flipped = flipped;
    kinds::load(cart, input);
    command::load(entity, tag);
}

fn display_value(state: Option<BlockState>) -> EntityValue {
    let wire = i32::from(data_serializers::OPTIONAL_BLOCK_STATE);
    state.map_or(EntityValue::Empty(wire), |state| EntityValue::Id(wire, i32::from(state.id())))
}

fn default_offset(entity: &Entity) -> i32 {
    match entity.data.initial(DISPLAY_OFFSET) {
        EntityValue::Int(offset) => *offset,
        _ => 0,
    }
}

pub fn save(entity: &Entity, put: &mut impl FnMut(&str, Tag)) {
    if let EntityValue::Id(_, id) = entity.data.get(DISPLAY_BLOCK)
        && *id != 0
        && let Some(state) = BlockState::from_id(*id as u16)
    {
        put("DisplayState", encode_state(state));
    }
    let offset = entity.data.int(DISPLAY_OFFSET);
    if offset != default_offset(entity) {
        put("DisplayOffset", Tag::Int(offset));
    }
    let Some(cart) = state(entity) else {
        return;
    };
    put("FlippedRotation", Tag::Byte(i8::from(cart.flipped)));
    put("HasTicked", Tag::Byte(i8::from(entity.first_tick)));
    kinds::save(cart, put);
    command::save(entity, put);
}

pub fn interact(entity: &Entity, player: &Interactor, game_master: bool) -> Interacted {
    let Some(cart) = state(entity) else {
        return Interacted::pass();
    };
    match cart.kind {
        CartKind::Ride if !player.secondary && entity.passengers.is_empty() => {
            Interacted { swing: Some(Swing::Server), held: Held::Kept, effects: vec![Effect::Ride(player.uuid)] }
        }
        CartKind::Chest | CartKind::Hopper => Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects: vec![Effect::OpenChest(player.uuid)] },
        CartKind::Furnace => kinds::fuel_interaction(entity, player),
        CartKind::Command if game_master => Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects: Vec::new() },
        _ => Interacted::pass(),
    }
}

pub fn experiment() -> crate::game::packs::Features {
    static FEATURES: std::sync::OnceLock<crate::game::packs::Features> = std::sync::OnceLock::new();
    *FEATURES.get_or_init(|| crate::game::packs::Features::from_names([EXPERIMENT]).0)
}
