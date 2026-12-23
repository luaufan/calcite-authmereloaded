use calcite_data::{Direction, FluidState, FluidType};
use calcite_physics::SupportType;
use calcite_world::Chunk;
use calcite_worldgen::feature::LevelReader;

use super::HORIZONTAL;
use crate::physics::Aabb;
use crate::world::{Level, Slot};
use crate::world::blocks::Pos;
use crate::world::chunk_map::FullStatus;
use crate::world::recall::Recall;

pub type FluidMemo = Option<Box<Recall<(Pos, Pos), bool>>>;

const BLOCKS_FLUID_FLOW: &str = "minecraft:blocks_fluid_flow";
const DROP_HEIGHT: f32 = 0.888_888_9;
const SHALLOW: f64 = 0.4;
const FALLING_PULL: f64 = -6.0;
const NORMALIZE_LIMIT: f64 = 1.0e-5_f32 as f64;
const STILL_SQUARED: f64 = 9.0e-6;
const MIN_IMPULSE: f64 = 0.004_500_000_000_000_000_5;

pub type FluidTag = fn(FluidType) -> bool;

#[derive(Default, Clone, Copy)]
struct Current {
    height: f64,
    sum: [f64; 3],
    count: i32,
}

impl Current {
    fn impulse(&self, scale: f64, player: bool) -> [f64; 3] {
        if self.count == 0 || length_squared(self.sum) < NORMALIZE_LIMIT {
            return [0.0; 3];
        }
        let direction = if player { self.sum.map(|axis| axis * (1.0 / f64::from(self.count))) } else { normalize(self.sum) };
        direction.map(|axis| axis * scale)
    }
}

#[derive(Clone)]
struct Tracker {
    kind: FluidType,
    was_in_fluid: bool,
    height: f64,
    eyes_inside: bool,
    touched_while_moving: bool,
    current: Option<Current>,
}

impl Tracker {
    fn new(kind: FluidType) -> Tracker {
        Tracker { kind, was_in_fluid: false, height: 0.0, eyes_inside: false, touched_while_moving: false, current: None }
    }

    fn reset(&mut self) -> bool {
        if self.height == 0.0 && !self.eyes_inside {
            return true;
        }
        self.was_in_fluid = true;
        self.height = 0.0;
        self.eyes_inside = false;
        self.touched_while_moving = false;
        if let Some(current) = &mut self.current {
            *current = Current::default();
        }
        false
    }
}

#[derive(Clone, Default)]
pub struct FluidContact {
    trackers: Vec<Tracker>,
}

fn normalize([x, y, z]: [f64; 3]) -> [f64; 3] {
    let length = (x * x + y * y + z * z).sqrt();
    if length < NORMALIZE_LIMIT { [0.0; 3] } else { [x / length, y / length, z / length] }
}

fn length_squared([x, y, z]: [f64; 3]) -> f64 {
    x * x + y * y + z * z
}

impl FluidContact {
    pub fn height(&self, tag: FluidTag) -> f64 {
        self.trackers.iter().filter(|tracker| tag(tracker.kind)).fold(0.0, |height, tracker| if tracker.height > height { tracker.height } else { height })
    }

    pub fn is_in(&self, tag: FluidTag) -> bool {
        self.trackers.iter().any(|tracker| tag(tracker.kind) && tracker.height > 0.0)
    }

    pub fn is_in_kind(&self, kind: FluidType) -> bool {
        self.trackers.iter().any(|tracker| tracker.kind == kind && tracker.height > 0.0)
    }

    pub fn is_in_any(&self) -> bool {
        self.trackers.iter().any(|tracker| tracker.height > 0.0)
    }

    pub fn eyes_in(&self, tag: FluidTag) -> bool {
        self.trackers.iter().any(|tracker| tracker.eyes_inside && tag(tracker.kind))
    }

    pub fn eyes_in_kind(&self, kind: FluidType) -> bool {
        self.trackers.iter().any(|tracker| tracker.eyes_inside && tracker.kind == kind)
    }

