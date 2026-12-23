use calcite_data::game_rule_ids::GLOBAL_SOUND_EVENTS;
use calcite_data::registry;
use calcite_protocol::play::{self, Particles, SimpleParticles, Sound};
use calcite_protocol::write_varint;

use super::play::{FORCED_PARTICLE_RANGE, PARTICLE_RANGE, pack_block_position};
use super::sounds::range;
use super::{Game, send};
use crate::world::block_events::{BlockEvent, SoundName};
use crate::world::eyeblossom::TrailParticle;
use crate::world::interaction::{Destination, Effect, ParticleEffect, SOUND_SOURCE_BLOCKS, VibrationParticle};
use crate::messages::ConnectionId;
use crate::world::{BlockTickPause, Level};
use crate::world::blocks::{ChunkChanges, Pos, section_block};

const LEVEL_EVENT_RANGE: f64 = 64.0;
const POSITION_SOURCE_TYPES: &str = "minecraft:position_source_type";
const VIBRATION: &str = "minecraft:vibration";
const TRAIL: &str = "minecraft:trail";
const BLOCK_SOURCE: &str = "minecraft:block";
const ENTITY_SOURCE: &str = "minecraft:entity";
const GLOBAL_EVENT_RANGE: f64 = 32.0;
const NORMALIZE_EPSILON: f32 = 1.0E-5;
const BLOCK_EVENT_RANGE: f64 = 64.0;
const SOUND_SOURCE_RECORDS: i32 = 2;

impl Game {
    pub(super) fn broadcast_block_changes(&mut self, level: usize) {
        let changes = self.shared.world.levels[level].blocks.take_changes();
        for chunk in &changes {
            let players: Vec<ConnectionId> = self
                .in_game()
                .filter(|(_, player)| player.level_index() == level && player.tracks_chunk(chunk.chunk))
                .map(|(id, _)| id)
                .collect();
            if players.is_empty() {
                continue;
            }
            for packet in change_packets(&self.shared.world.levels[level], chunk) {
                for id in &players {
                    send(&self.peers[id].commands, packet.clone());
                }
            }
        }
    }

    pub(super) fn tick_block_ticks(&mut self, level: usize) {
        self.update_fire_rules(level);
        self.update_command_rules(level);
        let mut lent = self.lend_container_entities(level);
        let mut pause = self.shared.world.tick_block_ticks(level, self.entities[level].entities_loaded());
        while let Some(paused) = pause {
            let outcome = match paused {
                BlockTickPause::Command(request) => {
                    let outcome = self.run_block_command(level, request);
                    self.prepare_occupants(level);
                    Some(outcome)
                }
                BlockTickPause::Occupants => {
                    self.count_level_occupants(level);
                    None
                }
                BlockTickPause::Effects => {
                    if self.settle_level_effects(level, &mut lent) {
                        self.prepare_occupants(level);
                    }
                    None
                }
            };
            pause = self.shared.world.resume_block_ticks(level, outcome);
        }
        self.return_container_entities(level, lent);
        self.send_level_events(level);
    }

    pub(super) fn tick_fluid_ticks(&mut self, level: usize) {
        self.shared.world.tick_fluid_ticks(level, self.entities[level].entities_loaded());
        self.send_level_events(level);
    }

    pub(super) fn run_block_events(&mut self, level: usize) {
        let events = self.shared.world.run_block_events(level);
        self.recompute_reshaped_paths(level);
        for fired in events {
            self.apply_level_effects(level, fired.effects);
            let BlockEvent { pos, block, b0, b1 } = fired.event;
            if let Some(sound) = fired.sound {
                let position = pos.map(|axis| f64::from(axis) + 0.5);
                let placed = Sound {
                    source: SOUND_SOURCE_RECORDS,
                    position,
                    volume: sound.volume,
                    pitch: sound.pitch,
                    seed: sound.seed,
                };
                let packet = match &sound.event {
                    SoundName::Registered(event) => Some(play::sound(*event as i32, &placed)),
                    SoundName::Direct(name) => play::direct_sound(name, None, &placed).ok(),
                };
                if let Some(packet) = packet {
                    self.broadcast_near(level, position, f64::from(range(sound.volume)), &packet);
                }
            }
            let packet = play::block_event(pack_position(pos), b0, b1, i32::from(block.id()));
            self.broadcast_near(level, pos.map(f64::from), BLOCK_EVENT_RANGE, &packet);
        }
        self.send_level_events(level);
    }

