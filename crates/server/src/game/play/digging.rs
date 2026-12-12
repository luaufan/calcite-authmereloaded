use crate::outbox::Outbox;
use calcite_data::{BlockState, Direction};
use calcite_protocol::play::{self, ActionRequest, ItemAction, unpack_block_position};


use super::PlayListener;
use super::chatting::Followup;
use super::scores::Scores;
use super::sight::Signal;
use crate::game::Shared;
use crate::log;
use crate::world::blocks::Pos;
use crate::world::interaction::{Effect, attack};

const NOT_SENT: i32 = -1;
const CUSTOM_STAT: &str = "minecraft:custom";
const CLEARED: i32 = -1;
const PROGRESS_RANGE: f64 = 32.0;
const STAGES: f32 = 10.0;
const EARLY_FINISH: f32 = 0.7;
const SLOW_EVENT: i32 = 2019;
const FAST_EVENT: i32 = 2020;
const FAST_EVENT_PERIOD: i32 = 4;
const REACH_BUFFER: f64 = 1.0;

pub struct DigStart {
    pub pos: Pos,
    pub direction: Direction,
    pub state: BlockState,
    pub sequence: i32,
}

pub struct Digging {
    game_ticks: i32,
    destroying: bool,
    progress_start: i32,
    pos: Pos,
    direction: Direction,
    delayed: Option<(Pos, i32)>,
    last_sent: i32,
}

impl Default for Digging {
    fn default() -> Digging {
        Digging {
            game_ticks: 0,
            destroying: false,
            progress_start: 0,
            pos: [0, 0, 0],
            direction: Direction::Down,
            delayed: None,
            last_sent: NOT_SENT,
        }
    }
}

