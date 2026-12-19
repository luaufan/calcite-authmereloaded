use std::time::Duration;
use crate::clock::Moment;

use calcite_java::format_fixed;
use calcite_nbt::Tag;
use calcite_protocol::play;

use super::commands::CommandSource;
use super::text::Text;
use super::Game;

const MIN_RATE: f32 = 1.0;
const NANOS_PER_SECOND: f64 = 1_000_000_000.0;
const NANOS_PER_MILLI: f32 = 1_000_000.0;
const MILLIS_PER_SECOND: i64 = 1000;
const SPRINT_REPORT: &str = "commands.tick.sprint.report";

pub struct SprintReport {
    pub ticks_per_second: i32,
    pub millis_per_tick: String,
}

pub struct TickRate {
    rate: f32,
    nanos_per_tick: u64,
    frozen_ticks_to_run: i32,
    runs_normally: bool,
    frozen: bool,
    remaining_sprint_ticks: i64,
    sprint_tick_start: Moment,
    sprint_time_spent: u64,
    scheduled_sprint_ticks: i64,
    previous_frozen: bool,
}

impl TickRate {
    pub fn new(tick: Duration) -> TickRate {
        TickRate {
            rate: (NANOS_PER_SECOND / tick.as_nanos() as f64) as f32,
            nanos_per_tick: tick.as_nanos() as u64,
            frozen_ticks_to_run: 0,
            runs_normally: true,
            frozen: false,
            remaining_sprint_ticks: 0,
            sprint_tick_start: Moment::now(),
            sprint_time_spent: 0,
            scheduled_sprint_ticks: 0,
            previous_frozen: false,
        }
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    pub fn nanos_per_tick(&self) -> u64 {
        self.nanos_per_tick
    }

    pub fn millis_per_tick(&self) -> f32 {
        self.nanos_per_tick as f32 / NANOS_PER_MILLI
    }

    pub fn runs_normally(&self) -> bool {
        self.runs_normally
    }

    pub fn frozen(&self) -> bool {
        self.frozen
    }

    pub fn stepping(&self) -> bool {
        self.frozen_ticks_to_run > 0
    }

    pub fn sprinting(&self) -> bool {
        self.scheduled_sprint_ticks > 0
    }

    pub fn state_packet(&self) -> Vec<u8> {
        play::ticking_state(self.rate, self.frozen)
    }

    pub fn step_packet(&self) -> Vec<u8> {
        play::ticking_step(self.frozen_ticks_to_run)
    }

    pub fn set_rate(&mut self, rate: f32) {
        self.rate = rate.max(MIN_RATE);
        self.nanos_per_tick = (NANOS_PER_SECOND / f64::from(self.rate)) as u64;
    }

    pub fn set_frozen(&mut self, frozen: bool) {
        self.frozen = frozen;
    }

    pub fn tick(&mut self) {
        self.runs_normally = !self.frozen || self.frozen_ticks_to_run > 0;
        if self.frozen_ticks_to_run > 0 {
            self.frozen_ticks_to_run -= 1;
        }
    }

    pub fn step_if_paused(&mut self, ticks: i32) -> bool {
        if !self.frozen {
            return false;
        }
        self.frozen_ticks_to_run = ticks;
        true
    }

    pub fn stop_stepping(&mut self) -> bool {
        if self.frozen_ticks_to_run > 0 {
            self.frozen_ticks_to_run = 0;
            return true;
        }
        false
    }

    pub fn sprint_remaining(&self) -> bool {
        self.remaining_sprint_ticks > 0
    }

    pub fn request_sprint(&mut self, ticks: i32) -> bool {
        let interrupted = self.remaining_sprint_ticks > 0;
        self.sprint_time_spent = 0;
        self.scheduled_sprint_ticks = i64::from(ticks);
        self.remaining_sprint_ticks = i64::from(ticks);
        self.previous_frozen = self.frozen;
        self.frozen = false;
        interrupted
    }

    pub fn start_sprint_tick(&mut self) -> bool {
        if self.remaining_sprint_ticks > 0 {
            self.sprint_tick_start = Moment::now();
            self.remaining_sprint_ticks -= 1;
            return true;
        }
        false
    }

    pub fn end_sprint_tick(&mut self) {
        self.sprint_time_spent += self.sprint_tick_start.elapsed().as_nanos() as u64;
    }

    pub fn finish_sprint(&mut self) -> SprintReport {
        let completed = self.scheduled_sprint_ticks - self.remaining_sprint_ticks;
        let millis = (self.sprint_time_spent.max(1) as f64) / f64::from(NANOS_PER_MILLI);
        let ticks_per_second = (MILLIS_PER_SECOND as f64 * completed as f64 / millis) as i32;
        let per_tick = if completed == 0 {
            f64::from(self.millis_per_tick())
        } else {
            millis / completed as f64
        };
        self.scheduled_sprint_ticks = 0;
        self.sprint_time_spent = 0;
        self.remaining_sprint_ticks = 0;
        self.frozen = self.previous_frozen;
        SprintReport {
            ticks_per_second,
            millis_per_tick: format_fixed(per_tick, 2),
        }
    }
}

impl Game {
    fn broadcast_tick_state(&self) {
        self.broadcast(&self.shared.tick_rate.state_packet());
    }

