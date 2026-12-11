mod flight;
mod trident;

use std::sync::LazyLock;

use calcite_data::entity_data_ids::{ABSTRACT_ARROW_ID_FLAGS, ABSTRACT_ARROW_IN_GROUND, ABSTRACT_ARROW_PIERCE_LEVEL, ARROW_ID_EFFECT_COLOR};
use calcite_data::{BlockState, entity_type_id, registry};
use calcite_items::{ItemStack, PotionContents};
use calcite_nbt::Tag;
use calcite_protocol::play::{self, EntityValue};

use super::data::{SynchedData, default_stack};
use super::entity::{Behavior, Entity};
use super::members::Member;
use super::projectile::can_break;
use super::load_codecs::{identifier_of, uuid};
use super::states::{block_state, encode_state};
use super::tick::Effect;
use crate::game::value_input::Input;
use calcite_codec::DataResult;
use crate::game::entities::projectile::brew;

pub use flight::{Flight, GRAVITY, fall_if_loose, finish_tick, hit_block, hit_sound, step, tick};
pub use trident::{Anchor, loyalty, returns, settle_loyalty};

const FLAGS: u8 = ABSTRACT_ARROW_ID_FLAGS;
const IN_GROUND: u8 = ABSTRACT_ARROW_IN_GROUND;
const PIERCE_LEVEL: u8 = ABSTRACT_ARROW_PIERCE_LEVEL;
const EFFECT_COLOR: u8 = ARROW_ID_EFFECT_COLOR;
const CRIT: u8 = 1;
const NO_PHYSICS: u8 = 2;
const DEFAULT_DAMAGE: f64 = 2.0;
const SPECTRAL_DURATION: i32 = 200;
const NO_COLOR: i32 = -1;
const POTION_WEAR_OFF_TICKS: i32 = 600;
const POTION_WORE_OFF_EVENT: u8 = 0;
pub const ARROW_HIT: &str = "minecraft:entity.arrow.hit";
const WATER_INERTIA: f32 = 0.6;
const TRIDENT_WATER_INERTIA: f32 = 0.99;

fn pickup(tag: &Tag) -> DataResult<'_, Pickup> {
    calcite_codec::number(tag).map(|number| Pickup::of(number.int_value() as i8))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowKind {
    Arrow,
    Spectral,
    Trident,
}

const ARROWS: [(ArrowKind, &str, &str, &str); 3] = [
    (ArrowKind::Arrow, "minecraft:arrow", "minecraft:arrow", ARROW_HIT),
    (ArrowKind::Spectral, "minecraft:spectral_arrow", "minecraft:spectral_arrow", ARROW_HIT),
    (ArrowKind::Trident, "minecraft:trident", "minecraft:trident", "minecraft:item.trident.hit_ground"),
];
const ARROW_ITEMS: [(&str, ArrowKind); 3] = [
    ("minecraft:arrow", ArrowKind::Arrow),
    ("minecraft:tipped_arrow", ArrowKind::Arrow),
    ("minecraft:spectral_arrow", ArrowKind::Spectral),
];
static ARROW_ITEM_IDS: LazyLock<Vec<(u32, ArrowKind)>> = LazyLock::new(|| {
    let items = registry("minecraft:item").expect("vanilla has items");
    ARROW_ITEMS.iter().map(|(name, kind)| (items.id_of(name).expect("vanilla has this arrow item") as u32, *kind)).collect()
});

impl ArrowKind {
    pub fn of(name: &str) -> Option<ArrowKind> {
        ARROWS.iter().find(|(_, entity, _, _)| *entity == name).map(|(kind, _, _, _)| *kind)
    }

    pub fn of_item(item: u32) -> Option<ArrowKind> {
        ARROW_ITEM_IDS.iter().find(|(id, _)| *id == item).map(|(_, kind)| *kind)
    }

    pub fn entity(self) -> usize {
        let (_, name, _, _) = ARROWS.iter().find(|(kind, _, _, _)| *kind == self).expect("every arrow kind is listed");
        entity_type_id(name).expect("vanilla has this arrow")
    }

    fn default_item(self) -> ItemStack {
        let (_, _, item, _) = ARROWS.iter().find(|(kind, _, _, _)| *kind == self).expect("every arrow kind is listed");
        default_stack(item).expect("vanilla has this arrow item")
    }

    fn default_hit_sound(self) -> String {
        let (_, _, _, sound) = ARROWS.iter().find(|(kind, _, _, _)| *kind == self).expect("every arrow kind is listed");
        (*sound).to_owned()
    }

