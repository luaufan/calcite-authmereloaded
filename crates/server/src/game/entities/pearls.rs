use calcite_data::damage_type_ids::ENDER_PEARL;
use calcite_data::game_rule_ids::{ENDER_PEARLS_VANISH_ON_DEATH, SPAWN_MOBS, SPAWN_MONSTERS};
use calcite_data::entity_type_id;
use calcite_random::RandomSource;

use super::entity::{Behavior, Entity};
use super::members::Member;
use super::mob::dead_or_dying;
use super::projectile::{PEARL_TICKET_RADIUS, Throwable, pearl_ticket_due};
use super::load_codecs::identifier_of;
use super::{create_entity, load_tree_reporting, read_kind};
use crate::game::value_input::Input;
use crate::log;
use calcite_nbt::{Compound, Tag};
use crate::game::play::body::Footstep;
use crate::game::play::{DamageSource, Relatives, chunk_of};
use crate::game::sounds::{PLAYERS, sound_id};
use crate::game::{Game, Listener};
use crate::messages::ConnectionId;
use crate::world::chunk_map::{KINDS, RULES};

const PEACEFUL: u8 = 0;
const ENDERMITE: &str = "minecraft:endermite";
const ENDERMITE_CHANCE: f32 = 0.05;
const LANDING_DAMAGE: f32 = 5.0;
const TELEPORT_SOUND: &str = "minecraft:entity.player.teleport";

pub(super) fn is_pearl(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Projectile(projectile) if projectile.throwable == Throwable::EnderPearl)
}

pub(super) fn pearl_owner(entity: &Entity) -> Option<u128> {
    match &entity.behavior {
        Behavior::Projectile(projectile) if is_pearl(entity) => projectile.owner,
        _ => None,
    }
}

impl Game {
    fn player_with_uuid(&self, uuid: u128) -> Option<ConnectionId> {
        self.in_game().find(|(_, player)| player.uuid() == uuid).map(|(connection, _)| connection)
    }

    pub(in crate::game) fn pearl_owner_entered(&mut self, level: usize, pearl: i32, state: calcite_data::BlockState) {
        let Some(connection) = self.entities[level].get(pearl).and_then(pearl_owner).and_then(|owner| self.player_with_uuid(owner)) else {
            return;
        };
        self.player_suffers(connection, |player, arena| player.trigger_enter_block(state, arena));
    }

    pub(super) fn pearl_owner_uncredited(&self, entity: &Entity) -> bool {
        pearl_owner(entity).and_then(|owner| self.player_with_uuid(owner)).and_then(|connection| self.player(connection)).is_some_and(|player| !player.seen_credits())
    }

    pub(super) fn pearl_vanishes(&self, entity: &Entity) -> bool {
        let Some(owner) = pearl_owner(entity) else {
            return false;
        };
        let dead = self.player_with_uuid(owner).and_then(|connection| self.player(connection)).is_some_and(|player| !player.is_alive());
        dead && self.shared.world.rules.boolean(ENDER_PEARLS_VANISH_ON_DEATH)
    }

    pub(super) fn keep_pearl_loaded(&mut self, level: usize, id: i32, before: [f64; 3]) {
        let Some(owner) = self.entities[level].get(id).filter(|entity| !entity.removed).and_then(pearl_owner) else {
            return;
        };
        let owned = self.player_with_uuid(owner).is_some();
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        if !pearl_ticket_due(entity, before) || !owned {
            return;
        }
        let chunk = chunk_of(entity.body.position);
        if let Behavior::Projectile(projectile) = &mut entity.behavior {
            projectile.ticket_timer = RULES.ticket_type(KINDS.ender_pearl).timeout - 1;
        }
        self.shared.world.levels[level].empty_time = 0;
        self.shared.world.levels[level].chunk_map.add_ticket_with_radius(chunk, KINDS.ender_pearl, PEARL_TICKET_RADIUS);
    }

    pub(in crate::game) fn teleport_pearl_owner(&mut self, level: usize, pearl: i32, to: [f64; 3]) {
        let Some((owner, portal_cooldown)) = self.entities[level].get(pearl).filter(|entity| !entity.removed).and_then(|entity| Some((pearl_owner(entity)?, entity.portal_cooldown > 0))) else {
            return;
        };
        if let Some(connection) = self.player_with_uuid(owner) {
            self.teleport_pearl_player(level, pearl, connection, (to, portal_cooldown));
            return;
        }
        let Some(id) = self.entities[level].entity_with_uuid(owner) else {
            return;
        };
        let Some(entity) = self.entities[level].get(id).filter(|entity| !entity.removed && !matches!(entity.behavior, Behavior::Mob(_) if dead_or_dying(entity))) else {
            return;
        };
        let rotation = entity.body.rotation;
        self.teleport_entity(level, id, to, rotation, Relatives::NONE);
        if let Some(entity) = self.entities[level].get_mut(id) {
            entity.body.reset_fall();
            if let Behavior::Mob(mob) = &mut entity.behavior {
                mob.living.reset_impulse();
            }
        }
        self.play_teleport_sound(level, to);
    }

