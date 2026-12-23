use std::cell::Cell;
use std::sync::LazyLock;

use calcite_ai::{
    BlockRemoverView, BreakDoorGoal, Combatant, HurtByTargetGoal, LookAtPlayerGoal, MeleeAttackGoal, MoveThroughVillageGoal, NearestAttackableTargetGoal, Prey, SpearUseGoal,
    RandomLookAroundGoal, RandomStrollGoal, RangedZombieRangedAttackGoal, RemoveBlockGoal, ResetUniversalAngerTargetGoal,
};
use calcite_pathfinding::PathType;
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_data::{Block, BlockState, registry};
use calcite_protocol::play::{self, Particles};
use calcite_protocol::write_varint;
use calcite_random::RandomSource;
use calcite_world::Chunk;

use super::{MobKind, MobState};
use super::view::MobCtx;
use super::voice::sound_id;
use crate::game::entities::data::SILENT;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::world::blocks::named;

const TURTLE_EGG: &str = "minecraft:turtle_egg";
static TURTLE_EGG_BLOCK: LazyLock<Block> = LazyLock::new(|| named(TURTLE_EGG));
const ITEM_PARTICLE: &str = "minecraft:item";
const ITEM_REGISTRY: &str = "minecraft:item";
const EGG: &str = "minecraft:egg";
const TEMPLATE_COUNT: i32 = 1;
const NO_COMPONENTS: i32 = 0;
const CRUMB_LIFT: f64 = 0.7;
const CRUMB_SPEED: f32 = 0.15;
const CRUMB_COUNT: i32 = 3;
const TURTLE_EGG_SPEED: f64 = 1.0;
const TURTLE_EGG_SEARCH_HEIGHT: i32 = 3;
const TURTLE_EGG_DISTANCE: f64 = 1.14;
const LOOK_DISTANCE: f32 = 8.0;
const ATTACK_SPEED: f64 = 1.0;
const STROLL_SPEED: f64 = 1.0;
const VILLAGERS: &[&str] = &["minecraft:villager", "minecraft:wandering_trader"];
const IRON_GOLEMS: &[&str] = &["minecraft:iron_golem"];
const TURTLES: &[&str] = &["minecraft:turtle"];
const NOT_ALERTED: &[&str] = &["minecraft:zombified_piglin"];
const TURTLE_INTERVAL: i32 = 10;
const DESTROY_EGG_SOUND: &str = "minecraft:entity.zombie.destroy_egg";
const DESTROY_EGG_VOLUME: f32 = 0.5;
const DESTROY_EGG_PITCH: f32 = 0.9;
const DESTROY_EGG_SPREAD: f32 = 0.2;
const BREAK_DOOR_PRIORITY: i32 = 1;
const SPEAR_SPEED: f64 = 1.0;
const VILLAGE_SPEED: f64 = 1.0;
const VILLAGE_POI_DISTANCE: i32 = 4;
const SPEAR_APPROACH: f32 = 10.0;
const SPEAR_RANGE: f32 = 2.0;
const HOSTILE: i32 = super::monster::HOSTILE;
const PIGLIN_LAVA_MALUS: f32 = 8.0;
const PIGLIN_PLAYER_INTERVAL: i32 = 10;
const FROSTBITE_THROW_RADIUS: f32 = 16.0;
const FROSTBITE_MELEE_INTERVAL: i32 = 30;

pub(super) fn baby_on_land(target: &Combatant) -> bool {
    target.baby && !target.in_water
}

pub fn register_zombie_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(4, Box::new(RemoveBlockGoal::new(TURTLE_EGG_SPEED, TURTLE_EGG_SEARCH_HEIGHT, TURTLE_EGG_DISTANCE)));
    goals.add_goal(8, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(8, Box::new(RandomLookAroundGoal::default()));
    match &mob.kind {
        MobKind::Zombie(zombie) if zombie.drowned() => super::drowned::add_behaviour_goals(mob),
        MobKind::Zombie(zombie) if zombie.piglin.is_some() => add_piglin_behaviour_goals(mob),
        MobKind::Zombie(zombie) if zombie.frostbite() => add_frostbite_behaviour_goals(mob),
        _ => add_behaviour_goals(mob),
    }
}

