use calcite_ai::{Glimpse, PlayerGlimpse};
use calcite_random::RandomSource;
use calcite_data::game_rule_ids::{ENTITY_DROPS, TNT_EXPLODES};

pub use super::effect::{DeathNotice, Effect, Heard, HeldStep, Onlookers, particle_id};
use super::entity::{Behavior, Entity};
use super::orb::Presence;
use super::portaling::Riders;
use super::pushing::Crowd;
use crate::game::scoreboard::Scoreboard;
use super::{Entities, cloud, falling, flying, game_event_on, item, mob, orb, tnt};
use crate::game::Game;
use crate::game::play::body::{Footstep, Motion, bounce_sound};
use crate::game::sounds::{BLOCKS, NEUTRAL};
use crate::game::play::{PlayListener, chunk_of};
use crate::world::World;

const PEACEFUL: u8 = 0;
const GENERIC_SWIM: &str = "minecraft:entity.generic.swim";
const SWIM_PITCH_SPREAD: f32 = 0.4;

#[derive(Default)]
struct Sighting {
    onlookers: Onlookers,
    pulse: u64,
    joined_len: usize,
    valid: bool,
    dirty_players: Vec<crate::messages::ConnectionId>,
}

struct Ticked {
    discarded: Vec<i32>,
    effects: Vec<Effect>,
    item_rest: Option<item::Rest>,
    paused: Option<Paused>,
}

impl Game {
    pub(in crate::game) fn experimental_carts(&self) -> bool {
        self.packs.features.intersects(super::minecart::experiment())
    }

    pub(in crate::game) fn tick_entities(&mut self, level: usize, runs: bool) {
        let peaceful = self.shared.difficulty() == PEACEFUL;
        self.entities[level].prune_departed();
        self.refresh_chest_vehicles(level);
        let order = self.entities[level].tick_order();
        let mut sighted = Sighting::default();
        for id in order {
            if let Some(connection) = self.entities[level].player_connection(id) {
                self.profiler.push("checkDespawn");
                self.profiler.pop();
                let pulse_before = crate::game::play::player_pulse();
                let joined_before = self.joined.len();
                self.tick_listed_player(level, connection);
                if sighted.valid {
                    let stirred = crate::game::play::player_pulse() != pulse_before || self.joined.len() != joined_before;
                    if stirred || !self.player(connection).is_some_and(|player| player.level_index() == level) {
                        sighted.valid = false;
                    } else if !sighted.dirty_players.contains(&connection) {
                        sighted.dirty_players.push(connection);
                    }
                }
                continue;
            }
            if !runs && self.entities[level].player_passengers(id) == 0 {
                continue;
            }
            let onlookers = self.sight(level, &mut sighted);
            self.profiler.push("checkDespawn");
            let rest = self.rest_idle(level, id);
            let despawns = rest.is_none()
                && self.entities[level]
                    .unmoved_mut(id)
                    .is_some_and(|entity| !entity.removed && (mob::check_despawn(entity, &onlookers.witnesses, peaceful) || peaceful && super::projectile::bullet::bullet_of(entity).is_some()));
            self.profiler.pop();
            match rest {
                Some(Rest::Outside) => continue,
                Some(Rest::Rested) => {
                    self.profiler.push("tick");
                    self.profile_entity(level, id, "tickNonPassenger");
                    self.profiler.pop();
                    self.apply_tracking_changes(level);
                    self.profiler.pop();
                    continue;
                }
                None => {}
            }
            if despawns {
                self.discard_entity(level, id);
                continue;
            }
            let Some(entity) = self.entities[level].get(id) else {
                continue;
            };
            if !self.entity_ticking(level, chunk_of(entity.body.position)) {
                continue;
            }
            if entity.vehicle.is_some() {
                if self.entities[level].rides(id) {
                    continue;
                }
                self.entities[level].stop_riding(id);
            }
            self.profiler.push("tick");
            self.profile_entity(level, id, "tickNonPassenger");
            self.tick_one(level, id, &mut sighted, false);
            self.profiler.pop();
            self.tick_passengers(level, id, &mut sighted);
            self.profiler.pop();
        }
        self.recompute_reshaped_paths(level);
        self.refresh_sitting_cats(level);
        let store = &mut self.entities[level];
        store.forgotten.clear();
        store.drop_absent_from_order(|_| true);
    }

