mod brain;
mod care;
mod riding;
mod spawn;
mod view;

use calcite_ai::brain::MemoryKind;
use calcite_ai::{LookStyle, MoveStyle, SmoothSwimming};
use calcite_data::damage_type_ids::DRY_OUT;
use calcite_data::entity_data_ids::ZOMBIE_NAUTILUS_DATA_VARIANT_ID;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::{NavigationKind, PathType};

use super::ageable::{Animal, in_item_tag};
use super::fauna::{Pet, is_tame};
use super::hurt::{Place, hurt};
use super::interact::{Held, stack_of};
use super::living::{health, no_ai};
use super::navigation::Navigation;
use super::variants::{key_in, set_key_in};
use super::voice::{Voice, sound_id};
use super::{MobKind, MobState, mob_mut, state};
use crate::game::entities::Entities;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;

pub use brain::make_brain;
pub use care::interact;
pub use riding::{BREATH, breath, controller, handle_start_jump, mount_facts, opens_inventory, ride_tried, tick_end, tick_ridden};
pub use spawn::{finalize_spawn, ride_out};
pub use view::{after_brain, hurt_by as brain_hurt_by};

pub const NAUTILUS: &str = "minecraft:nautilus";
pub const ZOMBIE_NAUTILUS: &str = "minecraft:zombie_nautilus";
pub const VARIANT_COMPONENT: &str = "minecraft:zombie_nautilus/variant";
pub const BABY_SCALE: f32 = 0.5;
const VARIANT_REGISTRY: &str = "minecraft:zombie_nautilus_variant";
const VARIANT: &str = "variant";
const NAUTILUS_CLASS: &str = "Nautilus";
const ZOMBIE_NAUTILUS_CLASS: &str = "ZombieNautilus";
const TAMING_ITEMS: &str = "minecraft:nautilus_taming_items";
const FOOD: &str = "minecraft:nautilus_food";
const BUCKET_FOOD: &str = "minecraft:nautilus_bucket_food";
const WATER_BUCKET: &str = "minecraft:water_bucket";
const SADDLE_SOUND: &str = "minecraft:item.nautilus_saddle_equip";
const UNDERWATER_SADDLE_SOUND: &str = "minecraft:item.nautilus_saddle_underwater_equip";
const MAX_AIR: i32 = 300;
const DROWNED_AIR: i32 = -20;
const DRY_OUT_DAMAGE: f32 = 2.0;
const LOOK_FROM_CENTER: i32 = 10;
const SMOOTH_SWIMMING: SmoothSwimming =
    SmoothSwimming { max_turn_x: 85, max_turn_y: 10, in_water_speed_modifier: 0.011, outside_water_speed_modifier: 0.0, apply_gravity: true };

#[derive(Default)]
pub struct Nautilus {
    pub animal: Animal,
    pub pet: Pet,
    pub zombie: bool,
    pub dash_cooldown: i32,
    pub mind: NautilusMind,
}

#[derive(Default)]
pub struct NautilusMind {}

impl Nautilus {
    pub fn new(zombie: bool) -> Nautilus {
        let mut nautilus = Nautilus { zombie, ..Nautilus::default() };
        nautilus.animal.ageable.never_baby = zombie;
        nautilus
    }

    pub fn class_name(&self) -> &'static str {
        if self.zombie { ZOMBIE_NAUTILUS_CLASS } else { NAUTILUS_CLASS }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        self.pet.save(data, put);
        if let Some(variant) = self.zombie.then(|| variant(data)).flatten() {
            put(VARIANT, Tag::String(variant.to_owned()));
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        self.pet.load(tag, data);
        if let Some(variant) = tag.string(VARIANT).filter(|_| self.zombie) {
            set_key_in(data, ZOMBIE_NAUTILUS_DATA_VARIANT_ID, VARIANT_REGISTRY, variant);
        }
    }

    pub fn voice(&self, baby: bool, voice: Voice, under_water: bool) -> Option<u32> {
        let family = match (self.zombie, baby) {
            (true, _) => "zombie_nautilus",
            (false, true) => "baby_nautilus",
            (false, false) => "nautilus",
        };
        let land = if under_water { "" } else { "_land" };
        let name = match voice {
            Voice::Ambient => format!("minecraft:entity.{family}.ambient{land}"),
            Voice::Hurt => format!("minecraft:entity.{family}.hurt{land}"),
            Voice::Death => format!("minecraft:entity.{family}.death{land}"),
            Voice::Eat => format!("minecraft:entity.{family}.eat"),
            Voice::Step => return None,
        };
        Some(sound_id(&name))
    }

    pub fn swim_sound(&self, baby: bool) -> u32 {
        let family = match (self.zombie, baby) {
            (true, _) => "zombie_nautilus",
            (false, true) => "baby_nautilus",
            (false, false) => "nautilus",
        };
        sound_id(&format!("minecraft:entity.{family}.swim"))
    }

    fn dash_sound(&self, under_water: bool, ready: bool) -> u32 {
        let family = if self.zombie { "zombie_nautilus" } else { "nautilus" };
        let kind = if ready { "dash_ready" } else { "dash" };
        let land = if under_water { "" } else { "_land" };
        sound_id(&format!("minecraft:entity.{family}.{kind}{land}"))
    }

