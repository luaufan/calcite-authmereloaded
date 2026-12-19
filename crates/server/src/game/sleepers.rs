use crate::outbox::Outbox;
use calcite_data::game_rule_ids::{ADVANCE_TIME, ADVANCE_WEATHER, PLAYERS_SLEEPING_PERCENTAGE, UNIVERSAL_ANGER};
use calcite_data::{RestRule, entity_types};
use calcite_protocol::play;
use calcite_world::GameRules;

use calcite_nbt::Tag;



use super::entities::mob::{VILLAGER, sleeping_pos_of};
use super::play::{PlayListener, rest_area};
use super::text::compound;
use super::{Game, Listener, send};
use crate::messages::ConnectionId;
use crate::physics::Aabb;

const WAKE_UP_FROM_SLEEP: &str = "minecraft:wake_up_from_sleep";
const SKIPPING_NIGHT: &str = "sleep.skipping_night";
const PLAYERS_SLEEPING: &str = "sleep.players_sleeping";
const MAX_PERCENTAGE: i32 = 100;
const PEACEFUL: u8 = 0;

#[derive(Default)]
pub struct SleepStatus {
    active: i32,
    sleeping: i32,
}

impl SleepStatus {
    fn sleepers_needed(&self, percentage: i32) -> i32 {
        ((self.active * percentage) as f32 / 100.0).ceil().max(1.0) as i32
    }

    fn enough_sleeping(&self, percentage: i32) -> bool {
        self.sleeping >= self.sleepers_needed(percentage)
    }

    fn update(&mut self, active: i32, sleeping: i32) -> bool {
        let (old_active, old_sleeping) = (self.active, self.sleeping);
        self.active = active;
        self.sleeping = sleeping;
        (old_sleeping > 0 || sleeping > 0) && (old_active != active || old_sleeping != sleeping)
    }

    fn announcement(&mut self, (active, sleeping): (i32, i32), rules: &GameRules, announces: bool) -> Option<Vec<u8>> {
        if !self.update(active, sleeping) || !can_sleep_through_nights(rules) || !announces {
            return None;
        }
        let percentage = rules.int(PLAYERS_SLEEPING_PERCENTAGE);
        let message = if self.enough_sleeping(percentage) {
            compound(vec![("translate", Tag::String(SKIPPING_NIGHT.to_owned()))])
        } else {
            let arguments = vec![Tag::Int(self.sleeping), Tag::Int(self.sleepers_needed(percentage))];
            compound(vec![("translate", Tag::String(PLAYERS_SLEEPING.to_owned())), ("with", Tag::List(arguments))])
        };
        Some(play::system_chat(&message, true))
    }
}

pub fn can_sleep_through_nights(rules: &GameRules) -> bool {
    rules.int(PLAYERS_SLEEPING_PERCENTAGE) <= MAX_PERCENTAGE
}

pub struct Dormitory<'a> {
    status: &'a mut SleepStatus,
    others_active: i32,
    others_sleeping: i32,
    announces: bool,
}

pub struct Roommates {
    active: i32,
    sleeping: i32,
    announces: bool,
}

impl<'a> Dormitory<'a> {
    pub(super) fn new(status: &'a mut SleepStatus, roommates: Roommates) -> Dormitory<'a> {
        Dormitory {
            status,
            others_active: roommates.active,
            others_sleeping: roommates.sleeping,
            announces: roommates.announces,
        }
    }

    pub fn update(&mut self, commands: &Outbox, sleeping: bool, rules: &GameRules) -> Option<Vec<u8>> {
        let sleepers = self.others_sleeping + i32::from(sleeping);
        let announced = self.status.announcement((self.others_active + 1, sleepers), rules, self.announces);
        if let Some(packet) = &announced {
            send(commands, packet.clone());
        }
        announced
    }
}

impl Game {
    pub(super) fn roommates(&self, id: ConnectionId, level: usize) -> Roommates {
        let mut roommates = Roommates { active: 0, sleeping: 0, announces: self.shared.is_published() };
        for (other, player) in self.in_game() {
            if other != id && player.level_index() == level && !player.is_spectator() {
                roommates.active += 1;
                roommates.sleeping += i32::from(player.is_sleeping());
            }
        }
        roommates
    }

    pub(in crate::game) fn announce_to_roommates(&self, id: ConnectionId, level: usize, packet: &[u8]) {
        for (other, player) in self.in_game() {
            if other != id && player.level_index() == level {
                send(&self.peers[&other].commands, packet.to_vec());
            }
        }
    }