    fn broadcast_tick_step(&self) {
        self.broadcast(&self.shared.tick_rate.step_packet());
    }

    pub(super) fn set_tick_rate(&mut self, rate: f32) {
        self.shared.tick_rate.set_rate(rate);
        self.on_tick_rate_changed();
        self.broadcast_tick_state();
    }

    pub(super) fn set_frozen(&mut self, frozen: bool) {
        if frozen && calcite_random::seeded_entities() {
            for level in &mut self.shared.world.levels {
                level.random.reseed(0);
                level.rand_value = 0;
            }
        }
        self.shared.tick_rate.set_frozen(frozen);
        self.broadcast_tick_state();
    }

    pub(super) fn step_if_paused(&mut self, ticks: i32) -> bool {
        let stepped = self.shared.tick_rate.step_if_paused(ticks);
        if stepped {
            self.broadcast_tick_step();
        }
        stepped
    }

    pub(super) fn stop_stepping(&mut self) -> bool {
        let stopped = self.shared.tick_rate.stop_stepping();
        if stopped {
            self.broadcast_tick_step();
        }
        stopped
    }

    pub(super) fn request_sprint(&mut self, ticks: i32) -> bool {
        let interrupted = self.shared.tick_rate.request_sprint(ticks);
        self.broadcast_tick_state();
        interrupted
    }

    pub(super) fn stop_sprinting(&mut self, source: &CommandSource) -> bool {
        if !self.shared.tick_rate.sprint_remaining() {
            return false;
        }
        self.finish_sprint(Some(source));
        true
    }

    pub(super) fn sprint_this_tick(&mut self) -> bool {
        if self.shared.host_paused() || !self.shared.tick_rate.sprinting() || !self.shared.tick_rate.runs_normally() {
            return false;
        }
        if self.shared.tick_rate.start_sprint_tick() {
            return true;
        }
        self.finish_sprint(None);
        false
    }

    fn finish_sprint(&mut self, source: Option<&CommandSource>) {
        let report = self.shared.tick_rate.finish_sprint();
        let args = vec![Tag::Int(report.ticks_per_second), Tag::String(report.millis_per_tick)];
        let message = || Text::translatable(SPRINT_REPORT, args).into_tag();
        match source {
            Some(source) => self.send_success(source, message, true),
            None => self.send_success(&CommandSource::console(&self.shared.world), message, true),
        }
        self.broadcast_tick_state();
        self.on_tick_rate_changed();
    }

    fn on_tick_rate_changed(&mut self) {
        self.ticks_until_autosave = self.ticks_until_autosave.min(self.next_autosave_interval());
    }

    pub(super) fn next_autosave_interval(&self) -> i32 {
        let settings = &self.shared.settings;
        let ticks_per_second = if self.shared.tick_rate.sprinting() {
            NANOS_PER_SECOND as f32 / (self.tick_times.average(self.tick_count) + 1) as f32
        } else {
            self.shared.tick_rate.rate()
        };
        settings.min_autosave_ticks.max((ticks_per_second * settings.autosave_seconds) as i32)
    }
}