    pub fn entered(&self) -> impl Iterator<Item = FluidType> + '_ {
        self.trackers.iter().filter(|tracker| !tracker.was_in_fluid && tracker.height > 0.0).map(|tracker| tracker.kind)
    }

    pub fn fluids_to_jump_in(&self, threshold: f64) -> Vec<FluidType> {
        self.trackers.iter().filter(|tracker| tracker.height > threshold).map(|tracker| tracker.kind).collect()
    }

    pub fn drag(&self) -> Option<f32> {
        let mut drag = f64::INFINITY;
        for tracker in self.trackers.iter().filter(|tracker| tracker.height > 0.0) {
            let fluid_drag = tracker.kind.drag();
            if f64::from(fluid_drag) < drag {
                drag = f64::from(fluid_drag);
            }
        }
        (drag != f64::INFINITY).then_some(drag as f32)
    }

    pub fn fall_distance_multiplier(&self) -> f32 {
        let mut multiplier = 1.0_f32;
        for tracker in &self.trackers {
            let fluid_multiplier = tracker.kind.fall_distance_multiplier();
            if tracker.touched_while_moving && fluid_multiplier == 0.0 {
                return 0.0;
            }
            if tracker.height > 0.0 {
                multiplier = multiplier.min(fluid_multiplier);
            }
        }
        multiplier
    }

    pub fn visited_during_movement(&mut self, kind: FluidType) {
        self.tracker(kind).touched_while_moving = true;
    }

    pub fn current_impulse(&self, delta: [f64; 3], player: bool, flow_scale: impl Fn(FluidType) -> f64) -> Option<[f64; 3]> {
        if self.trackers.is_empty() {
            return None;
        }
        let mut impulse = [0.0; 3];
        for tracker in &self.trackers {
            if let Some(current) = &tracker.current {
                let part = current.impulse(flow_scale(tracker.kind), player);
                impulse = [0, 1, 2].map(|axis| impulse[axis] + part[axis]);
            }
        }
        let length = length_squared(impulse).sqrt();
        let (x, z) = (delta[0] + impulse[0], delta[2] + impulse[2]);
        if x * x + z * z < STILL_SQUARED && length > NORMALIZE_LIMIT && length < MIN_IMPULSE {
            impulse = normalize(impulse).map(|axis| axis * MIN_IMPULSE);
        }
        Some(impulse)
    }

    fn begin(&mut self) {
        self.trackers.retain_mut(|tracker| !tracker.reset());
    }

    fn tracker(&mut self, kind: FluidType) -> &mut Tracker {
        let index = match self.trackers.iter().position(|tracker| tracker.kind == kind) {
            Some(index) => index,
            None => {
                self.trackers.push(Tracker::new(kind));
                self.trackers.len() - 1
            }
        };
        &mut self.trackers[index]
    }
}

fn affects_flow(kind: FluidType, neighbour: FluidState) -> bool {
    neighbour.is_empty() || neighbour.kind() == kind
}

impl Level {
    fn has_fluid_and_loaded(&self, low: Pos, high: Pos) -> bool {
        let mut has_fluid = false;
        for chunk_z in low[2] >> 4..=high[2] >> 4 {
            for chunk_x in low[0] >> 4..=high[0] >> 4 {
                let loaded = (self.chunk_map.full_status((chunk_x, chunk_z)) >= FullStatus::Full).then(|| self.chunks.get(&(chunk_x, chunk_z))).flatten();
                let Some(Slot { chunk, .. }) = loaded else {
                    self.chunk_reads.peek((chunk_x, chunk_z), false);
                    return false;
                };
                self.chunk_reads.peek((chunk_x, chunk_z), true);
                for section_y in low[1] >> 4..=high[1] >> 4 {
                    if let Some(index) = chunk.section_index(section_y << 4) {
                        has_fluid |= chunk.sections[index].fluids > 0;
                    }
                }
            }
        }
        has_fluid
    }

    fn touches_fluid(&self, low: Pos, high: Pos) -> bool {
        let fluid_in = |chunk: &Chunk, [chunk_x, chunk_z]: [i32; 2]| {
            let columns = |axis: usize, chunk: i32| low[axis].max(chunk << 4)..=high[axis].min((chunk << 4) + 15);
            (low[1].max(self.min_y())..=high[1].min(self.max_y())).any(|y| {
                chunk.section_index(y).is_some_and(|index| chunk.sections[index].fluids > 0)
                    && columns(2, chunk_z).any(|z| columns(0, chunk_x).any(|x| chunk.block((x & 15) as usize, y, (z & 15) as usize).has_fluid()))
            })
        };
        let wet = (low[2] >> 4..=high[2] >> 4).any(|chunk_z| {
            (low[0] >> 4..=high[0] >> 4).any(|chunk_x| self.chunks.get(&(chunk_x, chunk_z)).is_some_and(|Slot { chunk, .. }| fluid_in(chunk, [chunk_x, chunk_z])))
        });
        if !wet && low[1] <= self.max_y() && high[1] >= self.min_y() {
            for x in low[0]..=high[0] {
                for z in low[2]..=high[2] {
                    self.touch_chunk((x >> 4, z >> 4));
                }
            }
        }
        wet
    }

