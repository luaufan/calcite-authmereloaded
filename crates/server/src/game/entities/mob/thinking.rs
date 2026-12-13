use calcite_ai::{MobView, PlayerGlimpse, Selectors, resume_server_ai_step, server_ai_step};
use calcite_data::damage_tags::PANIC_CAUSES;
use calcite_data::damage_types;
use calcite_data::game_rule_ids::MOB_DROPS;
use calcite_random::LegacyRandom;

use super::tick::carries_mob;
use super::walk_value::walk_target;
use super::controlled::MobBody;
use super::view::{Breeding, MobCtx};
use super::{MobGoal, MobKind, MobState};
use crate::game::entities::Entities;
use crate::game::entities::data::NO_GRAVITY;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::world::World;

pub(super) fn think(
    entity: &mut Entity,
    store: &Entities,
    (world, level): (&World, usize),
    (players, keepers, strays): (&[PlayerGlimpse], &[super::fauna::Keeper], &[PlayerGlimpse]),
    level_random: &mut LegacyRandom,
    effects: &mut Vec<Effect>,
) -> Thinking {
    think_with(entity, store, (world, level), (players, keepers, strays), level_random, effects, |selectors, ctx| {
        if ctx.brain_halted() {
            resume_server_ai_step(ctx);
        } else {
            server_ai_step(selectors, ctx);
        }
    })
}

pub enum Thinking {
    Finished(Option<Breeding>),
    Halted,
}