    pub(super) fn tick_block_entities(&mut self, level: usize, runs: bool) {
        self.census_sign_editors(level);
        self.update_block_entity_rules(level);
        let mut lent = self.lend_container_entities(level);
        self.lend_loose_items(level);
        self.run_block_entity_pass(level, runs, &mut lent);
        self.return_loose_items(level);
        self.return_container_entities(level, lent);
        self.send_level_events(level);
    }

    pub(super) fn settle_level_effects(&mut self, level: usize, lent: &mut Vec<i32>) -> bool {
        let effects = self.shared.world.levels[level].release();
        let reaches = effects.iter().any(Effect::reaches_entities);
        let reads_cargo = effects.iter().any(Effect::reads_cargo);
        if reads_cargo {
            self.return_container_entities(level, std::mem::take(lent));
        }
        self.apply_level_effects(level, effects);
        if reads_cargo {
            *lent = self.lend_container_entities(level);
        }
        reaches
    }

    pub(super) fn send_level_events(&mut self, level: usize) {
        let effects = self.shared.world.levels[level].release();
        self.apply_level_effects(level, effects);
    }

    pub(super) fn apply_level_effects(&mut self, level: usize, effects: Vec<Effect>) {
        for effect in effects {
            let (packet, position, range) = match effect {
                Effect::Drop(drop) => {
                    self.spawn_block_drop(level, drop);
                    continue;
                }
                Effect::Protector(removal) => {
                    self.remove_protector(level, removal, None);
                    continue;
                }
                Effect::Beacon(event) => {
                    self.beacon_event(level, event);
                    continue;
                }
                Effect::Crafted(crafted) => {
                    self.crafter_crafted(level, crafted);
                    continue;
                }
                Effect::Fall(fall) => {
                    self.spawn_fall(level, &fall);
                    continue;
                }
                Effect::Primed(primed) => {
                    self.spawn_primed(level, &primed);
                    continue;
                }
                Effect::Dispense(request) => {
                    self.dispense_from(level, *request);
                    continue;
                }
                Effect::Shriek(pos, player) => {
                    self.try_shriek(level, pos, player);
                    continue;
                }
                Effect::Respond(pos, state, warning) => {
                    self.shrieker_respond(level, pos, state, warning);
                    continue;
                }
                Effect::AvoidVibration(player) => {
                    self.avoided_vibration(player);
                    continue;
                }
                Effect::Posted(posted) => {
                    self.post_to_entities(level, &posted);
                    continue;
                }
                Effect::CatalystKill(kill) => {
                    self.killed_near_catalyst(kill);
                    continue;
                }
                Effect::Geyser(geyser) => {
                    self.geyser(level, geyser);
                    continue;
                }
                Effect::Bell(call) => {
                    self.bell_call(level, call);
                    continue;
                }
                Effect::PushUp(grown) => {
                    self.push_entities_up(level, &grown);
                    continue;
                }
                Effect::Template(template) => {
                    self.template_effect(level, *template);
                    continue;
                }
                Effect::Infest(pos) => {
                    self.spawn_infestation(level, pos);
                    continue;
                }
                Effect::BlockExperience(pos, amount) => {
                    self.pop_block_experience(level, pos, amount);
                    continue;
                }
                Effect::Hatch(hatchling) => {
                    self.spawn_hatchling(level, &hatchling);
                    continue;
                }
                Effect::PortalSpawn(pos) => {
                    self.spawn_from_portal(level, pos);
                    continue;
                }
                Effect::Golem(golem) => {
                    self.spawn_built_golem(level, &golem);
                    continue;
                }
                Effect::ReleaseGolem(released) => {
                    self.release_statue_golem(level, *released);
                    continue;
                }
                Effect::ReleaseHive(release) => {
                    self.release_bees(level, *release);
                    continue;
                }
                Effect::AngerBees(pos) => {
                    self.anger_nearby_bees(level, pos);
                    continue;
                }
                Effect::Particle(particle) => {
                    self.send_block_particles(level, particle.position, &particle_packet(&particle));
                    continue;
                }
                Effect::AlternativeParticle(particle) => {
                    self.send_block_particles(level, particle.position, &alternative_particle_packet(&particle));
                    continue;
                }
                Effect::Trail(trail) => {
                    self.send_block_particles(level, trail.position, &trail_packet(&trail));
                    continue;
                }
                Effect::Vibration(vibration) => {
                    let sent = self.send_nearby_packet(level, vibration.position, vibration_packet(&vibration));
                    if vibration.reload && !sent && let Destination::Block(pos) = vibration.destination {
                        self.shared.world.levels[level].keep_reloading_vibration(pos);
                    }
                    continue;
                }
                Effect::Global { kind, pos, data } => {
                    self.global_level_event(level, kind, pos, data);
                    continue;
                }
                Effect::Experience(experience) => {
                    self.pop_recipe_experience(level, experience.position, experience.count, experience.experience);
                    continue;
                }
                Effect::Event { kind, pos, data, .. } => {
                    self.broadcast_level_event(level, kind, pos, data);
                    continue;
                }
                Effect::Sound { event, position, volume, pitch, seed, .. } => {
                    let sound = Sound {
                        source: SOUND_SOURCE_BLOCKS,
                        position,
                        volume,
                        pitch,
                        seed,
                    };
                    let (packet, fixed) = super::sounds::event_packet(event, &sound);
                    (packet, position, f64::from(fixed.unwrap_or_else(|| range(volume))))
                }
            };
            self.broadcast_near(level, position, range, &packet);
        }
    }

