use calcite_data::Direction;
use calcite_data::game_rule_ids::ENTITY_DROPS;

use super::entities::minecart::Contacts;
use super::entities::{Member, ignores_pistons, move_entity_by_piston, simulated_on_both_sides};
use super::play::Scores;
use super::{Game, Listener};
use crate::messages::ConnectionId;
use crate::physics::Aabb;
use crate::world::block_entities::BlockEntityStep;
use crate::world::{PistonStep, Stuck};

impl Game {
    pub(super) fn run_block_entity_pass(&mut self, level: usize, runs: bool, lent: &mut Vec<i32>) {
        while let Some(step) = self.shared.world.tick_block_entities(level, runs, self.entities[level].entities_loaded()) {
            let moved = match step {
                BlockEntityStep::Settle => {
                    let reached = self.settle_level_effects(level, lent);
                    self.settle_loose_items(level);
                    reached
                }
                BlockEntityStep::Piston(step) => {
                    let moved = self.push_by_piston(level, &step);
                    self.shared.world.levels[level].advance_moving_piston(&step);
                    moved
                }
                BlockEntityStep::Shulker(push) => self.push_by_shulker(level, &push),
                BlockEntityStep::Hive(release) => {
                    self.release_bees(level, release);
                    false
                }
                BlockEntityStep::CreakingHeart(pos) => {
                    self.tick_creaking_heart(level, pos);
                    false
                }
                BlockEntityStep::Spawner(pos) => {
                    self.fire_spawner(level, super::spawning::SpawnerOwner::Block(pos), pos);
                    false
                }
                BlockEntityStep::TrialSpawner(pos) => {
                    self.tick_trial_spawner(level, pos);
                    false
                }
                BlockEntityStep::Conduit(pulse) => {
                    let reached = self.settle_level_effects(level, lent);
                    self.conduit_pulse(level, &pulse);
                    self.shared.world.levels[level].conduit_ambience(pulse.pos);
                    reached
                }
            };
            if moved {
                self.return_loose_items(level);
                self.lend_loose_items(level);
            }
        }
    }

    fn push_by_piston(&mut self, level: usize, step: &PistonStep) -> bool {
        let movement = step.movement();
        let mut moved = false;
        if let Some(shove) = step.shove(&self.shared.world.levels[level]) {
            let targets: Vec<Member> = self.piston_targets(level, &shove.area).into_iter().filter(|member| !self.ignores_pistons(level, *member)).collect();
            for member in targets {
                if shove.bounces && self.simulates_movement(level, member) {
                    self.bounce_off_slime(level, member, movement);
                }
                let Some(delta) = self.member_box(level, member).and_then(|area| step.shove_distance(&shove, &area)) else {
                    continue;
                };
                self.move_member_by_piston(level, member, (movement, movement), delta);
                moved = true;
                if step.fixes_base()
                    && let Some(fix) = self.member_box(level, member).and_then(|area| step.base_fix(&area))
                {
                    self.move_member_by_piston(level, member, (movement, movement.opposite()), fix);
                }
            }
        }
        let Some(area) = step.sticky_area(&self.shared.world.levels[level]) else {
            return moved;
        };
        let stuck: Vec<Member> = self.entities[level]
            .members_near(&area)
            .into_iter()
            .filter(|member| self.member_box(level, *member).is_some_and(|other| other.intersects(&area)))
            .filter(|member| !self.ignores_pistons(level, *member) && self.stuck_by(level, *member, step.pos).is_some_and(|stuck| PistonStep::sticks(&area, &stuck)))
            .collect();
        for member in stuck {
            self.move_member_by_piston(level, member, (movement, movement), step.delta_progress());
            moved = true;
        }
        moved
    }

    fn piston_targets(&self, level: usize, area: &Aabb) -> Vec<Member> {
        self.entities[level]
            .members_near(area)
            .into_iter()
            .filter(|member| match member {
                Member::Player(connection) => self.player(*connection).is_some_and(|player| !player.is_spectator() && player.bounding_box(&self.shared).intersects(area)),
                Member::Entity(id) => self.entities[level].get(*id).is_some_and(|entity| !entity.removed && entity.bounding_box().intersects(area)),
            })
            .collect()
    }

    fn ignores_pistons(&self, level: usize, member: Member) -> bool {
        match member {
            Member::Player(_) => false,
            Member::Entity(id) => self.entities[level].get(id).is_none_or(ignores_pistons),
        }
    }