    fn rest_idle(&mut self, level: usize, id: i32) -> Option<Rest> {
        let world_level = &self.shared.world.levels[level];
        let entity = self.entities[level].unmoved_mut(id)?;
        if !rests_in_place(entity) {
            return None;
        }
        if !world_level.chunk_map.in_entity_ticking_range(chunk_of(entity.body.position)) {
            return Some(Rest::Outside);
        }
        tick_idle(entity, world_level.dimension_type.min_y).then_some(Rest::Rested)
    }

    pub(in crate::game) fn refresh_sitting_cats(&mut self, level: usize) {
        let cats = self.entities[level].of_kinds(mob::is_cat).filter(|entity| mob::sitting_cat(entity)).map(Entity::bounding_box).collect();
        self.shared.world.levels[level].sitting_cats = cats;
    }

    fn sight<'s>(&mut self, level: usize, sighting: &'s mut Sighting) -> &'s Onlookers {
        let pulse = crate::game::play::player_pulse();
        if !sighting.valid || sighting.pulse != pulse || sighting.joined_len != self.joined.len() {
            self.place_players();
            self.fill_onlookers(level, &mut sighting.onlookers);
            sighting.pulse = crate::game::play::player_pulse();
            sighting.joined_len = self.joined.len();
            sighting.dirty_players.clear();
            sighting.valid = true;
        } else if !sighting.dirty_players.is_empty() {
            let dirty = std::mem::take(&mut sighting.dirty_players);
            for connection in dirty {
                self.place_player(connection);
                if !self.refresh_onlooker(level, connection, &mut sighting.onlookers) {
                    self.place_players();
                    self.fill_onlookers(level, &mut sighting.onlookers);
                    break;
                }
            }
            sighting.pulse = crate::game::play::player_pulse();
            sighting.joined_len = self.joined.len();
        }
        &sighting.onlookers
    }

    fn fill_onlookers(&self, level: usize, onlookers: &mut Onlookers) {
        onlookers.presences.clear();
        onlookers.glimpses.clear();
        onlookers.pushees.clear();
        onlookers.keepers.clear();
        onlookers.strays.clear();
        onlookers.veils.clear();
        let store = &self.entities[level];
        self.shared.world.levels[level].chunk_reads.muted(|| {
            for (id, player) in self.in_game() {
                let player_level = player.level_index();
                onlookers.presences.push(Presence {
                    id,
                    life: player.life(),
                    level: player_level,
                    position: player.position(),
                    eye_height: player.eye_height(&self.shared) as f32,
                    spectator: player.is_spectator(),
                    alive: player.is_alive(),
                });
                if player_level == level {
                    onlookers.glimpses.push(self.player_glimpse(player));
                    onlookers.pushees.push(player.pushee(&self.shared, &self.scoreboard, store));
                    onlookers.keepers.push(player.keeper());
                    if let Some(veil) = player.veil() {
                        onlookers.veils.push(veil);
                    }
                } else {
                    onlookers.strays.push(self.player_glimpse(player));
                }
            }
        });
        onlookers.note_witnesses();
    }

    fn refresh_onlooker(&self, level: usize, connection: crate::messages::ConnectionId, onlookers: &mut Onlookers) -> bool {
        let Some(player) = self.player(connection) else {
            return false;
        };
        if player.level_index() != level {
            return false;
        }
        let Some(presence) = onlookers.presences.iter_mut().find(|presence| presence.id == connection) else {
            return false;
        };
        *presence = Presence {
            id: connection,
            life: player.life(),
            level,
            position: player.position(),
            eye_height: player.eye_height(&self.shared) as f32,
            spectator: player.is_spectator(),
            alive: player.is_alive(),
        };
        let entity_id = player.entity_id();
        let Some(index) = onlookers.glimpses.iter().position(|glimpse| glimpse.glimpse.id == entity_id) else {
            return false;
        };
        onlookers.glimpses[index] = self.player_glimpse(player);
        onlookers.note_witnesses();
        let store = &self.entities[level];
        onlookers.pushees[index] = self.shared.world.levels[level].chunk_reads.muted(|| player.pushee(&self.shared, &self.scoreboard, store));
        onlookers.keepers[index] = player.keeper();
        if !onlookers.veils.is_empty() || player.veil().is_some() {
            onlookers.veils.clear();
            for (_, other) in self.in_game() {
                if other.level_index() == level
                    && let Some(veil) = other.veil()
                {
                    onlookers.veils.push(veil);
                }
            }
        }
        true
    }

    fn tick_passengers(&mut self, level: usize, vehicle: i32, sighting: &mut Sighting) {
        let passengers = self.entities[level].get(vehicle).map(|entity| entity.passengers.clone()).unwrap_or_default();
        for id in passengers {
            if let Some(connection) = self.entities[level].player_connection(id) {
                self.tick_riding_player(level, vehicle, connection);
                sighting.valid = false;
                continue;
            }
            let rides = self.entities[level]
                .member_or_limb(id)
                .is_some_and(|entity| !entity.removed && entity.vehicle == Some(vehicle));
            if !rides {
                self.entities[level].stop_riding(id);
                continue;
            }
            if !self.entities[level].in_tick_list(id) {
                continue;
            }
            self.profile_entity(level, id, "tickPassenger");
            self.tick_one(level, id, sighting, true);
            self.profiler.pop();
            let game_time = self.shared.world.levels[level].game_time();
            let seat = self.entities[level].get(id).map(|entity| entity.body.position);
            self.entities[level].position_rider(vehicle, id, game_time);
            if let Some(rider) = self.entities[level].unmoved_mut(id)
                && matches!(rider.behavior, Behavior::Mob(_))
            {
                rider.body.reset_fall();
            }
            if self.entities[level].get(id).map(|entity| entity.body.position) != seat {
                self.update_entity_waypoint(level, id);
            }
            self.entities[level].follow_controlled_vehicle(id);
            self.tick_passengers(level, id, sighting);
        }
    }

    fn profile_entity(&mut self, level: usize, id: i32, counter: &str) {
        let entities = &self.entities[level];
        self.profiler.push_with(|| entities.get(id).map_or_else(String::new, |entity| calcite_data::entity_types()[entity.kind].name.to_owned()));
        self.profiler.count(counter);
    }

    fn tick_one(&mut self, level: usize, id: i32, sighting: &mut Sighting, riding: bool) {
        self.recompute_reshaped_paths(level);
        if !riding && self.tick_item_in_place(level, id) {
            return;
        }
        self.restore_leash(level, id);
        self.begin_boat_tick(level, id);
        let colliders = if self.entities[level].collidables() { self.entity_colliders(level, id) } else { Vec::new() };
        let own_texts = match self.entities[level].get(id) {
            Some(entity) if mob::sheds_soon(entity) => self.own_texts(crate::game::commands::Target::Entity(level, id)),
            _ => Vec::new(),
        };
        if riding {
            self.entities[level].lend_reins(id);
        }
        let controller_motion = self.controller_motion(level, id);
        let Some(mut entity) = self.take_related(level, id) else {
            return;
        };
        entity.body.colliders = colliders;
        entity.loot_texts = own_texts;
        entity.wetness.controller_motion = controller_motion;
        entity.wetness.vehicle_cover = entity.vehicle.and_then(|vehicle| self.entities[level].get(vehicle)).and_then(super::boat::passenger_cover);
        if riding {
            entity.body.delta = [0.0; 3];
        }
        entity.riders = self.portal_riders(level, &entity);
        let entity_drops = self.shared.world.rules.boolean(ENTITY_DROPS);
        if self.pearl_vanishes(&entity) {
            self.entities[level].restore(entity);
            self.discard_entity(level, id);
            return;
        }
        let before = entity.body.position;
        let rider = self.cart_rider(level, &entity);
        let marks = if matches!(entity.behavior, Behavior::Projectile(_) | Behavior::Arrow(_) | Behavior::Hook(_)) { self.player_marks(level) } else { Vec::new() };
        let shooter = self.arrow_shooter(&entity);
        let experimental_carts = self.experimental_carts();
        let onlookers = self.sight(level, sighting);
        let Game { entities, shared, scoreboard, .. } = self;
        let around = Around { onlookers, marks: &marks, shooter: shooter.as_ref(), board: scoreboard, rider, experimental_carts };
        let ticked = tick_entity(&mut entity, &mut entities[level], &mut shared.world, level, &around, entity_drops);
        let (removed, position) = (entity.removed, entity.body.position);
        let departed = removed
            .then(|| super::minecart::state_mut(&mut entity).and_then(|cart| cart.spawner.take()))
            .flatten()
            .map(|spawner| crate::game::spawning::DepartedCart::new(level, id, position, spawner));
        self.entities[level].restore(entity);
        self.entities[level].return_reins(id);
        self.apply_tracking_changes(level);
        if position != before {
            self.update_entity_waypoint(level, id);
        }
        self.refresh_entity_transmitting(level, id);
        for other in ticked.discarded {
            self.discard_entity(level, other);
        }
        let mut discarded = self.apply_entity_effects(level, id, position, ticked.effects);
        let mut removed = removed;
        let mut paused = ticked.paused;
        while let Some(pause) = paused.take().filter(|_| !discarded) {
            if let Paused::Mob(mob_pause) = &pause
                && let Some(charge) = mob_pause.charge()
            {
                self.mob_kinetic_charge(level, id, charge);
            }
            let onlookers = self.sight(level, sighting);
            let Some(finished) = self.finish_paused_tick(level, id, onlookers, pause) else {
                return;
            };
            (discarded, removed, paused) = finished;
        }
        if self.entities[level].get(id).is_some_and(|entity| mob::villager_of(entity).is_some())
            && let Some(villager) = self.entities[level].unmoved_mut(id).and_then(mob::villager_of_mut)
        {
            villager.trade_facts = None;
        }
        if removed && !discarded {
            self.discard_entity(level, id);
        }
        if let Some(departed) = departed {
            self.tick_departed_spawner(departed);
        }
        if let Some(rest) = ticked.item_rest {
            self.finish_item_tick(level, id, &rest);
        }
        let pushees = &self.sight(level, sighting).pushees;
        self.push_from_boat(level, id, pushees);
        self.push_from_cart(level, id, pushees);
        self.finish_cart_tick(level, id);
        self.keep_pearl_loaded(level, id, before);
    }

    fn finish_paused_tick(&mut self, level: usize, id: i32, onlookers: &Onlookers, paused: Paused) -> Option<(bool, bool, Option<Paused>)> {
        let mut entity = self.take_related(level, id)?;
        let Game { entities, shared, scoreboard, .. } = self;
        let around = Around { onlookers, marks: &[], shooter: None, board: scoreboard, rider: None, experimental_carts: false };
        let (effects, paused) = finish_paused(&mut entity, &mut entities[level], &mut shared.world, level, &around, paused);
        let (removed, position) = (entity.removed, entity.body.position);
        self.entities[level].restore(entity);
        self.apply_tracking_changes(level);
        Some((self.apply_entity_effects(level, id, position, effects), removed, paused))
    }

    fn controller_motion(&self, level: usize, id: i32) -> Option<[f64; 3]> {
        let store = &self.entities[level];
        let entity = store.get(id).filter(|entity| !entity.passengers.is_empty())?;
        let player_of = |id: i32| store.player_connection(id).and_then(|connection| self.player(connection));
        let controller = super::controlling::controlling_passenger(entity, store, |id| player_of(id).map(|player| player.hand_items()))?;
        player_of(controller).map(|player| player.motion()).or_else(|| store.get(controller).map(|rider| rider.body.delta))
    }

    fn portal_riders(&self, level: usize, entity: &Entity) -> Riders {
        let store = &self.entities[level];
        let player = |id: &i32| store.player_connection(*id).and_then(|connection| self.player(connection));
        Riders {
            player_first: entity.passengers.first().is_some_and(|id| store.has_player(*id)),
            uncredited_player: entity.passengers.iter().filter_map(player).any(|player| !player.seen_credits()) || self.pearl_owner_uncredited(entity),
        }
    }

    pub(super) fn player_keepers(&self, level: usize) -> Vec<mob::Keeper> {
        self.in_game().filter(|(_, player)| player.level_index() == level).map(|(_, player)| player.keeper()).collect()
    }

    pub(in crate::game) fn player_glimpses(&self, level: usize) -> Vec<PlayerGlimpse> {
        self.in_game().filter(|(_, player)| player.level_index() == level).map(|(_, player)| self.player_glimpse(player)).collect()
    }

    pub(super) fn player_strays(&self, level: usize) -> Vec<PlayerGlimpse> {
        self.in_game().filter(|(_, player)| player.level_index() != level).map(|(_, player)| self.player_glimpse(player)).collect()
    }

    pub(in crate::game) fn player_glimpse(&self, player: &PlayListener) -> PlayerGlimpse {
        let position = player.position();
        let alive = player.is_alive();
        let spectator = player.is_spectator();
        let size = player.dimensions(&self.shared);
        let collider = player.collider();
        PlayerGlimpse {
            glimpse: Glimpse {
                id: player.entity_id(),
                position,
                eye_y: position[1] + player.eye_height(&self.shared),
                rotation: player.rotation(),
                alive,
                size: [size.width, size.height],
            },
            spectator,
            seen_by_anyone: !spectator && alive,
            visibility: player.target_visibility(),
            vehicle: player.vehicle(),
            hands: player.hand_items(),
            selected: player.selected_hotbar_slot(),
            invulnerable: player.invulnerable_to_enemies(),
            creative: player.is_creative(),
            adventure: player.is_adventure(),
            known_movement: self.live_known_movement(player),
            uuid: player.uuid(),
            sprinting: player.sprinting(),
            swimming: player.is_swimming(),
            hero: player.has_effect(calcite_data::effect_ids::HERO_OF_THE_VILLAGE),
            discrete: player.shift_key_down(),
            in_water: player.in_water(),
            head: player.head_item(),
            head_rotation: player.head_rotation(),
            held_item: collider.held_item,
            walks_on_powder_snow: collider.walks_on_powder_snow,
            fall_distance: player.fall_distance(),
            drives_forward: player.drives_forward(),
        }
    }

    pub(in crate::game) fn player_marks(&self, level: usize) -> Vec<flying::PlayerMark> {
        self.in_game()
            .filter(|(_, player)| player.level_index() == level)
            .map(|(connection, player)| flying::PlayerMark {
                connection,
                eye: {
                    let [x, y, z] = player.position();
                    [x, y + player.eye_height(&self.shared), z]
                },
                entity_id: player.entity_id(),
                position: player.position(),
                hands: player.hand_items(),
                uuid: player.uuid(),
                area: player.bounding_box(&self.shared),
                alive: player.is_alive(),
                spectator: player.is_spectator(),
                carrier: player.rocket_carrier(connection),
                team: self.mark_team(player),
                vehicle: player.vehicle(),
            })
            .collect()
    }

    fn mark_team(&self, player: &PlayListener) -> Option<(String, bool)> {
        self.scoreboard.team_of(player.profile_name()).map(|team| (team.name.clone(), team.friendly_fire))
    }

    pub(in crate::game) fn arrow_shooter(&self, entity: &Entity) -> Option<super::shooting::Shooter> {
        let owner = match &entity.behavior {
            Behavior::Arrow(_) => super::arrow::state_of(entity).owner?,
            _ => return None,
        };
        let player = self.player_by_uuid(owner).and_then(|connection| self.player(connection))?;
        Some(super::shooting::Shooter { team: self.mark_team(player) })
    }
}