    pub(in crate::game) fn broadcast_level_event(&self, level: usize, kind: i32, pos: Pos, data: i32) {
        let [x, y, z] = pos;
        let packet = play::level_event(kind, pack_block_position(x, y, z), data, false);
        self.broadcast_near(level, pos.map(f64::from), LEVEL_EVENT_RANGE, &packet);
    }

    pub(super) fn global_level_event(&self, level: usize, kind: i32, pos: Pos, data: i32) {
        let center = pos.map(|axis| f64::from(axis) + 0.5);
        if !self.shared.world.rules.boolean(GLOBAL_SOUND_EVENTS) {
            self.broadcast_level_event(level, kind, pos, data);
            return;
        }
        for (id, player) in self.in_game() {
            let position = player.position();
            let heard = if player.level_index() != level {
                position
            } else if near(position, center, GLOBAL_EVENT_RANGE) {
                center
            } else {
                let toward: [f64; 3] = std::array::from_fn(|axis| center[axis] - position[axis]);
                let length = toward.iter().map(|axis| axis * axis).sum::<f64>().sqrt();
                let unit = if length < f64::from(NORMALIZE_EPSILON) { [0.0; 3] } else { toward.map(|axis| axis / length) };
                std::array::from_fn(|axis| position[axis] + unit[axis] * GLOBAL_EVENT_RANGE)
            };
            let [x, y, z] = heard.map(|axis| axis.floor() as i32);
            send(&self.peers[&id].commands, play::level_event(kind, pack_block_position(x, y, z), data, true));
        }
    }

    fn send_block_particles(&self, level: usize, position: [f64; 3], packet: &[u8]) {
        for (id, player) in self.in_game() {
            if player.level_index() == level && player.block_center_within(position, PARTICLE_RANGE) {
                send(&self.peers[&id].commands, packet.to_vec());
            }
        }
    }

    pub(super) fn send_forced_particles(&self, level: usize, position: [f64; 3], packet: &[u8]) {
        for (id, player) in self.in_game() {
            if player.level_index() == level && player.block_center_within(position, FORCED_PARTICLE_RANGE) {
                send(&self.peers[&id].commands, packet.to_vec());
            }
        }
    }

    pub(super) fn broadcast_near(&self, level: usize, position: [f64; 3], range: f64, packet: &[u8]) {
        for (id, player) in self.in_game() {
            if self.delisted == Some(id) {
                continue;
            }
            if player.level_index() == level && near(player.position(), position, range) {
                send(&self.peers[&id].commands, packet.to_vec());
            }
        }
    }
}

pub fn particle_packet(particle: &ParticleEffect) -> Vec<u8> {
    let mut kind = Vec::new();
    write_varint(&mut kind, particle.kind);
    play::level_particles(&Particles {
        particle: &kind,
        override_limiter: false,
        position: particle.position,
        spread: particle.spread,
        speed: particle.speed,
        count: particle.count,
        always_show: false,
    })
}