fn add_behaviour_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(2, Box::new(SpearUseGoal::new(SPEAR_SPEED, SPEAR_SPEED, SPEAR_APPROACH, SPEAR_RANGE)));
    goals.add_goal(3, Box::new(MeleeAttackGoal::zombie(ATTACK_SPEED, false)));
    goals.add_goal(6, Box::new(MoveThroughVillageGoal::new(VILLAGE_SPEED, true, VILLAGE_POI_DISTANCE)));
    goals.add_goal(7, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::alerting_others(NOT_ALERTED)));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Players, true)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(VILLAGERS), false)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(IRON_GOLEMS), true)));
    targets.add_goal(5, Box::new(NearestAttackableTargetGoal::with(Prey::Kinds(TURTLES), TURTLE_INTERVAL, true, Some(baby_on_land))));
}

fn add_frostbite_behaviour_goals(mob: &mut MobState) {
    mob.navigation.malus.set(PathType::PowderSnow, 0.0);
    mob.navigation.malus.set(PathType::OnTopOfPowderSnow, 0.0);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(RangedZombieRangedAttackGoal::new(ATTACK_SPEED, FROSTBITE_THROW_RADIUS)));
    goals.add_goal(2, Box::new(MeleeAttackGoal::ranged_zombie(ATTACK_SPEED, false, FROSTBITE_MELEE_INTERVAL)));
    goals.add_goal(3, Box::new(RandomStrollGoal::new(STROLL_SPEED)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::alerting_others(NOT_ALERTED)));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Players, true)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(VILLAGERS), false)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(IRON_GOLEMS), true)));
    targets.add_goal(5, Box::new(NearestAttackableTargetGoal::with(Prey::Kinds(TURTLES), TURTLE_INTERVAL, true, Some(baby_on_land))));
}

fn add_piglin_behaviour_goals(mob: &mut MobState) {
    mob.navigation.malus.set(PathType::Lava, PIGLIN_LAVA_MALUS);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(SpearUseGoal::new(SPEAR_SPEED, SPEAR_SPEED, SPEAR_APPROACH, SPEAR_RANGE)));
    goals.add_goal(2, Box::new(MeleeAttackGoal::zombie(ATTACK_SPEED, false)));
    goals.add_goal(7, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::alerting_others(&[])));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::angry(Prey::Players, PIGLIN_PLAYER_INTERVAL, true)));
    targets.add_goal(3, Box::new(ResetUniversalAngerTargetGoal::new(true)));
}

pub fn set_can_break_doors(mob: &mut MobState, can_break_doors: bool) {
    let MobKind::Zombie(zombie) = &mut mob.kind else {
        return;
    };
    if zombie.can_break_doors == can_break_doors {
        return;
    }
    zombie.can_break_doors = can_break_doors;
    mob.navigation.path.set_can_open_doors(can_break_doors);
    let goals = &mut mob.selectors.goals;
    if can_break_doors {
        goals.add_goal(BREAK_DOOR_PRIORITY, Box::new(BreakDoorGoal::new()));
    } else {
        goals.remove_where(|goal| goal.breaks_doors());
    }
}

fn holds_eggs(chunk: &Chunk, y: i32) -> bool {
    let egg = *TURTLE_EGG_BLOCK;
    chunk
        .section_index(y)
        .and_then(|index| chunk.sections.get(index))
        .is_some_and(|section| section.blocks.maybe_has(|id| u16::try_from(id).ok().and_then(BlockState::from_id).is_some_and(|state| state.block() == egg)))
}

