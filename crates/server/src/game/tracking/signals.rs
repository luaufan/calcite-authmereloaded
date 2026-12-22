use calcite_data::game_rule_ids::LOCATOR_BAR;

use super::waypoints::{Lookout, Transmitter, Waypoints};
use super::mob_waypoints::{entity_emblem, entity_source, transmitter_level};
use super::{player_of, send_shared};
use crate::game::play::{Emblem, Leaver, PARTICLE_RANGE, PlayListener, Signal, WaypointReceiver, WaypointSource};
use crate::game::entities::{Dropped, Member};
use crate::game::sounds::{BLOCKS, PLAYERS};
use crate::game::{Game, send};
use crate::messages::{Command, ConnectionId};

const LONGEST_SHARED_FLUSH: u64 = 50_000_000;

pub(super) enum Lens {
    Current,
    Moved(ConnectionId, [f64; 3]),
    Leaving(Transmitter, Leaver),
}

impl Game {
    pub(in crate::game) fn flush_all_signals(&mut self) {
        match self.joined.as_slice() {
            [] => {}
            &[id] => self.flush_signals(id),
            _ => {
                for id in self.joined.clone() {
                    self.flush_signals(id);
                }
            }
        }
    }

    pub(in crate::game) fn settle_after_command(&mut self) {
        self.add_all_worldgen_entities();
        if let &[id] = self.joined.as_slice()
            && !self.shared.world.follow_ups.reshaped()
            && self.settle_quiet_player(id)
        {
            return;
        }
        self.flush_all_signals();
        self.recompute_every_reshaped_path();
        self.place_players();
    }

    fn settle_quiet_player(&mut self, id: ConnectionId) -> bool {
        let Some(player) = self.player_mut(id) else {
            return false;
        };
        if !player.settle_if_quiet() {
            return false;
        }
        let level = player.level_index();
        let unplaced = player.take_unplaced().then(|| (player.entity_id(), player.position()));
        self.spawn_block_drops(level);
        if let Some((entity, position)) = unplaced
            && let Some(store) = self.entities.get_mut(level)
        {
            store.move_player(entity, position);
        }
        true
    }

    pub(in crate::game) fn flush_enchanted(&mut self, id: ConnectionId) {
        let Some(deferring) = self.player(id).filter(|player| player.awaits_enchanted()).map(PlayListener::defers_own_packets) else {
            return;
        };
        self.flush_signals(id);
        if deferring && let Some(player) = self.player_mut(id) {
            player.defer_own_packets();
        }
    }

    pub(in crate::game) fn flush_signals(&mut self, id: ConnectionId) {
        self.flush_signals_inner(id);
    }

    pub(super) fn flush_signals_moved(&mut self, id: ConnectionId) -> Option<[f64; 3]> {
        self.flush_signals_inner(id)
    }

