use std::cell::{Cell, RefCell};

const CACHED: usize = 4;
const TRACED: usize = 8;

type ChunkPos = (i32, i32);

#[derive(Default)]
pub struct ChunkReads {
    recent: Cell<[Option<(ChunkPos, bool)>; CACHED]>,
    newest: Cell<Option<ChunkPos>>,
    touched: RefCell<Vec<ChunkPos>>,
    recording: Cell<bool>,
    missed: Cell<Option<ChunkPos>>,
    attempted: RefCell<Vec<ChunkPos>>,
    muted: Cell<bool>,
    stale: Cell<bool>,
    tracing: Cell<bool>,
    trace: RefCell<Trace>,
    trace_muted: Cell<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Read {
    Touch(ChunkPos),
    Peek(ChunkPos, bool),
    Miss(ChunkPos),
}

#[derive(Clone, Copy)]
pub struct Trace {
    reads: [Option<Read>; TRACED],
    exact: bool,
}

impl Read {
    fn covers(self, later: Read) -> bool {
        match (self, later) {
            (Read::Touch(seen), Read::Touch(pos) | Read::Peek(pos, _)) | (Read::Peek(seen, _), Read::Peek(pos, _)) => seen == pos,
            _ => self == later,
        }
    }
}

fn repeats(reads: &[Option<Read>], read: Read) -> bool {
    match *reads {
        [.., Some(last)] if last.covers(read) => true,
        [.., Some(first), Some(middle), Some(last)] => first.covers(last) && middle.covers(read) && !matches!(read, Read::Miss(_)),
        _ => false,
    }
}

impl Default for Trace {
    fn default() -> Trace {
        Trace::new()
    }
}

impl Trace {
    fn new() -> Trace {
        Trace { reads: [None; TRACED], exact: true }
    }

    fn note(&mut self, read: Read, steady: bool) {
        self.exact &= steady;
        let used = self.reads.iter().take_while(|slot| slot.is_some()).count();
        if repeats(&self.reads[..used], read) {
            return;
        }
        match self.reads.get_mut(used) {
            Some(slot) => *slot = Some(read),
            None => self.exact = false,
        }
    }

    pub fn exact(&self) -> bool {
        self.exact
    }

    pub fn reads(&self) -> impl Iterator<Item = Read> + '_ {
        self.reads.iter().map_while(|read| *read)
    }
}

impl ChunkReads {
    pub fn touch(&self, pos: ChunkPos, below_full: impl FnOnce() -> bool) {
        self.note(Read::Touch(pos));
        if self.newest.get() == Some(pos) {
            return;
        }
        if self.cached(|entry| entry == (pos, true)) {
            self.newest.set(Some(pos));
        } else if self.store(pos, true) {
            self.touched.borrow_mut().push(pos);
            if below_full() {
                self.stale.set(true);
            }
        }
    }

    pub fn knows(&self, pos: ChunkPos) -> bool {
        self.newest.get() == Some(pos) || self.cached(|entry| entry == (pos, true))
    }

    pub fn take_stale(&self) -> bool {
        self.stale.replace(false)
    }

    pub fn take_touched(&self) -> Vec<ChunkPos> {
        std::mem::take(&mut self.touched.borrow_mut())
    }

    pub fn forget_recent(&self) {
        self.recent.set([None; CACHED]);
        self.newest.set(None);
    }

    pub fn peek(&self, pos: ChunkPos, present: bool) {
        self.note(Read::Peek(pos, present));
        if !self.cached(|(cached, _)| cached == pos) {
            self.store(pos, present);
        }
    }

    pub fn traced<T>(&self, read: impl FnOnce() -> T) -> (T, Trace) {
        let outer_tracing = self.tracing.replace(true);
        let outer = self.trace.replace(Trace::new());
        let outer_muted = self.trace_muted.replace(self.muted.get());
        let value = read();
        let trace = self.trace.replace(outer);
        let inner_muted = self.trace_muted.replace(outer_muted);
        self.tracing.set(outer_tracing);
        if outer_tracing {
            let mut outer = self.trace.borrow_mut();
            for read in trace.reads() {
                outer.note(read, inner_muted == outer_muted);
            }
            outer.exact &= trace.exact;
        }
        (value, trace)
    }