    pub(super) fn rest_blockers(&self, level: usize, pos: [i32; 3], sleeper: Option<u128>) -> Vec<Aabb> {
        let entities = &self.entities[level];
        let area = rest_area(pos).inflate([1.0, 0.0, 1.0]);
        let game_time = self.shared.world.levels[level].game_time();
        let universal_anger = self.shared.world.rules.boolean(UNIVERSAL_ANGER);
        let peaceful = self.shared.world.difficulty == PEACEFUL;
        let blocks = |entity: &super::entities::Entity| match super::entities::mob::zombified_piglin::piglin_of(entity) {
            Some(piglin) => !peaceful && sleeper.is_some_and(|sleeper| piglin.angry_at_player(sleeper, game_time, universal_anger)),
            None => entity_types()[entity.kind].rest == RestRule::Blocks,
        };
        entities
            .search(&area)
            .into_iter()
            .filter_map(|id| entities.get(id))
            .filter(|entity| blocks(entity))
            .map(|entity| entity.bounding_box())
            .collect()
    }

    pub(super) fn bed_villagers(&self, level: usize, pos: [i32; 3]) -> Vec<(i32, Aabb)> {
        let entities = &self.entities[level];
        let area = Aabb::of_block(pos).inflate([1.0, 0.0, 1.0]);
        entities
            .search(&area)
            .into_iter()
            .filter_map(|id| entities.get(id))
            .filter(|entity| entity.definition().name == VILLAGER && sleeping_pos_of(&entity.data).is_some())
            .map(|entity| (entity.id, entity.bounding_box()))
            .collect()
    }

    pub(super) fn kick_out_of_bed(&mut self, level: usize, villager: i32) {
        let mut effects = Vec::new();
        let Some(entity) = self.entities[level].get_mut(villager) else {
            return;
        };
        super::entities::mob_sleep::wake(entity, &self.shared.world, level, &mut effects);
        let position = entity.body.position;
        self.apply_entity_effects(level, villager, position, effects);
    }

    pub(super) fn update_sleepers(&mut self, level: usize) {
        let present: Vec<bool> = self
            .in_game()
            .map(|(_, player)| player)
            .filter(|player| player.level_index() == level && !player.is_spectator())
            .map(PlayListener::is_sleeping)
            .collect();
        let sleeping = present.iter().filter(|&&sleeping| sleeping).count() as i32;
        let Some(packet) = self.sleep_status[level].announcement((present.len() as i32, sleeping), &self.shared.world.rules, self.shared.is_published()) else {
            return;
        };
        for (id, player) in self.in_game() {
            if player.level_index() == level {
                send(&self.peers[&id].commands, packet.clone());
            }
        }
    }

    pub(super) fn skip_night(&mut self, level: usize) {
        let rules = &self.shared.world.rules;
        let percentage = rules.int(PLAYERS_SLEEPING_PERCENTAGE);
        let needed = self.sleep_status[level].sleepers_needed(percentage);
        let deep = self
            .in_game()
            .filter(|(_, player)| player.level_index() == level && player.is_sleeping_long_enough())
            .count() as i32;
        if !self.sleep_status[level].enough_sleeping(percentage) || deep < needed {
            return;
        }
        let clock = self.shared.world.levels[level].dimension_type.default_clock.and_then(|name| self.shared.world.clocks.id_of(name));
        if let Some(clock) = clock.filter(|_| self.shared.world.rules.boolean(ADVANCE_TIME)) {
            self.move_to_time_marker(clock, WAKE_UP_FROM_SLEEP);
        }
        self.wake_up_all(level);
        let world = &mut self.shared.world;
        if world.rules.boolean(ADVANCE_WEATHER) && world.levels[level].weather.is_raining() {
            let clear = world.weather.clear_weather_time();
            world.weather.set(clear, 0, 0, false, false);
        }
    }

    fn wake_up_all(&mut self, level: usize) {
        self.sleep_status[level].sleeping = 0;
        let sleepers: Vec<ConnectionId> = self
            .in_game()
            .filter(|(_, player)| player.level_index() == level && player.is_sleeping())
            .map(|(id, _)| id)
            .collect();
        for id in sleepers {
            if let Some(peer) = self.peers.get_mut(&id)
                && let Listener::Play(player) = &mut peer.listener
            {
                player.stop_sleep_in_bed(false, None, &peer.commands, &mut self.shared);
            }
            self.flush_signals(id);
        }
    }

    pub(super) fn wake_up(&mut self, id: ConnectionId, forceful: bool) {
        self.end_sleep(id, forceful, false);
    }

    pub(super) fn end_sleep(&mut self, id: ConnectionId, forceful: bool, risen: bool) {
        let Some(level) = self.player(id).map(PlayListener::level_index) else {
            return;
        };
        let roommates = self.roommates(id, level);
        let mut dormitory = Dormitory::new(&mut self.sleep_status[level], roommates);
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            player.end_sleep((forceful, risen), Some(&mut dormitory), &peer.commands, &mut self.shared);
        }
        self.flush_signals(id);
    }
}
