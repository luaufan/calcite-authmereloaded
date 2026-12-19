use calcite_ai::PlayerGlimpse;
use calcite_data::attribute_ids::{FOLLOW_RANGE, MAX_ABSORPTION, MAX_HEALTH, SCALE, TEMPT_RANGE, WAYPOINT_TRANSMIT_RANGE};
use calcite_data::damage_type_ids::{ON_FIRE, OUT_OF_WORLD};
use calcite_data::game_rule_ids::{ENTITY_DROPS, MOB_GRIEFING};
use calcite_data::entity_data_ids::{LIVING_ENTITY_DATA_ARROW_COUNT_ID, LIVING_ENTITY_DATA_STINGER_COUNT_ID};
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::afflictions::tick_effects;
use super::ageable::Spot;
use super::breath::breathe;
use super::death::tick_death;
use super::hurt::{Place as HurtPlace, dead_or_dying, hurt};
use super::living::{health, no_ai};
use super::navigation::{Navigation, Walker};
use super::controlled::MobBody;
use super::view::Breeding;
use super::wearing::pick_up_loot;
use super::conversion::Conversion;
use super::monster::{burn_in_daylight, update_no_action_time};
use super::fauna::{Keeper, Temperament};
use super::physique::{motion_effects, physique};
use super::{MobKind, MobState, mob_mut, swimming};
use crate::game::entities::Entities;
use crate::game::entities::pushing::Crowd;
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::{BURN_DAMAGE, Behavior, Entity};
use crate::game::entities::resize::refit;
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::play::item_use::KineticTick;
use crate::game::play::body::Place;
use crate::physics::Dimensions;
use crate::world::World;

const AMBIENT_CHANCE: i32 = 1000;
const BELOW_WORLD_DAMAGE: f32 = 4.0;
const SCREECH_RANGE: f64 = 16.0;
const PEACEFUL: u8 = 0;
const ARROW_COUNT: u8 = LIVING_ENTITY_DATA_ARROW_COUNT_ID;
const IDLE_MOTION: f64 = 0.003;
const CLIENT_DRAG: f64 = 0.98;

pub enum Paused {
    Charging { charge: KineticTick, was_baby: bool },
    Striking(Box<Struck>),
    Enchanted(Enchanted),
    Portal { was_baby: bool },
}

pub enum Enchanted {
    Ticked,
    Placed { was_baby: bool, air: i32 },
    Equipped { was_baby: bool },
}

fn enchanted(effects: &[Effect]) -> bool {
    effects.iter().any(|effect| matches!(effect, Effect::Enchanted(..)))
}

pub struct Struck {
    was_baby: bool,
    thought: Thought,
}

#[derive(Clone, Copy)]
struct Controller {
    rotation: [f32; 2],
    drives_forward: bool,
}

struct Thought {
    bred: Option<Breeding>,
    controller: Option<Controller>,
    travels: bool,
    dead: bool,
    halted: bool,
}

impl Paused {
    pub fn charge(&self) -> Option<KineticTick> {
        match self {
            Paused::Charging { charge, .. } => Some(*charge),
            Paused::Striking(_) | Paused::Enchanted(_) | Paused::Portal { .. } => None,
        }
    }
}

