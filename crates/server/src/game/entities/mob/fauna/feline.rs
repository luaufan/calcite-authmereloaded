use calcite_ai::{CatView, FelineView, RelaxerView, Sleeper};
use calcite_data::{BlockState, entity_is};
use calcite_java::mth;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::view::MobCtx;
use super::super::voice::sound_effect;
use super::super::{MobKind, state};
use super::pet::is_tame;
use super::{Fauna, cat, ocelot};
use crate::game::entities::data::{CROUCHING, FLAGS, POSE, SILENT, STANDING};
use crate::game::play::body::Footstep;
use crate::game::sounds::NEUTRAL;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::random_teleport::{Destination, Hard, find_landing};
use crate::physics::Aabb;
use crate::world::interaction::has_tag;

const SPRINTING_FLAG: u8 = 3;
const CREEP_SPEED: f64 = 0.6;
const SPRINT_SPEED: f64 = 1.33;
const SPRINT_BONUS: f32 = 0.3;
const CAT_PITCH: f32 = 1.0;
const BEG_PERIOD: i32 = 100;
const BEG_VOLUME: f32 = 1.0;
const PURR_PERIOD: i32 = 5;
const PURR_VOLUME: f32 = 0.6;
const PURR_SPREAD: f32 = 0.4;
const CATS_CAN_SIT_ON: &str = "minecraft:cats_can_sit_on";
const CATS_CAN_LIE_ON: &str = "minecraft:cats_can_lie_on";
const BEDS: &str = "minecraft:beds";
const CHEST: &str = "minecraft:chest";
const FURNACE: &str = "minecraft:furnace";
const RELAX_REACH: f64 = 2.0;
const GIFT_CHANCE: usize = calcite_data::env_ids::CAT_WAKING_UP_GIFT_CHANCE;
const NO_TELEPORT: &str = "minecraft:cat_does_not_teleport_to";
pub const MORNING_GIFT_TABLE: &str = "minecraft:gameplay/cat_morning_gift";
const GIFT_SPREAD: [i32; 3] = [11, 5, 11];
const GIFT_OFFSET: [i32; 3] = [5, 2, 5];

#[derive(Default)]
pub struct Feline {
    pub tempting: bool,
}

pub fn is_feline(entity: &Entity) -> bool {
    entity_is(entity.kind, cat::CLASS_NAME) || entity_is(entity.kind, ocelot::CLASS_NAME)
}

pub fn stepping_carefully(entity: &Entity) -> bool {
    is_feline(entity) && entity.data.crouching()
}

fn sound_at(entity: &Entity, sound: Option<calcite_data::SoundEvent>, volume: f32) -> Option<Effect> {
    let sound = sound.filter(|_| !entity.data.boolean(SILENT))?;
    Some(Effect::Sound(Footstep { sound, volume, pitch: CAT_PITCH, position: entity.body.position }, NEUTRAL))
}

pub fn hiss(entity: &mut Entity) -> Option<Effect> {
    let mob = state(entity)?;
    if !matches!(mob.kind, MobKind::Fauna(Fauna::Cat(_))) {
        return None;
    }
    let sound = cat::hiss_sound(&entity.data, mob.baby())?;
    let voicing = mob.voicing();
    sound_effect(&entity.data, &mut entity.random, entity.body.position, sound, &voicing)
}

pub fn cat_tick_end(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let Some(MobKind::Fauna(Fauna::Cat(cat))) = state(entity).map(|mob| &mob.kind) else {
        return;
    };
    let tempting = cat.feline.tempting;
    let baby = state(entity).is_some_and(|mob| mob.baby());
    if tempting && !is_tame(&entity.data) && entity.tick_count % BEG_PERIOD == 0 {
        effects.extend(sound_at(entity, cat::beg_sound(&entity.data, baby), BEG_VOLUME));
    }
    if (cat::lying(&entity.data) || cat::relaxed(&entity.data)) && entity.tick_count % PURR_PERIOD == 0 {
        let volume = PURR_VOLUME + PURR_SPREAD * (entity.random.next_float() - entity.random.next_float());
        effects.extend(sound_at(entity, cat::purr_sound(&entity.data, baby), volume));
    }
}

impl MobCtx<'_> {
    fn cat(&self) -> bool {
        entity_is(self.kind, cat::CLASS_NAME)
    }

    pub fn set_crouch(&mut self) {
        let (pose, sprinting) = if !self.controls.movement.has_wanted() {
            (STANDING, false)
        } else {
            let speed = self.controls.movement.speed_modifier();
            if speed == CREEP_SPEED {
                (CROUCHING, false)
            } else {
                (STANDING, speed == SPRINT_SPEED)
            }
        };
        self.synched.push((POSE, EntityValue::Pose(pose)));
        if let EntityValue::Byte(flags) = *self.pending(FLAGS) {
            let flags = if sprinting { flags | 1 << SPRINTING_FLAG } else { flags & !(1 << SPRINTING_FLAG) };
            self.synched.push((FLAGS, EntityValue::Byte(flags)));
        }
        self.me.living.attributes.set_sprinting(sprinting, SPRINT_BONUS);
    }

    fn feline_block(&self, block: [i32; 3]) -> BlockState {
        self.me.world.block_state(self.me.level, block)
    }
}

