use calcite_data::{BlastInteraction, Blasting, Disk, GameEvent, ParticleSpawn, damage_type_id};
use calcite_java::mth::floor;
use calcite_java::uuid::uuid_to_string;
use calcite_random::RandomSource;

use super::Game;
use super::commands::{CommandSource, FUNCTION_LEVEL, Target, in_spawnable_bounds};
use super::enchanted_effects::Subject;
use super::enchanted_particle::particle_bytes;
use super::explosion::{Explosion, Interaction, Shaped, Source as BlastSource};
use crate::world::explosion::Calculator;
use super::entities::mob::{DiskPlacement, SpawnReason};
use super::entities::{Behavior, Member, vibration_source};
use super::spawn_eggs::{can_spawn, snapped};
use super::play::enchanted_particles;
use crate::log;
use crate::world::blocks::UPDATE_ALL;
use crate::world::game_events::{Context, Source};

const CENTER: f64 = 0.5;

fn interaction(kind: BlastInteraction) -> Interaction {
    match kind {
        BlastInteraction::Keep => Interaction::Inert,
        BlastInteraction::Block => Interaction::Block,
        BlastInteraction::Mob => Interaction::Mob,
        BlastInteraction::Tnt => Interaction::Tnt,
        BlastInteraction::Trigger => Interaction::Trigger,
    }
}

type BlockProperties = (&'static [(&'static str, &'static str)], [i32; 3], Option<&'static str>);

impl Game {
    pub(super) fn vibration_source_of(&self, level: usize, member: Member) -> Option<Source> {
        match member {
            Member::Player(connection) => self.player(connection).map(|player| player.vibration_source()),
            Member::Entity(id) => self.entities[level].get(id).map(|entity| self.online_source(vibration_source(entity))),
        }
    }

    pub(super) fn summon_at(&mut self, level: usize, kinds: &[u32], position: [f64; 3], (cause, team): (Option<u128>, Option<String>)) {
        let pos = position.map(floor);
        if !in_spawnable_bounds(pos) || kinds.is_empty() {
            return;
        }
        let random = &mut self.shared.world.levels[level].random;
        let kind = kinds[random.next_int_bounded(kinds.len() as i32) as usize] as usize;
        if !can_spawn(kind, self.shared.difficulty()) {
            return;
        }
        let id = self.shared.next_entity_id();
        let Some(mut spawned) = snapped(kind, (pos, false, false), (&mut self.shared.world, level, id)) else {
            return;
        };
        let rider = self.finalize_hosted(level, &mut spawned, SpawnReason::Triggered);
        self.play_copper_spawn_sound(level, &spawned);
        if let Behavior::Lightning(bolt) = &mut spawned.behavior {
            bolt.cause = cause;
        }
        let name = uuid_to_string(spawned.uuid);
        self.spawn_sounding(level, spawned, rider);
        if let Some(team) = team {
            let mut packets = Vec::new();
            self.scoreboard.add_to_team(&name, &team, &mut packets);
            self.scoreboard_packets(packets);
        }
        if let Some(entity) = self.entities[level].get_mut(id) {
            entity.snap_to(position);
        }
        self.entities[level].relocate(id);
    }

    pub(super) fn spawn_member_particles(&mut self, level: usize, member: Member, spawn: &ParticleSpawn, at: [f64; 3]) {
        let spawned = match member {
            Member::Entity(id) => self.entities[level].get_mut(id).map(|entity| {
                let size = entity.size();
                enchanted_particles(spawn, (at, [size.width, size.height], entity.body.delta), &mut entity.random)
            }),
            Member::Player(connection) => {
                let shape = self.player(connection).map(|player| (player.dimensions(&self.shared), player.known_movement()));
                shape.and_then(|(size, movement)| self.player_mut(connection).map(|player| enchanted_particles(spawn, (at, [size.width, size.height], movement), player.random())))
            }
        };
        if let Some((position, packet)) = spawned {
            self.send_nearby_packet(level, position, packet);
        }
    }

    pub(super) fn place_member_disk(&mut self, level: usize, member: Member, (disk, enchantment_level): (&'static Disk, i32), position: [f64; 3]) {
        if let Some(source) = self.vibration_source_of(level, member) {
            self.place_disk(level, member, &DiskPlacement { disk, enchantment_level, position, source });
        }
    }

    pub(super) fn run_enchanted_function(&mut self, level: usize, id: &str, target: &Subject, position: [f64; 3]) {
        let Some(function) = self.functions.library.function(id).cloned() else {
            log::error(&format!("Enchantment run_function effect failed for non-existent function {id}"));
            return;
        };
        let entity = Target::of(level, target.member);
        let Some(view) = self.view(entity) else {
            return;
        };
        let server = CommandSource { permission: FUNCTION_LEVEL, silent: true, level, position, rotation: target.rotation, ..CommandSource::console(&self.shared.world) };
        let source = server.with_entity(entity, view, &self.shared);
        self.execute_function(&function, source);
    }

    pub(super) fn explode_enchanted(&mut self, level: usize, (blasting, enchantment_level): (&'static Blasting, i32), target: &Subject, at: [f64; 3]) {
        let user = blasting.attribute_to_user.then(|| self.culprit_of_member(level, target.member)).flatten();
        let source = user.map(|user| BlastSource { id: user.entity_id, kind: user.kind, uuid: user.uuid, name: user.name, position: user.position, in_water: target.in_water, projectile_fire: user.projectile_fire });
        let shaped = Shaped {
            damages: blasting.damage_type.is_some(),
            knockback: blasting.knockback.as_ref().map(|value| value.calculate(enchantment_level)),
            attributed: blasting.attribute_to_user,
            particles: [blasting.small_particle.map(particle_bytes), blasting.large_particle.map(particle_bytes)],
            block_particles: blasting.block_particles.iter().map(|shown| (particle_bytes(shown.particle), shown.scaling, shown.speed, shown.weight)).collect(),
            sound: blasting.sound,
        };
        self.explode(level, Explosion {
            center: std::array::from_fn(|axis| at[axis] + blasting.offset[axis]),
            radius: blasting.radius.calculate(enchantment_level).max(0.0),
            fire: blasting.create_fire,
            interaction: interaction(blasting.interaction),
            calculator: Calculator::Simple { explodes_blocks: blasting.interaction != BlastInteraction::Keep, immune: blasting.immune_blocks },
            owner: source.as_ref().map(|source| source.uuid),
            source,
            silent: blasting.attribute_to_user && target.silent,
            damage: blasting.damage_type.and_then(damage_type_id),
            wind: None,
            shaped: Some(shaped),
        });
    }

    pub(super) fn set_block_properties(&mut self, level: usize, (properties, offset, game_event): BlockProperties, member: Member, at: [f64; 3]) {
        let pos: [i32; 3] = std::array::from_fn(|axis| floor(at[axis]) + offset[axis]);
        let world = &mut self.shared.world.levels[level];
        let state = world.block(pos);
        let modified = properties.iter().fold(state, |state, (property, value)| state.with_named(property, value).unwrap_or(state));
        if state == modified || !world.set_block(pos, modified, UPDATE_ALL) {
            return;
        }
        if let (Some(event), Some(source)) = (game_event, self.vibration_source_of(level, member)) {
            let center = pos.map(|axis| f64::from(axis) + CENTER);
            self.shared.world.levels[level].game_event(GameEvent::named(event), center, Context::of(Some(source), None));
        }
        self.send_level_events(level);
    }
}