pub fn think_with(
    entity: &mut Entity,
    store: &Entities,
    (world, level): (&World, usize),
    (players, keepers, strays): (&[PlayerGlimpse], &[super::fauna::Keeper], &[PlayerGlimpse]),
    level_random: &mut LegacyRandom,
    effects: &mut Vec<Effect>,
    act: impl FnOnce(&mut Selectors<MobGoal>, &mut MobCtx<'_>),
) -> Thinking {
    if super::awaits_trades(entity) {
        let this = super::loot_facts(entity, &world.levels[level]);
        if let Some(villager) = super::villager_of_mut(entity) {
            villager.trade_facts = Some(Box::new(calcite_loot::EntityParams { this, ..calcite_loot::EntityParams::default() }));
        }
    }
    let size = entity.size();
    let on_fire = entity.on_fire();
    let carries_mob = carries_mob(entity, store);
    let controlled = crate::game::entities::controlling::controlling_mob(entity, store).is_some();
    let passenger = entity.vehicle.is_some();
    let carrying = !entity.passengers.is_empty();
    let in_liquid = entity.in_water() || entity.in_lava();
    let (in_water, eye_in_water) = (entity.in_water(), entity.eye_in_water());
    let in_powder_snow = entity.in_powder_snow;
    let climbs_out_of_powder_snow = entity.climbs_out_of_powder_snow(&world.levels[level]);
    let game_time = world.levels[level].game_time();
    let first_tick = entity.first_tick;
    let vehicle = entity.vehicle;
    let boarding_cooldown = entity.boarding_cooldown;
    let leashed = entity.leash.is_some();
    let collider = entity.collider();
    let walks_on_powder_snow = collider.walks_on_powder_snow;
    let physique = matches!(super::state(entity).map(|mob| &mob.kind), Some(MobKind::Aquatic(super::aquatic::Aquatic::Dolphin(_)))).then(|| super::physique::physique(entity));
    let keeps_x_rot = super::frog::has_tongue_target(entity, store);
    let head_x_limit = match super::state(entity).map(|mob| &mob.kind) {
        Some(MobKind::Fauna(fauna)) => fauna.max_head_x_rot(&entity.data),
        Some(MobKind::Aquatic(super::aquatic::Aquatic::Dolphin(_))) => Some(super::aquatic::DOLPHIN_MAX_HEAD_ROT),
        Some(MobKind::Axolotl(_)) => Some(super::axolotl::MAX_HEAD_ROT),
        Some(MobKind::Guardian(_)) => Some(super::guardian::MAX_HEAD_X_ROT),
        Some(MobKind::Hostile(hostile)) => hostile.max_head_x_rot(),
        Some(MobKind::Golem(super::golem::Golem::Shulker(_))) => Some(super::golem::SHULKER_MAX_HEAD_ROT),
        _ => None,
    };
    let saddled = super::wearing::is_saddled(entity);
    let ghast_harnessed = super::happy_ghast::harnessed(entity);
    let dead = super::hurt::dead_or_dying(entity);
    let mut shulker = super::golem::shulker_ctx(entity);
    let first_passenger = entity.passengers.first().map(|first| {
        if players.iter().any(|player| player.glimpse.id == *first) { calcite_ai::Passenger::Player(*first) } else { calcite_ai::Passenger::Other }
    });
    let Entity { id, uuid, kind, tick_count, body, random, behavior, data, wetness, leash, .. } = entity;
    let Behavior::Mob(mob) = behavior else {
        unreachable!("only mobs think");
    };
    let offspring = super::offspring::draw(&mob.kind);
    let panic_tag = match &mob.kind {
        MobKind::Fauna(fauna) => fauna.panic_causes(mob.baby()),
        _ => PANIC_CAUSES,
    };
    let panic_cause = mob
        .combat
        .recent_damage(game_time)
        .is_some_and(|damage| damage_types()[damage].is(panic_tag));
    let last_hurt_by = mob
        .combat
        .hurt_by_mob
        .and_then(|hurt_by| Some((hurt_by.id.or_else(|| store.entity_with_uuid(hurt_by.uuid)).or_else(|| keeper_with(keepers, hurt_by.uuid))?, hurt_by.time)));
    let hurt_by_mob = last_hurt_by.map(|(id, _)| id);
    let recent_hurt = mob.combat.recent_hurt(game_time);
    let baby = mob.baby();
    let tempted_by = match &mob.kind {
        MobKind::HappyGhast(_) => super::happy_ghast::lure(baby, ghast_harnessed),
        kind => super::brain_mob::kind_tempts(kind),
    };
    let after_brain = after_brain_of(&mob.kind);
    let loot_rule = super::wearing::loot_rule(&mob.kind);
    let can_pick_up_loot = mob.can_pick_up_loot;
    let max_head_y_rot = mob.max_head_y_rot();
    let head_rot_speed = mob.head_rot_speed();
    let sound_source = mob.sound_source();
    let mut piglin_part: Option<Box<super::zombified_piglin::ZombifiedPiglin>> = None;
    let MobState { living, selectors, controls, sensing, navigation, home, kind: mob_kind, target, equipment, thinker, reins, persistence_required, .. } = &mut **mob;
    let own_movement = match reins.as_deref_mut() {
        Some(reins) => &mut reins.movement,
        None => &mut controls.movement,
    };
    own_movement.set_in_water(wetness.in_water());
    super::fauna::set_turtle_steering(mob_kind, own_movement, baby);
    if matches!(mob_kind, MobKind::Guardian(_)) {
        own_movement.style = calcite_ai::MoveStyle::Guardian { phase: tick_count.wrapping_add(*id) };
    }
    let walk_target = walk_target(mob_kind);
    let breaks_doors = matches!(&*mob_kind, MobKind::Zombie(zombie) if zombie.can_break_doors);
    let sight = super::fauna::Sight { keepers, players, strays, store, game_time };
    let owner = mob_kind.pet().is_some().then(|| super::fauna::owner_of(data, &sight)).flatten();
    let mut pet = None;
    let mut hostile = None;
    let keeps_love_while_aging = super::fauna::keeps_love_while_aging(mob_kind);
    let mut shell = None;
    let mut turtle = None;
    let mut bee = None;
    let mut feline = None;
    let mut fox_crouch = None;
    let mut bear_warning = None;
    let mut panda = None;
    let mut anger = None;
    let mut steed = None;
    let mut allay = None;
    let mut guardian = None;
    let mut bat = None;
    let mut golem = None;
    let mut raider = None;
    let mut villager = None;
    let mut nether = None;
    let mut zombie = None;
    let mut trader = None;
    let mut enderman = None;
    let mut nautilus = None;
    let mut happy_ghast = None;
    let (animal, hops, aquatic) = match mob_kind {
        MobKind::Nautilus(kind) => {
            pet = Some(super::fauna::PetCtx { pet: &mut kind.pet, owner, leashed });
            nautilus = Some(&mut kind.mind);
            (Some(&mut kind.animal), None, None)
        }
        MobKind::HappyGhast(ghast) => {
            happy_ghast = Some(super::happy_ghast_view::HappyGhastCtx { halt_brain: &mut ghast.halt_brain });
            (Some(&mut ghast.animal), None, None)
        }
        MobKind::Fauna(fauna) => {
            let anger_slot = fauna.anger_slot();
            let parts = fauna.split();
            turtle = parts.turtle;
            bee = parts.bee;
            feline = parts.feline;
            fox_crouch = parts.fox_crouch;
            bear_warning = parts.bear_warning;
            panda = parts.panda;
            pet = parts.pet.map(|tamable| super::fauna::PetCtx { pet: tamable, owner, leashed });
            anger = parts.anger.map(|anger| super::fauna::AngerCtx { anger, slot: anger_slot, forget_hurt_by: false, calm_kin: None });
            (Some(parts.animal), None, None)
        }
        MobKind::Aquatic(aquatic) => (None, None, Some(aquatic)),
        MobKind::Equine(equine) => {
            let flags = data.byte(calcite_data::entity_data_ids::ABSTRACT_HORSE_DATA_ID_FLAGS);
            let pose_tick = super::equine::camel_pose_tick(equine.breed, data);
            steed = Some(super::equine::SteedCtx { steed: &mut equine.steed, trap: &mut equine.trap, pack: &mut equine.pack, breed: equine.breed, flags, saddled, dead, first_passenger, pose_tick, pose: data.pose() });
            (Some(&mut equine.animal), None, None)
        }
        MobKind::Rabbit(rabbit) => (Some(&mut rabbit.animal), Some(&mut rabbit.hops), None),
        MobKind::Armadillo(armadillo) => {
            shell = Some(&mut armadillo.shell);
            (Some(&mut armadillo.animal), None, None)
        }
        MobKind::Hostile(super::hostile::Hostile::Enderman(kind)) => {
            anger = Some(super::fauna::AngerCtx { anger: &mut kind.anger, slot: None, forget_hurt_by: false, calm_kin: None });
            enderman = Some(&mut kind.mind);
            (None, None, None)
        }
        MobKind::Hostile(kind) => {
            hostile = Some(kind);
            (None, None, None)
        }
        MobKind::Allay(kind) => {
            allay = Some(kind);
            (None, None, None)
        }
        MobKind::Guardian(kind) => {
            guardian = Some(kind);
            (None, None, None)
        }
        MobKind::Bat(kind) => {
            bat = Some(kind);
            (None, None, None)
        }
        MobKind::Golem(super::golem::Golem::Iron(iron)) => {
            golem = Some(super::golem::GolemCtx::Iron(&mut iron.ticks));
            anger = Some(super::fauna::AngerCtx { anger: &mut iron.anger, slot: None, forget_hurt_by: false, calm_kin: None });
            (None, None, None)
        }
        MobKind::Golem(super::golem::Golem::Snow) => {
            golem = Some(super::golem::GolemCtx::Snow);
            (None, None, None)
        }
        MobKind::Golem(super::golem::Golem::Copper(copper)) => {
            golem = Some(super::golem::GolemCtx::Copper(copper));
            (None, None, None)
        }
        MobKind::Golem(super::golem::Golem::Shulker(_)) => {
            controls.look.style = calcite_ai::LookStyle::Shulker { up: super::golem::shulker_look_up(data) };
            golem = shulker.take().map(super::golem::GolemCtx::Shulker);
            (None, None, None)
        }
        MobKind::Raider(kind) => {
            raider = Some(kind);
            (None, None, None)
        }
        MobKind::Villager(kind) => {
            villager = Some(&mut **kind);
            (None, None, None)
        }
        MobKind::Nether(kind) => {
            let (animal, parts) = kind.split();
            nether = parts;
            (animal, None, None)
        }
        MobKind::Zombie(kind) => {
            piglin_part = kind.piglin.take();
            zombie = Some(kind);
            (None, None, None)
        }
        MobKind::Trader(kind) => {
            trader = Some(&mut **kind);
            (None, None, None)
        }
        other => (other.animal_mut(), None, None),
    };
    if let Some(piglin) = piglin_part.as_deref_mut() {
        anger = Some(super::fauna::AngerCtx { anger: &mut piglin.anger, slot: None, forget_hurt_by: false, calm_kin: None });
        nether = Some(super::nether::NetherCtx::ZombifiedPiglin(&mut piglin.alarm));
    }
    let (mind, brain) = match thinker.as_deref_mut() {
        Some(thinker) => (Some(&mut thinker.mind), Some(std::mem::take(&mut thinker.brain))),
        None => (None, None),
    };
    let mut ctx = MobCtx {
        me: MobBody { body, living, world, level, size, carries_mob, in_liquid, walks_on_powder_snow, head_x_limit, in_water, eye_in_water, no_gravity: None, max_head_y_rot, head_rot_speed, keeps_x_rot },
        controls,
        sensing,
        navigation,
        reins: reins.as_deref_mut(),
        keeps_own_navigation: false,
        random,
        data,
        offspring,
        id: *id,
        uuid: *uuid,
        baby,
        tempted_by,
        recent_hurt,
        leash: leash.as_mut(),
        shell,
        kind: *kind,
        tick_count: *tick_count,
        home: *home,
        on_fire,
        panic_cause,
        bred: None,
        effects: Vec::new(),
        mob_drops: world.rules.boolean(MOB_DROPS),
        controlled,
        passenger,
        carrying,
        animal,
        hops,
        aquatic,
        hostile,
        hurt_by_mob,
        walk_target,
        store,
        players,
        wetness,
        first_tick,
        target: *target,
        aggression: Vec::new(),
        synched: Vec::new(),
        last_hurt_by,
        vehicle,
        boarding_cooldown,
        equipment,
        persistence_required,
        mind,
        brain,
        level_random,
        after_brain,
        loot_rule,
        can_pick_up_loot,
        pet,
        anger,
        keepers,
        keeps_love_while_aging,
        collider,
        physique,
        turtle,
        breaks_doors,
        bee,
        feline,
        fox_crouch,
        bear_warning,
        panda,
        in_powder_snow,
        climbs_out_of_powder_snow,
        steed,
        allay,
        guardian,
        bat,
        golem,
        raider,
        villager,
        nether,
        zombie,
        trader,
        enderman,
        nautilus,
        happy_ghast,
        held: None,
        sound_source,
        refresh_brain: false,
        struck: false,
        woken: None,
    };
    if !ctx.brain_halted() && !selectors.halted {
        super::villager_brain::stop_retired_brain(&mut ctx);
        selectors.goals.stop_retired(&mut ctx);
        selectors.targets.stop_retired(&mut ctx);
        super::hostile::settle_weapon_goal(&mut selectors.goals, &mut ctx);
    }
    act(selectors, &mut ctx);
    let halted = ctx.brain_halted() || selectors.halted;
    if std::mem::take(&mut ctx.refresh_brain) {
        super::villager_brain::refresh(&mut ctx);
    }
    let brain = ctx.brain.take();
    let bred = ctx.bred.take();
    let woken = ctx.woken.take();
    effects.append(&mut ctx.effects);
    let (aimed, aggression, synched) = (ctx.target, std::mem::take(&mut ctx.aggression), std::mem::take(&mut ctx.synched));
    let no_gravity = ctx.me.no_gravity;
    let fitted = ctx.me.size;
    let homed = ctx.home;
    let guarding = ctx.guardian.is_some();
    let steed_flags = ctx.steed.as_ref().map(|steed| steed.flags);
    let camel_pose = ctx.steed.as_ref().filter(|steed| steed.breed.camel()).map(|steed| (steed.pose_tick, steed.pose));
    let (forget_hurt_by, calm_kin) = ctx.anger.as_ref().map_or((false, None), |anger| (anger.forget_hurt_by, anger.calm_kin));
    drop(ctx);
    if let Some(flags) = steed_flags {
        data.set(calcite_data::entity_data_ids::ABSTRACT_HORSE_DATA_ID_FLAGS, calcite_protocol::play::EntityValue::Byte(flags));
    }
    if let Some((tick, pose)) = camel_pose {
        super::equine::set_camel_pose(data, tick, pose);
    }
    if let Some(no_gravity) = no_gravity {
        data.set(NO_GRAVITY, calcite_protocol::play::EntityValue::Bool(no_gravity));
    }
    if let Some(area) = calm_kin {
        effects.push(Effect::RefreshAnger(area));
    }
    *target = aimed;
    *home = homed;
    if guarding {
        data.set(calcite_data::entity_data_ids::GUARDIAN_DATA_ID_MOVING, calcite_protocol::play::EntityValue::Bool(controls.moving));
    }
    for aggressive in aggression {
        super::living::set_aggressive(data, aggressive);
    }
    for (slot, value) in synched {
        data.set(slot, value);
    }
    if let (Some(brain), Some(thinker)) = (brain, mob.thinker.as_deref_mut()) {
        thinker.brain = brain;
    }
    if forget_hurt_by {
        mob.combat.forget_hurt_by_mob(*tick_count);
    }
    if let MobKind::Zombie(zombie) = &mut mob.kind
        && piglin_part.is_some()
    {
        zombie.piglin = piglin_part;
    }
    mob.panicking = mob.selectors.panicking::<MobCtx>();
    if woken.is_some() {
        crate::game::entities::mob_sleep::wake(entity, world, level, effects);
    }
    crate::game::entities::resize::refit(entity, &world.levels[level], fitted);
    if halted { Thinking::Halted } else { Thinking::Finished(bred) }
}

fn keeper_with(keepers: &[super::fauna::Keeper], uuid: u128) -> Option<i32> {
    keepers.iter().find(|keeper| keeper.uuid == uuid).map(|keeper| keeper.id)
}

fn after_brain_of(kind: &MobKind) -> fn(&mut MobCtx<'_>) {
    match kind {
        MobKind::Villager(_) => super::villager::after_brain,
        MobKind::Armadillo(_) => super::armadillo_view::after_brain,
        MobKind::Goat(_) => super::goat_view::after_brain,
        MobKind::Equine(equine) if equine.breed.camel() => super::equine::camel_after_brain,
        MobKind::Frog(_) => super::frog_view::after_brain,
        MobKind::Axolotl(_) => super::axolotl_view::after_brain,
        MobKind::Nautilus(_) => super::nautilus::after_brain,
        MobKind::Sniffer(_) => super::sniffer_view::after_brain,
        MobKind::Allay(_) => super::allay_view::after_brain,
        MobKind::Nether(super::nether::Nether::Hoglin(_)) => super::nether::after_hoglin_brain,
        MobKind::Nether(super::nether::Nether::Zoglin(_)) => super::nether::after_zoglin_brain,
        MobKind::Nether(super::nether::Nether::Piglin(_)) => super::nether::after_piglin_brain,
        MobKind::Nether(super::nether::Nether::Brute(_)) => super::nether::after_brute_brain,
        MobKind::Hostile(super::hostile::Hostile::Breeze(_)) => super::hostile::after_breeze_brain,
        MobKind::Golem(super::golem::Golem::Copper(_)) => super::golem::copper_after_brain,
        MobKind::Hostile(super::hostile::Hostile::Warden(_)) => super::hostile::after_warden_brain,
        MobKind::Hostile(super::hostile::Hostile::Creaking(_)) => super::hostile::after_creaking_brain,
        kind if super::aquatic::is_tadpole(kind) => super::aquatic::tadpole_after_brain,
        _ => |_| {},
    }
}