    pub fn volatile(&self) {
        if self.tracing.get() {
            self.trace.borrow_mut().exact = false;
        }
    }

    fn note(&self, read: Read) {
        if self.tracing.get() {
            self.trace.borrow_mut().note(read, self.muted.get() == self.trace_muted.get());
        }
    }

    pub fn muted<T>(&self, read: impl FnOnce() -> T) -> T {
        let was = self.muted.replace(true);
        let value = read();
        self.muted.set(was);
        value
    }

    fn cached(&self, matches: impl Fn((ChunkPos, bool)) -> bool) -> bool {
        self.recent.get().into_iter().flatten().any(matches)
    }

    fn store(&self, pos: ChunkPos, present: bool) -> bool {
        if self.muted.get() {
            return false;
        }
        let mut recent = self.recent.get();
        recent.rotate_right(1);
        recent[0] = Some((pos, present));
        self.recent.set(recent);
        self.newest.set(present.then_some(pos));
        true
    }

    pub fn take(&self) -> Vec<ChunkPos> {
        self.forget_recent();
        self.stale.set(false);
        self.take_touched()
    }

    pub fn miss(&self, pos: ChunkPos) {
        self.note(Read::Miss(pos));
        if self.recording.get() && self.missed.get().is_none() && !self.attempted.borrow().contains(&pos) {
            self.missed.set(Some(pos));
        }
    }

    pub(super) fn record(&self) {
        self.recording.set(true);
        self.missed.set(None);
    }

    pub(super) fn first_miss(&self) -> Option<ChunkPos> {
        self.recording.set(false);
        let missed = self.missed.take();
        if let Some(pos) = missed {
            self.attempted.borrow_mut().push(pos);
        }
        missed
    }

    pub(super) fn forget_attempts(&self) {
        self.attempted.borrow_mut().clear();
    }
}

#[cfg(test)]
mod tests {
    use calcite_random::{LegacyRandom, RandomSource};

    use super::{CACHED, ChunkReads, Read, Trace};

    fn play(reads: impl Iterator<Item = Read>, start: [Option<((i32, i32), bool)>; CACHED]) -> ([Option<((i32, i32), bool)>; CACHED], Vec<(i32, i32)>) {
        let chunks = ChunkReads::default();
        chunks.recent.set(start);
        for read in reads {
            match read {
                Read::Touch(pos) => chunks.touch(pos, || false),
                Read::Peek(pos, present) => chunks.peek(pos, present),
                Read::Miss(pos) => chunks.miss(pos),
            }
        }
        (chunks.recent.get(), chunks.take_touched())
    }

    #[test]
    fn a_trace_replays_like_every_read() {
        let mut random = LegacyRandom::new(7);
        let mut shortened = 0;
        for _ in 0..200_000 {
            let mut draw = |bound: i32| random.next_int_bounded(bound);
            let spread = 2 + draw(4);
            let mut start = [None; CACHED];
            for slot in 0..CACHED {
                let entry = ((draw(6), 0), draw(4) > 0);
                if draw(5) > 0 && !start.iter().flatten().any(|&(pos, _)| pos == entry.0) {
                    start[slot] = Some(entry);
                }
            }
            let reads: Vec<Read> = (0..1 + draw(12))
                .map(|_| match (draw(3), (draw(spread), 0)) {
                    (0, pos) => Read::Peek(pos, pos.0 != 3),
                    (_, pos) if pos.0 == 3 => Read::Miss(pos),
                    (_, pos) => Read::Touch(pos),
                })
                .collect();
            let mut trace = Trace::new();
            reads.iter().for_each(|&read| trace.note(read, true));
            if trace.exact() {
                shortened += reads.len() - trace.reads().count();
                assert_eq!(play(reads.iter().copied(), start), play(trace.reads(), start), "{:?}", reads.len());
            }
        }
        assert!(shortened > 100_000);
    }
}