    fn flush_signals_inner(&mut self, id: ConnectionId) -> Option<[f64; 3]> {
        if let Some(player) = self.player_mut(id)
            && player.settle_if_quiet()
        {
            let level = player.level_index();
            self.spawn_block_drops(level);
            return None;
        }
        self.grant_pending_rewards(id);
        let Some(player) = self.player_mut(id) else {
            return None;
        };
        let signals = player.take_signals();
        let level = player.level_index();
        let mut unspawned_bees = 0;
        let mut updated_waypoint_at = None;
        for signal in signals {
            match signal {
                Signal::Moved(position) => {
                    if self.waypoint_moved(level, id, position) {
                        updated_waypoint_at = Some(position);
                    }
                }
                Signal::Pushed(target, impulse) => self.push_member(level, target, impulse),
                Signal::ToTrackers(packet) => self.send_to_trackers(level, id, packet),
                Signal::ToOthers(packets) => self.broadcast_from(id, &packets),
                Signal::Roommates(packet) => self.announce_to_roommates(id, level, &packet),
                Signal::Stepped(step) => self.play_footstep(level, &step, PLAYERS, Some(id)),
                Signal::Bounced(step) => self.play_footstep(level, &step, BLOCKS, None),
                Signal::Transmitting(true) => {
                    self.with_waypoints(level, Lens::Current, |waypoints, lookout| {
                        waypoints.track_waypoint(lookout, Transmitter::Player(id));
                    });
                }
                Signal::Transmitting(false) => {
                    self.with_waypoints(level, Lens::Current, |waypoints, lookout| {
                        waypoints.untrack_waypoint(lookout, Transmitter::Player(id));
                    });
                }
                Signal::Receiving(true) => {
                    self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.add_player(lookout, id));
                }
                Signal::Nearby { position, range, packet } => self.send_nearby(level, id, position, range, &packet),
                Signal::DropResources(drop) => self.drop_resources(level, *drop),
                Signal::Beacon(event) => self.beacon_event(level, event),
                Signal::Crafted(crafted) => self.crafter_crafted(level, crafted),
                Signal::Fall(fall) => self.spawn_fall(level, &fall),
                Signal::Primed(primed) => self.spawn_primed(level, &primed),
                Signal::Dispense(request) => self.dispense_from(level, *request),
                Signal::Explode(explosion) => self.explode(level, *explosion),
                Signal::Drop(drop) => self.spawn_block_drop(level, drop),
                Signal::WakeUp { forceful, risen } => self.end_sleep(id, forceful, risen),
                Signal::RidingJump(amount) => self.start_riding_jump(level, id, amount),
                Signal::LeftVehicle(vehicle) => self.left_vehicle(level, id, vehicle),
                Signal::OpenVehicleInventory => self.open_vehicle_inventory(level, id),
                Signal::Experience(experience) => self.pop_recipe_experience(level, experience.position, experience.count, experience.experience),
                Signal::Global { kind, pos, data } => self.global_level_event(level, kind, pos, data),
                Signal::Own(packet) => {
                    if let Some(peer) = self.peers.get(&id) {
                        send(&peer.commands, packet);
                    }
                }
                Signal::Receiving(false) => {
                    self.with_waypoints(level, Lens::Current, |waypoints, lookout| {
                        waypoints.remove_player(lookout, id);
                    });
                }
                Signal::Announce(broadcast) => self.announce(id, std::slice::from_ref(&broadcast)),
                Signal::DeathMessage(chat, hearers) => self.send_death_message(id, &chat, &hearers),
                Signal::Killed(kill, packets) => self.credit_kill(id, &kill, packets),
                Signal::Spawned(entity, seen) => self.spawn_entity_seen(level, *entity, seen.then_some(id)),
                Signal::Launched(entity, seen, item) => {
                    let projectile = entity.id;
                    self.spawn_entity_seen(level, *entity, seen.then_some(id));
                    self.projectile_spawned(level, projectile, &item);
                }
                Signal::Respawned(respawn) => self.respawn_from_shoulder(level, *respawn),
                Signal::DeathHooks(dying) => self.run_player_death_hooks(id, level, *dying),
                Signal::Infested(launches) => {
                    for (center, motion) in launches {
                        self.spawn_infested_silverfish(level, center, motion);
                    }
                }
                Signal::Hatched(hatching) => self.place_hatched(level, *hatching),
                Signal::UsedAfterSpawn(item) => {
                    let mut others = Vec::new();
                    self.with_arena(id, &mut others, |player, arena| player.award_item_used_in(item, arena));
                    self.broadcast_from(id, &others);
                }
                Signal::DeathOrbs(orbs) => self.award_death_orbs(level, id, *orbs),
                Signal::Thrown(drop) => {
                    let thrown = Dropped::Thrown {
                        delta: drop.delta,
                        from_hand: drop.from_hand,
                    };
                    self.drop_from_player(id, drop.stack, thrown);
                }
                Signal::Particles { position, packet } => self.send_particles(level, id, position, &packet),
                Signal::Removed => self.remove_dead(id),
                Signal::GameEvent(event, position, context) => {
                    self.shared.world.levels[level].game_event(event, position, context);
                    self.deliver_posted(level);
                    if context.dying.is_some() {
                        self.send_level_events(level);
                    }
                }
                Signal::SpinAttack(strike) => self.spin_attack(id, &strike),
                Signal::ShieldSound(sound) => self.play_shield_sound(level, &sound),
                Signal::BlockedMob(attacker) => self.mob_blocked(level, attacker, id),
                Signal::Struck(hurt, blocked_stat) => self.struck(id, &hurt, blocked_stat),
                Signal::HurtByPlayer(player, hurt) => self.hurt_by_player(player, &hurt, crate::game::commands::Target::Player(id)),
                Signal::Stab => self.stab(id),
                Signal::Enchanted(effect, enchantment_level, slot) => self.run_located_effect(level, Member::Player(id), (effect, enchantment_level), slot),
                Signal::Shriek(pos, player) => self.try_shriek(level, pos, player),
                Signal::Trample(trampled) => self.trample_farmland(level, trampled),
                Signal::CrackEgg(pos, broken) => {
                    let state = broken.unwrap_or_else(|| self.shared.world.levels[level].block(pos));
                    self.crack_turtle_egg(level, pos, state);
                }
                Signal::MeltBrokenIce(pos, melted) => {
                    self.shared.world.levels[level].melt_broken_ice(pos, melted);
                    self.send_level_events(level);
                }
                Signal::Respond(pos, state, warning) => self.shrieker_respond(level, pos, state, warning),
                Signal::AvoidVibration(player) => self.avoided_vibration(player),
                Signal::Posted(posted) => self.post_to_entities(level, &posted),
                Signal::DropLeashes => self.drop_player_leashes(id),
                Signal::CatalystKill(kill) => self.killed_near_catalyst(kill),
                Signal::Geyser(geyser) => self.geyser(level, geyser),
                Signal::Bell(call) => self.bell_call(level, call),
                Signal::PushUp(grown) => self.push_entities_up(level, &grown),
                Signal::Template(template) => self.template_effect(level, *template),
                Signal::Infest(pos) => self.spawn_infestation(level, pos),
                Signal::BlockExperience(pos, amount) => self.pop_block_experience(level, pos, amount),
                Signal::Hatch(hatchling) => self.spawn_hatchling(level, &hatchling),
                Signal::PortalSpawn(pos) => self.spawn_from_portal(level, pos),
                Signal::Golem(golem) => self.spawn_built_golem(level, &golem),
                Signal::ReleaseGolem(released) => self.release_statue_golem(level, *released),
                Signal::WitherRose(position) => self.create_wither_rose(level, position),
                Signal::ReleaseHive(release) => unspawned_bees = self.release_bees(level, *release),
                Signal::AngerBees(pos) => self.anger_nearby_bees(level, pos),
                Signal::AngerPiglins(only_if_seen) => self.anger_nearby_piglins(id, only_if_seen),
                Signal::Protector(removal) => self.remove_protector(level, removal, None),
                Signal::NestDestroyed(nest) => {
                    let (state, tool, left, released) = *nest;
                    let unspawned = if released { std::mem::take(&mut unspawned_bees) } else { 0 };
                    let bees = left + unspawned as i32;
                    self.player_suffers(id, |player, arena| player.trigger_bee_nest_destroyed(state, &tool, bees, arena));
                }
                Signal::PufferTouch(puffer, at) => self.touched_at(id, at, |game| game.puffer_touch_player(level, puffer, id)),
                Signal::CubeTouch(cube, at) => self.touched_at(id, at, |game| game.cube_touch_player(level, cube, id)),
                Signal::SulfurPush(cube, at) => self.touched_at(id, at, |game| game.sulfur_push_player(level, cube, id)),
                Signal::ForgiveDead(block) => self.forgive_dead_player(level, id, block),
                Signal::ThrownPickup(picked) => self.thrown_pickup_by_player(id, &picked.0, picked.1),
                Signal::RaidOmen { origin, amplifier, packets } => self.create_or_extend_raid(id, (origin, amplifier), packets),
            }
        }
        self.spawn_block_drops(level);
        updated_waypoint_at
    }

    fn touched_at(&mut self, id: ConnectionId, position: [f64; 3], touch: impl FnOnce(&mut Game)) {
        let Some(snapped) = self.player_mut(id).map(|player| player.place_for_touch(position)) else {
            return;
        };
        touch(self);
        if let Some(player) = self.player_mut(id) {
            player.place_for_touch(snapped);
        }
    }

    pub(in crate::game) fn receive_waypoints_at(&mut self, id: ConnectionId, level: usize, position: [f64; 3]) {
        let receiving = self.player(id).is_some_and(|player| player.receive_range() > 0.0);
        if receiving {
            self.with_waypoints(level, Lens::Moved(id, position), |waypoints, lookout| waypoints.update_player(lookout, id));
        }
    }

    pub(in crate::game) fn transmit_created(&mut self, id: ConnectionId, level: usize) {
        let transmitting = self.player(id).is_some_and(|player| player.transmit_range() > 0.0);
        if transmitting {
            self.with_waypoints(level, Lens::Current, |waypoints, lookout| waypoints.track_waypoint(lookout, Transmitter::Player(id)));
        }
    }

    pub(in crate::game) fn flush_leaver_moves(&mut self, id: ConnectionId, player: &mut PlayListener) {
        let moved = player.take_signals().into_iter().any(|signal| matches!(signal, Signal::Moved(_)));
        let leaver = player.leaver(&self.scoreboard, &self.shared.settings.tracking.waypoint_style);
        if moved && leaver.source.transmit_range > 0.0 {
            self.with_waypoints(player.level_index(), Lens::Leaving(Transmitter::Player(id), leaver), |waypoints, lookout| {
                waypoints.update_waypoint(lookout, Transmitter::Player(id));
            });
        }
    }

    fn waypoint_moved(&mut self, level: usize, id: ConnectionId, position: [f64; 3]) -> bool {
        let Some((transmit_range, receive_range)) = self.player(id).map(|player| (player.transmit_range(), player.receive_range())) else {
            return false;
        };
        if transmit_range <= 0.0 && receive_range <= 0.0 {
            return false;
        }
        self.with_waypoints(level, Lens::Moved(id, position), |waypoints, lookout| {
            if transmit_range > 0.0 {
                waypoints.update_waypoint(lookout, Transmitter::Player(id));
            }
            if receive_range > 0.0 {
                waypoints.update_player(lookout, id);
            }
        });
        receive_range > 0.0
    }

    fn send_particles(&self, level: usize, origin: ConnectionId, position: [f64; 3], packet: &[u8]) {
        for viewer in self.level_players(level) {
            if viewer == origin {
                continue;
            }
            if let Some(player) = self.player(viewer)
                && player.block_center_within(position, PARTICLE_RANGE)
            {
                send(&self.peers[&viewer].commands, packet.to_vec());
            }
        }
    }

    fn send_to_trackers(&self, level: usize, id: ConnectionId, packet: Vec<u8>) {
        let Some(player) = self.player(id) else {
            return;
        };
        let Some(tracked) = self.sights[level].entities.get(&player.entity_id()) else {
            return;
        };
        let packet = crate::messages::SharedPacket::new(packet);
        for viewer in &tracked.seen_by {
            send_shared(&self.peers, *viewer, &packet);
        }
    }

    pub(super) fn with_waypoints(&mut self, level: usize, lens: Lens, act: impl FnOnce(&mut Waypoints, &Lookout)) {
        let Game {
            sights,
            peers,
            scoreboard,
            shared,
            entities,
            ..
        } = self;
        let style = &shared.settings.tracking.waypoint_style;
        let source = |waypoint: Transmitter| -> Option<WaypointSource> {
            if let Lens::Leaving(leaving, leaver) = &lens
                && *leaving == waypoint
            {
                return Some(leaver.source.clone());
            }
            let id = match waypoint {
                Transmitter::Player(id) => id,
                Transmitter::Entity(id) => return entity_source(&entities[transmitter_level(entities, level, id)], id, peers),
            };
            let mut source = player_of(peers, id)?.waypoint_source();
            if let Lens::Moved(mover, position) = &lens
                && *mover == id
            {
                source.position = *position;
            }
            Some(source)
        };
        let receiver = |id: ConnectionId| -> Option<WaypointReceiver> {
            if let Lens::Leaving(Transmitter::Player(leaving), leaver) = &lens
                && *leaving == id
            {
                return leaver.receiver;
            }
            let mut receiver = player_of(peers, id)?.waypoint_receiver();
            if let Lens::Moved(mover, position) = &lens
                && *mover == id
            {
                receiver.position = *position;
            }
            Some(receiver)
        };
        let emblem = |waypoint: Transmitter| -> Option<Emblem> {
            if let Lens::Leaving(leaving, leaver) = &lens
                && *leaving == waypoint
            {
                return Some(leaver.emblem.clone());
            }
            match waypoint {
                Transmitter::Player(id) => Some(player_of(peers, id)?.emblem(scoreboard, style)),
                Transmitter::Entity(id) => entity_emblem(&entities[transmitter_level(entities, level, id)], id, (scoreboard, &shared.world.loot.scores), style),
            }
        };
        let with_tick = shared.host.is_none() && shared.tick_rate.nanos_per_tick() <= LONGEST_SHARED_FLUSH;
        let deliver = |id: ConnectionId, packet: Vec<u8>| {
            if let Some(peer) = peers.get(&id) {
                if with_tick {
                    peer.commands.send_with_tick(Command::Send(packet));
                } else {
                    send(&peer.commands, packet);
                }
            }
        };
        let lookout = Lookout {
            source: &source,
            receiver: &receiver,
            emblem: &emblem,
            send: &deliver,
            tuning: &shared.settings.tracking,
            locator_bar: shared.world.rules.boolean(LOCATOR_BAR),
        };
        act(&mut sights[level].waypoints, &lookout);
    }
}