impl PlayListener {
    pub(super) fn handle_dig(
        &mut self,
        request: &ActionRequest,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) -> bool {
        if self.demo_refuses(commands) {
            return false;
        }
        let pos = unpack_block_position(request.position);
        let direction = Direction::ALL[usize::from(request.direction) % Direction::ALL.len()];
        if !self.within_block_reach(shared, pos, REACH_BUFFER) {
            if self.interaction.digging.destroying && request.action == ItemAction::AbortDestroyBlock {
                self.abort_destroying(pos);
            }
            return false;
        }
        let level = &shared.world.levels[self.level];
        if pos[1] > level.max_y() {
            self.resend_block(commands, level, pos);
            return false;
        }
        match request.action {
            ItemAction::StartDestroyBlock => return self.start_destroying(pos, direction, request.sequence, commands, shared, scores, followups),
            ItemAction::ChangeDestroyDirection => self.interaction.digging.direction = direction,
            ItemAction::StopDestroyBlock => self.stop_destroying(pos, commands, shared, scores),
            ItemAction::AbortDestroyBlock => self.abort_destroying(pos),
            _ => {}
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn start_destroying(
        &mut self,
        pos: Pos,
        direction: Direction,
        sequence: i32,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        followups: &mut Vec<Followup>,
    ) -> bool {
        if self.under_spawn_protection(shared, pos) {
            self.send_spawn_protection(commands, pos);
            return false;
        }
        let level = &shared.world.levels[self.level];
        if !self.may_interact(shared, pos) {
            self.resend_block(commands, level, pos);
            return false;
        }
        if self.abilities.instabuild() {
            self.destroy_and_ack(pos, commands, shared, scores);
            return false;
        }
        if self.block_action_restricted(level, pos) {
            self.resend_block(commands, level, pos);
            return false;
        }
        self.interaction.digging.progress_start = self.interaction.digging.game_ticks;
        let state = level.block(pos);
        if !state.is_air() {
            followups.push(Followup::DigStart(DigStart { pos, direction, state, sequence }));
            return true;
        }
        self.dig_from(pos, direction, state, commands, shared, scores);
        false
    }

    pub fn resume_destroying(&mut self, dig: &DigStart, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) {
        self.attack_block(dig.state, dig.pos, commands, shared, scores);
        self.dig_from(dig.pos, dig.direction, dig.state, commands, shared, scores);
        self.ack_action(dig.sequence);
    }

    fn dig_from(&mut self, pos: Pos, direction: Direction, state: BlockState, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) {
        let progress = if state.is_air() { 1.0 } else { self.destroy_progress(state) };
        if !state.is_air() && progress >= 1.0 {
            self.destroy_and_ack(pos, commands, shared, scores);
            return;
        }
        if self.interaction.digging.destroying {
            let previous = self.interaction.digging.pos;
            self.resend_block(commands, &shared.world.levels[self.level], previous);
        }
        let digging = &mut self.interaction.digging;
        digging.destroying = true;
        digging.pos = pos;
        digging.direction = direction;
        let stage = (progress * STAGES) as i32;
        digging.last_sent = stage;
        self.destroy_block_progress(pos, stage);
    }

    fn attack_block(&mut self, state: BlockState, pos: Pos, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) {
        let mut effects = Vec::new();
        let level = &mut shared.world.levels[self.level];
        let Ok(stat) = attack(level, state, pos, self.vibration_source(), &mut effects) else {
            return;
        };
        self.apply_effects(commands, effects);
        if let Some(stat) = stat {
            self.award_named_stat(CUSTOM_STAT, stat, 1, commands, scores);
        }
    }

    fn stop_destroying(
        &mut self,
        pos: Pos,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) {
        let digging = &self.interaction.digging;
        if pos != digging.pos {
            return;
        }
        let ticks = digging.game_ticks - digging.progress_start;
        let state = shared.world.levels[self.level].block(pos);
        if state.is_air() {
            return;
        }
        let progress = self.destroy_progress(state) * (ticks + 1) as f32;
        if progress >= EARLY_FINISH {
            self.interaction.digging.destroying = false;
            self.destroy_block_progress(pos, CLEARED);
            self.destroy_and_ack(pos, commands, shared, scores);
            return;
        }
        let digging = &mut self.interaction.digging;
        if digging.delayed.is_none() {
            digging.destroying = false;
            digging.delayed = Some((pos, digging.progress_start));
        }
    }

    fn abort_destroying(&mut self, pos: Pos) {
        self.interaction.digging.destroying = false;
        let current = self.interaction.digging.pos;
        if current != pos {
            log::warn(&format!(
                "Mismatch in destroy block pos: {} {}",
                block_pos_text(current),
                block_pos_text(pos)
            ));
            self.destroy_block_progress(current, CLEARED);
        }
        self.destroy_block_progress(pos, CLEARED);
    }

    fn destroy_block_progress(&mut self, pos: Pos, stage: i32) {
        self.signal(Signal::Nearby {
            position: pos.map(f64::from),
            range: PROGRESS_RANGE,
            packet: play::block_destruction(self.entity_id, pos, stage),
        });
    }

    pub(super) fn destroy_and_ack(
        &mut self,
        pos: Pos,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
    ) {
        if !self.destroy_block(pos, commands, shared, scores) {
            self.resend_block(commands, &shared.world.levels[self.level], pos);
        }
    }

    pub fn tick_game_mode(&mut self, commands: &Outbox, shared: &mut Shared, scores: &mut Scores) -> bool {
        self.interaction.digging.game_ticks += 1;
        if let Some((pos, start)) = self.interaction.digging.delayed {
            let state = shared.world.levels[self.level].block(pos);
            if state.is_air() {
                self.interaction.digging.delayed = None;
                return false;
            }
            let ticks = self.interaction.digging.game_ticks - start;
            let progress = self.increment_destroy_progress(shared, pos, ticks);
            if progress >= 1.0 {
                self.interaction.digging.delayed = None;
                self.destroy_block(pos, commands, shared, scores);
            }
            return true;
        }
        if !self.interaction.digging.destroying {
            return false;
        }
        let pos = self.interaction.digging.pos;
        if shared.world.levels[self.level].block(pos).is_air() {
            self.destroy_block_progress(pos, CLEARED);
            self.interaction.digging.last_sent = NOT_SENT;
            self.interaction.digging.destroying = false;
            return true;
        }
        let digging = &self.interaction.digging;
        let ticks = digging.game_ticks - digging.progress_start;
        let event = if ticks % FAST_EVENT_PERIOD == 0 { FAST_EVENT } else { SLOW_EVENT };
        let direction = digging.direction as i32;
        let progress = self.increment_destroy_progress(shared, pos, ticks);
        if (0.0..=1.0).contains(&progress) {
            let effect = Effect::Event {
                kind: event,
                pos,
                data: direction,
                from_actor: false,
            };
            self.apply_effects(commands, vec![effect]);
        }
        true
    }

    fn increment_destroy_progress(&mut self, shared: &Shared, pos: Pos, ticks: i32) -> f32 {
        let state = shared.world.levels[self.level].block(pos);
        let progress = self.destroy_progress(state) * (ticks + 1) as f32;
        let stage = (progress * STAGES) as i32;
        if stage != self.interaction.digging.last_sent {
            self.destroy_block_progress(pos, stage);
            self.interaction.digging.last_sent = stage;
        }
        progress
    }
}

fn block_pos_text([x, y, z]: Pos) -> String {
    format!("BlockPos{{x={x}, y={y}, z={z}}}")
}