fn tick_entity(
    entity: &mut Entity,
    store: &mut Entities,
    world: &mut World,
    level: usize,
    around: &Around,
    entity_drops: bool,
) -> Ticked {
    let (players, glimpses, marks) = (&around.onlookers.presences[..], &around.onlookers.glimpses[..], around.marks);
    begin_tick(entity);
    let mut discarded = Vec::new();
    if matches!(&entity.behavior, Behavior::Item(item) if item.stack.is_empty()) {
        entity.removed = true;
        return Ticked { discarded, effects: Vec::new(), item_rest: None, paused: None };
    }
    let mut portaled = Vec::new();
    if portals_at_base_tick(&entity.behavior) && !flying::portals_after_move(entity) && !lodged_last_tick(&entity.behavior) {
        entity.handle_portal(world, level, &mut portaled);
        if matches!(entity.behavior, Behavior::Item(_)) && portaled.iter().any(Effect::portaled_within) {
            item::merge_with_neighbours(entity, store, &mut discarded);
        }
        if entity.removed && !matches!(entity.behavior, Behavior::Item(_)) {
            if let Behavior::Orb(_) = entity.behavior {
                discarded = orb::scan_for_merges(entity, store);
            }
            return Ticked { discarded, effects: portaled, item_rest: None, paused: None };
        }
    }
    let mut effects = Vec::new();
    let mut item_rest = None;
    let mut paused = None;
    match &entity.behavior {
        Behavior::Item(_) => {
            let rest = tick_item(entity, world, level, &mut effects);
            item_rest = (!entity.removed).then_some(rest);
        }
        Behavior::Orb(_) => discarded = orb::tick(entity, store, world, level, players, &mut effects),
        Behavior::Falling(_) => effects = falling::tick(entity, world, level, entity_drops),
        Behavior::Tnt(_) => effects = tnt::tick(entity, world, level),
        Behavior::Mob(_) => {
            mob::probe_treasure(entity, &mut world.levels[level]);
            let mut level_random = std::mem::replace(&mut *world.levels[level].random, calcite_random::LegacyRandom::new(0));
            let crowd = Crowd { store, players: &around.onlookers.pushees, board: around.board, world, level };
            let veiled = mob::veiled_glimpses(glimpses, &around.onlookers.veils, entity.kind);
            let glimpses = veiled.as_deref().unwrap_or(glimpses);
            let (mob_effects, mob_paused) = mob::tick(entity, &crowd, (glimpses, &around.onlookers.keepers, &around.onlookers.strays), &mut level_random);
            (effects, paused) = (mob_effects, mob_paused.map(Paused::Mob));
            *world.levels[level].random = level_random;
        }
        Behavior::Projectile(_) => {
            let flight = flying::fly(entity, store, (world, level), marks);
            effects = flight.effects;
            if flying::portals_after_move(entity) || flight.bullet.is_some() && crate::game::portal_process::inside_this_tick(&entity.portal) {
                entity.handle_portal(world, level, &mut effects);
            }
            if let Some(landing) = flight.landing.filter(|_| !entity.removed) {
                effects.extend(flying::land(entity, store, (world, level), marks, landing));
            }
            if let Some(hit) = flight.bullet.filter(|_| !entity.removed) {
                effects.extend(flying::bullet_land(entity, store, (world, level), marks, hit));
            }
        }
        Behavior::Cloud(_) => {
            entity.base_tick(&world.levels[level], &mut effects);
            cloud::tick(entity, &mut effects);
        }
        Behavior::Arrow(_) => effects = super::shooting::tick(entity, store, (world, level), (marks, around.shooter)),
        Behavior::Hook(_) => effects = super::fishing::tick(entity, store, (world, level), marks),
        Behavior::Knot(_) => effects = super::knot::tick(entity, world, level),
        Behavior::Cushion(_) => effects = super::cushion::tick(entity, world, level, entity_drops),
        Behavior::Lightning(_) => effects = super::lightning::tick(entity, world, level),
        Behavior::Crystal => effects = super::crystal::tick(entity, world, level),
        Behavior::Marker | Behavior::Limb(_) | Behavior::Interaction(_) | Behavior::Display(_) => {}
        Behavior::Fangs(_) => effects = super::fangs::tick(entity, world, level),
        Behavior::ItemSpawner(_) => effects = super::ominous_spawner::tick(entity, world, level),
        Behavior::Eye(_) => effects = super::eye::tick(entity, world, level),
        Behavior::Frame(_) | Behavior::Painting(_) => effects = super::hanging::tick(entity, world, level, store, entity_drops),
        Behavior::Boat(_) => {
            let around = super::leash::Around { store, players: glimpses, world, level, entity_drops };
            super::boat::tick(entity, &around, &mut effects);
        }
        Behavior::Minecart(_) => {
            let tnt_explodes = world.rules.boolean(TNT_EXPLODES);
            let max_minecart_speed = world.rules.int(calcite_data::game_rule_ids::MAX_MINECART_SPEED);
            let contacts = std::cell::RefCell::new(super::minecart::Contacts { store, players: &around.onlookers.pushees, board: around.board });
            let cart = super::minecart::CartAround { world, level, rider: around.rider, tnt_explodes, experimental: around.experimental_carts, max_minecart_speed, contacts: &contacts };
            paused = super::minecart::tick(entity, &cart, &mut effects).map(Paused::Cart);
        }
    }
    if paused.is_none() {
        effects.extend(motion_effects(entity));
    }
    portaled.extend(effects);
    Ticked { discarded, effects: portaled, item_rest, paused }
}

