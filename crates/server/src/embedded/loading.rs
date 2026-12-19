use std::time::{Duration, Instant};

use serde_json::json;

use super::machine::report;

#[derive(Clone, Copy)]
pub enum Stage {
    PrepareGlobalSpawn,
    LoadInitialChunks,
    LoadPlayerChunks,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Stage::PrepareGlobalSpawn => "prepare_global_spawn",
            Stage::LoadInitialChunks => "load_initial_chunks",
            Stage::LoadPlayerChunks => "load_player_chunks",
        }
    }
}

pub struct LoadingView {
    radius: i32,
    interval: Duration,
    last_statuses: Option<Instant>,
    focus: Option<(usize, i32, i32)>,
    preferred: Option<(usize, (i32, i32))>,
}

impl LoadingView {
    pub fn new(radius: i32, interval: Duration, preferred: Option<(usize, (i32, i32))>) -> LoadingView {
        LoadingView { radius, interval, last_statuses: None, focus: None, preferred }
    }

    pub fn preferred_focus(&self) -> Option<(usize, (i32, i32))> {
        self.preferred
    }

    pub fn start(&self, stage: Stage, total: i32) {
        report(&json!({"type": "load", "event": "start", "stage": stage.name(), "total": total}));
    }

    pub fn update(&self, stage: Stage, ready: i32, total: i32) {
        report(&json!({"type": "load", "event": "update", "stage": stage.name(), "ready": ready, "total": total}));
    }

    pub fn finish(&self, stage: Stage) {
        report(&json!({"type": "load", "event": "finish", "stage": stage.name()}));
    }

    pub fn move_to(&mut self, level: usize, dimension: &str, (x, z): (i32, i32)) {
        self.focus = Some((level, x, z));
        report(&json!({"type": "load", "event": "focus", "dimension": dimension, "x": x, "z": z}));
    }

    pub fn is_due(&self) -> bool {
        self.last_statuses.is_none_or(|last| last.elapsed() >= self.interval)
    }

    pub fn take_area(&mut self) -> Option<(usize, (i32, i32), i32)> {
        let (level, x, z) = self.focus?;
        self.last_statuses = Some(Instant::now());
        Some((level, (x - self.radius, z - self.radius), self.radius * 2 + 1))
    }

    pub fn send_statuses(&self, statuses: &str) {
        report(&json!({"type": "chunks", "radius": self.radius, "statuses": statuses}));
    }
}
