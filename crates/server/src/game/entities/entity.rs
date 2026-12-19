use calcite_math::JavaFloat;
use calcite_data::damage_type_ids::{IN_FIRE, ON_FIRE};
use calcite_data::{EntityTypeDefinition, entity_types};
use calcite_java::uuid::{UuidKey, uuid_to_string};
use calcite_nbt::{Compound, Tag};
use calcite_random::{LegacyRandom, RandomSource, unique_seed};

use super::data::{NO_GRAVITY, ON_FIRE_FLAG, SILENT, SynchedData};
use super::falling::FallingState;
use super::item::ItemState;
use super::mob::MobState;
use super::orb::OrbState;
use super::projectile::ProjectileState;
use super::tnt::TntState;
use super::tick::Effect;
use super::wetness::Wetness;
use super::sections::section_key;
use crate::game::component::Component;
use crate::game::play::{DamageSource, Live};
use crate::game::portal_process::PortalProcess;
use crate::game::play::body::{Body, Physique};
use crate::physics::{Aabb, Dimensions};
use crate::world::Level;

const BELOW_WORLD: i32 = 64;
const FULL_TURN: f32 = 360.0;
const MAX_PITCH: f32 = 90.0;
const BURN_INTERVAL: i32 = 20;
pub const BURN_DAMAGE: f32 = 1.0;
const UUID_VERSION_MASK: u64 = 0xFFFF_FFFF_FFFF_0FFF;
const UUID_VERSION: u64 = 0x4000;
const UUID_VARIANT_MASK: u64 = 0x3FFF_FFFF_FFFF_FFFF;
const UUID_VARIANT: u64 = 0x8000_0000_0000_0000;

pub enum Behavior {
    Item(ItemState),
    Orb(OrbState),
    Falling(FallingState),
    Tnt(TntState),
    Mob(Box<MobState>),
    Projectile(ProjectileState),
    Arrow(Box<super::arrow::ArrowState>),
    Cloud(super::cloud::CloudState),
    Hook(Box<super::fishing::HookState>),
    Lightning(super::lightning::LightningState),
    Knot(super::knot::KnotState),
    Crystal,
    Marker,
    Frame(super::hanging::frame::FrameState),
    Painting(super::hanging::painting::PaintingState),
    Boat(Box<super::boat::BoatState>),
    Minecart(Box<super::minecart::MinecartState>),
    Eye(super::eye::EyeState),
    Cushion(super::cushion::CushionState),
    Fangs(super::fangs::FangsState),
    ItemSpawner(super::ominous_spawner::SpawnerState),
    Limb(super::mob::dragon::Part),
    Interaction(super::interaction::InteractionState),
    Display(super::display::DisplayState),
}

#[repr(C)]
pub struct Entity {
    pub kind: usize,
    pub section: i64,
    pub id: i32,
    pub portal_cooldown: i32,
    pub(in crate::game) slot: u32,
    pub tick_count: i32,
    pub vehicle: Option<i32>,
    pub removed: bool,
    pub sync_velocity: bool,
    pub first_tick: bool,
    pub no_physics: bool,
    pub in_powder_snow: bool,
    pub was_in_powder_snow: bool,
    pub has_visual_fire: bool,
    pub invulnerable: bool,
    pub invulnerable_time: i32,
    pub boarding_cooldown: i32,
    pub extinguish_cooldown: i32,
    pub fire_ticks: i32,
    pub glowing_tag: bool,
    pub name_settled: bool,
    pub uuid: u128,
    pub data: SynchedData,
    pub passengers: Vec<i32>,
    pub last_known_speed: [f64; 3],
    pub last_known_position: Option<[f64; 3]>,
    pub leash: Option<super::leash::Leash>,
    pub behavior: Behavior,
    pub body: Body,
    pub portal: Option<PortalProcess>,
    pub riders: super::portaling::Riders,
    pub wetness: Wetness,
    pub tags: super::tag_set::TagSet,
    pub loot_texts: Vec<calcite_loot::ResolvedText>,
    pub own_parts: Option<Box<crate::game::loot_facts::OwnParts>>,
    pub custom_data: Option<Tag>,
    uuid_key: UuidKey,
    uuid_text: Box<str>,
    pub custom_name: Option<Component>,
    pub random: LegacyRandom,
    pub old_position: Option<[f64; 3]>,
    pub(in crate::game) pending_team: Option<Box<str>>,
}

impl Entity {
    pub fn custom_compound(&self) -> Option<&Compound> {
        match &self.custom_data {
            Some(Tag::Compound(data)) => Some(data),
            _ => None,
        }
    }

    pub fn in_rain(&self, place: &crate::world::Level) -> bool {
        let block = self.body.block_position();
        let top = self.bounding_box().max[1].floor() as i32;
        place.is_raining_at(block) || place.is_raining_at([block[0], top, block[2]])
    }

