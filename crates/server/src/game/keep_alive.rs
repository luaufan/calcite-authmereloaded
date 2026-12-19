use calcite_protocol::Component;

use super::translatable;

pub struct KeepAlive {
    time: u64,
    pending: bool,
    challenge: i64,
    closed_at: Option<u64>,
    pub latency: i32,
}

impl KeepAlive {
    pub fn new(now: u64, latency: i32) -> KeepAlive {
        KeepAlive {
            time: now,
            pending: false,
            challenge: 0,
            closed_at: None,
            latency,
        }
    }

    pub fn close(&mut self, now: u64) {
        self.closed_at = Some(now);
    }

    pub fn tick(&mut self, now: u64, interval: u64, owner: bool, send: impl FnOnce(i64)) -> Option<Component> {
        if owner || now.saturating_sub(self.time) < interval {
            return None;
        }
        if self.pending {
            return Some(translatable("disconnect.timeout"));
        }
        if let Some(closed_at) = self.closed_at {
            return (now.saturating_sub(closed_at) >= interval)
                .then(|| translatable("disconnect.timeout"));
        }
        self.pending = true;
        self.time = now;
        self.challenge = now as i64;
        send(self.challenge);
        None
    }

    pub fn answered(&mut self, id: i64, now: u64, owner: bool) -> Option<Component> {
        if !self.pending || id != self.challenge {
            return (!owner).then(|| translatable("disconnect.timeout"));
        }
        let round_trip = now.saturating_sub(self.time) as i32;
        self.latency = (self.latency * 3 + round_trip) / 4;
        self.pending = false;
        None
    }
}