    pub fn update_fluid_contact(&self, contact: &mut FluidContact, area: Option<(&Aabb, f64)>, eye: [f64; 3], with_current: bool, memo: &mut FluidMemo) -> bool {
        contact.begin();
        let Some((area, entity_y)) = area else {
            return false;
        };
        let low = area.min.map(|axis| axis.floor() as i32);
        let high = area.max.map(|axis| axis.ceil() as i32 - 1);
        let eye_block = [eye[0].floor() as i32, eye[2].floor() as i32];
        let around = ([low[0] - 1, low[1], low[2] - 1], [high[0] + 1, high[1], high[2] + 1]);
        if !self.recall(memo, (low, high), || self.has_fluid_and_loaded(around.0, around.1) && self.touches_fluid(low, high)) {
            return false;
        }
        let mut any = false;
        for x in low[0]..=high[0] {
            for y in low[1]..=high[1] {
                for z in low[2]..=high[2] {
                    let pos = [x, y, z];
                    let fluid = self.fluid(pos);
                    if fluid.is_empty() {
                        continue;
                    }
                    let bottom = f64::from(y);
                    let top = bottom + f64::from(self.fluid_height(fluid, pos));
                    if top < area.min[1] {
                        continue;
                    }
                    any = true;
                    let tracker = contact.tracker(fluid.kind());
                    if x == eye_block[0] && z == eye_block[1] && eye[1] >= bottom && eye[1] <= bottom + f64::from(self.camera_height(fluid, pos)) {
                        tracker.eyes_inside = true;
                    }
                    tracker.height = tracker.height.max(top - entity_y);
                    if !with_current {
                        continue;
                    }
                    let height = tracker.height;
                    let mut flow = self.flow(fluid, pos);
                    let current = tracker.current.get_or_insert_with(Current::default);
                    current.height = height.max(current.height);
                    if current.height < SHALLOW {
                        flow = flow.map(|axis| axis * current.height);
                    }
                    current.sum = [0, 1, 2].map(|axis| current.sum[axis] + flow[axis]);
                    current.count += 1;
                }
            }
        }
        any
    }

    fn camera_height(&self, fluid: FluidState, pos: Pos) -> f32 {
        let above = Direction::Up.relative(pos);
        if fluid.is_source() && self.face_sturdy(self.block(above), above, Direction::Down, SupportType::Full) {
            return 1.0;
        }
        self.fluid_height(fluid, pos)
    }

    pub fn flow(&self, fluid: FluidState, pos: Pos) -> [f64; 3] {
        let kind = fluid.kind();
        let own = fluid.own_height();
        let (mut flow_x, mut flow_z) = (0.0_f64, 0.0_f64);
        for direction in HORIZONTAL {
            let side = direction.relative(pos);
            let neighbour = self.fluid(side);
            if !affects_flow(kind, neighbour) {
                continue;
            }
            let height = neighbour.own_height();
            let mut distance = 0.0_f32;
            if height == 0.0 {
                if !self.block(side).is_in_tag(BLOCKS_FLUID_FLOW) {
                    let below = self.fluid(Direction::Down.relative(side));
                    if affects_flow(kind, below) {
                        let below_height = below.own_height();
                        if below_height > 0.0 {
                            distance = own - (below_height - DROP_HEIGHT);
                        }
                    }
                }
            } else if height > 0.0 {
                distance = own - height;
            }
            if distance != 0.0 {
                let [step_x, _, step_z] = direction.offset();
                flow_x += f64::from(step_x) * f64::from(distance);
                flow_z += f64::from(step_z) * f64::from(distance);
            }
        }
        let mut flow = [flow_x, 0.0, flow_z];
        if fluid.is_falling() {
            for direction in HORIZONTAL {
                let side = direction.relative(pos);
                if self.is_solid_face(kind, side, direction) || self.is_solid_face(kind, Direction::Up.relative(side), direction) {
                    let [x, y, z] = normalize(flow);
                    flow = [x, y + FALLING_PULL, z];
                    break;
                }
            }
        }
        normalize(flow)
    }

    fn is_solid_face(&self, kind: FluidType, pos: Pos, direction: Direction) -> bool {
        let state = self.block(pos);
        if state.fluid_state().kind() == kind {
            return false;
        }
        if direction == Direction::Up {
            return true;
        }
        !state.block().is_ice() && self.face_sturdy(state, pos, direction, SupportType::Full)
    }
}