impl BlockRemoverView for MobCtx<'_> {
    fn mob_griefing(&self) -> bool {
        self.me.world.rules.boolean(MOB_GRIEFING)
    }

    fn is_block_to_remove(&self, block: [i32; 3]) -> bool {
        self.me.world.block_state(self.me.level, block).block() == *TURTLE_EGG_BLOCK
    }

    fn may_hold_removal_target(&self, from: [i32; 3], to: [i32; 3]) -> bool {
        let level = &self.me.world.levels[self.me.level];
        let sections = |axis: usize| from[axis] >> 4..=to[axis] >> 4;
        let mut found = false;
        for x in sections(0) {
            for z in sections(2) {
                if let Some(chunk) = level.chunk_without_loading(x, z) {
                    found |= sections(1).any(|y| holds_eggs(chunk, y << 4));
                }
            }
        }
        found
    }

    fn removal_targets(&self) -> impl Fn([i32; 3]) -> bool + '_ {
        let level = &self.me.world.levels[self.me.level];
        let egg = *TURTLE_EGG_BLOCK;
        let chunks = Cell::new(None);
        let sections = Cell::new(None);
        move |[x, y, z]| {
            let at = (x >> 4, z >> 4);
            let chunk = match chunks.get() {
                Some((seen, chunk)) if seen == at => chunk,
                _ => {
                    let chunk = level.chunk_without_loading(at.0, at.1);
                    chunks.set(Some((at, chunk)));
                    chunk
                }
            };
            let Some(chunk) = chunk else {
                return false;
            };
            let section = (at.0, y >> 4, at.1);
            let may_hold = match sections.get() {
                Some((seen, may_hold)) if seen == section => may_hold,
                _ => {
                    let may_hold = holds_eggs(chunk, y);
                    sections.set(Some((section, may_hold)));
                    may_hold
                }
            };
            let (x, z) = ((x & 15) as usize, (z & 15) as usize);
            may_hold && chunk.block(x, y, z).block() == egg && chunk.block(x, y + 1, z).is_air() && chunk.block(x, y + 2, z).is_air()
        }
    }

    fn set_delta_y(&mut self, y: f64) {
        self.me.body.delta[1] = y;
    }

    fn set_fall_distance(&mut self, distance: f64) {
        self.me.body.fall_distance = distance;
    }

    fn crumbs(&mut self, [x, y, z]: [i32; 3], spread: [f64; 3]) {
        let particle = calcite_data::particle_id(ITEM_PARTICLE);
        let egg = registry(ITEM_REGISTRY).and_then(|items| items.id_of(EGG)).expect("vanilla has eggs");
        let mut bytes = Vec::new();
        for value in [particle, egg as i32, TEMPLATE_COUNT, NO_COMPONENTS, NO_COMPONENTS] {
            write_varint(&mut bytes, value);
        }
        let at = [f64::from(x) + 0.5, f64::from(y) + CRUMB_LIFT, f64::from(z) + 0.5];
        let spread = spread.map(|axis| axis as f32);
        let packet = play::level_particles(&Particles { particle: &bytes, override_limiter: false, position: at, spread, speed: CRUMB_SPEED, count: CRUMB_COUNT, always_show: false });
        self.effects.push(Effect::Nearby(packet, at));
    }

    fn progress_sound(&mut self, [x, y, z]: [i32; 3]) {
        if self.data.boolean(SILENT) {
            return;
        }
        let pitch = DESTROY_EGG_PITCH + self.random.next_float() * DESTROY_EGG_SPREAD;
        let position = [f64::from(x) + 0.5, f64::from(y) + 0.5, f64::from(z) + 0.5];
        let sound = Footstep { sound: sound_id(DESTROY_EGG_SOUND).into(), volume: DESTROY_EGG_VOLUME, pitch, position };
        self.effects.push(Effect::Sound(sound, HOSTILE));
    }

    fn remove_block(&mut self, block: [i32; 3], poofs: Vec<[f64; 3]>) {
        self.strike(Effect::RemoveBlock(block, poofs, self.data.boolean(SILENT)));
    }
}
