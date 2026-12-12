use calcite_ai::{
    BreedGoal, EatBlockGoal, FloatGoal, FollowParentGoal, LookAtPlayerGoal, PanicGoal, RandomLookAroundGoal, RandomStrollGoal,
    TemptGoal,
};
use calcite_data::entity_data_ids::SHEEP_DATA_WOOL_ID;
use calcite_data::tags;
use calcite_items::{ItemStack, Patch, Value};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::MobState;
use super::ageable::{Ageable, Animal, in_item_tag};
use super::conversion::{Shearing, Shorn};
use super::interact::{Held, Interacted, Interactor, Swing, dye_use, held_is, sheared_by};
use super::voice::{Voice, sound_id};
use crate::crafting;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::{Effect, Heard};
use crate::game::play::body::{Footstep, StepSound};
use crate::game::sounds::PLAYERS;
use crate::physics::Dimensions;

pub const SHEEP: &str = "minecraft:sheep";
pub const BABY_DIMENSIONS: Dimensions = Dimensions {
    width: 0.45,
    height: 0.65,
    eye_height: 0.656_25,
};
const SHEEP_FOOD: &str = "minecraft:sheep_food";
const SHEARS: &str = "minecraft:shears";
const DYE: &str = "minecraft:dye";
const WOOL_DYES: &str = "minecraft:sheep_wool_dyes";
const SHEARING_TABLE: &str = "minecraft:shearing/sheep";
const SHEAR_SOUND: &str = "minecraft:entity.sheep.shear";
const AMBIENT: &str = "minecraft:entity.sheep.ambient";
const HURT: &str = "minecraft:entity.sheep.hurt";
const DEATH: &str = "minecraft:entity.sheep.death";
const STEP: &str = "minecraft:entity.sheep.step";
const STEP_VOLUME: f32 = 0.15;
const STEP_PITCH: f32 = 1.0;
const USE_VOLUME: f32 = 1.0;
const USE_PITCH: f32 = 1.0;
const COLOR_MASK: u8 = 15;
const SHEARED_BIT: u8 = 16;
const SHEARED: &str = "Sheared";
const COLOR: &str = "Color";
const ATE_SECONDS: i32 = 60;
const PANIC_SPEED: f64 = 1.25;
const BREED_SPEED: f64 = 1.0;
const TEMPT_SPEED: f64 = 1.1;
const FOLLOW_SPEED: f64 = 1.1;
const STROLL_SPEED: f64 = 1.0;
const LOOK_DISTANCE: f32 = 6.0;
const ITEM_REGISTRY: &str = "minecraft:item";
const MIX_WIDTH: usize = 2;
const MIX_HEIGHT: usize = 1;
const BIOME_REGISTRY: &str = "minecraft:worldgen/biome";
const WARM_BIOMES: &str = "minecraft:spawns_warm_variant_farm_animals";
const COLD_BIOMES: &str = "minecraft:spawns_cold_variant_farm_animals";
const WHITE: usize = 0;
const GRAY: usize = 7;
const LIGHT_GRAY: usize = 8;
const PINK: usize = 6;
const BROWN: usize = 12;
const BLACK: usize = 15;
const COMMON_WEIGHT: i32 = 499;
const PINK_WEIGHT: i32 = 1;
const TEMPERATE: [(Shade, i32); 5] = [(Shade::Single(BLACK), 5), (Shade::Single(GRAY), 5), (Shade::Single(LIGHT_GRAY), 5), (Shade::Single(BROWN), 3), (Shade::Common(WHITE), 82)];
const WARM: [(Shade, i32); 5] = [(Shade::Single(GRAY), 5), (Shade::Single(LIGHT_GRAY), 5), (Shade::Single(WHITE), 5), (Shade::Single(BLACK), 3), (Shade::Common(BROWN), 82)];
const COLD: [(Shade, i32); 5] = [(Shade::Single(LIGHT_GRAY), 5), (Shade::Single(GRAY), 5), (Shade::Single(WHITE), 5), (Shade::Single(BROWN), 3), (Shade::Common(BLACK), 82)];