enum Paused {
    Mob(mob::Paused),
    Cart(super::minecart::Resume),
}

fn finish_paused(entity: &mut Entity, store: &mut Entities, world: &mut World, level: usize, around: &Around, paused: Paused) -> (Vec<Effect>, Option<Paused>) {
    let paused = match paused {
        Paused::Mob(paused) => paused,
        Paused::Cart(resume) => {
            let mut effects = Vec::new();
            super::minecart::resume(entity, world, level, resume, &mut effects);
            effects.extend(motion_effects(entity));
            return (effects, None);
        }
    };
    let mut effects = Vec::new();
    if matches!(paused, mob::Paused::Portal { .. }) {
        entity.handle_portal(world, level, &mut effects);
        if entity.removed {
            return (effects, None);
        }
    }
    let mut level_random = std::mem::replace(&mut *world.levels[level].random, calcite_random::LegacyRandom::new(0));
    let crowd = Crowd { store, players: &around.onlookers.pushees, board: around.board, world, level };
    let veiled = mob::veiled_glimpses(&around.onlookers.glimpses, &around.onlookers.veils, entity.kind);
    let glimpses = veiled.as_deref().unwrap_or(&around.onlookers.glimpses);
    let (resumed, paused) = mob::resume_tick(entity, &crowd, (glimpses, &around.onlookers.keepers, &around.onlookers.strays), &mut level_random, paused);
    effects.extend(resumed);
    let paused = paused.map(Paused::Mob);
    *world.levels[level].random = level_random;
    if paused.is_none() {
        effects.extend(motion_effects(entity));
    }
    (effects, paused)
}

