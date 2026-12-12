use calcite_ai::{LookAtPlayerGoal, TemptGoal, TurtleBreedGoal, TurtleGoHomeGoal, TurtleGoToWaterGoal, TurtleLayEggGoal, TurtlePanicGoal, TurtleRandomStrollGoal, TurtleTravelGoal};
use calcite_data::entity_data_ids::{TURTLE_HAS_EGG, TURTLE_LAYING_EGG};
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::{NavigationKind, PathType};
use calcite_protocol::play::EntityValue;

use super::super::MobState;
use super::super::ageable::{Animal, in_item_tag};
use super::super::navigation::Navigation;
use super::super::voice::{Voice, sound_id};
use crate::game::entities::data::SynchedData;
use crate::game::play::body::{Body, StepSound};
use crate::game::spawning::SpawnView;
use crate::physics::Dimensions;

pub const TURTLE: &str = "minecraft:turtle";
pub const CLASS_NAME: &str = "Turtle";
const BABY_SCALE: f32 = 0.3;
pub const BABY_DIMENSIONS: Dimensions = Dimensions {
    width: 1.2 * BABY_SCALE,
    height: 0.4 * BABY_SCALE,
    eye_height: 0.4 * 0.85 * BABY_SCALE,
};
pub const AMBIENT_INTERVAL: i32 = 200;
pub const STRIDE: f32 = 0.15;
pub const GROW_TABLE: &str = "minecraft:gameplay/turtle_grow";
pub const LAY_EGG_SOUND: &str = "minecraft:entity.turtle.lay_egg";
pub const LAY_EVENT_PERIOD: i32 = 5;
pub const EGG_LOVE_TICKS: i32 = 600;
const TURTLE_FOOD: &str = "minecraft:turtle_food";
const SAND: &str = "minecraft:sand";
const HOME_POS: &str = "home_pos";
const HAS_EGG: &str = "has_egg";
const PANIC_SPEED: f64 = 1.2;
const BREED_SPEED: f64 = 1.0;
const LAY_SPEED: f64 = 1.0;
const TEMPT_SPEED: f64 = 1.1;
const WATER_SPEED: f64 = 1.0;
const HOME_SPEED: f64 = 1.0;
const TRAVEL_SPEED: f64 = 1.0;
const LOOK_DISTANCE: f32 = 8.0;
const STROLL_SPEED: f64 = 1.0;
const STROLL_INTERVAL: i32 = 100;
const STEP_VOLUME: f32 = 0.15;
const WATER_PUSH: f32 = 0.1;
const WATER_SPEED_KEPT: f64 = 0.9;
const IDLE_SINK: f64 = 0.005;
const HOME_SINK_DISTANCE: f64 = 20.0;
const WALK_TARGET: f32 = 10.0;

#[derive(Default)]
pub struct Turtle {
    pub animal: Animal,
    pub state: TurtleState,
}

#[derive(Default)]
pub struct TurtleState {
    pub home: [i32; 3],
    pub travel_pos: Option<[i32; 3]>,
    pub going_home: bool,
    pub lay_egg_counter: i32,
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, TURTLE_FOOD)
}

pub fn has_egg(data: &SynchedData) -> bool {
    data.boolean(TURTLE_HAS_EGG)
}

pub fn set_has_egg(data: &mut SynchedData, has: bool) {
    data.set(TURTLE_HAS_EGG, EntityValue::Bool(has));
}

pub fn laying_egg(data: &SynchedData) -> bool {
    data.boolean(TURTLE_LAYING_EGG)
}