pub fn alternative_particle_packet(particle: &ParticleEffect) -> Vec<u8> {
    play::alternative_particles(&SimpleParticles { particle: particle.kind, position: particle.position, spread: particle.spread, speed: [particle.speed; 3], count: particle.count })
}

pub fn trail_packet(trail: &TrailParticle) -> Vec<u8> {
    shown_trail_packet(trail, false)
}

pub fn shown_trail_packet(trail: &TrailParticle, forced: bool) -> Vec<u8> {
    let mut particle = Vec::new();
    let id = calcite_data::particle_id(TRAIL);
    write_varint(&mut particle, id);
    for axis in trail.target {
        particle.extend_from_slice(&axis.to_be_bytes());
    }
    particle.extend_from_slice(&trail.color.to_be_bytes());
    write_varint(&mut particle, trail.duration);
    play::level_particles(&Particles { particle: &particle, override_limiter: forced, position: trail.position, spread: [0.0; 3], speed: 0.0, count: 1, always_show: forced })
}

pub fn vibration_packet(vibration: &VibrationParticle) -> Vec<u8> {
    let id = |registry_name: &str, name: &str| {
        registry(registry_name).and_then(|entries| entries.id_of(name)).unwrap_or_else(|| panic!("{name} is in {registry_name}")) as i32
    };
    let mut particle = Vec::new();
    write_varint(&mut particle, calcite_data::particle_id(VIBRATION));
    match vibration.destination {
        Destination::Block([x, y, z]) => {
            write_varint(&mut particle, id(POSITION_SOURCE_TYPES, BLOCK_SOURCE));
            particle.extend_from_slice(&pack_block_position(x, y, z).to_be_bytes());
        }
        Destination::Entity { id: entity, y_offset } => {
            write_varint(&mut particle, id(POSITION_SOURCE_TYPES, ENTITY_SOURCE));
            write_varint(&mut particle, entity);
            particle.extend_from_slice(&y_offset.to_be_bytes());
        }
    }
    write_varint(&mut particle, vibration.ticks);
    play::level_particles(&Particles {
        particle: &particle,
        override_limiter: false,
        position: vibration.position,
        spread: [0.0; 3],
        speed: 0.0,
        count: 1,
        always_show: false,
    })
}

fn near(from: [f64; 3], to: [f64; 3], range: f64) -> bool {
    let distance: f64 = from.iter().zip(to).map(|(from, to)| (from - to) * (from - to)).sum();
    distance < range * range
}

fn change_packets(level: &Level, changes: &ChunkChanges) -> Vec<Vec<u8>> {
    let (chunk_x, chunk_z) = changes.chunk;
    let min_section = level.min_y() >> 4;
    let mut packets = Vec::new();
    for (index, section) in changes.sections.iter().enumerate() {
        let Some(section) = section else {
            continue;
        };
        let origin: Pos = [chunk_x, min_section + index as i32, chunk_z];
        let positions: Vec<(i16, Pos)> = section.iter().map(|packed| (packed, section_block(origin, packed))).collect();
        if let [(_, pos)] = positions[..] {
            let state = level.block(pos);
            packets.push(play::block_update(pack_position(pos), i32::from(state.id())));
        } else {
            let blocks: Vec<(i16, i32)> = positions
                .iter()
                .map(|&(packed, pos)| (packed, i32::from(level.block(pos).id())))
                .collect();
            packets.push(play::section_blocks_update(pack_section_position(origin), &blocks));
        }
        for &(_, pos) in &positions {
            if let Some(packet) = block_entity_packet(level, pos) {
                packets.push(packet);
            }
        }
    }
    packets
}

fn block_entity_packet(level: &Level, pos: Pos) -> Option<Vec<u8>> {
    if !level.block(pos).has_block_entity() {
        return None;
    }
    held_entity_packet(level, pos)
}

pub(super) fn held_entity_packet(level: &Level, pos: Pos) -> Option<Vec<u8>> {
    let entity = level.block_entity(pos).filter(|entity| entity.has_update_packet())?;
    Some(play::block_entity_data(pack_position(pos), i32::from(entity.kind), &entity.update_tag()))
}

fn pack_position([x, y, z]: Pos) -> i64 {
    pack_block_position(x, y, z)
}

fn pack_section_position([x, y, z]: Pos) -> i64 {
    ((i64::from(x) & 0x3f_ffff) << 42) | (i64::from(y) & 0xf_ffff) | ((i64::from(z) & 0x3f_ffff) << 20)
}
