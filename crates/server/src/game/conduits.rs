use calcite_data::damage_type_ids::MAGIC;
use calcite_data::entity_is;
use calcite_protocol::play::Sound;
use calcite_random::RandomSource;

use super::Game;
use super::entities::{Behavior, Member};
use super::play::{DamageSource, EffectInstance, effect_id};
use super::sounds::{self, PlacedSound};
use crate::physics::Aabb;
use crate::world::blocks::{Pos, sound_event};
use crate::world::conduit::ConduitPulse;

const CONDUIT_POWER: &str = "minecraft:conduit_power";
const POWER_TICKS: i32 = 260;
const HUNT_RANGE: f64 = 8.0;
const ATTACK_DAMAGE: f32 = 4.0;
const ATTACK_SOUND: &str = "minecraft:block.conduit.attack.target";
const ENEMY: &str = "Enemy";

fn closer_than(from: Pos, to: Pos, range: f64) -> bool {
    let distance: i64 = (0..3).map(|axis| i64::from(from[axis] - to[axis]).pow(2)).sum();
    (distance as f64) < range * range
}

fn block_of(position: [f64; 3]) -> Pos {
    position.map(|axis| axis.floor() as i32)
}

impl Game {
    pub(in crate::game) fn conduit_pulse(&mut self, level: usize, pulse: &ConduitPulse) {
        self.give_conduit_power(level, pulse);
        self.hunt_with_conduit(level, pulse);
    }

    fn give_conduit_power(&mut self, level: usize, pulse: &ConduitPulse) {
        let Some(effect) = effect_id(CONDUIT_POWER) else {
            return;
        };
        let range = f64::from(pulse.range);
        let [x, y, z] = pulse.pos.map(f64::from);
        let height = f64::from(self.shared.world.levels[level].dimension_type.height);
        let area = Aabb { min: [x - range, y - range, z - range], max: [x + 1.0 + range, y + 1.0 + range + height, z + 1.0 + range] };
        for member in self.entities[level].members_near(&area) {
            let Member::Player(connection) = member else {
                continue;
            };
            let powered = self.player(connection).is_some_and(|player| {
                !player.is_spectator()
                    && player.bounding_box(&self.shared).intersects(&area)
                    && closer_than(pulse.pos, block_of(player.position()), range)
                    && player.in_water_or_rain(&self.shared)
            });
            if powered {
                self.add_member_effect(level, member, EffectInstance::new(effect, POWER_TICKS, 0, true, true), None);
            }
        }
    }

    fn hunt_with_conduit(&mut self, level: usize, pulse: &ConduitPulse) {
        let target = match pulse.target {
            _ if !pulse.hunting => None,
            None => self.new_conduit_target(level, pulse.pos).map(|id| (level, Member::Entity(id))),
            Some(uuid) => self.living_in_any_dimension(uuid).filter(|&(home, member)| {
                self.conduit_target_alive(home, member)
                    && self.member_position(home, member).is_some_and(|position| closer_than(pulse.pos, block_of(position), HUNT_RANGE))
            }),
        };
        if let Some((home, member)) = target
            && let Some(position) = self.member_position(home, member)
        {
            self.play_attack_sound(level, position);
            self.hurt_member(home, member, &DamageSource::of(MAGIC.get()), ATTACK_DAMAGE);
        }
        let uuid = target.and_then(|(home, member)| self.member_uuid(home, member));
        self.shared.world.levels[level].set_conduit_target(pulse.pos, uuid);
    }

    fn play_attack_sound(&self, level: usize, position: [f64; 3]) {
        let seed = self.shared.world.levels[level].sound_seeds.borrow_mut().next_long();
        let sound = Sound { source: sounds::BLOCKS, position, volume: 1.0, pitch: 1.0, seed };
        let (packet, range) = sounds::event_packet(sound_event(ATTACK_SOUND).into(), &sound);
        self.send_sound(&PlacedSound { level, position, volume: 1.0, range, packet }, None);
    }

    fn living_in_any_dimension(&self, uuid: u128) -> Option<(usize, Member)> {
        if let Some(connection) = self.player_by_uuid(uuid) {
            let home = self.player(connection)?.level_index();
            return Some((home, Member::Player(connection)));
        }
        (0..self.entities.len()).find_map(|home| {
            let id = self.entities[home].entity_with_uuid(uuid)?;
            let living = matches!(self.entities[home].get(id)?.behavior, Behavior::Mob(_));
            living.then_some((home, Member::Entity(id)))
        })
    }

    fn conduit_target_alive(&self, home: usize, member: Member) -> bool {
        match member {
            Member::Player(connection) => self.player(connection).is_some_and(|player| player.alive()),
            Member::Entity(id) => self.entities[home].get(id).is_some_and(|entity| entity.is_alive()),
        }
    }

    fn new_conduit_target(&mut self, level: usize, pos: Pos) -> Option<i32> {
        let [x, y, z] = pos.map(f64::from);
        let area = Aabb { min: [x - HUNT_RANGE, y - HUNT_RANGE, z - HUNT_RANGE], max: [x + 1.0 + HUNT_RANGE, y + 1.0 + HUNT_RANGE, z + 1.0 + HUNT_RANGE] };
        let candidates: Vec<i32> = self.entities[level]
            .members_near(&area)
            .into_iter()
            .filter_map(|member| match member {
                Member::Entity(id) => Some(id),
                Member::Player(_) => None,
            })
            .filter(|&id| {
                self.entities[level].get(id).is_some_and(|entity| {
                    matches!(entity.behavior, Behavior::Mob(_))
                        && entity.bounding_box().intersects(&area)
                        && entity_is(entity.kind, ENEMY)
                        && self.mob_in_water_or_rain(level, id)
                })
            })
            .collect();
        if candidates.is_empty() {
            return None;
        }
        let index = self.shared.world.levels[level].random.next_int_bounded(candidates.len() as i32);
        Some(candidates[index as usize])
    }

    fn mob_in_water_or_rain(&self, level: usize, id: i32) -> bool {
        let Some(entity) = self.entities[level].get(id) else {
            return false;
        };
        let place = &self.shared.world.levels[level];
        let block = block_of(entity.body.position);
        let top = entity.bounding_box().max[1].floor() as i32;
        entity.in_water() || place.is_raining_at(block) || place.is_raining_at([block[0], top, block[2]])
    }
}