    pub fn ignores_block_triggers(&self) -> bool {
        matches!(self.behavior, Behavior::Interaction(_) | Behavior::Display(_) | Behavior::Marker | Behavior::ItemSpawner(_)) || super::mob::armor_stand(self).is_some_and(|stand| stand.marker()) || super::mob::is_bat(self)
    }

    pub fn blocks_building(&self) -> bool {
        !self.removed
            && matches!(self.behavior, Behavior::Mob(_) | Behavior::Tnt(_) | Behavior::Falling(_) | Behavior::Crystal | Behavior::Minecart(_) | Behavior::Boat(_))
            && !super::mob::armor_stand(self).is_some_and(|stand| stand.marker())
    }

    pub fn new(id: i32, kind: usize, behavior: Behavior, data: SynchedData) -> Entity {
        let mut random = LegacyRandom::new(unique_seed());
        let uuid = insecure_uuid(&mut random);
        calcite_random::seed_entity(&mut random, id);
        Entity {
            slot: super::box_slots::NO_SLOT,
            id,
            uuid,
            uuid_key: UuidKey::of(uuid),
            uuid_text: uuid_to_string(uuid).into_boxed_str(),
            kind,
            body: Body::spawned([0.0; 3], [0.0; 2], [0.0; 3]),
            data,
            tick_count: 0,
            removed: false,
            section: section_key([0, 0, 0]),
            fire_ticks: 0,
            has_visual_fire: false,
            invulnerable: false,
            invulnerable_time: 0,
            glowing_tag: false,
            first_tick: true,
            wetness: Wetness::default(),
            sync_velocity: false,
            portal_cooldown: 0,
            riders: Default::default(),
            portal: None,
            tags: super::tag_set::TagSet::default(),
            custom_data: None,
            custom_name: None,
            name_settled: false,
            no_physics: false,
            in_powder_snow: false,
            was_in_powder_snow: false,
            random,
            vehicle: None,
            passengers: Vec::new(),
            boarding_cooldown: 0,
            extinguish_cooldown: 0,
            leash: None,
            last_known_speed: [0.0; 3],
            last_known_position: None,
            old_position: None,
            pending_team: None,
            loot_texts: Vec::new(),
            own_parts: None,
            behavior,
        }
    }

    pub fn uuid_key(&self) -> UuidKey {
        if self.uuid_key.uuid() == self.uuid { self.uuid_key } else { UuidKey::of(self.uuid) }
    }

    pub fn uuid_name(&self) -> Option<(&str, i32)> {
        (self.uuid_key.uuid() == self.uuid).then(|| (&*self.uuid_text, self.uuid_key.hash()))
    }

    pub fn refresh_uuid_key(&mut self) {
        if self.uuid_key.uuid() != self.uuid {
            self.uuid_key = UuidKey::of(self.uuid);
            self.uuid_text = uuid_to_string(self.uuid).into_boxed_str();
        }
    }

    pub fn compute_speed(&mut self) {
        let position = self.body.position;
        let last = *self.last_known_position.get_or_insert(position);
        self.last_known_speed = [0, 1, 2].map(|axis| position[axis] - last[axis]);
        self.last_known_position = Some(position);
    }

    pub fn silent(&self) -> bool {
        self.data.boolean(SILENT)
    }