pub(super) fn tick_item(entity: &mut Entity, world: &World, level: usize, effects: &mut Vec<Effect>) -> item::Rest {
    if calcite_ai::tracing() {
        let ([x, y, z], [dx, dy, dz]) = (entity.body.position, entity.body.delta);
        eprintln!("ITEMTRACE {} {} {:016x} {:016x} {:016x} {:016x} {:016x} {:016x} {} {:016x}", entity.id, entity.tick_count, x.to_bits(), y.to_bits(), z.to_bits(), dx.to_bits(), dy.to_bits(), dz.to_bits(), entity.in_water(), entity.fluid_height(calcite_data::FluidType::is_water).to_bits());
    }
    entity.base_tick(&world.levels[level], effects);
    item::tick_motion(entity, world, level, effects)
}

pub(super) fn begin_tick(entity: &mut Entity) {
    if entity.invulnerable_time > 0 {
        entity.invulnerable_time -= 1;
    }
    entity.old_position = Some(entity.body.position);
    entity.tick_count += 1;
}

enum Rest {
    Outside,
    Rested,
}

fn rests_in_place(entity: &Entity) -> bool {
    let still = matches!(entity.behavior, Behavior::Cushion(_) | Behavior::Frame(_) | Behavior::Painting(_) | Behavior::Marker | Behavior::Interaction(_) | Behavior::Display(_));
    still && !entity.removed && entity.vehicle.is_none() && entity.passengers.is_empty() && !entity.body.has_motions()
}