#[derive(Clone, Copy)]
enum Shade {
    Single(usize),
    Common(usize),
}

#[derive(Default)]
pub struct Sheep {
    pub animal: Animal,
}

pub fn register_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    mob.navigation.path.set_can_float(true);
    goals.add_goal(1, Box::new(PanicGoal::new(PANIC_SPEED)));
    goals.add_goal(2, Box::new(BreedGoal::new(BREED_SPEED)));
    goals.add_goal(3, Box::new(TemptGoal::new(TEMPT_SPEED, Box::new(is_food), false)));
    goals.add_goal(4, Box::new(FollowParentGoal::new(FOLLOW_SPEED)));
    goals.add_goal(5, Box::new(EatBlockGoal::default()));
    goals.add_goal(6, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    goals.add_goal(7, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(8, Box::new(RandomLookAroundGoal::default()));
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, SHEEP_FOOD)
}

fn wool(data: &SynchedData) -> u8 {
    match data.get(SHEEP_DATA_WOOL_ID) {
        EntityValue::Byte(wool) => *wool,
        _ => 0,
    }
}

pub fn color(data: &SynchedData) -> usize {
    (wool(data) & COLOR_MASK) as usize
}

pub fn set_color(data: &mut SynchedData, color: usize) {
    let current = wool(data);
    data.set(SHEEP_DATA_WOOL_ID, EntityValue::Byte(current & !COLOR_MASK | color as u8 & COLOR_MASK));
}

pub fn sheared(data: &SynchedData) -> bool {
    wool(data) & SHEARED_BIT != 0
}

pub fn set_sheared(data: &mut SynchedData, value: bool) {
    let current = wool(data);
    let wool = if value { current | SHEARED_BIT } else { current & !SHEARED_BIT };
    data.set(SHEEP_DATA_WOOL_ID, EntityValue::Byte(wool));
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Ambient => Some(sound_id(AMBIENT)),
        Voice::Hurt => Some(sound_id(HURT)),
        Voice::Death => Some(sound_id(DEATH)),
        Voice::Eat => None,
        Voice::Step => Some(sound_id(STEP)),
    }
}

pub fn step_sound() -> StepSound {
    StepSound::Fixed { sound: sound_id(STEP).into(), volume: STEP_VOLUME, pitch: STEP_PITCH }
}

pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    put(SHEARED, Tag::Byte(i8::from(sheared(data))));
    put(COLOR, Tag::Byte(color(data) as i8));
}

pub fn load(tag: &Compound, data: &mut SynchedData) {
    set_sheared(data, tag.boolean(SHEARED).unwrap_or(false));
    let saved = tag.int(COLOR).map(|color| color as i8);
    let color = saved.filter(|color| (0..=COLOR_MASK as i8).contains(color)).map_or(WHITE, |color| color as usize);
    set_color(data, color);
}

fn pick(shades: &[(Shade, i32)], random: &mut impl RandomSource) -> usize {
    let total: i32 = shades.iter().map(|(_, weight)| weight).sum();
    let mut selection = random.next_int_bounded(total);
    let mut chosen = shades[0].0;
    for &(shade, weight) in shades {
        if selection < weight {
            chosen = shade;
            break;
        }
        selection -= weight;
    }
    match chosen {
        Shade::Single(color) => color,
        Shade::Common(color) => pick(&[(Shade::Single(color), COMMON_WEIGHT), (Shade::Single(PINK), PINK_WEIGHT)], random),
    }
}

pub(super) fn in_biome_tag(tag: &str, biome: Option<u32>) -> bool {
    biome.is_some_and(|biome| tags().get(BIOME_REGISTRY, tag).is_some_and(|members| members.contains(&biome)))
}

