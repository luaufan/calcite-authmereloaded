use calcite_world::Chunk;

use super::ChunkTickRules;
use crate::world::chunk_map::{ChunkMap, ChunkPos};
use crate::world::{Level, Slot};

const PLANNED: usize = 12;
const LOOKAHEAD: usize = 8;

#[derive(Clone, Copy)]
pub(super) struct Plan {
    pub pos: ChunkPos,
    writes: Option<u64>,
    count: u8,
    sections: [u8; PLANNED],
    cells: [u64; PLANNED],
}

impl Plan {
    pub fn unread(pos: ChunkPos) -> Plan {
        Plan { pos, writes: None, count: 0, sections: [0; PLANNED], cells: [0; PLANNED] }
    }

    pub fn sections(&self) -> impl Iterator<Item = (usize, u64)> + use<> {
        let Plan { count, sections, cells, .. } = *self;
        (0..usize::from(count)).map(move |at| (usize::from(sections[at]), cells[at]))
    }

    fn read(&mut self, chunk: &Chunk, sections: usize) -> bool {
        self.count = 0;
        for (index, section) in chunk.sections.iter().take(sections).enumerate().filter(|(_, section)| section.is_randomly_ticking()) {
            let at = usize::from(self.count);
            let (Some(kept), Ok(index)) = (self.sections.get_mut(at), u8::try_from(index)) else {
                return false;
            };
            *kept = index;
            self.cells[at] = section.ticking_cells();
            self.count += 1;
        }
        true
    }
}

#[derive(Default)]
pub struct TickPlans {
    version: Option<(u64, u64)>,
    plans: Vec<Plan>,
}

impl TickPlans {
    fn follow(&mut self, chunk_map: &ChunkMap) {
        let version = chunk_map.ticking_version();
        if self.version == Some(version) {
            return;
        }
        self.version = Some(version);
        let old = std::mem::take(&mut self.plans);
        self.plans.reserve(old.len() + LOOKAHEAD);
        let mut next = 0;
        for pos in chunk_map.random_ticking_chunks() {
            match old[next..].iter().take(LOOKAHEAD).position(|plan| plan.pos == pos) {
                Some(ahead) => {
                    self.plans.push(old[next + ahead]);
                    next += ahead + 1;
                }
                None => self.plans.push(Plan::unread(pos)),
            }
        }
    }
}

impl Level {
    pub fn tick_random_chunks(&mut self, rules: &ChunkTickRules) {
        let mut ticked = std::mem::take(&mut self.tick_plans);
        ticked.follow(&self.chunk_map);
        for plan in &mut ticked.plans {
            self.tick_planned_chunk(plan, rules);
        }
        self.tick_plans = ticked;
    }

    pub(super) fn plan_holds(&self, plan: &Plan) -> bool {
        plan.writes.is_some_and(|writes| self.chunks.quiet_since(plan.pos, writes))
    }

    pub(super) fn refresh_plan(&self, plan: &mut Plan) -> bool {
        if self.plan_holds(plan) {
            return true;
        }
        let Some(Slot { chunk, .. }) = self.chunks.get(&plan.pos) else {
            return false;
        };
        let complete = plan.read(chunk, self.dimension_type.section_count());
        plan.writes = complete.then(|| self.chunks.writes());
        complete
    }
}