pub fn register_goals(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::Turtle, &mob.living);
    for (path_type, malus) in [(PathType::Water, 0.0), (PathType::DoorIronClosed, -1.0), (PathType::DoorWoodClosed, -1.0), (PathType::DoorOpen, -1.0)] {
        mob.navigation.malus.set(path_type, malus);
    }
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(TurtlePanicGoal::new(PANIC_SPEED)));
    goals.add_goal(1, Box::new(TurtleBreedGoal::new(BREED_SPEED)));
    goals.add_goal(1, Box::new(TurtleLayEggGoal::new(LAY_SPEED)));
    goals.add_goal(2, Box::new(TemptGoal::new(TEMPT_SPEED, Box::new(is_food), false)));
    goals.add_goal(3, Box::new(TurtleGoToWaterGoal::new(WATER_SPEED)));
    goals.add_goal(4, Box::new(TurtleGoHomeGoal::new(HOME_SPEED)));
    goals.add_goal(7, Box::new(TurtleTravelGoal::new(TRAVEL_SPEED)));
    goals.add_goal(8, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(9, Box::new(TurtleRandomStrollGoal::new(STROLL_SPEED, STROLL_INTERVAL)));
}

pub fn voice(baby: bool, voice: Voice) -> Option<u32> {
    let name = match (voice, baby) {
        (Voice::Hurt, true) => "minecraft:entity.turtle.hurt_baby",
        (Voice::Hurt, false) => "minecraft:entity.turtle.hurt",
        (Voice::Death, true) => "minecraft:entity.turtle.death_baby",
        (Voice::Death, false) => "minecraft:entity.turtle.death",
        (Voice::Ambient | Voice::Eat | Voice::Step, _) => return None,
    };
    Some(sound_id(name))
}

pub fn ambient_voice(baby: bool, in_water: bool, on_ground: bool) -> Option<u32> {
    (!in_water && on_ground && !baby).then(|| sound_id("minecraft:entity.turtle.ambient_land"))
}

pub fn step_sound(baby: bool) -> StepSound {
    let name = if baby { "minecraft:entity.turtle.shamble_baby" } else { "minecraft:entity.turtle.shamble" };
    StepSound::Fixed { sound: sound_id(name).into(), volume: STEP_VOLUME, pitch: 1.0 }
}

pub fn is_sand(level: &dyn SpawnView, block: [i32; 3]) -> bool {
    level.block(block).is_in_tag(SAND)
}

pub fn on_sand(level: &dyn SpawnView, [x, y, z]: [i32; 3]) -> bool {
    is_sand(level, [x, y - 1, z])
}

pub fn walk_target_value(level: &dyn SpawnView, block: [i32; 3], going_home: bool) -> f32 {
    if !going_home && level.block(block).fluid().is_water() || on_sand(level, block) {
        return WALK_TARGET;
    }
    level.pathfinding_cost_from_light(block)
}

pub fn spawn_walk_target_value(level: &dyn SpawnView, block: [i32; 3]) -> f32 {
    walk_target_value(level, block, false)
}

fn closer_to_center_than([x, y, z]: [i32; 3], [px, py, pz]: [f64; 3], distance: f64) -> bool {
    let [dx, dy, dz] = [f64::from(x) + 0.5 - px, f64::from(y) + 0.5 - py, f64::from(z) + 0.5 - pz];
    dx * dx + dy * dy + dz * dz < distance * distance
}

impl TurtleState {
    pub fn water_push() -> f32 {
        WATER_PUSH
    }

    pub fn after_water_move(&self, body: &mut Body, targeting: bool) {
        body.delta = body.delta.map(|axis| axis * WATER_SPEED_KEPT);
        if !targeting && (!self.going_home || !closer_to_center_than(self.home, body.position, HOME_SINK_DISTANCE)) {
            body.delta[1] -= IDLE_SINK;
        }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put(HOME_POS, Tag::IntArray(self.home.to_vec()));
        put(HAS_EGG, Tag::Byte(i8::from(has_egg(data))));
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, block: [i32; 3]) {
        self.home = match tag.int_array(HOME_POS) {
            Some(&[x, y, z]) => [x, y, z],
            _ => block,
        };
        set_has_egg(data, tag.boolean(HAS_EGG).unwrap_or(false));
    }
}
