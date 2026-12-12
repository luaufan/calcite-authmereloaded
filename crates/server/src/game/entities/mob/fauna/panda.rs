use calcite_ai::{
    FloatGoal, FollowParentGoal, PandaAttackGoal, PandaAvoidGoal, PandaBreedGoal, PandaGene, PandaHurtByTargetGoal, PandaLieOnBackGoal, PandaLookAtPlayerGoal, PandaPanicGoal,
    PandaRollGoal, PandaSitGoal, PandaSneezeGoal, RandomLookAroundGoal, RandomStrollGoal, TemptGoal, Threats,
};
use calcite_data::entity_data_ids::{PANDA_DATA_ID_FLAGS, PANDA_EAT_COUNTER, PANDA_HIDDEN_GENE_ID, PANDA_MAIN_GENE_ID, PANDA_SNEEZE_COUNTER, PANDA_UNHAPPY_COUNTER};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::MobState;
use super::super::ageable::{Animal, in_item_tag};
use super::super::voice::{Voice, sound_id};
use crate::game::entities::data::SynchedData;
use crate::game::play::body::StepSound;
use crate::physics::Dimensions;

pub const PANDA: &str = "minecraft:panda";
pub const CLASS_NAME: &str = "Panda";
pub const BABY_DIMENSIONS: Dimensions = Dimensions { width: 1.3 * 0.5, height: 1.25 * 0.5, eye_height: 0.281_25 };
pub const BABY_CHANCE: f32 = 0.2;
pub const SNEEZE_TABLE: &str = "minecraft:gameplay/panda_sneeze";
pub const EATS_FROM_GROUND: &str = "minecraft:panda_eats_from_ground";
const PANDA_FOOD: &str = "minecraft:panda_food";
const GENES: [PandaGene; 7] = [PandaGene::Normal, PandaGene::Lazy, PandaGene::Worried, PandaGene::Playful, PandaGene::Brown, PandaGene::Weak, PandaGene::Aggressive];
const GENE_NAMES: [&str; 7] = ["normal", "lazy", "worried", "playful", "brown", "weak", "aggressive"];
const GENE_ROLL: i32 = 16;
const MAIN_GENE: &str = "MainGene";
const HIDDEN_GENE: &str = "HiddenGene";
const STEP_VOLUME: f32 = 0.15;
const PANIC_SPEED: f64 = 2.0;
const BREED_SPEED: f64 = 1.0;
const ATTACK_SPEED: f64 = 1.2000000476837158;
const TEMPT_SPEED: f64 = 1.0;
const PLAYER_AVOID_DISTANCE: f32 = 8.0;
const MONSTER_AVOID_DISTANCE: f32 = 4.0;
const AVOID_SPEED: f64 = 2.0;
const LOOK_DISTANCE: f32 = 6.0;
const FOLLOW_SPEED: f64 = 1.25;
const STROLL_SPEED: f64 = 1.0;
pub const WEAK_HEALTH: f64 = 10.0;
pub const LAZY_SPEED: f64 = 0.07000000029802322;

#[derive(Default)]
pub struct PandaMind {
    pub got_bamboo: bool,
    pub did_bite: bool,
    pub look_at: Option<i32>,
    pub drops_held: bool,
}

#[derive(Default)]
pub struct Panda {
    pub animal: Animal,
    pub mind: PandaMind,
    pub roll_counter: i32,
    pub roll_delta: [f64; 3],
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, PANDA_FOOD)
}

pub fn gene_by_id(id: i32) -> PandaGene {
    usize::try_from(id).ok().and_then(|index| GENES.get(index)).copied().unwrap_or(PandaGene::Normal)
}

fn gene_id(gene: PandaGene) -> i8 {
    GENES.iter().position(|known| *known == gene).unwrap_or(0) as i8
}

fn recessive(gene: PandaGene) -> bool {
    matches!(gene, PandaGene::Brown | PandaGene::Weak)
}

pub fn random_gene(random: &mut impl RandomSource) -> PandaGene {
    match random.next_int_bounded(GENE_ROLL) {
        0 => PandaGene::Lazy,
        1 => PandaGene::Worried,
        2 => PandaGene::Playful,
        4 => PandaGene::Aggressive,
        roll if roll < 9 => PandaGene::Weak,
        roll if roll < 11 => PandaGene::Brown,
        _ => PandaGene::Normal,
    }
}

pub fn main_gene(data: &SynchedData) -> PandaGene {
    gene_by_id(i32::from(data.byte(PANDA_MAIN_GENE_ID) as i8))
}

pub fn hidden_gene(data: &SynchedData) -> PandaGene {
    gene_by_id(i32::from(data.byte(PANDA_HIDDEN_GENE_ID) as i8))
}

pub fn set_main_gene(data: &mut SynchedData, gene: PandaGene) {
    data.set(PANDA_MAIN_GENE_ID, EntityValue::Byte(gene_id(gene) as u8));
}

pub fn set_hidden_gene(data: &mut SynchedData, gene: PandaGene) {
    data.set(PANDA_HIDDEN_GENE_ID, EntityValue::Byte(gene_id(gene) as u8));
}

pub fn variant_from_genes(main: PandaGene, hidden: PandaGene) -> PandaGene {
    if !recessive(main) || main == hidden { main } else { PandaGene::Normal }
}

