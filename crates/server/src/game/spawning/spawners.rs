use calcite_data::{GameEvent, entity_class, entity_types, mob_categories, mob_category};
use calcite_lighting::LightLayer;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::natural::{no_collision_among, spawn_box, unobstructed_among};
use super::obstruction::{Obstacles, check_spawn_obstruction};
use super::rules::{RuleContext, check_spawn_rules};
use super::space::SpawnView;
use super::spawner_carts::SpawnerOwner;
use super::state::SpawnPlayer;
use crate::game::entities::load_codecs::entity_kind;
use crate::game::value_input::Input;
use crate::game::{Game, Problems};
use crate::game::entities::mob::{self, SpawnReason, walk_target};
use crate::game::entities::{Behavior, Entities, Entity, StoreHost, load_tree_reporting, report_problems, vibration_source};
use crate::game::shared::Shared;
use crate::physics::{Aabb, no_collision_in_for};
use crate::world::block_entities::LightLimits;
use crate::world::game_events::Context;
use crate::world::interaction::block_center;
use crate::world::{Level, LightReader};

type Pos = [i32; 3];

const ENTITY: &str = "entity";
const EQUIPMENT: &str = "equipment";
const ID: &str = "id";
const POS: &str = "Pos";
const CUSTOM_SPAWN_RULES: &str = "custom_spawn_rules";
const SPAWNER_PARTICLES: i32 = 2004;
const SPAWN_ANIM_EVENT: u8 = 20;
const ENTITY_PLACE: &str = "minecraft:entity_place";
const FULL_TURN: f32 = 360.0;
const PEACEFUL: u8 = 0;
const BLOCK_CENTER: f64 = 0.5;
const HEIGHT_SPREAD: i32 = 3;
const LOGGER: &str = "net.minecraft.world.level.BaseSpawner";
const HASH_STEP: u32 = 31;

struct LiveObstacles<'a> {
    level: &'a Level,
    entities: &'a Entities,
    players: &'a [SpawnPlayer],
}

impl Obstacles for LiveObstacles<'_> {
    type View = Level;

    fn view(&self) -> &Level {
        self.level
    }

    fn unobstructed(&self, area: &Aabb) -> bool {
        unobstructed_among(self.entities, self.players, area)
    }

    fn no_collision_for(&self, entity: &Entity, area: Aabb) -> bool {
        no_collision_in_for(self.level, area, &entity.collision_context())
    }

    fn can_stand_on(&self, entity: &Entity, block: [i32; 3]) -> bool {
        calcite_physics::entity_can_stand_on(self.level.block(block), self.level, block, &entity.collision_context())
    }
}

fn within([min, max]: [i32; 2], value: i32) -> bool {
    (min..=max).contains(&value)
}

pub(super) fn lit_within(limits: &LightLimits, level: &Level, pos: Pos) -> bool {
    let sky = (SpawnView::brightness(level, LightLayer::Sky, pos) - level.sky_darkening()).max(0);
    within(limits.block, SpawnView::brightness(level, LightLayer::Block, pos)) && within(limits.sky, sky)
}

pub(super) fn spawn_spot(entity: &Compound, pos: Pos, range: i32, random: &mut impl RandomSource) -> [f64; 3] {
    if let Some(Tag::List(values)) = entity.get(POS)
        && let [x, y, z] = values.as_slice()
        && let (Some(x), Some(y), Some(z)) = (x.double_value(), y.double_value(), z.double_value())
    {
        return [x, y, z];
    }
    let range = f64::from(range);
    let [x, y, z] = pos;
    let spot_x = f64::from(x) + (random.next_double() - random.next_double()) * range + BLOCK_CENTER;
    let spot_y = f64::from(y + random.next_int_bounded(HEIGHT_SPREAD) - 1);
    let spot_z = f64::from(z) + (random.next_double() - random.next_double()) * range + BLOCK_CENTER;
    [spot_x, spot_y, spot_z]
}

fn friendly(kind: usize) -> bool {
    mob_category(entity_types()[kind].category).is_some_and(|category| mob_categories()[category].friendly)
}

fn same_class_near(entities: &Entities, kind: usize, pos: Pos, range: i32) -> usize {
    let area = Aabb::of_block(pos).inflate([f64::from(range); 3]);
    let class = entity_class(kind);
    entities.search(&area).into_iter().filter_map(|id| entities.get(id)).filter(|other| entity_class(other.kind) == class).count()
}

fn spawner_name(class: &str, [x, y, z]: Pos) -> String {
    let hash = [y, z].into_iter().fold(x as u32, |hash, axis| hash.wrapping_mul(HASH_STEP).wrapping_add(axis as u32));
    format!("{class}@{hash:x}")
}

pub(super) fn unconfigured(entity: &Compound) -> bool {
    entity.len() == 1 && entity.string(ID).is_some()
}

enum SpawnerTry {
    Skipped,
    Spawned,
    Stop,
}

impl Game {
    pub(in crate::game) fn fire_spawner(&mut self, level: usize, owner: SpawnerOwner, pos: Pos) {
        if self.spawn_from_spawner(level, owner, pos) {
            self.delay_owned_spawner(level, owner);
        }
    }

