use crate::outbox::Outbox;
use std::array;

use calcite_java::mth::wrap_degrees;
use calcite_protocol::play;


use super::PlayListener;
use super::dimension::{Arrival, Transition};
use super::body::Place;
use super::relative::Relatives;
use crate::game::{Shared, send};

const DIMENSION_CHANGING_DELAY: i32 = 10;

impl PlayListener {
    /// Sends the player to the server's own view of where they are, used after an AuthMe-style
    /// login whose movement packets were held back.
    pub(in crate::game) fn resync_position(&mut self, shared: &Shared, commands: &Outbox) {
        let position = self.movement.body.position;
        let rotation = self.movement.body.rotation;
        self.teleport_to(shared, commands, position, rotation);
    }

    pub fn teleport(
        &mut self,
        shared: &Shared,
        commands: &Outbox,
        position: [f64; 3],
        rotation: [f32; 2],
        relatives: Relatives,
    ) {
        self.move_to(shared, commands, (position, rotation, relatives), true);
    }

    pub fn teleport_as_passenger(&mut self, commands: &Outbox, change: [f64; 3], rotation: [f32; 2], relatives: Relatives) {
        self.stir();
        self.movement.relocate(commands, change, rotation, relatives);
    }

    pub fn teleport_to(&mut self, shared: &Shared, commands: &Outbox, position: [f64; 3], rotation: [f32; 2]) {
        self.move_to(shared, commands, (position, rotation, Relatives::NONE), false);
    }

    pub fn pearl_portal_cooldown(&mut self, portal_cooldown: bool) {
        if portal_cooldown {
            self.timers.portal_cooldown = DIMENSION_CHANGING_DELAY;
        }
    }

    pub fn land_from_pearl(&mut self, shared: &Shared, commands: &Outbox, position: [f64; 3], portal_cooldown: bool) {
        self.pearl_portal_cooldown(portal_cooldown);
        let rotation = self.movement.body.rotation;
        self.move_to(shared, commands, (position, rotation, Relatives::ROTATION), false);
        self.movement.body.reset_fall();
        self.reset_impulse();
    }

    fn command_change(&self, (position, [y_rot, x_rot], relatives): ([f64; 3], [f32; 2], Relatives), settle: bool) -> ([f64; 3], [f32; 2]) {
        let body = &self.movement.body;
        let change = array::from_fn(|axis| {
            if relatives.has_position(axis) { position[axis] - body.position[axis] } else { position[axis] }
        });
        let [current_y_rot, current_x_rot] = body.rotation;
        let wrap = |degrees: f32| if settle { wrap_degrees(degrees) } else { degrees };
        let y_rot = wrap(if relatives.has_y_rot() { y_rot - current_y_rot } else { y_rot });
        let x_rot = wrap(if relatives.has_x_rot() { x_rot - current_x_rot } else { x_rot });
        (change, [y_rot, x_rot])
    }

    fn move_to(
        &mut self,
        shared: &Shared,
        commands: &Outbox,
        (position, rotation, relatives): ([f64; 3], [f32; 2], Relatives),
        settle: bool,
    ) {
        self.stir();
        let (change, rotation) = self.command_change((position, rotation, relatives), settle);
        if settle {
            self.movement.teleport_to(commands, change, rotation, relatives);
            self.settle_after_command(shared, rotation[0], relatives);
        } else {
            self.movement.teleport_to(commands, change, rotation, relatives);
            self.turn_head_after_teleport(rotation[0], relatives);
        }
    }

    pub fn command_transition(&self, level: usize, position: [f64; 3], rotation: [f32; 2], relatives: Relatives) -> Transition {
        let (change, rotation) = self.command_change((position, rotation, relatives), true);
        Transition { level, position: change, rotation, relatives, missing_respawn_block: false, arrival: Arrival::Quiet }
    }

    pub fn settle_after_command(&mut self, shared: &Shared, y_rot: f32, relatives: Relatives) {
        self.turn_head_after_teleport(y_rot, relatives);
        self.movement.reset_flying_ticks();
        if !self.entity_data.fall_flying() {
            let size = self.dimensions(shared);
            let place = Place {
                world: &shared.world,
                level: self.level,
                size,
            };
            let context = self.collision_context();
            self.movement.settle(&place, &context);
        }
    }

    fn turn_head_after_teleport(&mut self, y_rot: f32, relatives: Relatives) {
        let body = &mut self.movement.body;
        body.head = if relatives.has_y_rot() { body.head + y_rot } else { y_rot };
    }

    pub fn force_set_rotation(&mut self, commands: &Outbox, rotation: [f32; 2], relatives: Relatives) {
        self.movement.body.force_rotation(rotation, relatives);
        let [y_rot, x_rot] = rotation;
        send(commands, play::player_rotation(y_rot, relatives.has_y_rot(), x_rot, relatives.has_x_rot()));
    }
}
