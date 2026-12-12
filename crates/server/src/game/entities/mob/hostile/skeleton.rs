use calcite_ai::{
    AvoidEntityGoal, FleeSunGoal, GoalSelector, HurtByTargetGoal, LookAtPlayerGoal, MeleeAttackGoal, NearestAttackableTargetGoal, Prey, RandomLookAroundGoal,
    RandomStrollGoal, RangedBowAttackGoal, RestrictSunGoal, Threats,
};
use calcite_data::effect_ids::{POISON, SLOWNESS, WEAKNESS, WITHER};
use calcite_data::entity_data_ids::{BOGGED_DATA_SHEARED, SKELETON_DATA_STRAY_CONVERSION_ID};
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::super::ageable::in_item_tag;
use super::super::conversion_tracker::{ConversionTracker, TrackerRule};
use super::super::equipment::MobEquipment;
use super::super::view::MobCtx;
use super::super::voice::{Voice, sound_id};
use super::super::{MobGoal, MobKind, MobState};
use super::Hostile;
use crate::game::entities::data::SynchedData;
use crate::game::play::body::StepSound;

pub const SKELETON: &str = "minecraft:skeleton";
pub const STRAY: &str = "minecraft:stray";
pub const BOGGED: &str = "minecraft:bogged";
pub const PARCHED: &str = "minecraft:parched";
pub const WITHER_SKELETON: &str = "minecraft:wither_skeleton";
pub const BOW: &str = "minecraft:bow";
const SPEARS: &str = "minecraft:spears";
const WITHER_SKELETON_DISLIKED_WEAPONS: &str = "minecraft:wither_skeleton_disliked_weapons";
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
const BOW_SPEED: f64 = 1.0;
const BOW_RADIUS: f32 = 15.0;
const MELEE_SPEED: f64 = 1.2;
const WEAPON_PRIORITY: i32 = 4;
const FLEE_SUN_SPEED: f64 = 1.0;
const AVOID_DISTANCE: f32 = 6.0;
const AVOID_WALK_SPEED: f64 = 1.0;
const AVOID_SPRINT_SPEED: f64 = 1.2;
const STROLL_SPEED: f64 = 1.0;
const LOOK_DISTANCE: f32 = 8.0;
const IRON_GOLEMS: &[&str] = &["minecraft:iron_golem"];
const TURTLES: &[&str] = &["minecraft:turtle"];
const PIGLINS: &[&str] = &["minecraft:piglin", "minecraft:piglin_brute"];
const TURTLE_INTERVAL: i32 = 10;
const SHEARED: &str = "sheared";
const HARD: u8 = 3;
const CONSTRUCTED_BOW_INTERVAL: i32 = 20;
const SLOWNESS_TICKS: i32 = 600;
const POISON_TICKS: i32 = 100;
const WEAKNESS_TICKS: i32 = 600;
const WITHER_HIT_TICKS: i32 = 200;
pub const STRAY_CONVERSION_EVENT: i32 = 1048;