    fn spawn_from_spawner(&mut self, level: usize, owner: SpawnerOwner, pos: Pos) -> bool {
        let Some(spawner) = self.owned_spawner(level, owner) else {
            return false;
        };
        let Some(data) = spawner.next_spawn_data.clone() else {
            return false;
        };
        let (count, range, max_nearby) = (spawner.spawn_count, spawner.spawn_range, spawner.max_nearby_entities);
        let players = self.spawn_players(level);
        let mut spawned = false;
        for _ in 0..count {
            match self.try_spawner_spawn(level, (owner, pos), &data, (range, max_nearby), &players) {
                SpawnerTry::Skipped => {}
                SpawnerTry::Spawned => spawned = true,
                SpawnerTry::Stop => return true,
            }
        }
        spawned
    }

    fn try_spawner_spawn(&mut self, level: usize, (owner, pos): (SpawnerOwner, Pos), data: &Compound, limits: (i32, i32), players: &[SpawnPlayer]) -> SpawnerTry {
        let mut problems = Problems::new(&spawner_name(owner.class_name(), pos));
        let outcome = self.try_spawner_spawn_reporting(level, pos, data, limits, (players, &mut problems));
        report_problems(LOGGER, &problems);
        outcome
    }

    fn try_spawner_spawn_reporting(
        &mut self,
        level: usize,
        pos: Pos,
        data: &Compound,
        (range, max_nearby): (i32, i32),
        (players, problems): (&[SpawnPlayer], &mut Problems),
    ) -> SpawnerTry {
        let empty = Compound::new();
        let entity_tag = data.compound(ENTITY).unwrap_or(&empty);
        let Some(kind) = Input::new(entity_tag, problems).read(ID, entity_kind) else {
            return SpawnerTry::Stop;
        };
        let peaceful = self.shared.difficulty() == PEACEFUL;
        let here = &mut self.shared.world.levels[level];
        let at = spawn_spot(entity_tag, pos, range, &mut here.random);
        if !no_collision_among(here, &self.entities[level], spawn_box(kind, at)) {
            return SpawnerTry::Skipped;
        }
        let block = at.map(|axis| axis.floor() as i32);
        let limits = data.compound(CUSTOM_SPAWN_RULES).map(LightLimits::read);
        match &limits {
            Some(limits) if (!friendly(kind) && peaceful) || !lit_within(limits, here, block) => return SpawnerTry::Skipped,
            Some(_) => {}
            None => {
                let mut context = RuleContext { level: here, players, peaceful, reason: SpawnReason::Spawner };
                if check_spawn_rules(&mut context, kind, block) != Some(true) {
                    return SpawnerTry::Skipped;
                }
            }
        }
        let difficulty = self.shared.difficulty();
        let shared = &mut self.shared;
        let Some(mut tree) = load_tree_reporting(kind, entity_tag, (Some(at), &mut *shared), problems, Some(difficulty)) else {
            return SpawnerTry::Stop;
        };
        if same_class_near(&self.entities[level], tree[0].kind, pos, range) >= max_nearby as usize {
            return SpawnerTry::Stop;
        }
        let yaw = self.shared.world.levels[level].random.next_float() * FULL_TURN;
        tree[0].body.rotation = [yaw, 0.0];
        let is_mob = matches!(&tree[0].behavior, Behavior::Mob(mob) if mob.kind.is_mob());
        if is_mob {
            if !self.fits_spawner_spot(level, &tree[0], limits.is_none(), players) {
                return SpawnerTry::Skipped;
            }
            if unconfigured(entity_tag) {
                self.finalize_from_spawner(level, &mut tree, SpawnReason::Spawner);
            }
            if let Some(equipment) = data.compound(EQUIPMENT) {
                self.equip_from_table(level, &mut tree[0], equipment);
            }
        }
        if tree.iter().any(|entity| self.entities[level].has_uuid(entity.uuid)) {
            return SpawnerTry::Stop;
        }
        let (root, source) = (tree[0].id, vibration_source(&tree[0]));
        for entity in tree {
            self.spawn_entity(level, entity);
        }
        self.shared.world.levels[level].level_event(SPAWNER_PARTICLES, pos, 0);
        self.send_level_events(level);
        self.shared.world.levels[level].game_event(GameEvent::named(ENTITY_PLACE), block_center(block), Context::of(Some(source), None));
        if is_mob {
            self.send_to_entity_trackers(level, root, &play::entity_event(root, SPAWN_ANIM_EVENT));
        }
        SpawnerTry::Spawned
    }

    pub(super) fn fits_spawner_spot(&self, level: usize, entity: &Entity, rules: bool, players: &[SpawnPlayer]) -> bool {
        let Behavior::Mob(mob) = &entity.behavior else {
            return false;
        };
        let room = LiveObstacles { level: &self.shared.world.levels[level], entities: &self.entities[level], players };
        let block = entity.body.position.map(|axis| axis.floor() as i32);
        (!rules || walk_target(&mob.kind)(room.level, block) >= 0.0) && check_spawn_obstruction(entity, &room)
    }

    pub(super) fn finalize_from_spawner(&mut self, level: usize, tree: &mut Vec<Entity>, reason: SpawnReason) {
        let Shared { world, entity_ids, .. } = &mut self.shared;
        let mut host = StoreHost { store: &self.entities[level], ids: entity_ids, jockey: None };
        mob::finalize_spawn(&mut tree[0], world, level, reason, &mut host);
        let jockey = host.jockey;
        self.play_copper_spawn_sound(level, &tree[0]);
        if let Some(rider) = self.seat_jockey(level, &mut tree[0], jockey) {
            tree.push(rider);
        }
    }
}