    fn teleport_pearl_player(&mut self, level: usize, pearl: i32, connection: ConnectionId, (to, portal_cooldown): ([f64; 3], bool)) {
        let Some(player) = self.player(connection).filter(|player| player.is_alive() && (player.level_index() != level || !player.is_sleeping())) else {
            return;
        };
        let across = player.level_index() != level;
        let (position, rotation) = (player.position(), player.rotation());
        let roll = self.entities[level].get_mut(pearl).map_or(1.0, |entity| entity.random.next_float());
        let rules = &self.shared.world.rules;
        if roll < ENDERMITE_CHANCE && rules.boolean(SPAWN_MOBS) && rules.boolean(SPAWN_MONSTERS) && self.shared.difficulty() != PEACEFUL {
            self.spawn_endermite(level, position, rotation);
        }
        if across {
            self.cross_with_pearl(connection, level, to, portal_cooldown);
        } else {
            self.remove_player_vehicle(connection);
            let shared = &self.shared;
            if let Some(peer) = self.peers.get_mut(&connection)
                && let Listener::Play(player) = &mut peer.listener
            {
                player.land_from_pearl(shared, &peer.commands, to, portal_cooldown);
            }
        }
        self.hurt_member(level, Member::Player(connection), &DamageSource::of(ENDER_PEARL.get()), LANDING_DAMAGE);
        self.play_teleport_sound(level, to);
    }

    fn cross_with_pearl(&mut self, connection: ConnectionId, level: usize, to: [f64; 3], portal_cooldown: bool) {
        let Some(transition) = self.player_mut(connection).map(|player| {
            player.pearl_portal_cooldown(portal_cooldown);
            player.command_transition(level, to, player.rotation(), Relatives::ROTATION)
        }) else {
            return;
        };
        self.change_player_dimension(connection, &transition, None);
        if let Some(player) = self.player_mut(connection) {
            player.reset_fall_distance();
            player.reset_impulse();
        }
    }

    fn spawn_endermite(&mut self, level: usize, position: [f64; 3], rotation: [f32; 2]) {
        let Some(mut endermite) = entity_type_id(ENDERMITE).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        endermite.snap_to(position);
        endermite.body.rotation = rotation;
        self.spawn_entity(level, endermite);
    }

    fn play_teleport_sound(&self, level: usize, position: [f64; 3]) {
        let sound = Footstep { sound: sound_id(TELEPORT_SOUND).into(), volume: 1.0, pitch: 1.0, position };
        self.play_footstep(level, &sound, PLAYERS, None);
    }
}

const DIMENSION_KEY: &str = "ender_pearl_dimension";
const PEARLS_KEY: &str = "ender_pearls";

fn dimension_key(dimension: &str) -> String {
    format!("ResourceKey[minecraft:dimension / {dimension}]")
}

impl Game {
    fn pearls_of(&self, owner: u128) -> Vec<(usize, i32)> {
        let owned = |entity: &&Entity| !entity.removed && pearl_owner(entity) == Some(owner);
        self.entities.iter().enumerate().flat_map(|(level, store)| store.all().filter(owned).map(move |entity| (level, entity.id))).collect()
    }

    pub(in crate::game) fn saved_pearls(&self, owner: u128) -> Vec<Compound> {
        self.pearls_of(owner)
            .into_iter()
            .filter_map(|(level, id)| {
                let mut tag = self.entities[level].get(id)?.save_alone()?;
                tag.insert(DIMENSION_KEY.to_owned(), Tag::String(self.shared.world.levels[level].name.clone()));
                Some(tag)
            })
            .collect()
    }

    pub(in crate::game) fn unload_pearls_of(&mut self, owner: u128) {
        for (level, id) in self.pearls_of(owner) {
            self.discard_entity(level, id);
        }
    }

    pub(in crate::game) fn load_pearls(&mut self, saved: &mut Input) {
        saved.each_child(PEARLS_KEY, |pearl, _| self.load_pearl(pearl));
    }

    fn load_pearl(&mut self, input: &mut Input) {
        let Some(dimension) = input.read(DIMENSION_KEY, identifier_of) else {
            return;
        };
        let Some(level) = self.shared.world.level_index(&dimension) else {
            log::warn(&format!("Trying to load ender pearl without level ({}) being loaded, skipping", dimension_key(&dimension)));
            return;
        };
        let difficulty = self.shared.difficulty();
        let shared = &mut self.shared;
        let tree = read_kind(input).and_then(|kind| load_tree_reporting(kind, input.tag, (None, &mut *shared), input.problems, Some(difficulty)));
        let Some(tree) = tree.filter(|tree| !self.entities[level].has_uuid(tree[0].uuid)) else {
            log::warn(&format!("Failed to spawn player ender pearl in level ({}), skipping", dimension_key(&dimension)));
            return;
        };
        let chunk = chunk_of(tree[0].body.position);
        self.add_loaded_trees(level, tree);
        self.shared.world.levels[level].chunk_map.add_ticket_with_radius(chunk, KINDS.ender_pearl, PEARL_TICKET_RADIUS);
    }
}