fn tick_idle(entity: &mut Entity, min_y: i32) -> bool {
    let rests = match entity.behavior {
        Behavior::Cushion(_) => super::cushion::rests(entity, min_y),
        Behavior::Frame(_) | Behavior::Painting(_) => super::hanging::rests(entity, min_y),
        _ => true,
    };
    if rests {
        begin_tick(entity);
    }
    rests
}

pub fn motion_effects(entity: &mut Entity) -> Vec<Effect> {
    if matches!(entity.behavior, Behavior::Mob(_)) {
        return super::mob::motion_effects(entity);
    }
    let muffled = matches!(entity.behavior, Behavior::Item(_) | Behavior::Tnt(_));
    let silent = entity.silent();
    let motions = entity.body.take_motions_vec();
    if motions.is_empty() {
        return Vec::new();
    }
    let mut effects = Vec::new();
    for motion in motions {
        match motion {
            Motion::Bounced(pos) if !muffled => effects.push(Effect::Sound(bounce_sound(pos), BLOCKS)),
            Motion::Stepped(step) if !silent => effects.push(Effect::Sound(step, NEUTRAL)),
            Motion::Swam { volume, position } => {
                let pitch = 1.0 + (entity.random.next_float() - entity.random.next_float()) * SWIM_PITCH_SPREAD;
                if !silent {
                    effects.push(Effect::Sound(Footstep { sound: mob::sound_id(GENERIC_SWIM).into(), volume, pitch, position }, NEUTRAL));
                }
            }
            Motion::Chimed(position) => {
                let chime = entity.body.chime(entity.tick_count, position, || entity.random.next_float());
                effects.extend(chime.filter(|_| !silent).map(|chime| Effect::Sound(chime, NEUTRAL)));
            }
            Motion::Vibrated { event, position, affected } => effects.push(game_event_on(entity, event, position, affected)),
            _ => {}
        }
    }
    effects
}

struct Around<'a> {
    onlookers: &'a Onlookers,
    marks: &'a [flying::PlayerMark],
    shooter: Option<&'a super::shooting::Shooter>,
    board: &'a Scoreboard,
    rider: Option<[f64; 3]>,
    experimental_carts: bool,
}

fn lodged_last_tick(behavior: &Behavior) -> bool {
    matches!(behavior, Behavior::Arrow(arrow) if arrow.in_ground_time > 0)
}

fn portals_at_base_tick(behavior: &Behavior) -> bool {
    matches!(
        behavior,
        Behavior::Item(_) | Behavior::Orb(_) | Behavior::Projectile(_) | Behavior::Arrow(_) | Behavior::Cloud(_) | Behavior::Hook(_) | Behavior::Lightning(_) | Behavior::Boat(_) | Behavior::Minecart(_) | Behavior::Eye(_)
    )
}