static FREEZING: TrackerRule = TrackerRule {
    slot: SKELETON_DATA_STRAY_CONVERSION_ID,
    affliction_tag: "FreezingTime",
    total_affliction: 140,
    conversion_tag: "StrayConversionTime",
    total_conversion: 300,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Breed {
    Skeleton,
    Stray,
    Bogged,
    Parched,
    Wither,
}

pub struct Skeleton {
    pub breed: Breed,
    pub freezing: Option<ConversionTracker>,
    spare_weapon: Option<Box<MobGoal>>,
    bow_in_selector: bool,
    bow_interval: i32,
    interval_stale: bool,
    reassess_due: bool,
}

impl Skeleton {
    fn choose_weapon(&mut self, current: Box<MobGoal>, bow: bool) -> Box<MobGoal> {
        if bow == self.bow_in_selector {
            return current;
        }
        let other = self.spare_weapon.take().expect("a skeleton keeps its other weapon goal");
        self.spare_weapon = Some(current);
        self.bow_in_selector = bow;
        other
    }

    pub fn create(name: &str) -> Option<Skeleton> {
        let breed = match name {
            SKELETON => Breed::Skeleton,
            STRAY => Breed::Stray,
            BOGGED => Breed::Bogged,
            PARCHED => Breed::Parched,
            WITHER_SKELETON => Breed::Wither,
            _ => return None,
        };
        let freezing = (breed == Breed::Skeleton).then(|| ConversionTracker::new(&FREEZING));
        Some(Skeleton { breed, freezing, spare_weapon: None, bow_in_selector: false, bow_interval: CONSTRUCTED_BOW_INTERVAL, interval_stale: false, reassess_due: false })
    }

    pub fn loot_rule(&self) -> fn(&ItemStack) -> bool {
        match self.breed {
            Breed::Wither => wither_skeleton_wants,
            _ => skeleton_wants,
        }
    }

    pub fn class_name(&self) -> &'static str {
        match self.breed {
            Breed::Skeleton => "Skeleton",
            Breed::Stray => "Stray",
            Breed::Bogged => "Bogged",
            Breed::Parched => "Parched",
            Breed::Wither => "WitherSkeleton",
        }
    }

    fn sound_prefix(&self) -> &'static str {
        match self.breed {
            Breed::Skeleton => "skeleton",
            Breed::Stray => "stray",
            Breed::Bogged => "bogged",
            Breed::Parched => "parched",
            Breed::Wither => "wither_skeleton",
        }
    }

    pub fn voice(&self, voice: Voice) -> Option<u32> {
        let sound = match voice {
            Voice::Ambient => "ambient",
            Voice::Hurt => "hurt",
            Voice::Death => "death",
            Voice::Step => "step",
            Voice::Eat => return None,
        };
        Some(sound_id(&format!("minecraft:entity.{}.{sound}", self.sound_prefix())))
    }

    pub fn step_sound(&self) -> StepSound {
        StepSound::Fixed { sound: self.voice(Voice::Step).expect("skeletons have a step sound").into(), volume: STEP_VOLUME, pitch: STEP_PITCH }
    }

    pub fn bow_interval(&self, difficulty: u8) -> i32 {
        if self.interval_stale { self.attack_interval(difficulty) } else { self.bow_interval }
    }

    pub fn settle_bow_interval(&mut self, difficulty: u8) {
        if self.interval_stale {
            self.bow_interval = self.attack_interval(difficulty);
            self.interval_stale = false;
        }
    }

    fn attack_interval(&self, difficulty: u8) -> i32 {
        let slow = matches!(self.breed, Breed::Bogged | Breed::Parched);
        match (difficulty == HARD, slow) {
            (true, false) => 20,
            (false, false) => 40,
            (true, true) => 50,
            (false, true) => 70,
        }
    }

    pub fn arrow_effect(&self) -> Option<(usize, i32)> {
        match self.breed {
            Breed::Stray => Some((SLOWNESS, SLOWNESS_TICKS)),
            Breed::Bogged => Some((POISON, POISON_TICKS)),
            Breed::Parched => Some((WEAKNESS, WEAKNESS_TICKS)),
            Breed::Skeleton | Breed::Wither => None,
        }
    }

    pub fn hit_effect(&self) -> Option<(usize, i32)> {
        (self.breed == Breed::Wither).then_some((WITHER, WITHER_HIT_TICKS))
    }


    pub fn save(&self, data: &SynchedData, afflicted: bool, put: &mut impl FnMut(&str, Tag)) {
        if let Some(freezing) = &self.freezing {
            freezing.save(data, afflicted, put);
        }
        if self.breed == Breed::Bogged {
            put(SHEARED, Tag::Byte(i8::from(data.boolean(BOGGED_DATA_SHEARED))));
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        if let Some(freezing) = &mut self.freezing {
            freezing.load(tag, data);
        }
        if self.breed == Breed::Bogged {
            set_sheared(data, tag.boolean(SHEARED).unwrap_or(false));
        }
    }
}

pub fn sheared(data: &SynchedData) -> bool {
    data.boolean(BOGGED_DATA_SHEARED)
}

pub fn set_sheared(data: &mut SynchedData, sheared: bool) {
    data.set(BOGGED_DATA_SHEARED, EntityValue::Bool(sheared));
}

