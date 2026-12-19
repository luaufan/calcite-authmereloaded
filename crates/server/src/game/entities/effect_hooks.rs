use calcite_data::effect_ids::{OOZING, WEAVING, WIND_CHARGED};
use calcite_data::game_rule_ids::{MAX_ENTITY_CRAMMING, MOB_GRIEFING};
use calcite_data::{Block, Direction, entity_type_id};
use calcite_physics::SupportType;
use calcite_random::{LegacyRandom, RandomSource};
use calcite_worldgen::feature::LevelReader;

use super::create_entity;
use super::mob;
use crate::game::Game;
use crate::game::explosion::{Explosion, Interaction, Source, Wind};
use crate::physics::Aabb;
use crate::world::blocks::UPDATE_ALL;
use crate::world::explosion::Calculator;

const OOZING_SLIMES: i32 = 2;
const OOZING_SLIME_SIZE: i32 = 2;
const OOZING_REACH: f64 = 2.0;
const OOZING_LIFT: f64 = 0.5;
const FULL_TURN: f32 = 360.0;
const SLIME: &str = "minecraft:slime";
const SILVERFISH: &str = "minecraft:silverfish";
const SILVERFISH_HURT: &str = "minecraft:entity.silverfish.hurt";
const GUST_STRENGTH: f32 = 3.0;
const GUST_SPREAD: f32 = 2.0;
const GUST_KNOCKBACK: f32 = 1.0;
const GUST_SOUND: &str = "minecraft:entity.breeze.wind_burst";
const FEWEST_COBWEBS: i32 = 2;
const MOST_COBWEBS: i32 = 3;
const COBWEB_TRIES: usize = 15;
const COBWEB_REACH: i32 = 1;
const COBWEB: &str = "minecraft:cobweb";
const WEAVE_EVENT: i32 = 3018;
const HASH_BUCKETS: i32 = 16;

pub struct DeathHooks {
    pub oozing: bool,
    pub wind_charged: bool,
    pub weaving: bool,
}

impl DeathHooks {
    pub fn of(has: impl Fn(usize) -> bool) -> Option<DeathHooks> {
        let hooks = DeathHooks { oozing: has(OOZING), wind_charged: has(WIND_CHARGED), weaving: has(WEAVING) };
        (hooks.oozing || hooks.wind_charged || hooks.weaving).then_some(hooks)
    }
}

pub struct Dying {
    pub hooks: DeathHooks,
    pub source: Source,
    pub area: Aabb,
    pub height: f32,
    pub silent: bool,
    pub player: bool,
    pub random: LegacyRandom,
}

impl Game {
    pub(super) fn trigger_death_effects(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let Some(hooks) = DeathHooks::of(|effect| mob::state(entity).is_some_and(|mob| mob.living.effects.has(effect))) else {
            return;
        };
        let random = std::mem::replace(&mut entity.random, LegacyRandom::new(0));
        let mut dying = Dying { hooks, source: Source::of(entity), area: entity.bounding_box(), height: entity.size().height, silent: entity.silent(), player: false, random };
        self.run_death_hooks(level, &mut dying);
        if let Some(entity) = self.entities[level].get_mut(id) {
            entity.random = dying.random;
        }
    }

    pub(in crate::game) fn run_death_hooks(&mut self, level: usize, dying: &mut Dying) {
        if dying.hooks.oozing {
            self.ooze(level, dying);
        }
        if dying.hooks.wind_charged {
            self.burst_wind_charged(level, dying);
        }
        if dying.hooks.weaving && (dying.player || self.shared.world.rules.boolean(MOB_GRIEFING)) {
            self.weave_cobwebs(level, dying);
        }
    }

    fn burst_wind_charged(&mut self, level: usize, dying: &mut Dying) {
        let [x, y, z] = dying.source.position;
        let center = [x, y + f64::from(dying.height / 2.0), z];
        let radius = GUST_STRENGTH + dying.random.next_float() * GUST_SPREAD;
        let owner = dying.source.uuid;
        let explosion = Explosion {
            center,
            radius,
            fire: false,
            interaction: Interaction::Trigger,
            calculator: Calculator::WindCharge,
            source: Some(dying.source.clone()),
            owner: Some(owner),
            silent: dying.silent,
            damage: None,
            wind: Some(Wind { knockback: GUST_KNOCKBACK, sound: GUST_SOUND }),
            shaped: None,
        };
        self.explode(level, explosion);
    }