    fn simulates_movement(&self, level: usize, member: Member) -> bool {
        let Member::Entity(id) = member else {
            return true;
        };
        let store = &self.entities[level];
        let Some(entity) = store.get(id) else {
            return false;
        };
        let controller = entity.passengers.first().and_then(|passenger| store.player_connection(*passenger));
        simulated_on_both_sides(entity) || controller.is_none_or(|connection| self.controlled_vehicle(connection) != Some((level, id)))
    }

    fn bounce_off_slime(&mut self, level: usize, member: Member, movement: Direction) {
        let axis = movement.axis();
        let step = f64::from(movement.offset()[axis]);
        let body = match member {
            Member::Player(connection) => self.player_mut(connection).map(|player| player.body_mut()),
            Member::Entity(id) => self.entities[level].get_mut(id).map(|entity| &mut entity.body),
        };
        if let Some(body) = body {
            body.delta[axis] = step;
        }
    }

    pub(in crate::game) fn member_box(&self, level: usize, member: Member) -> Option<Aabb> {
        match member {
            Member::Player(connection) => self.player(connection).map(|player| player.bounding_box(&self.shared)),
            Member::Entity(id) => self.entities[level].get(id).filter(|entity| !entity.removed).map(|entity| entity.bounding_box()),
        }
    }

    fn stuck_by(&self, level: usize, member: Member, pos: [i32; 3]) -> Option<Stuck> {
        let body = match member {
            Member::Player(connection) => self.player(connection)?.body(),
            Member::Entity(id) => &self.entities[level].get(id)?.body,
        };
        Some(Stuck { on_ground: body.on_ground, supported_here: body.support() == Some(pos), position: body.position })
    }

    fn move_member_by_piston(&mut self, level: usize, member: Member, (no_clip, direction): (Direction, Direction), delta: f64) {
        let vector = direction.offset().map(|step| delta * f64::from(step));
        self.shared.world.levels[level].piston_no_clip.set(Some(no_clip));
        match member {
            Member::Player(connection) => self.move_player_by_piston(level, connection, vector),
            Member::Entity(id) => self.move_one_by_piston(level, id, vector),
        }
        self.shared.world.levels[level].piston_no_clip.set(None);
    }

    fn move_one_by_piston(&mut self, level: usize, id: i32, vector: [f64; 3]) {
        let target = self.entities[level].get(id).map(|entity| [0, 1, 2].map(|axis| entity.body.position[axis] + vector[axis]));
        let colliders = target.map(|target| self.steered_colliders(level, id, target)).unwrap_or_default();
        let Some(mut entity) = self.entities[level].take(id) else {
            return;
        };
        entity.body.colliders = colliders;
        let entity_drops = self.shared.world.rules.boolean(ENTITY_DROPS);
        let players = self.cart_contact_players(level, &entity);
        let Game { entities, shared, scoreboard, .. } = self;
        let mut contacts = players.as_deref().map(|players| Contacts { store: &mut entities[level], players, board: scoreboard });
        let effects = move_entity_by_piston(&mut entity, (&shared.world, level), vector, entity_drops, contacts.as_mut());
        let position = entity.body.position;
        self.entities[level].restore(entity);
        self.apply_tracking_changes(level);
        self.apply_entity_effects(level, id, position, effects);
    }

    fn move_player_by_piston(&mut self, level: usize, connection: ConnectionId, vector: [f64; 3]) {
        let target = self.player(connection).map(|player| [0, 1, 2].map(|axis| player.position()[axis] + vector[axis]));
        let colliders = self.player_colliders(connection, target);
        let (mut others, mut announcements) = (Vec::new(), Vec::new());
        let Game { peers, scoreboard, shared, .. } = self;
        let Some(peer) = peers.get_mut(&connection) else {
            return;
        };
        let Listener::Play(player) = &mut peer.listener else {
            return;
        };
        player.set_colliders(colliders);
        let mut scores = Scores { board: scoreboard, to_others: &mut others };
        player.move_by_piston((&peer.commands, shared, &mut scores), &mut announcements, vector);
        player.set_colliders(Vec::new());
        let (id, position) = (player.entity_id(), player.position());
        self.entities[level].move_player(id, position);
        self.broadcast_from(connection, &others);
        self.announce(connection, &announcements);
    }
}