pub fn is_bow(stack: Option<&ItemStack>) -> bool {
    stack.is_some_and(|stack| calcite_data::entry_id("minecraft:item", BOW) == Some(stack.item))
}

pub fn never_freezes(kind: usize) -> bool {
    calcite_data::entity_types()[kind].name == SKELETON
}

pub fn holds_bow(mob: &MobState) -> bool {
    bow_in_hands(&mob.equipment)
}

fn bow_in_hands(equipment: &MobEquipment) -> bool {
    is_bow(equipment.get(EquipmentSlot::MainHand)) || is_bow(equipment.get(EquipmentSlot::OffHand))
}

pub fn register_goals(mob: &mut MobState) {
    let wither = matches!(&mob.kind, MobKind::Hostile(Hostile::Skeleton(skeleton)) if skeleton.breed == Breed::Wither);
    if wither {
        mob.navigation.malus.set(calcite_pathfinding::PathType::Lava, 8.0);
        mob.selectors.targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(PIGLINS), true)));
    }
    let goals = &mut mob.selectors.goals;
    goals.add_goal(2, Box::new(RestrictSunGoal));
    goals.add_goal(3, Box::new(FleeSunGoal::new(FLEE_SUN_SPEED)));
    goals.add_goal(3, Box::new(AvoidEntityGoal::new(Threats::Wolves, AVOID_DISTANCE, AVOID_WALK_SPEED, AVOID_SPRINT_SPEED)));
    goals.add_goal(5, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    goals.add_goal(6, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(6, Box::new(RandomLookAroundGoal::default()));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::new()));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Players, true)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(IRON_GOLEMS), true)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::with(Prey::Kinds(TURTLES), TURTLE_INTERVAL, true, Some(super::super::undead::baby_on_land))));
    if let MobKind::Hostile(Hostile::Skeleton(skeleton)) = &mut mob.kind {
        skeleton.spare_weapon = Some(Box::new(RangedBowAttackGoal::new(BOW_SPEED, BOW_RADIUS)));
        mob.selectors.goals.add_goal(WEAPON_PRIORITY, Box::new(MeleeAttackGoal::new(MELEE_SPEED, false).as_weapon()));
    }
}

pub fn settle_bow_interval(mob: &mut MobState, difficulty: u8) {
    if let MobKind::Hostile(Hostile::Skeleton(skeleton)) = &mut mob.kind {
        skeleton.settle_bow_interval(difficulty);
    }
}

pub fn reassess_weapon_goal(mob: &mut MobState) {
    let bow = holds_bow(mob);
    let MobState { kind: MobKind::Hostile(Hostile::Skeleton(skeleton)), selectors, .. } = mob else {
        return;
    };
    skeleton.interval_stale |= bow;
    if selectors.goals.running_where(|goal| goal.weapon_goal()) {
        skeleton.reassess_due = true;
        return;
    }
    let Some(current) = selectors.goals.take_where(|goal| goal.weapon_goal()) else {
        return;
    };
    selectors.goals.add_goal(WEAPON_PRIORITY, skeleton.choose_weapon(current, bow));
}

pub fn settle_weapon_goal(goals: &mut GoalSelector<MobGoal>, ctx: &mut MobCtx<'_>) {
    let Some(Hostile::Skeleton(skeleton)) = ctx.hostile.as_deref_mut() else {
        return;
    };
    if !std::mem::take(&mut skeleton.reassess_due) {
        return;
    }
    let bow = bow_in_hands(ctx.equipment);
    let Some(current) = goals.take_stopped(|goal| goal.weapon_goal(), ctx) else {
        return;
    };
    let Some(Hostile::Skeleton(skeleton)) = ctx.hostile.as_deref_mut() else {
        return;
    };
    goals.add_goal(WEAPON_PRIORITY, skeleton.choose_weapon(current, bow));
}

fn skeleton_wants(stack: &ItemStack) -> bool {
    !in_item_tag(stack.item, SPEARS)
}

fn wither_skeleton_wants(stack: &ItemStack) -> bool {
    skeleton_wants(stack) && !in_item_tag(stack.item, WITHER_SKELETON_DISLIKED_WEAPONS)
}