    fn weave_cobwebs(&mut self, level: usize, dying: &mut Dying) {
        let center = dying.source.position.map(|axis| axis.floor() as i32);
        let random = &mut dying.random;
        let wanted = random.next_int_bounded(MOST_COBWEBS - FEWEST_COBWEBS + 1) + FEWEST_COBWEBS;
        let world = &mut self.shared.world.levels[level];
        let mut woven: Vec<[i32; 3]> = Vec::new();
        for _ in 0..COBWEB_TRIES {
            let pos: [i32; 3] = std::array::from_fn(|axis| center[axis] - COBWEB_REACH + random.next_int_bounded(2 * COBWEB_REACH + 1));
            let below = [pos[0], pos[1] - 1, pos[2]];
            if !woven.contains(&pos) && world.block(pos).block().is_replaceable()
                && world.face_sturdy(world.block(below), below, Direction::Up, SupportType::Full)
            {
                woven.push(pos);
                if woven.len() >= wanted as usize {
                    break;
                }
            }
        }
        woven.sort_by_key(|pos| hash_bucket(*pos));
        let cobweb = Block::from_name(COBWEB).expect("vanilla has cobwebs").default_state();
        for pos in woven {
            world.set_block(pos, cobweb, UPDATE_ALL);
            world.level_event(WEAVE_EVENT, pos, 0);
        }
        self.send_level_events(level);
    }

    pub(in crate::game) fn spawn_infested_silverfish(&mut self, level: usize, center: [f64; 3], motion: [f64; 3]) {
        let Some(mut silverfish) = entity_type_id(SILVERFISH).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        let yaw = self.shared.world.levels[level].random.next_float() * FULL_TURN;
        silverfish.snap_to(center);
        silverfish.body.rotation = [yaw, 0.0];
        silverfish.body.delta = motion;
        let id = silverfish.id;
        self.spawn_entity(level, silverfish);
        self.entity_sound(level, id, SILVERFISH_HURT);
    }

    fn ooze(&mut self, level: usize, dying: &Dying) {
        let slime = entity_type_id(SLIME).expect("vanilla has slimes");
        if !crate::game::spawn_eggs::can_spawn(slime, self.shared.difficulty()) {
            return;
        }
        let area = dying.area.inflate([OOZING_REACH; 3]);
        let [x, y, z] = dying.source.position;
        let id = dying.source.id;
        let cramming = self.shared.world.rules.int(MAX_ENTITY_CRAMMING);
        let count = if cramming < 1 {
            OOZING_SLIMES
        } else {
            let store = &self.entities[level];
            let nearby = store.search(&area).into_iter().filter(|other| *other != id && store.get(*other).is_some_and(|other| other.kind == slime)).count();
            let nearby = i32::try_from(nearby).unwrap_or(i32::MAX).min(cramming);
            (cramming - nearby).max(0).min(OOZING_SLIMES)
        };
        for _ in 0..count {
            let Some(mut offspring) = create_entity(slime, self.shared.next_entity_id()) else {
                continue;
            };
            let mut effects = Vec::new();
            mob::set_cube_size(&mut offspring, OOZING_SLIME_SIZE, true, &mut effects);
            let yaw = self.shared.world.levels[level].random.next_float() * FULL_TURN;
            offspring.body.rotation = [yaw, 0.0];
            offspring.snap_to([x, y + OOZING_LIFT, z]);
            self.spawn_entity(level, offspring);
        }
    }
}

fn hash_bucket([x, y, z]: [i32; 3]) -> i32 {
    let hash = (y.wrapping_add(z.wrapping_mul(31))).wrapping_mul(31).wrapping_add(x);
    (hash ^ ((hash as u32) >> 16) as i32) & (HASH_BUCKETS - 1)
}
