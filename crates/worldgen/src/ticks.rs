use crate::key_hasher::FastSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tick {
    pub kind: u16,
    pub position: [i32; 3],
    pub priority: i32,
    pub delay: i32,
}

#[derive(Default)]
pub struct Ticks {
    list: Vec<Tick>,
    scheduled: FastSet<(u16, [i32; 3])>,
}

impl Ticks {
    pub fn schedule(&mut self, tick: Tick) {
        if self.scheduled.insert((tick.kind, tick.position)) {
            self.list.push(tick);
        }
    }

    pub fn has(&self, kind: u16, position: [i32; 3]) -> bool {
        self.scheduled.contains(&(kind, position))
    }

    pub fn list(&self) -> &[Tick] {
        &self.list
    }
}
