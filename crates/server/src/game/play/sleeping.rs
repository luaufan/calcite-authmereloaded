use crate::outbox::Outbox;
use calcite_data::damage_type_ids::BAD_RESPAWN_POINT;
use calcite_data::{BedBehavior, BedRule, BlockState};
use calcite_nbt::Tag;
use calcite_protocol::play;
use calcite_worldgen::feature::LevelReader;


use super::block_item::Used;
use super::chat::{compound, text};
use super::combat::Arena;
use super::placing::Nearby;
use super::pose::Pose;
use super::respawn::respawn_data;
use super::scores::Scores;
use super::sight::Signal;
use super::stats::Custom;
use super::{CREATIVE, PlayListener};
use crate::game::explosion::{Explosion, Interaction};
use crate::game::sleepers::{Dormitory, can_sleep_through_nights};
use crate::game::{Shared, send};
use crate::physics::Aabb;
use crate::world::beds::{bed_facing, bed_kind, is_head, is_occupied, neighbour_direction};
use crate::world::blocks::Pos;
use crate::world::explosion::Calculator;
use crate::world::respawn::{leave_bed, rise_from_bed};

const TOO_FAR_AWAY: &str = "block.minecraft.bed.too_far_away";
const OBSTRUCTED: &str = "block.minecraft.bed.obstructed";
const NOT_SAFE: &str = "block.minecraft.bed.not_safe";
const OCCUPIED: &str = "block.minecraft.bed.occupied";
const NOT_POSSIBLE: &str = "sleep.not_possible";
const SPAWN_SET: &str = "block.minecraft.set_spawn";
const CUSTOM_STAT: &str = "minecraft:custom";
const SLEEP_IN_BED: &str = "minecraft:sleep_in_bed";
const SLEEP_IN_STRAW_BED: &str = "minecraft:sleep_in_straw_bed";
const REACH_HORIZONTAL: f64 = 3.0;
const REACH_VERTICAL: f64 = 2.0;
const REST_HORIZONTAL: f64 = 8.0;
const REST_VERTICAL: f64 = 5.0;
const BED_HEIGHT_ADJUSTMENT: f64 = 0.125;
const WAKE_UP: u8 = 0;
const BLAST_RADIUS: f32 = 5.0;
const BLAST_CENTER: f64 = 0.5;
pub const SLEEP_LONG_ENOUGH: i32 = 100;

pub struct BedRest {
    pos: Pos,
    kind: BedRule,
    sets_spawn: bool,
}

struct Bed {
    state: BlockState,
    pos: Pos,
    kind: BedRule,
    behavior: BedBehavior,
}

pub fn rest_area([x, y, z]: Pos) -> Aabb {
    let center = [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5];
    Aabb::new(center, center).inflate([REST_HORIZONTAL, REST_VERTICAL, REST_HORIZONTAL])
}

fn translated(key: &str) -> Tag {
    compound(vec![("translate", text(key))])
}

fn overlay(commands: &Outbox, message: &Tag) {
    send(commands, play::system_chat(message, true));
}

impl PlayListener {
    pub fn is_sleeping(&self) -> bool {
        self.entity_data.sleeping_pos().is_some()
    }

    pub fn is_sleeping_long_enough(&self) -> bool {
        self.is_sleeping() && self.timers.sleep_timer >= SLEEP_LONG_ENOUGH
    }