impl FelineView for MobCtx<'_> {
    fn wary(&self) -> bool {
        if self.cat() {
            return !calcite_ai::TamableView::tame(self);
        }
        !matches!(self.pending(calcite_data::entity_data_ids::OCELOT_DATA_TRUSTING), EntityValue::Bool(true))
    }

    fn set_tempting(&mut self, tempting: bool) {
        if let Some(feline) = self.feline.as_deref_mut() {
            feline.tempting = tempting;
        }
    }
}

fn sits_on(state: BlockState, open_count: i32) -> bool {
    let name = state.block().name();
    if name == CHEST {
        return open_count < 1;
    }
    if name == FURNACE {
        return crate::world::interaction::value(state, "lit") == Some("true");
    }
    if has_tag(state, BEDS) {
        return crate::world::interaction::value(state, "part").is_none_or(|part| part != "head");
    }
    true
}

impl CatView for MobCtx<'_> {
    fn lying(&self) -> bool {
        matches!(self.pending(calcite_data::entity_data_ids::CAT_IS_LYING), EntityValue::Bool(true))
    }

    fn set_lying(&mut self, lying: bool) {
        self.synched.push(cat::lying_value(lying));
    }

    fn can_sit_on(&self, [x, y, z]: [i32; 3]) -> bool {
        if !self.feline_block([x, y + 1, z]).is_air() {
            return false;
        }
        let state = self.feline_block([x, y, z]);
        has_tag(state, CATS_CAN_SIT_ON) && sits_on(state, self.me.world.levels[self.me.level].open_count([x, y, z]))
    }

    fn can_lie_on(&self, [x, y, z]: [i32; 3]) -> bool {
        self.feline_block([x, y + 1, z]).is_air() && has_tag(self.feline_block([x, y, z]), CATS_CAN_LIE_ON)
    }
}

impl MobCtx<'_> {
    fn sleeper_of(&self, id: i32) -> Option<Sleeper> {
        let player = self.players.iter().find(|player| player.glimpse.id == id)?;
        let keeper = self.keepers.iter().find(|keeper| keeper.id == id);
        Some(Sleeper {
            glimpse: player.glimpse,
            sleeping: keeper.is_some_and(|keeper| keeper.sleeping),
            sleep_timer: keeper.map_or(0, |keeper| keeper.sleep_timer),
        })
    }
}

impl RelaxerView for MobCtx<'_> {
    fn owner_player(&self) -> Option<Sleeper> {
        let owner = calcite_ai::TamableView::owner(self)?;
        self.sleeper_of(owner.glimpse.id)
    }

    fn sleeper(&self, player: i32) -> Option<Sleeper> {
        self.sleeper_of(player)
    }

    fn lie_spot(&self, block: [i32; 3]) -> Option<[i32; 3]> {
        let state = self.feline_block(block);
        if !has_tag(state, CATS_CAN_LIE_ON) {
            return None;
        }
        let Some(facing) = crate::world::interaction::facing(state) else {
            return Some(block);
        };
        let [dx, dy, dz] = facing.opposite().offset();
        Some([block[0] + dx, block[1] + dy, block[2] + dz])
    }

    fn cat_relaxing_near(&self, [x, y, z]: [i32; 3]) -> bool {
        let area = Aabb::new([f64::from(x), f64::from(y), f64::from(z)], [f64::from(x + 1), f64::from(y + 1), f64::from(z + 1)]).inflate([RELAX_REACH; 3]);
        self.store.search(&area).into_iter().filter(|&id| id != self.id).filter_map(|id| self.store.get(id)).any(|other| {
            entity_is(other.kind, cat::CLASS_NAME) && other.body.area(other.size()).intersects(&area) && (cat::lying(&other.data) || cat::relaxed(&other.data))
        })
    }

    fn set_relax_state_one(&mut self, relaxed: bool) {
        self.synched.push(cat::relaxed_value(relaxed));
    }

    fn wakes_with_gift(&mut self) -> bool {
        let level = &self.me.world.levels[self.me.level];
        let chance = level.attribute(GIFT_CHANCE, self.me.body.position).float();
        self.level_random.next_float() < chance
    }

    fn give_morning_gift(&mut self) {
        let origin = self.leash_holder_block().unwrap_or_else(|| self.me.body.block_position());
        let target: [i32; 3] = std::array::from_fn(|axis| origin[axis] + self.random.next_int_bounded(GIFT_SPREAD[axis]) - GIFT_OFFSET[axis]);
        let destination = Destination { world: self.me.world, level: self.me.level, size: self.me.size, hard: Hard::Store(self.store) };
        if let Some(landing) = find_landing(&destination, target.map(f64::from), |state| has_tag(state, NO_TELEPORT)) {
            let rotation = self.me.body.rotation;
            self.me.body.snap_to(landing, rotation);
            self.navigation.path.stop();
        }
        let [x, y, z] = self.me.body.block_position();
        let angle = f64::from(self.me.living.y_body_rot * mth::DEG_TO_RAD);
        let at = [f64::from(x) - f64::from(mth::sin(angle)), f64::from(y), f64::from(z) + f64::from(mth::cos(angle))];
        self.effects.push(Effect::MorningGift(at));
    }
}

impl MobCtx<'_> {
    fn leash_holder_block(&self) -> Option<[i32; 3]> {
        let holder = self.leash.as_deref()?.holder()?;
        let position = match self.players.iter().find(|player| player.glimpse.id == holder) {
            Some(player) => player.glimpse.position,
            None => self.store.get(holder)?.body.position,
        };
        Some(position.map(|value| value.floor() as i32))
    }
}