pub fn tick(entity: &mut Entity, crowd: &Crowd, (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom) -> (Vec<Effect>, Option<Paused>) {
    let (store, world, level) = (crowd.store, crowd.world, crowd.level);
    let mut effects = Vec::new();
    let around = super::hostile::WardenSurroundings { store, players, world, level, warden: entity.uuid };
    super::hostile::warden_tick_start(entity, around, &mut effects);
    super::hostile::vex_tick_start(entity);
    super::hostile::creaking_tick_start(entity, &world.levels[level]);
    super::nether::tick_start(entity, store, (world, level), &mut effects);
    super::sniffer_view::tick_start(entity, (world, level), level_random, &mut effects);
    super::happy_ghast::follow_entity_age(entity);
    let above = super::happy_ghast::is_happy_ghast(entity) && super::happy_ghast_life::player_above(entity, store, players);
    super::happy_ghast_life::passengers_changed(entity, above, &mut effects);
    if super::hostile::tick_start(entity, &mut effects) || super::hostile::sulfur_tick_start(entity, world, level, &mut effects) {
        return (effects, None);
    }
    let living = alive(entity);
    if let Some(cure) = super::zombie_villager::tick_conversion(entity, &world.levels[level], living) {
        effects.push(cure);
        return (effects, None);
    }
    super::aquatic::tick_start(entity, &world.levels[level], &mut effects);
    super::golem::shulker_tick_start(entity);
    super::enchanted_location::tick_enchantments(entity, (world, level), level_random, &mut effects);
    if enchanted(&effects) {
        return (effects, Some(Paused::Enchanted(Enchanted::Ticked)));
    }
    base_tick(entity, crowd, (players, keepers, strays), level_random, effects)
}

fn base_tick(entity: &mut Entity, crowd: &Crowd, (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom, mut effects: Vec<Effect>) -> (Vec<Effect>, Option<Paused>) {
    let (world, level) = (crowd.world, crowd.level);
    let living = &mut mob_mut(&mut entity.behavior).living;
    living.old_position = entity.body.position;
    let was_baby = mob_mut(&mut entity.behavior).baby();
    let living = &mut mob_mut(&mut entity.behavior).living;
    living.x_rot_o = entity.body.rotation[1];
    living.y_rot_o = entity.body.rotation[0];
    mob_mut(&mut entity.behavior).living.swinging.tick();
    if entity.first_tick
        && let Some(bed) = super::villager::sleeping_pos_of(&entity.data)
    {
        let beds = &world.levels[level];
        match beds.sleep_height(beds.block(bed), bed) {
            Some(height) => entity.body.position = crate::game::entities::mob_sleep::bed_position(bed, height),
            None => crate::game::entities::mob_sleep::wake(entity, world, level, &mut effects),
        }
    }
    if entity.awaits_portal() {
        return (effects, Some(Paused::Portal { was_baby }));
    }
    after_portal(entity, crowd, (players, keepers, strays), level_random, (was_baby, effects))
}

fn after_portal(entity: &mut Entity, crowd: &Crowd, (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom, (was_baby, mut effects): (bool, Vec<Effect>)) -> (Vec<Effect>, Option<Paused>) {
    let (store, world, level) = (crowd.store, crowd.world, crowd.level);
    let place = HurtPlace { world, level, store: Some(store) };
    let size = entity.size();
    if entity.data.sprinting() && !entity.in_water() && !super::is_crouching(entity) && !entity.in_lava() && alive(entity) {
        super::block_particles::particle_draws(entity, &Place { world, level, size });
    }
    super::golem::sprint_particle(entity, &Place { world, level, size });
    let burning = entity.start_burning(&world.levels[level], &mut effects);
    if super::drowned::is_drowned(entity) {
        swimming::update_flag(entity, (store, players), world, level);
    } else {
        entity.update_swimming(&world.levels[level]);
    }
    if burning == Some(true) {
        hurt(entity, &DamageSource::of(ON_FIRE.get()), BURN_DAMAGE, &place, &mut effects);
    }
    entity.end_base_tick_with(&world.levels[level], burning, |entity| {
        hurt(entity, &DamageSource::of(OUT_OF_WORLD.get()), BELOW_WORLD_DAMAGE, &place, &mut effects);
    });
    let around = crate::game::entities::leash::Around { store, players, world, level, entity_drops: world.rules.boolean(ENTITY_DROPS) };
    super::leashed::tick(entity, &around, &mut effects);
    let air = entity.data.air();
    track_place(entity, (&place, &mut *level_random), &mut effects);
    if enchanted(&effects) || effects.iter().any(|effect| matches!(effect, Effect::Alight)) {
        return (effects, Some(Paused::Enchanted(Enchanted::Placed { was_baby, air })));
    }
    after_placed(entity, crowd, (players, keepers, strays), level_random, (was_baby, air, effects))
}

fn after_placed(entity: &mut Entity, crowd: &Crowd, (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom, (was_baby, air, mut effects): (bool, i32, Vec<Effect>)) -> (Vec<Effect>, Option<Paused>) {
    let (store, world, level) = (crowd.store, crowd.world, crowd.level);
    let place = HurtPlace { world, level, store: Some(store) };
    living_base_tick(entity, (store, players), &place, &mut effects);
    ambient_sound(entity, (world, level), (level_random, players), &mut effects);
    super::axolotl::handle_air_supply(entity, air, &place, &mut effects);
    super::aquatic::handle_air_supply(entity, air, &place, &mut effects);
    super::nautilus::handle_air_supply(entity, air, &place, &mut effects);
    if let Some(charge) = super::consuming::tick_item_use(entity, &place, &mut effects) {
        return (effects, Some(Paused::Charging { charge, was_baby }));
    }
    finish(entity, crowd, (players, keepers, strays), level_random, (was_baby, effects))
}

pub fn resume(entity: &mut Entity, crowd: &Crowd, (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom, paused: Paused) -> (Vec<Effect>, Option<Paused>) {
    match paused {
        Paused::Charging { was_baby, .. } => finish(entity, crowd, (players, keepers, strays), level_random, (was_baby, Vec::new())),
        Paused::Portal { was_baby } => after_portal(entity, crowd, (players, keepers, strays), level_random, (was_baby, Vec::new())),
        Paused::Enchanted(Enchanted::Ticked) => base_tick(entity, crowd, (players, keepers, strays), level_random, Vec::new()),
        Paused::Enchanted(Enchanted::Placed { was_baby, air }) => after_placed(entity, crowd, (players, keepers, strays), level_random, (was_baby, air, Vec::new())),
        Paused::Enchanted(Enchanted::Equipped { was_baby }) => finish_equipped(entity, crowd, (players, keepers, strays), level_random, (was_baby, Vec::new())),
        Paused::Striking(struck) => {
            let Struck { was_baby, thought } = *struck;
            if !thought.halted {
                return (finish_after_thought(entity, crowd, (players, keepers, strays), level_random, (was_baby, Some(thought)), Vec::new()), None);
            }
            let mut effects = Vec::new();
            let thought = rethink(entity, crowd, (players, keepers, strays), level_random, thought, &mut effects);
            after_thought(entity, crowd, (players, keepers, strays), level_random, (was_baby, thought), effects)
        }
    }
}

fn finish(entity: &mut Entity, crowd: &Crowd, (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom, (was_baby, mut effects): (bool, Vec<Effect>)) -> (Vec<Effect>, Option<Paused>) {
    let (world, level) = (crowd.world, crowd.level);
    decay_arrows(entity);
    detect_equipment_updates(entity, (world, level), level_random, &mut effects);
    if enchanted(&effects) {
        return (effects, Some(Paused::Enchanted(Enchanted::Equipped { was_baby })));
    }
    finish_equipped(entity, crowd, (players, keepers, strays), level_random, (was_baby, effects))
}

fn finish_equipped(entity: &mut Entity, crowd: &Crowd, (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom, (was_baby, mut effects): (bool, Vec<Effect>)) -> (Vec<Effect>, Option<Paused>) {
    let (world, level) = (crowd.world, crowd.level);
    if crate::game::entities::mob_sleep::is_sleeping(entity) {
        let lies = super::villager::sleeping_pos_of(&entity.data).is_some_and(|bed| world.levels[level].sleep_height(world.levels[level].block(bed), bed).is_some());
        if !alive(entity) || !lies {
            crate::game::entities::mob_sleep::wake(entity, world, level, &mut effects);
        }
    }
    let thought = if entity.removed { None } else { think_step(entity, crowd, (players, keepers, strays), level_random, &mut effects) };
    match thought {
        Some(thought) => after_thought(entity, crowd, (players, keepers, strays), level_random, (was_baby, thought), effects),
        None => (finish_after_thought(entity, crowd, (players, keepers, strays), level_random, (was_baby, None), effects), None),
    }
}

fn after_thought(entity: &mut Entity, crowd: &Crowd, (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom, (was_baby, thought): (bool, Thought), effects: Vec<Effect>) -> (Vec<Effect>, Option<Paused>) {
    if thought.halted || effects.iter().any(|effect| matches!(effect, Effect::Attack(_) | Effect::WitherBreak(_) | Effect::WitherBlast(_) | Effect::WitherSkull(_) | Effect::Board(_) | Effect::Alight | Effect::WitchThrow(_) | Effect::SpringTrap(_))) {
        return (effects, Some(Paused::Striking(Box::new(Struck { was_baby, thought }))));
    }
    (finish_after_thought(entity, crowd, (players, keepers, strays), level_random, (was_baby, Some(thought)), effects), None)
}

fn finish_after_thought(
    entity: &mut Entity,
    crowd: &Crowd,
    (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]),
    level_random: &mut LegacyRandom,
    (was_baby, thought): (bool, Option<Thought>),
    mut effects: Vec<Effect>,
) -> Vec<Effect> {
    let (store, world, level) = (crowd.store, crowd.world, crowd.level);
    let place = HurtPlace { world, level, store: Some(store) };
    if let Some(partner) = thought.and_then(|thought| act_step(entity, crowd, (players, keepers, strays), level_random, thought, &mut effects)) {
        effects.push(Effect::Bred(Box::new(partner)));
    }
    super::gliding::count_fall_flying(entity);
    super::hostile::follow_sulfur_age(entity, was_baby, &mut effects);
    if crate::game::entities::mob_sleep::is_sleeping(entity) {
        entity.body.rotation[1] = 0.0;
    }
    super::happy_ghast_life::face_rider(entity);
    turn_body(entity, store, world, level);
    if let Some(old) = refresh_attributes(entity) {
        refit(entity, &world.levels[level], old);
    }
    let living = &mut mob_mut(&mut entity.behavior).living;
    living.impulse_grace_time = (living.impulse_grace_time - 1).max(0);
    effects.extend(super::grew_up(entity, was_baby));
    let tick_count = entity.tick_count;
    let flags = super::reins::control_flags(entity, store);
    let mob = mob_mut(&mut entity.behavior);
    mob.selectors.update_control_flags(tick_count, (flags.no_mob_controller, flags.not_in_boat), flags.gates_targets);
    mob.living.look_overridden = false;
    effects.extend(motion_effects(entity));
    track_drowning(entity, &mut effects);
    let game_time = world.levels[level].game_time();
    let Entity { data, behavior, .. } = entity;
    if let Behavior::Mob(mob) = behavior
        && let MobKind::Villager(villager) = &mut mob.kind
    {
        villager.tick(data, game_time);
    }
    super::armadillo_view::tick(entity);
    super::nether::follow_boar_age(entity);
    super::hostile::tick_end(entity);
    super::hostile::cube_land(entity, &mut effects);
    super::fauna::tick_end(entity, &world.levels[level], level_random, &mut effects);
    let targeting = super::fauna::is_fox(entity) && super::hostility::checked_target(entity, (store, players), world.difficulty).is_some();
    super::fauna::fox_tick_end(entity, targeting, &world.levels[level], level_random, &mut effects);
    super::fauna::panda_tick_end(entity, (store, players), (&world.levels[level], world.difficulty), &mut effects);
    super::equine::tick_end(entity);
    super::equine::camel_tick(entity, &world.levels[level], &mut effects);
    super::aquatic::tick_end(entity, &world.levels[level], &place, &mut effects);
    super::aquatic::school_tick(entity, store, level_random);
    super::allay_view::tick_end(entity, &world.levels[level], &mut effects);
    super::bat::tick_end(entity);
    super::nether::float(entity, world, level);
    super::golem::shulker_tick_end(entity, store, world, level, &mut effects);
    super::hostile::vex_tick_end(entity, &place, &mut effects);
    super::happy_ghast_life::tick_end(entity, store, players, &mut effects);
    super::golem::copper_tick_end(entity, &mut effects);
    super::nautilus::tick_end(entity, players, &world.levels[level], &mut effects);
    effects
}

fn track_drowning(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if !alive(entity) || !super::is_mob(entity) || no_ai(&entity.data) {
        return;
    }
    let eyes_in_water = entity.eye_in_water();
    let freezing = entity.freezing_in_powder_snow();
    let block = entity.body.block_position();
    let silent = entity.data.boolean(SILENT);
    let Entity { data, behavior, .. } = entity;
    let MobKind::Zombie(zombie) = &mut mob_mut(behavior).kind else {
        return;
    };
    let Some(converting) = zombie.track_drowning(data, eyes_in_water).or_else(|| zombie.track_freezing(data, freezing)) else {
        return;
    };
    let after = if silent { Vec::new() } else { vec![Effect::LevelEvent(converting.event, block, 0)] };
    effects.push(Effect::Convert(Box::new(Conversion { kind: converting.into, keep: true, after, grown_from: None, finalized: false })));
}

fn effective_ai(entity: &Entity) -> bool {
    match &super::state(entity).expect("only mobs tick as mobs").kind {
        MobKind::ArmorStand(stand) => stand.has_physics(&entity.data),
        MobKind::Mannequin(_) => !super::mannequin::Mannequin::immovable(&entity.data),
        _ => !no_ai(&entity.data),
    }
}

pub(super) fn alive(entity: &Entity) -> bool {
    !entity.removed && health(&entity.data) > 0.0
}

fn track_place(entity: &mut Entity, (place, level_random): (&HurtPlace, &mut LegacyRandom), effects: &mut Vec<Effect>) {
    super::breath::suffocate(entity, place, effects);
    breathe(entity, place, effects);
    super::enchanted_location::track_block_position(entity, (place.world, place.level), level_random, effects);
}

fn living_base_tick(entity: &mut Entity, (store, players): (&Entities, &[PlayerGlimpse]), place: &HurtPlace, effects: &mut Vec<Effect>) {
    let mob = mob_mut(&mut entity.behavior);
    if mob.living.hurt_time > 0 {
        mob.living.hurt_time -= 1;
    }
    if mob.combat.damage_cooldown > 0 {
        mob.combat.damage_cooldown -= 1;
    }
    if dead_or_dying(entity) {
        tick_death(entity, place, effects);
    }
    let tick_count = entity.tick_count;
    mob_mut(&mut entity.behavior).combat.tick_memories(tick_count, |hurt_by| {
        let player = players.iter().find(|player| hurt_by.id.map_or(player.uuid == hurt_by.uuid, |id| player.glimpse.id == id));
        if let Some(player) = player {
            return Some(player.glimpse.alive);
        }
        let id = hurt_by.id.or_else(|| store.entity_with_uuid(hurt_by.uuid))?;
        store.get(id).map(|other| !other.removed && super::state(other).is_none_or(|_| health(&other.data) > 0.0))
    });
    tick_effects(entity, place, effects);
    let living = &mut mob_mut(&mut entity.behavior).living;
    living.y_body_rot_o = living.y_body_rot;
    living.y_head_rot_o = entity.body.head;
}

pub fn reset_ambient_sound_time(entity: &mut Entity) {
    let carrying = super::happy_ghast::is_happy_ghast(entity) && !entity.passengers.is_empty();
    let mob = mob_mut(&mut entity.behavior);
    mob.ambient_sound_time = -super::happy_ghast::ambient_interval(mob.kind.ambient_interval(), carrying);
}

fn ambient_sound(entity: &mut Entity, (world, level): (&World, usize), (level_random, players): (&mut LegacyRandom, &[PlayerGlimpse]), effects: &mut Vec<Effect>) {
    if !alive(entity) || !super::is_mob(entity) {
        return;
    }
    let mob = mob_mut(&mut entity.behavior);
    let time = mob.ambient_sound_time;
    mob.ambient_sound_time += 1;
    if entity.random.next_int_bounded(AMBIENT_CHANCE) >= time {
        return;
    }
    reset_ambient_sound_time(entity);
    effects.extend(play_ambient_sound(entity, (world, level), (level_random, players)));
}

pub fn play_ambient_sound(entity: &mut Entity, (world, level): (&World, usize), (level_random, players): (&mut LegacyRandom, &[PlayerGlimpse])) -> Option<Effect> {
    if !super::is_mob(entity) {
        return None;
    }
    let position = entity.body.position;
    let call = super::fauna::parrot_call(entity, world.difficulty == PEACEFUL, level_random);
    let game_time = world.levels[level].game_time();
    let dark = !world.levels[level].is_bright_outside();
    let alone = super::fauna::is_fox(entity) && alone(entity, players);
    let zombifies = world.levels[level].attribute_flag(calcite_data::env_ids::PIGLINS_ZOMBIFY, position);
    let moment = super::fauna::Ambience { game_time, in_water: entity.in_water(), eye_in_water: entity.eye_in_water(), under_water: entity.under_water(), on_ground: entity.body.on_ground, call, dark, alone, zombifies };
    let Entity { data, random, behavior, .. } = entity;
    mob_mut(behavior).make_ambient_sound(data, random, position, &moment)
}

fn alone(entity: &Entity, players: &[PlayerGlimpse]) -> bool {
    let area = entity.bounding_box().inflate([SCREECH_RANGE; 3]);
    !players.iter().filter(|player| !player.spectator).any(|player| {
        let [width, height] = player.glimpse.size;
        crate::physics::Aabb::of_body(player.glimpse.position, width, height).intersects(&area)
    })
}

fn decay_arrows(entity: &mut Entity) {
    let Entity { data, behavior, .. } = entity;
    let living = &mut mob_mut(behavior).living;
    decay_stuck(data, ARROW_COUNT, &mut living.remove_arrow_time);
    decay_stuck(data, LIVING_ENTITY_DATA_STINGER_COUNT_ID, &mut living.remove_stinger_time);
}

fn decay_stuck(data: &mut crate::game::entities::data::SynchedData, slot: u8, remove_time: &mut i32) {
    let count = data.int(slot);
    if count <= 0 {
        return;
    }
    let (left, time) = crate::game::combat_rules::decay_stuck_arrows(count, *remove_time);
    *remove_time = time;
    if left != count {
        data.set(slot, EntityValue::Int(left));
    }
}

fn detect_equipment_updates(entity: &mut Entity, around: (&World, usize), level_random: &mut LegacyRandom, effects: &mut Vec<Effect>) {
    let id = entity.id;
    let MobState { living, equipment, kind, .. } = mob_mut(&mut entity.behavior);
    let has_changed = matches!(kind, MobKind::Allay(_)).then_some(super::allay::equipment_has_changed as super::equipment::HasChanged);
    let detected = equipment.detect_changes(id, &mut living.attributes, has_changed);
    effects.extend(detected.packets.into_iter().map(Effect::ToTrackers));
    super::hostile::follow_sulfur_body(entity, &detected.changed, around, level_random, effects);
    super::enchanted_location::relocate_equipment(entity, &detected.changed, around, level_random, effects);
}

fn settle(value: f64) -> f64 {
    if value.abs() < IDLE_MOTION { 0.0 } else { value }
}

fn think_step(entity: &mut Entity, crowd: &Crowd, (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom, effects: &mut Vec<Effect>) -> Option<Thought> {
    let (store, world, level) = (crowd.store, crowd.world, crowd.level);
    if super::dragon::is_dragon(entity) {
        let place = &world.levels[level];
        let fight = place.dragon_fight.as_ref().map(super::dragon::FightView::of);
        let arena = super::dragon::Arena { level: place, store, players, teams: &world.loot.scores, griefing: world.rules.boolean(MOB_GRIEFING), fight };
        super::dragon::ai_step(entity, &arena, effects);
        return None;
    }
    super::hostile::wither_ai_step_start(entity, store, players);
    super::hostile::creaking_ai_step_start(entity, players, (world, level), effects);
    let targeting = super::fauna::is_fox(entity) && super::hostility::checked_target(entity, (store, players), world.difficulty).is_some();
    let living = alive(entity);
    super::fauna::fox_ai_step_start(entity, targeting, living, &HurtPlace { world, level, store: Some(store) }, effects);
    super::equine::ai_step_start(entity);
    super::fauna::parrot_ai_step_start(entity, store, level_random, effects);
    super::aquatic::fish_flop(entity, effects);
    super::guardian::ai_step_start(entity);
    super::nether::ai_step_start(entity);
    super::happy_ghast_life::ai_step_start(entity);
    let controller = controller_of(entity, players);
    let travels = effective_ai(entity) && controller.is_none();
    let thinking = travels && super::is_mob(entity);
    let dead = dead_or_dying(entity);
    let immobile = super::equine::immobile(entity, dead) || super::raider::ravager_busy(entity);
    super::raider::ai_step_start(entity, (store, players), &world.levels[level], effects);
    if super::hostile::is_enderman(entity) {
        mob_mut(&mut entity.behavior).living.jumping = false;
        let temperament = Temperament { store, players, keepers, strays, game_time: world.levels[level].game_time(), difficulty: world.difficulty };
        super::fauna::update_persistent_anger(entity, &temperament);
    }
    if mob_mut(&mut entity.behavior).kind.monster() {
        update_no_action_time(entity, world, level);
    }
    {
        let mob = mob_mut(&mut entity.behavior);
        if mob.living.no_jump_delay > 0 {
            mob.living.no_jump_delay -= 1;
        }
        if controller.is_some() {
            entity.body.delta = entity.body.delta.map(|value| value * CLIENT_DRAG);
        }
        mob.equipment.tick(&world.levels[level]);
        entity.body.delta = entity.body.delta.map(settle);
        mob.living.apply_input();
        if immobile {
            mob.living.jumping = false;
            mob.living.xxa = 0.0;
            mob.living.zza = 0.0;
        }
    }
    let thought = Thought { bred: None, controller, travels, dead, halted: false };
    if !immobile && thinking {
        super::golem::shulker_team(entity, crowd);
        return Some(rethink(entity, crowd, (players, keepers, strays), level_random, thought, effects));
    }
    Some(thought)
}

fn rethink(entity: &mut Entity, crowd: &Crowd, (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom, mut thought: Thought, effects: &mut Vec<Effect>) -> Thought {
    let (store, world, level) = (crowd.store, crowd.world, crowd.level);
    thought.halted = false;
    match super::thinking::think(entity, store, (world, level), (players, keepers, strays), level_random, effects) {
        super::thinking::Thinking::Halted => {
            thought.halted = true;
            return thought;
        }
        super::thinking::Thinking::Finished(bred) => thought.bred = bred,
    }
    super::aquatic::after_think(entity, effects);
    super::fauna::bee_after_think(entity, &HurtPlace { world, level, store: Some(store) }, effects);
    super::fauna::panda_after_think(entity, effects);
    super::armadillo_produce::shed_if_due(entity, (world, level), level_random, effects);
    thought
}

fn act_step(entity: &mut Entity, crowd: &Crowd, (players, keepers, strays): (&[PlayerGlimpse], &[Keeper], &[PlayerGlimpse]), level_random: &mut LegacyRandom, thought: Thought, effects: &mut Vec<Effect>) -> Option<Breeding> {
    let (store, world, level) = (crowd.store, crowd.world, crowd.level);
    let Thought { bred, controller, travels, dead, .. } = thought;
    let size = entity.size();
    let physique = physique(entity).controlled_by_passenger(crate::game::entities::controlling::controlling_mob(entity, store).is_some());
    let mob = mob_mut(&mut entity.behavior);
    let place = Place { world, level, size };
    let (input, speed) = ([mob.living.xxa, mob.living.yya, mob.living.zza], mob.living.speed);
    effects.extend(swimming::jump(entity, &place, &physique));
    super::gliding::update_fall_flying(entity, &HurtPlace { world, level, store: Some(store) }, effects);
    let physique = physique.gliding_by_flag(super::gliding::gliding(&entity.data));
    entity.body.reset_fall_while_floating(&physique);
    match controller {
        Some(Controller { rotation, drives_forward }) if !dead => {
            if super::equine::camel_refuses_to_move(entity, world.levels[level].game_time()) {
                super::equine::hold_camel_rotation(entity);
            } else if !super::nautilus::tick_ridden(entity, rotation) && !super::happy_ghast_life::tick_ridden(entity, rotation) {
                super::pig::tick_ridden(entity, rotation);
            }
            super::equine::tick_ridden(entity, drives_forward);
            entity.body.delta = [0.0; 3];
        }
        Some(_) => {}
        None if travels => {
            let climbed_off = entity.body.glide_ends_climbing(&place, &physique);
            let input = super::equine::camel_travel_input(entity, world.levels[level].game_time(), input);
            if !super::golem::shulker_travel(entity)
                && !super::allay_view::travel(entity, &place, &physique, (input, speed))
                && !super::aquatic::travel(entity, (store, players), &place, &physique, (input, speed))
                && !super::fauna::turtle_travel(entity, (store, players), &place, &physique, (input, speed))
                && !super::frog::travel(entity, &place, &physique, (input, speed))
                && !super::guardian::travel(entity, (store, players), &place, &physique, input)
                && !super::nether::travel(entity, &place, &physique, input)
                && !super::hostile::travel(entity, &place, &physique, input)
                && !super::drowned::travel(entity, (store, players), &place, &physique, input)
                && !super::happy_ghast_life::travel(entity, &place, &physique, input)
            {
                swimming::travel(entity, &place, &physique, input, speed);
            }
            if climbed_off {
                super::gliding::set_gliding(&mut entity.data, false);
            }
            super::gliding::hit_wall(entity, &HurtPlace { world, level, store: Some(crowd.store) }, effects);
            effects.extend(motion_effects(entity));
        }
        None => {}
    }
    let old_position = mob_mut(&mut entity.behavior).living.old_position;
    entity.apply_block_effects_among(world, level, Some(crowd.store), old_position, effects);
    super::frost::tick_freezing(entity, &HurtPlace { world, level, store: Some(crowd.store) }, effects);
    super::crowding::push_entities(entity, crowd, players, effects);
    super::golem::hurt_by_water(entity, &HurtPlace { world, level, store: Some(crowd.store) }, effects);
    burn_in_daylight(entity, (world, level), level_random, effects);
    pick_up_loot(entity, store, (world, level), effects);
    super::allay_view::ai_step(entity, &world.levels[level]);
    let alive = alive(entity);
    let size = entity.size();
    let spot = Spot { position: entity.body.position, width: size.width, height: size.height };
    let mob = mob_mut(&mut entity.behavior);
    let was_baby = mob.baby();
    if let Some(animal) = mob.kind.animal_mut() {
        for (particle, at) in animal.ai_step(&mut entity.data, &mut entity.random, alive, &spot) {
            effects.push(Effect::Particle(particle, at));
        }
    } else if let Some(ageable) = mob.kind.ageable_mut() {
        for (particle, at) in ageable.ai_step(&mut entity.data, &mut entity.random, alive, &spot) {
            effects.push(Effect::Particle(particle, at));
        }
    }
    if mob.baby() != was_baby {
        super::villager::age_boundary_reached(mob, &entity.data, &mut entity.random);
    }
    crate::game::entities::resize::refit(entity, &world.levels[level], size);
    if let Some(MobKind::Goat(_)) = super::state(entity).map(|mob| &mob.kind) {
        super::goat::follow_age(entity);
    }
    super::happy_ghast::follow_entity_age(entity);
    super::happy_ghast_life::heal_continuously(entity, &world.levels[level]);
    super::equine::ai_step_end(entity, (world, level), alive);
    let has_target = super::hostility::target_combatant(super::state(entity).and_then(|mob| mob.target), (store, players), world.difficulty == PEACEFUL).is_some();
    super::raider::ravager_ai_step(entity, &place, &physique, (alive, has_target), effects);
    if super::wandering_trader::trader_of_mut(entity).is_some_and(|trader| trader.tick_despawn()) {
        effects.push(Effect::Discard);
    }
    if super::equine::trap_expired(entity) {
        effects.push(Effect::Discard);
    }
    if super::equine::trader_llama_despawn_due(entity, store) {
        effects.extend(crate::game::entities::leash::drop_leash(entity, true, false).map(Effect::Unleashed));
        effects.push(Effect::Discard);
    }
    let MobState { living, kind, .. } = mob_mut(&mut entity.behavior);
    if let MobKind::Chicken(chicken) = kind {
        chicken.flap_speed = super::chicken::flap_speed(chicken.flap_speed, !entity.body.on_ground);
        super::chicken::slow_fall(entity.body.on_ground, &mut entity.body.delta);
        if chicken.ready_to_lay(alive) {
            effects.push(Effect::Lay);
        }
    }
    if let MobKind::Rabbit(rabbit) = kind
        && rabbit.hops.count_jump()
    {
        living.jumping = false;
    }
    super::aquatic::ai_step(entity, store, &physique, effects);
    super::hostile::ai_step(entity, effects);
    super::hostile::wither_ai_step_end(entity, level_random);
    let temperament = Temperament { store, players, keepers, strays, game_time: world.levels[level].game_time(), difficulty: world.difficulty };
    super::fauna::ai_step(entity, &temperament, (world, level), effects);
    super::golem::ai_step(entity, &temperament, &HurtPlace { world, level, store: Some(crowd.store) }, effects);
    bred
}

fn controller_of(entity: &Entity, players: &[PlayerGlimpse]) -> Option<Controller> {
    let glimpse = |id: i32| players.iter().find(|player| player.glimpse.id == id);
    let controller = crate::game::entities::controlling::controlling_player(entity, |id| glimpse(id).map(|player| player.hands))?;
    glimpse(controller).map(|player| Controller { rotation: player.glimpse.rotation, drives_forward: player.drives_forward })
}

pub(super) fn carries_mob(entity: &Entity, store: &Entities) -> bool {
    entity
        .passengers
        .first()
        .and_then(|id| store.get(*id))
        .is_some_and(|passenger| matches!(passenger.behavior, Behavior::Mob(_)))
}

fn turn_body(entity: &mut Entity, store: &Entities, world: &World, level: usize) {
    if super::golem::is_shulker(entity) {
        return;
    }
    if super::armor_stand(entity).is_some() {
        let yaw = entity.body.rotation[0];
        mob_mut(&mut entity.behavior).living.y_body_rot = yaw;
        return;
    }
    let size = entity.size();
    let carries_mob = carries_mob(entity, store);
    let in_liquid = entity.in_water() || entity.in_lava();
    let (in_water, eye_in_water) = (entity.in_water(), entity.eye_in_water());
    let walks_on_powder_snow = entity.collider().walks_on_powder_snow;
    let refuses = super::equine::camel_refuses_to_move(entity, world.levels[level].game_time());
    let Entity { body, behavior, .. } = entity;
    let Behavior::Mob(mob) = behavior else {
        unreachable!("only mobs turn their bodies");
    };
    if mob.turns_head_only() || refuses || mob.controls.frozen {
        return;
    }
    let max_head_y_rot = mob.max_head_y_rot();
    let head_rot_speed = mob.head_rot_speed();
    let MobState { living, controls, .. } = &mut **mob;
    let mut me = MobBody { body, living, world, level, size, carries_mob, in_liquid, walks_on_powder_snow, head_x_limit: None, in_water, eye_in_water, no_gravity: None, max_head_y_rot, head_rot_speed, keeps_x_rot: false };
    controls.body.tick(&mut me);
}

pub(super) fn refresh_attributes(entity: &mut Entity) -> Option<Dimensions> {
    let Behavior::Mob(mob) = &mut entity.behavior else {
        unreachable!("only mobs refresh mob attributes");
    };
    let updated = mob.living.attributes.take_updated();
    if updated.is_empty() {
        return None;
    }
    let size = entity.size();
    let passenger = entity.vehicle.is_some();
    let soaking = super::navigation::Soaking::of(&entity.wetness);
    let walks_on_powder_snow = entity.collider().walks_on_powder_snow;
    let Entity { body, random, behavior, data, .. } = entity;
    let Behavior::Mob(mob) = behavior else {
        unreachable!("only mobs refresh mob attributes");
    };
    let MobState { living, navigation, controls, reins, .. } = &mut **mob;
    let rescaled = updated.contains(&SCALE) && living.applied_scale != living.attributes.scale();
    if rescaled {
        living.applied_scale = living.attributes.scale();
    }
    living.transmit_changed |= updated.contains(&WAYPOINT_TRANSMIT_RANGE);
    if updated.contains(&MAX_HEALTH) && health(data) > living.max_health() {
        super::living::set_health(data, living, living.max_health());
    }
    if updated.contains(&MAX_ABSORPTION) && living.absorption > living.max_absorption() {
        let max = living.max_absorption();
        living.set_absorption(max);
    }
    if reins.is_none() && updated.iter().any(|&id| id == FOLLOW_RANGE || id == TEMPT_RANGE) {
        let Navigation { path, malus, stands_on_lava, .. } = navigation;
        let walker = Walker {
            body,
            living,
            size,
            movement: &mut controls.movement,
            random,
            malus,
            passenger,
            soaking,
            walks_on_powder_snow,
            stands_on_lava: *stands_on_lava,
            max_fall_distance: super::navigation::IDLE_FALL_DISTANCE,
            water_hooks: None,
            creaking_home: None,
        };
        path.update_pathfinder_max_visited_nodes(&walker);
    }
    rescaled.then_some(size)
}