    pub fn water_inertia(self) -> f32 {
        if self == ArrowKind::Trident { TRIDENT_WATER_INERTIA } else { WATER_INERTIA }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pickup {
    Disallowed,
    Allowed,
    CreativeOnly,
}

impl Pickup {
    fn of(ordinal: i8) -> Pickup {
        match ordinal {
            1 => Pickup::Allowed,
            2 => Pickup::CreativeOnly,
            _ => Pickup::Disallowed,
        }
    }

    fn ordinal(self) -> i8 {
        match self {
            Pickup::Disallowed => 0,
            Pickup::Allowed => 1,
            Pickup::CreativeOnly => 2,
        }
    }
}

pub struct ArrowState {
    pub kind: ArrowKind,
    pub owner: Option<u128>,
    pub owner_id: Option<i32>,
    pub left_owner: bool,
    pub has_been_shot: bool,
    pub last_state: Option<BlockState>,
    pub in_ground_time: i32,
    pub pickup: Pickup,
    pub shake: i32,
    pub life: i32,
    pub base_damage: f64,
    pub hit_sound: String,
    pub item: ItemStack,
    pub weapon: Option<ItemStack>,
    pub glowing_duration: i32,
    pub pierced: Vec<Member>,
    pub last_deflected_by: Option<Member>,
    pub pierced_and_killed: Vec<(Member, Option<calcite_loot::EntityFacts>)>,
    pub dealt_damage: bool,
    pub return_ticks: i32,
    pub can_break: Option<calcite_items::Value>,
    pub loyalty_unsettled: bool,
}

impl ArrowState {
    pub fn new(kind: ArrowKind, entity_kind: usize) -> Option<(ArrowState, SynchedData)> {
        let data = SynchedData::of_type(entity_kind)?;
        let state = ArrowState {
            kind,
            owner: None,
            owner_id: None,
            left_owner: false,
            has_been_shot: false,
            last_state: None,
            in_ground_time: 0,
            pickup: Pickup::Disallowed,
            shake: 0,
            life: 0,
            base_damage: DEFAULT_DAMAGE,
            hit_sound: kind.default_hit_sound(),
            item: kind.default_item(),
            weapon: None,
            glowing_duration: SPECTRAL_DURATION,
            pierced: Vec::new(),
            last_deflected_by: None,
            pierced_and_killed: Vec::new(),
            dealt_damage: false,
            return_ticks: 0,
            can_break: None,
            loyalty_unsettled: false,
        };
        Some((state, data))
    }

    pub fn hold_trident(&mut self, data: &mut SynchedData, stack: &ItemStack) {
        self.set_item(data, stack);
        trident::set_foil(data, &self.item);
    }

    pub fn pick_up_components(&mut self, stack: &ItemStack) {
        self.can_break = can_break::of_item(stack);
    }

    pub fn set_item(&mut self, data: &mut SynchedData, stack: &ItemStack) {
        self.set_pickup_item(data, stack);
        if self.kind == ArrowKind::Trident {
            self.loyalty_unsettled = true;
        }
    }

    pub fn set_pickup_item(&mut self, data: &mut SynchedData, stack: &ItemStack) {
        self.item = if stack.is_empty() { self.kind.default_item() } else { stack.clone() };
        if self.kind == ArrowKind::Arrow {
            let color = tipping(&self.item).map_or(NO_COLOR, |contents| brew(Some(contents)).color);
            data.set(EFFECT_COLOR, EntityValue::Int(color));
        }
    }

    pub fn set_player_owner(&mut self, uuid: u128, id: i32) {
        self.owner = Some(uuid);
        self.owner_id = Some(id);
        if self.pickup == Pickup::Disallowed {
            self.pickup = Pickup::Allowed;
        }
    }

    pub fn load(&mut self, input: &mut Input, data: &mut SynchedData) {
        self.owner = input.read("Owner", uuid);
        self.owner_id = None;
        self.left_owner = input.boolean_or("LeftOwner", false);
        self.has_been_shot = input.boolean_or("HasBeenShot", false);
        self.can_break = can_break::load(input.tag);
        self.life = i32::from(input.short_or("life", 0));
        self.last_state = input.read("inBlockState", block_state);
        self.shake = i32::from(input.byte_or("shake", 0) as u8);
        let in_ground = input.boolean_or("inGround", false);
        set_in_ground(data, in_ground);
        self.base_damage = input.double_or("damage", DEFAULT_DAMAGE);
        self.pickup = input.read("pickup", pickup).unwrap_or(Pickup::Disallowed);
        let crit = input.boolean_or("crit", false);
        set_crit(data, crit);
        let pierce = input.byte_or("PierceLevel", 0);
        data.set(PIERCE_LEVEL, EntityValue::Byte(pierce as u8));
        self.hit_sound = input.read("SoundEvent", identifier_of).unwrap_or_else(|| self.kind.default_hit_sound());
        let item = input.read("item", ItemStack::decode_reported).unwrap_or_else(|| self.kind.default_item());
        self.set_item(data, &item);
        self.weapon = input.read("weapon", ItemStack::decode_reported);
        match self.kind {
            ArrowKind::Spectral => self.glowing_duration = input.int_or("Duration", SPECTRAL_DURATION),
            ArrowKind::Trident => self.dealt_damage = input.boolean_or("DealtDamage", false),
            ArrowKind::Arrow => {}
        }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        if let Some(owner) = self.owner {
            put("Owner", Tag::from_uuid(owner));
        }
        if self.left_owner {
            put("LeftOwner", Tag::Byte(1));
        }
        put("HasBeenShot", Tag::Byte(i8::from(self.has_been_shot)));
        can_break::save(self.can_break.as_ref(), put);
        put("life", Tag::Short(self.life as i16));
        if let Some(state) = self.last_state {
            put("inBlockState", encode_state(state));
        }
        put("shake", Tag::Byte(self.shake as i8));
        put("inGround", Tag::Byte(i8::from(in_ground(data))));
        put("pickup", Tag::Byte(self.pickup.ordinal()));
        put("damage", Tag::Double(self.base_damage));
        put("crit", Tag::Byte(i8::from(is_crit(data))));
        put("PierceLevel", Tag::Byte(pierce_level(data) as i8));
        put("SoundEvent", Tag::String(self.hit_sound.clone()));
        put("item", self.item.encode());
        if let Some(weapon) = &self.weapon {
            put("weapon", weapon.encode());
        }
        if self.kind == ArrowKind::Spectral {
            put("Duration", Tag::Int(self.glowing_duration));
        }
        if self.kind == ArrowKind::Trident {
            put("DealtDamage", Tag::Byte(i8::from(self.dealt_damage)));
        }
    }
}

fn byte(data: &SynchedData, index: u8) -> u8 {
    match data.get(index) {
        EntityValue::Byte(value) => *value,
        _ => 0,
    }
}

fn tipping(item: &ItemStack) -> Option<PotionContents<'_>> {
    item.potion_contents().filter(|contents| {
        contents.potion.is_some() || contents.custom_color.is_some() || !contents.custom_effects.is_empty() || contents.custom_name.is_some()
    })
}

pub fn wear_off_potion(entity: &mut Entity) -> Option<Effect> {
    let arrow = state_of(entity);
    let worn = arrow.kind == ArrowKind::Arrow && arrow.in_ground_time >= POTION_WEAR_OFF_TICKS && tipping(&arrow.item).is_some();
    if entity.removed || !in_ground(&entity.data) || !worn {
        return None;
    }
    let Entity { data, behavior, .. } = entity;
    if let Behavior::Arrow(arrow) = behavior {
        arrow.set_pickup_item(data, &ArrowKind::Arrow.default_item());
    }
    Some(Effect::ToTrackers(play::entity_event(entity.id, POTION_WORE_OFF_EVENT)))
}

pub fn in_ground(data: &SynchedData) -> bool {
    data.boolean(IN_GROUND)
}

fn set_in_ground(data: &mut SynchedData, on: bool) {
    data.set(IN_GROUND, EntityValue::Bool(on));
}

pub fn is_crit(data: &SynchedData) -> bool {
    byte(data, FLAGS) & CRIT != 0
}

pub fn set_crit(data: &mut SynchedData, on: bool) {
    let flags = byte(data, FLAGS);
    data.set(FLAGS, EntityValue::Byte(if on { flags | CRIT } else { flags & !CRIT }));
}

pub fn set_no_physics(entity: &mut Entity) {
    entity.no_physics = true;
    let flags = byte(&entity.data, FLAGS);
    entity.data.set(FLAGS, EntityValue::Byte(flags | NO_PHYSICS));
}

pub fn pierce_level(data: &SynchedData) -> u8 {
    byte(data, PIERCE_LEVEL)
}

pub fn set_pierce_level(data: &mut SynchedData, level: u8) {
    data.set(PIERCE_LEVEL, EntityValue::Byte(level));
}

pub fn state_of(entity: &Entity) -> &ArrowState {
    match &entity.behavior {
        Behavior::Arrow(arrow) => arrow,
        _ => unreachable!("only arrows fly as arrows"),
    }
}

pub fn state(entity: &mut Entity) -> &mut ArrowState {
    match &mut entity.behavior {
        Behavior::Arrow(arrow) => arrow,
        _ => unreachable!("only arrows fly as arrows"),
    }
}