    pub fn definition(&self) -> &'static EntityTypeDefinition {
        &entity_types()[self.kind]
    }

    pub fn fire_immune(&self) -> bool {
        if let Behavior::Item(item) = &self.behavior
            && !item.stack.can_be_hurt_by(IN_FIRE.get() as u32)
        {
            return true;
        }
        self.definition().fire_immune || super::mob::creaking_heart_bound(self)
    }

    pub fn type_size(&self) -> Dimensions {
        let definition = self.definition();
        Dimensions {
            width: definition.width,
            height: definition.height,
            eye_height: definition.eye_height,
        }
    }

    pub fn size(&self) -> Dimensions {
        let size = self.type_size();
        match &self.behavior {
            Behavior::Mob(mob) => mob.dimensions(size, &self.data),
            Behavior::Cloud(_) => super::cloud::dimensions(&self.data),
            Behavior::Limb(part) => part.dimensions(),
            Behavior::Interaction(_) => super::interaction::dimensions(self),
            _ => size,
        }
    }

    pub fn fluid_jump_threshold(&self) -> f64 {
        super::mob::fluid_jump_threshold(self.kind, self.size())
    }

    pub fn aim(&self) -> crate::game::play::Aim {
        crate::game::play::Aim::of(self.body.position, f64::from(self.size().eye_height), self.body.rotation)
    }

    pub fn bounding_box(&self) -> Aabb {
        self.bounding_box_sized(self.size())
    }

    pub fn bounding_box_sized(&self, size: Dimensions) -> Aabb {
        match &self.behavior {
            Behavior::Projectile(projectile) => projectile.throwable.bounding_box(self.body.position, size),
            Behavior::Frame(frame) => super::hanging::frame::bounding_box(frame),
            Behavior::Painting(painting) => super::hanging::painting::bounding_box(painting),
            Behavior::Mob(_) => super::mob::shulker_box(self).unwrap_or_else(|| self.body.area(size)),
            _ => self.body.area(size),
        }
    }

    pub(in crate::game) fn y_head_rot(&self) -> f32 {
        if matches!(self.behavior, Behavior::Mob(_)) { self.body.head } else { 0.0 }
    }

    pub fn live(&self) -> Live {
        Live {
            id: self.id,
            uuid: self.uuid,
            position: self.tracking_position(),
            rotation: self.body.rotation,
            head: self.y_head_rot(),
            delta: self.delta(),
            on_ground: self.body.on_ground,
            needs_sync: self.body.needs_sync,
            fall_flying: super::mob::fall_flying(self),
            spectator: false,
            spectating: false,
            power: match &self.behavior {
                Behavior::Projectile(projectile) if projectile.throwable.accelerates() => Some(projectile.acceleration),
                _ => None,
            },
        }
    }

    fn tracking_position(&self) -> [f64; 3] {
        super::hanging::hanging(self).map_or(self.body.position, |hanging| hanging.pos.map(f64::from))
    }

    pub fn delta(&self) -> [f64; 3] {
        if super::mob::is_shulker(self) { [0.0; 3] } else { self.body.delta }
    }

    pub fn interpolates_in_steps(&self) -> bool {
        matches!(self.behavior, Behavior::Mob(_)) && !super::mob::is_shulker(self)
    }

    pub fn no_gravity(&self) -> bool {
        self.data.boolean(NO_GRAVITY)
    }

    pub fn gravity(&self, default: f64) -> f64 {
        if self.no_gravity() { 0.0 } else { default }
    }

    pub fn apply_gravity(&mut self, gravity: f64) {
        if gravity != 0.0 {
            let [x, y, z] = self.body.delta;
            self.body.delta = [x + 0.0, y - gravity, z + 0.0];
        }
    }

    pub fn physique(&self, default_gravity: f64, movement_offset: f32) -> Physique {
        Physique::inert(self.gravity(default_gravity), self.no_physics, movement_offset).colliding(self.collider())
    }

    pub fn snap_to(&mut self, position: [f64; 3]) {
        self.body.position = position;
        self.body.rotation[1] = pitch(self.body.rotation[1]);
        self.attach_at_position();
    }

    pub fn attach_at_position(&mut self) {
        super::hanging::snap(self);
        if matches!(self.behavior, Behavior::Knot(_)) {
            let block = self.body.position.map(|axis| axis.floor() as i32);
            super::knot::place(self, block);
        }
        super::cushion::snap(self);
        super::mob::settle_shulker(self);
    }

    pub fn base_tick(&mut self, place: &Level, effects: &mut Vec<Effect>) {
        let departed = self.removed;
        let burning = self.start_burning(place, effects);
        if burning == Some(true) && self.hurt_object_noting(&DamageSource::of(ON_FIRE.get()), BURN_DAMAGE, effects) && self.removed && !departed {
            effects.push(Effect::Discard);
        }
        self.end_base_tick(place, burning);
    }

    pub fn start_burning(&mut self, place: &Level, effects: &mut Vec<Effect>) -> Option<bool> {
        self.compute_speed();
        if self.boarding_cooldown > 0 {
            self.boarding_cooldown -= 1;
        }
        self.extinguish_cooldown = self.extinguish_cooldown.wrapping_sub(1);
        self.was_in_powder_snow = std::mem::take(&mut self.in_powder_snow);
        self.update_fluid_interaction(place, effects);
        if self.fire_ticks <= 0 {
            return None;
        }
        if self.fire_immune() {
            self.fire_ticks = self.fire_ticks.min(0);
            return None;
        }
        Some(self.fire_ticks % BURN_INTERVAL == 0 && !self.in_lava())
    }

    pub fn end_base_tick(&mut self, place: &Level, burning: Option<bool>) {
        self.end_base_tick_with(place, burning, |entity| entity.removed = true);
    }

    pub fn end_base_tick_with(&mut self, place: &Level, burning: Option<bool>, below_world: impl FnOnce(&mut Entity)) {
        if burning.is_some() {
            self.fire_ticks -= 1;
        }
        let min_y = place.dimension_type.min_y;
        if self.body.position[1] < f64::from(min_y - BELOW_WORLD) {
            below_world(self);
        }
        let burning = self.fire_ticks > 0 || self.has_visual_fire;
        self.data.set_flag(ON_FIRE_FLAG, burning);
        self.first_tick = false;
    }
}

pub(super) fn pitch(x_rot: f32) -> f32 {
    (x_rot % FULL_TURN).java_clamp(-MAX_PITCH, MAX_PITCH)
}

pub fn insecure_uuid(random: &mut impl RandomSource) -> u128 {
    let most = (random.next_long() as u64 & UUID_VERSION_MASK) | UUID_VERSION;
    let least = (random.next_long() as u64 & UUID_VARIANT_MASK) | UUID_VARIANT;
    (u128::from(most) << 64) | u128::from(least)
}
