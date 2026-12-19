use calcite_data::damage_type_ids::CRAMMING;
use calcite_data::entity_type_id;

use super::PlayListener;
use super::body::Place;
use super::combat::{Arena, DamageSource};
use super::sight::Signal;
use crate::game::Shared;
use crate::game::entities::pushing::{Crowd, Pushee, Receiver, Shoves, crammed, shoves, team_name};
use crate::game::entities::{Entities, Reach};
use crate::game::scoreboard::Scoreboard;

const PLAYER: &str = "minecraft:player";
const CRAMMING_DAMAGE: f32 = 6.0;

impl PlayListener {
    pub fn pushable(&self, shared: &Shared) -> bool {
        let place = Place { world: &shared.world, level: self.level, size: self.dimensions(shared) };
        self.is_alive() && !self.is_spectator() && !self.movement.body.gripping(&place, self.bearing().grip())
    }

    pub fn set_colliders(&mut self, colliders: Vec<crate::physics::Aabb>) {
        self.movement.body.colliders = colliders;
    }

    pub fn push(&mut self, impulse: [f64; 3]) {
        self.movement.body.push(impulse);
    }

    pub fn sync_velocity(&mut self) {
        self.combat.sync_velocity = true;
    }

    pub fn pushee(&self, shared: &Shared, board: &Scoreboard, store: &Entities) -> Pushee {
        let id = self.entity_id();
        let mut pushee = Pushee {
            id,
            kind: entity_type_id(PLAYER).expect("vanilla has players"),
            position: self.position(),
            area: self.bounding_box(shared),
            width: self.dimensions(shared).width,
            root: id,
            no_physics: self.is_spectator(),
            vehicle: false,
            passenger: self.vehicle().is_some(),
            pushable: self.pushable(shared),
            spectator: self.is_spectator(),
            living: true,
            receiver: Receiver::Living { sleeping: self.is_sleeping() },
            team: None,
        };
        self.link_pushee(board, store, &mut pushee);
        pushee
    }

    pub fn link_pushee(&self, board: &Scoreboard, store: &Entities, pushee: &mut Pushee) {
        pushee.root = self.vehicle().map_or(pushee.id, |vehicle| store.root_vehicle(vehicle));
        pushee.team = team_name(board, || self.profile_name().to_owned());
    }

    pub(super) fn push_entities(&mut self, arena: &mut Arena, reach: &mut Reach) {
        let shared = arena.shared;
        if !shared.tick_rate.runs_normally() {
            return;
        }
        let pushed = {
            let board = &*arena.scores.board;
            let crowd = Crowd { store: reach.entities, players: reach.pushees, board, world: &shared.world, level: self.level };
            crowd.pushable_by(&self.pushee(shared, board, reach.entities).pusher(), &self.bounding_box(shared))
        };
        if pushed.is_empty() {
            return;
        }
        if crammed(&mut self.random, &pushed, &shared.world) {
            self.hurt(&DamageSource::of(CRAMMING.get()), CRAMMING_DAMAGE, arena);
        }
        let pusher = self.pushee(shared, arena.scores.board, reach.entities);
        let Shoves { on_targets, on_pusher: on_self } = shoves(&pusher, &pushed);
        for (target, impulse) in on_targets {
            match reach.entities.get_mut(target) {
                Some(entity) => entity.push(impulse),
                None => self.signal(Signal::Pushed(target, impulse)),
            }
        }
        for impulse in on_self {
            self.push(impulse);
        }
    }
}