pub fn variant(data: &SynchedData) -> PandaGene {
    variant_from_genes(main_gene(data), hidden_gene(data))
}

pub fn flags(data: &SynchedData) -> u8 {
    data.byte(PANDA_DATA_ID_FLAGS)
}

pub fn has(data: &SynchedData, flag: u8) -> bool {
    flags(data) & flag != 0
}

pub fn flag_value(flags: u8, flag: u8, on: bool) -> (u8, EntityValue) {
    let flags = if on { flags | flag } else { flags & !flag };
    (PANDA_DATA_ID_FLAGS, EntityValue::Byte(flags))
}

pub fn set_flag(data: &mut SynchedData, flag: u8, on: bool) {
    let (id, value) = flag_value(flags(data), flag, on);
    data.set(id, value);
}

pub fn unhappy_counter(data: &SynchedData) -> i32 {
    data.int(PANDA_UNHAPPY_COUNTER)
}

pub fn unhappy_value(ticks: i32) -> (u8, EntityValue) {
    (PANDA_UNHAPPY_COUNTER, EntityValue::Int(ticks))
}

pub fn sneeze_counter(data: &SynchedData) -> i32 {
    data.int(PANDA_SNEEZE_COUNTER)
}

pub fn set_sneeze_counter(data: &mut SynchedData, count: i32) {
    data.set(PANDA_SNEEZE_COUNTER, EntityValue::Int(count));
}

pub fn eat_counter(data: &SynchedData) -> i32 {
    data.int(PANDA_EAT_COUNTER)
}

pub fn set_eat_counter(data: &mut SynchedData, count: i32) {
    data.set(PANDA_EAT_COUNTER, EntityValue::Int(count));
}

pub fn set_eating(data: &mut SynchedData, eating: bool) {
    set_eat_counter(data, i32::from(eating));
}

pub fn scared(data: &SynchedData, thundering: bool) -> bool {
    variant(data) == PandaGene::Worried && thundering
}

pub fn can_perform_action(data: &SynchedData, thundering: bool) -> bool {
    let busy = [calcite_ai::PANDA_ON_BACK, calcite_ai::PANDA_ROLLING, calcite_ai::PANDA_SITTING].into_iter().any(|flag| has(data, flag));
    !busy && !scared(data, thundering) && eat_counter(data) <= 0
}

pub fn voice(data: &SynchedData, voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Ambient => match variant(data) {
            PandaGene::Aggressive => "minecraft:entity.panda.aggressive_ambient",
            PandaGene::Worried => "minecraft:entity.panda.worried_ambient",
            _ => "minecraft:entity.panda.ambient",
        },
        Voice::Hurt => "minecraft:entity.panda.hurt",
        Voice::Death => "minecraft:entity.panda.death",
        Voice::Step => "minecraft:entity.panda.step",
        Voice::Eat => return None,
    };
    Some(sound_id(name))
}

pub fn step_sound(data: &SynchedData) -> StepSound {
    voice(data, Voice::Step).map_or(StepSound::Block, |sound| StepSound::Fixed { sound: sound.into(), volume: STEP_VOLUME, pitch: 1.0 })
}

pub fn register_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    mob.navigation.path.set_can_float(true);
    goals.add_goal(2, Box::new(PandaPanicGoal::new(PANIC_SPEED)));
    goals.add_goal(2, Box::new(PandaBreedGoal::new(BREED_SPEED)));
    goals.add_goal(3, Box::new(PandaAttackGoal::new(ATTACK_SPEED, true)));
    goals.add_goal(4, Box::new(TemptGoal::new(TEMPT_SPEED, Box::new(is_food), false)));
    goals.add_goal(6, Box::new(PandaAvoidGoal::new(Threats::Players, PLAYER_AVOID_DISTANCE, AVOID_SPEED, AVOID_SPEED)));
    goals.add_goal(6, Box::new(PandaAvoidGoal::new(Threats::Monsters, MONSTER_AVOID_DISTANCE, AVOID_SPEED, AVOID_SPEED)));
    goals.add_goal(7, Box::new(PandaSitGoal::default()));
    goals.add_goal(8, Box::new(PandaLieOnBackGoal::default()));
    goals.add_goal(8, Box::new(PandaSneezeGoal));
    goals.add_goal(9, Box::new(PandaLookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(10, Box::new(RandomLookAroundGoal::default()));
    goals.add_goal(12, Box::new(PandaRollGoal));
    goals.add_goal(13, Box::new(FollowParentGoal::new(FOLLOW_SPEED)));
    goals.add_goal(14, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    mob.selectors.targets.add_goal(1, Box::new(PandaHurtByTargetGoal::alerting_others()));
    mob.can_pick_up_loot = true;
}

pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    put(MAIN_GENE, Tag::String(GENE_NAMES[gene_id(main_gene(data)) as usize].to_owned()));
    put(HIDDEN_GENE, Tag::String(GENE_NAMES[gene_id(hidden_gene(data)) as usize].to_owned()));
}

fn named_gene(tag: &Compound, key: &str) -> PandaGene {
    tag.string(key).and_then(|name| GENE_NAMES.iter().position(|known| *known == name)).map_or(PandaGene::Normal, |index| GENES[index])
}

pub fn load(tag: &Compound, data: &mut SynchedData) {
    set_main_gene(data, named_gene(tag, MAIN_GENE));
    set_hidden_gene(data, named_gene(tag, HIDDEN_GENE));
}