    pub fn eats(&self, data: &SynchedData, item: u32) -> bool {
        let baby = !self.animal.ageable.never_baby && self.animal.ageable.age < 0;
        is_food(is_tame(data), baby, item)
    }

    pub fn can_use_slot(slot: EquipmentSlot, alive: bool, baby: bool, tame: bool) -> bool {
        !matches!(slot, EquipmentSlot::Saddle | EquipmentSlot::Body) || alive && !baby && tame
    }
}

pub fn constructed(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::WaterBound { allow_breaching: false }, &mob.living);
    mob.navigation.malus.set(PathType::Water, 0.0);
    mob.controls.movement.style = MoveStyle::SmoothSwimming(SMOOTH_SWIMMING);
    mob.controls.look.style = LookStyle::SmoothSwimming { max_y_rot_from_center: LOOK_FROM_CENTER };
}

pub fn nautilus(entity: &Entity) -> Option<&Nautilus> {
    match &state(entity)?.kind {
        MobKind::Nautilus(nautilus) => Some(nautilus),
        _ => None,
    }
}

fn nautilus_mut(entity: &mut Entity) -> Option<&mut Nautilus> {
    match &mut mob_mut(&mut entity.behavior).kind {
        MobKind::Nautilus(nautilus) => Some(nautilus),
        _ => None,
    }
}

pub fn is_nautilus(entity: &Entity) -> bool {
    nautilus(entity).is_some()
}

pub fn is_food(tame: bool, baby: bool, item: u32) -> bool {
    in_item_tag(item, if !tame && !baby { TAMING_ITEMS } else { FOOD })
}

pub fn tempts(item: u32) -> bool {
    in_item_tag(item, FOOD)
}

pub fn eats(entity: &Entity, stack: &ItemStack) -> bool {
    !stack.is_empty() && nautilus(entity).is_some_and(|nautilus| nautilus.eats(&entity.data, stack.item))
}

pub fn used_food(held: &ItemStack) -> Held {
    if !held.is_empty() && in_item_tag(held.item, BUCKET_FOOD) {
        return Held::Filled { result: stack_of(WATER_BUCKET), limit_creative: true };
    }
    Held::Used
}

pub fn under_water(entity: &Entity) -> bool {
    entity.under_water()
}

pub fn sound_wetness(entity: &Entity) -> bool {
    if is_nautilus(entity) { under_water(entity) } else { entity.in_water() }
}

pub fn saddle_sound(entity: &Entity, slot: EquipmentSlot) -> Option<u32> {
    (is_nautilus(entity) && slot == EquipmentSlot::Saddle).then(|| sound_id(if under_water(entity) { UNDERWATER_SADDLE_SOUND } else { SADDLE_SOUND }))
}

pub fn variant(data: &SynchedData) -> Option<&'static str> {
    key_in(data, ZOMBIE_NAUTILUS_DATA_VARIANT_ID, VARIANT_REGISTRY)
}

pub fn set_variant_id(data: &mut SynchedData, id: u32) {
    if let calcite_protocol::play::EntityValue::Id(serializer, _) = *data.get(ZOMBIE_NAUTILUS_DATA_VARIANT_ID) {
        data.set(ZOMBIE_NAUTILUS_DATA_VARIANT_ID, calcite_protocol::play::EntityValue::Id(serializer, id as i32));
    }
}

pub fn touched(entity: &mut Entity) {
    if is_nautilus(entity) {
        mob_mut(&mut entity.behavior).persistence_required = true;
    }
}

pub fn aggravated(entity: &Entity) -> bool {
    let memories = state(entity).and_then(|mob| mob.thinker.as_deref()).map(|thinker| &thinker.mind.memories);
    memories.is_some_and(|memories| memories.has(MemoryKind::AngryAt) || memories.has(MemoryKind::AttackTarget))
}

pub fn can_be_leashed(entity: &Entity, store: &Entities) -> bool {
    let Some(nautilus) = nautilus(entity) else {
        return true;
    };
    !aggravated(entity) && !(nautilus.zombie && super::steering::mob_controlled(entity, store))
}

pub fn requires_custom_persistence(entity: &Entity) -> bool {
    is_nautilus(entity) && is_tame(&entity.data)
}

pub fn handle_air_supply(entity: &mut Entity, before: i32, place: &Place, effects: &mut Vec<Effect>) {
    if nautilus(entity).is_none_or(|nautilus| nautilus.zombie) || no_ai(&entity.data) {
        return;
    }
    let alive = !entity.removed && health(&entity.data) > 0.0;
    if !alive || entity.in_water() {
        entity.data.set_air(MAX_AIR);
        return;
    }
    entity.data.set_air(before - 1);
    if entity.data.air() <= DROWNED_AIR {
        entity.data.set_air(0);
        hurt(entity, &DamageSource::of(DRY_OUT.get()), DRY_OUT_DAMAGE, place, effects);
    }
}

pub fn pass_on(child: &mut Entity, breeder: &Entity) {
    if is_tame(&breeder.data) {
        super::fauna::set_pet_owner(&mut child.data, super::fauna::pet_owner(&breeder.data));
        super::fauna::set_tame_flag(&mut child.data, true);
    }
}