pub fn finalize_spawn(data: &mut SynchedData, biome: Option<u32>, random: &mut impl RandomSource) {
    let shades: &[(Shade, i32)] = if in_biome_tag(WARM_BIOMES, biome) {
        &WARM
    } else if in_biome_tag(COLD_BIOMES, biome) {
        &COLD
    } else {
        &TEMPERATE
    };
    set_color(data, pick(shades, random));
}

pub fn ate(animal: &mut Animal, data: &mut SynchedData) {
    set_sheared(data, false);
    if animal.ageable.age < 0 && !Ageable::age_locked(data) {
        animal.ageable.age_up(data, ATE_SECONDS, false);
    }
}

fn use_sound(name: &str, position: [f64; 3]) -> Footstep {
    Footstep { sound: sound_id(name).into(), volume: USE_VOLUME, pitch: USE_PITCH, position }
}

pub fn shear(entity: &Entity, baby: bool, player: &Interactor) -> Option<Interacted> {
    if !held_is(player.held, SHEARS) {
        return None;
    }
    if sheared(&entity.data) || baby {
        return Some(Interacted { swing: Some(Swing::Silent), held: Held::Kept, effects: Vec::new() });
    }
    Some(Interacted {
        swing: Some(Swing::Server),
        held: Held::Worn,
        effects: shear_effects(entity, PLAYERS, player.held).into_iter().chain([sheared_by(entity, player)]).collect(),
    })
}

pub fn shear_effects(entity: &Entity, source: i32, tool: &ItemStack) -> Vec<Effect> {
    let heard = Heard { sound: use_sound(SHEAR_SOUND, entity.body.position), source, entity: true, except: None };
    let shearing = Shearing { table: SHEARING_TABLE, tool: tool.clone(), shorn: Shorn::Lifted };
    vec![Effect::Heard(heard), Effect::Shear(Box::new(shearing))]
}

pub fn dye(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if !in_item_tag(player.held.item, WOOL_DYES) || sheared(&entity.data) {
        return None;
    }
    let Some(dye) = dye_of(player.held).filter(|dye| *dye != color(&entity.data)) else {
        return Some(Interacted { swing: Some(Swing::Silent), held: Held::Kept, effects: Vec::new() });
    };
    let sound = dye_use(entity, Some(player.uuid));
    set_color(&mut entity.data, dye);
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Consumed, effects: vec![sound] })
}

fn dye_of(stack: &ItemStack) -> Option<usize> {
    match stack.component(DYE) {
        Some(Value::Enum(dye)) => Some(usize::from(*dye)),
        _ => None,
    }
}

fn dyes(color: usize) -> Vec<ItemStack> {
    let count = calcite_data::registry(ITEM_REGISTRY).map_or(0, |items| items.entries.len());
    (0..count as u32)
        .map(|item| ItemStack::new(item, 1, Patch::default()))
        .filter(|stack| dye_of(stack) == Some(color))
        .collect()
}

fn mix_in_recipes(first: usize, second: usize) -> Option<usize> {
    let seconds = dyes(second);
    for one in dyes(first) {
        for two in &seconds {
            let slots = [Some(one.clone()), Some(two.clone())];
            let grid = crafting::grid(&slots, MIX_WIDTH, MIX_HEIGHT);
            if let Some(recipe) = crafting::find(&grid, &mut crafting::NoMaps)
                && let Some(mixed) = crafting::assemble(recipe, &grid).as_ref().and_then(dye_of)
            {
                return Some(mixed);
            }
        }
    }
    None
}

pub fn mixed_color(mother: &SynchedData, father: &SynchedData, random: &mut LegacyRandom) -> usize {
    mixed_dye(color(mother), color(father), random)
}

pub fn mixed_dye(first: usize, second: usize, random: &mut LegacyRandom) -> usize {
    mix_in_recipes(first, second).unwrap_or_else(|| if random.next_boolean() { first } else { second })
}