    pub(super) fn use_bed(
        &mut self,
        state: BlockState,
        pos: Pos,
        nearby: &mut Nearby,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> Used {
        let level = &shared.world.levels[self.level];
        let partner = level.block(neighbour_direction(state).relative(pos));
        if partner.block() != state.block() || is_head(partner) == is_head(state) {
            return Used::Consume;
        }
        let (state, pos) = if is_head(state) { (state, pos) } else { (partner, bed_facing(state).relative(pos)) };
        let Some(kind) = bed_kind(state) else {
            return Used::Consume;
        };
        let behavior = level.bed_behavior(kind, pos);
        if behavior.destroy_on_use {
            if let Some(message) = behavior.error_message {
                overlay(commands, message);
            }
            let level = &mut shared.world.levels[self.level];
            match kind {
                BedRule::Bed => level.remove_bed(state, pos),
                BedRule::Straw => level.destroy_straw_bed(pos),
            }
            let mut effects = Vec::new();
            level.drain_events(&mut effects);
            self.apply_effects(commands, effects);
            if kind == BedRule::Bed {
                self.signal(Signal::Explode(Box::new(Explosion {
                    center: pos.map(|axis| f64::from(axis) + BLAST_CENTER),
                    radius: BLAST_RADIUS,
                    fire: true,
                    interaction: Interaction::Block,
                    calculator: Calculator::Default,
                    source: None,
                    owner: None,
                    silent: false,
                    damage: Some(BAD_RESPAWN_POINT.get()),
                    wind: None,
                    shaped: None,
                })));
                self.defer_own_packets();
            }
            return Used::Success { to_self: true };
        }
        if is_occupied(state) {
            match nearby.bed_villagers.iter().find(|(_, area)| area.intersects(&Aabb::of_block(pos))) {
                Some(&(villager, _)) => nearby.kicked = Some(villager),
                None => overlay(commands, &translated(OCCUPIED)),
            }
            return Used::Success { to_self: true };
        }
        let bed = Bed { state, pos, kind, behavior };
        if let Err(Some(message)) = self.try_sleep(&bed, nearby, commands, shared, scores) {
            overlay(commands, &message);
        }
        Used::Success { to_self: true }
    }

    fn try_sleep(
        &mut self,
        bed: &Bed,
        nearby: &mut Nearby,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) -> Result<(), Option<Tag>> {
        if self.is_sleeping() || !self.is_alive() {
            return Err(None);
        }
        let pos = bed.pos;
        let level = &shared.world.levels[self.level];
        let dark = level.is_dark_outside();
        let can_sleep = bed.behavior.can_sleep.holds(dark);
        let can_set_spawn = bed.behavior.can_set_spawn.holds(dark);
        let foot = bed_facing(bed.state).opposite().relative(pos);
        if !self.reaches_bed(pos) && !self.reaches_bed(foot) {
            return Err(Some(translated(TOO_FAR_AWAY)));
        }
        let above = |[x, y, z]: Pos| level.suffocating(level.block([x, y + 1, z]), [x, y + 1, z]);
        if above(pos) || above(foot) {
            return Err(Some(translated(OBSTRUCTED)));
        }
        if can_set_spawn {
            let spawn = respawn_data(level.name.clone(), pos, self.rotation());
            let moved = self.respawn_config().is_none_or(|config| config.dimension != spawn.dimension || config.position != pos);
            if moved && self.accepts_system_chat() {
                send(commands, play::system_chat(&compound(vec![("translate", text(SPAWN_SET))]), false));
            }
            self.set_respawn(&spawn, false);
        }
        if !can_sleep {
            return Err(bed.behavior.error_message.cloned());
        }
        let area = rest_area(pos);
        if self.game_mode != CREATIVE && nearby.monsters.iter().any(|monster| monster.intersects(&area)) {
            return Err(Some(translated(NOT_SAFE)));
        }
        let rest = BedRest { pos, kind: bed.kind, sets_spawn: can_set_spawn };
        let level = &shared.world.levels[self.level];
        if self.vehicle().is_some() && level.sleep_height(level.block(pos), pos).is_some() {
            nearby.bed_rest = Some(rest);
            return Ok(());
        }
        self.fall_asleep(rest, &mut nearby.dormitory, commands, shared, scores);
        Ok(())
    }

    pub fn fall_asleep(&mut self, rest: BedRest, dormitory: &mut Dormitory, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) {
        if self.start_sleeping(rest.pos, commands, shared, scores) {
            self.timers.sleep_timer = 0;
            let stat = match rest.kind {
                BedRule::Bed => SLEEP_IN_BED,
                BedRule::Straw => SLEEP_IN_STRAW_BED,
            };
            self.award_named_stat(CUSTOM_STAT, stat, 1, commands, scores);
            if rest.sets_spawn {
                self.trigger_slept_in_bed(&mut Arena { commands, shared, scores });
            }
        }
        if !can_sleep_through_nights(&shared.world.rules) {
            overlay(commands, &translated(NOT_POSSIBLE));
        }
        if let Some(packet) = dormitory.update(commands, self.is_sleeping(), &shared.world.rules) {
            self.signal(Signal::Roommates(packet));
        }
    }

    fn reaches_bed(&self, [x, y, z]: Pos) -> bool {
        let [px, py, pz] = self.position();
        (px - (f64::from(x) + 0.5)).abs() <= REACH_HORIZONTAL
            && (py - f64::from(y)).abs() <= REACH_VERTICAL
            && (pz - (f64::from(z) + 0.5)).abs() <= REACH_HORIZONTAL
    }

    fn start_sleeping(&mut self, pos: Pos, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) -> bool {
        let level = &mut shared.world.levels[self.level];
        let Some(height) = level.sleep_height(level.block(pos), pos) else {
            return false;
        };
        let [x, y, z] = pos;
        let position = [f64::from(x) + 0.5, f64::from(y) + height + BED_HEIGHT_ADJUSTMENT, f64::from(z) + 0.5];
        self.movement.body.set_position(position);
        level.set_bed_occupied(pos, true);
        let mut effects = Vec::new();
        level.drain_events(&mut effects);
        self.apply_effects(commands, effects);
        self.set_pose(Pose::Sleeping);
        self.entity_data.set_sleeping_pos(Some(pos));
        self.movement.body.delta = [0.0; 3];
        self.reset_stat(Custom::TimeSinceRest, commands, scores);
        self.movement.resend_position(commands);
        true
    }

    pub fn stop_sleep_in_bed(
        &mut self,
        forceful: bool,
        dormitory: Option<&mut Dormitory>,
        commands: &Outbox,
        shared: &mut Shared,
    ) {
        self.end_sleep((forceful, false), dormitory, commands, shared);
    }

    pub(super) fn rise_before_harm(&mut self, shared: &Shared) {
        let Some(pos) = self.entity_data.sleeping_pos() else {
            return;
        };
        let level = &shared.world.levels[self.level];
        let state = level.block(pos);
        if level.has_chunk_at(pos)
            && let Some(kind) = bed_kind(state)
        {
            let gone = level.bed_behavior(kind, pos).destroy_on_leave;
            let size = self.standing_size(shared);
            let arrival = rise_from_bed(&shared.world, self.level, (pos, gone), (bed_facing(state), self.rotation()[0]), size);
            self.movement.body.set_position(arrival.position);
            self.movement.body.rotation = [arrival.yaw, arrival.pitch];
        }
        self.movement.body.delta = [0.0; 3];
    }

    pub fn end_sleep(
        &mut self,
        (forceful, risen): (bool, bool),
        dormitory: Option<&mut Dormitory>,
        commands: &Outbox,
        shared: &mut Shared,
    ) {
        let Some(pos) = self.entity_data.sleeping_pos() else {
            return;
        };
        let packet = play::animate(self.entity_id, WAKE_UP);
        self.signal(Signal::ToTrackers(packet.clone()));
        send(commands, packet);
        let level = &mut shared.world.levels[self.level];
        let state = level.block(pos);
        if level.has_chunk_at(pos)
            && let Some(kind) = bed_kind(state)
        {
            let forward = bed_facing(state);
            level.set_bed_occupied(pos, false);
            if level.bed_behavior(kind, pos).destroy_on_leave {
                level.destroy_straw_bed(pos);
            }
            let mut effects = Vec::new();
            level.drain_events(&mut effects);
            self.apply_effects(commands, effects);
            if !risen {
                let size = self.standing_size(shared);
                let arrival = leave_bed(&mut shared.world, self.level, pos, forward, self.rotation()[0], size);
                self.movement.body.set_position(arrival.position);
                self.movement.body.rotation = [arrival.yaw, arrival.pitch];
            }
        }
        self.set_pose(Pose::Standing);
        self.entity_data.set_sleeping_pos(None);
        if let Some(dormitory) = dormitory
            && let Some(packet) = dormitory.update(commands, false, &shared.world.rules)
        {
            self.signal(Signal::Roommates(packet));
        }
        self.timers.sleep_timer = if forceful { 0 } else { SLEEP_LONG_ENOUGH };
        let knocked = risen.then_some(self.movement.body.delta);
        self.movement.resend_position(commands);
        if let Some(delta) = knocked {
            self.movement.body.delta = delta;
        }
    }

    pub(super) fn tick_bed(&mut self, dormitory: Option<&mut Dormitory>, commands: &Outbox, shared: &mut Shared) {
        if self.entity_data.sleeping_pos().is_none() {
            return;
        }
        let level = &shared.world.levels[self.level];
        let feet = self.movement.body.block_position();
        let inside = level.block(feet);
        let dark = level.is_dark_outside();
        if bed_kind(inside).is_some_and(|kind| !level.bed_behavior(kind, feet).can_sleep.holds(dark)) {
            self.stop_sleep_in_bed(false, dormitory, commands, shared);
        }
    }

    pub fn lost_bed(&self, shared: &Shared) -> bool {
        let Some(bed) = self.entity_data.sleeping_pos() else {
            return false;
        };
        let level = &shared.world.levels[self.level];
        !self.is_alive() || self.is_removed() || self.is_spectator() || level.sleep_height(level.block(bed), bed).is_none()
    }
}
