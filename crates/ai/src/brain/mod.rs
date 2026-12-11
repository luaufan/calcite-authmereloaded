mod activity;
mod behavior;
mod block_scan;
mod by_mob;
pub mod behaviors;
mod gate;
pub mod keys;
pub mod mobs;
mod kinds;
mod memory;
mod mind;
mod schedule;
mod sensor;
pub mod sensors;
pub mod vec;
mod view;
pub mod village_sensors;
pub mod poi_sensors;

use calcite_random::LegacyRandom;

pub use activity::Activity;
pub use by_mob::{ByMob, ByMobMut, ByTarget, ByTargetMut, Fixed, Ignore, OnTarget};
pub use block_scan::ManhattanBox;
pub use behavior::{Behavior, BrainView, Conditions, DoNothing, OneShot, Status, Task, Timed, Trigger, draw_duration, meets};
pub use gate::{GateBehavior, OrderPolicy, RunningPolicy, ShufflingList, TriggerGate};
pub use kinds::{MemoryCodec, MemoryKind};
pub use memory::{
    Entities, EntityRef, GlobalPos, Hurt, Memories, Memory, MemoryStatus, MemoryType, MemoryValue, PackedMemory, PositionTracker, Positions,
    SpearStatus, Uuids, VisibleEntities, WalkTarget,
};
pub use sensors::MobSensor;
pub use view::{BrainBody, BrainMob, Category, Seer, DamageTag, Living, is_visible, targetable, tracker_block, tracker_position, tracker_visible, visible_all, visible_closest};
pub use mind::Mind;
pub use schedule::Schedule;
pub use sensor::{DEFAULT_SCAN_RATE, Sensor, SensorSlot};

use mind::activity_bucket;

pub struct ActivityData<B: ?Sized> {
    pub activity: Activity,
    pub behaviors: Vec<(i32, Box<B>)>,
    pub conditions: Vec<(MemoryKind, MemoryStatus)>,
    pub erased_on_stop: Vec<MemoryKind>,
}

impl<B: ?Sized> ActivityData<B> {
    pub fn ranked(activity: Activity, first_priority: i32, behaviors: Vec<Box<B>>) -> ActivityData<B> {
        ActivityData::prioritized(activity, (first_priority..).zip(behaviors).collect())
    }

    pub fn prioritized(activity: Activity, behaviors: Vec<(i32, Box<B>)>) -> ActivityData<B> {
        ActivityData {
            activity,
            behaviors,
            conditions: Vec::new(),
            erased_on_stop: Vec::new(),
        }
    }

    pub fn requiring(mut self, conditions: &Conditions) -> ActivityData<B> {
        self.conditions = conditions.to_vec();
        self
    }

    pub fn erasing(mut self, memories: &[MemoryKind]) -> ActivityData<B> {
        self.erased_on_stop = memories.to_vec();
        self
    }
}

struct Group<B: ?Sized> {
    priority: i32,
    activity: Activity,
    behaviors: Vec<Box<B>>,
}

enum Cursor {
    Starting { group: usize, index: usize, retired: Option<Vec<Activity>> },
    Running { pending: Vec<(usize, usize)>, next: usize },
    Settled,
}

pub struct Brain<B: ?Sized, S: ?Sized> {
    sensors: Vec<SensorSlot<S>>,
    groups: Vec<Group<B>>,
    halted: Option<Cursor>,
}

impl<B: ?Sized, S: ?Sized> Default for Brain<B, S> {
    fn default() -> Brain<B, S> {
        Brain {
            sensors: Vec::new(),
            groups: Vec::new(),
            halted: None,
        }
    }
}

impl<B: ?Sized, S: ?Sized> Brain<B, S> {
    pub fn build<C: ?Sized>(
        sensors: Vec<Box<S>>,
        activities: Vec<ActivityData<B>>,
        packed: Vec<PackedMemory>,
        random: &mut LegacyRandom,
    ) -> (Brain<B, S>, Mind)
    where
        B: Behavior<C>,
        S: Sensor<C>,
    {
        Brain::build_remembering::<C>(&[], sensors, activities, packed, random)
    }

    pub fn build_remembering<C: ?Sized>(
        memories: &[MemoryKind],
        sensors: Vec<Box<S>>,
        activities: Vec<ActivityData<B>>,
        packed: Vec<PackedMemory>,
        random: &mut LegacyRandom,
    ) -> (Brain<B, S>, Mind)
    where
        B: Behavior<C>,
        S: Sensor<C>,
    {
        let mut brain = Brain::default();
        let mut mind = Mind::default();
        for &kind in memories {
            mind.memories.register(kind);
        }
        for sensor in sensors {
            let slot = SensorSlot::new::<C>(sensor, random);
            for kind in slot.sensor.requires() {
                mind.memories.register(kind);
            }
            brain.sensors.push(slot);
        }
        for data in activities {
            brain.add_activity::<C>(&mut mind, data);
        }
        for memory in packed {
            mind.memories.restore(memory);
        }
        (brain, mind)
    }

    pub fn add_activity<C: ?Sized>(&mut self, mind: &mut Mind, data: ActivityData<B>)
    where
        B: Behavior<C>,
    {
        mind.require(data.activity, data.conditions, data.erased_on_stop);
        for (priority, behavior) in data.behaviors {
            for kind in behavior.required_memories() {
                mind.memories.register(kind);
            }
            let index = self.group_index(priority, data.activity);
            self.groups[index].behaviors.push(behavior);
        }
    }

    fn group_index(&mut self, priority: i32, activity: Activity) -> usize {
        if let Some(index) = self.groups.iter().position(|group| group.priority == priority && group.activity == activity) {
            return index;
        }
        let start = self.groups.iter().position(|group| group.priority >= priority).unwrap_or(self.groups.len());
        let end = self.groups[start..].iter().position(|group| group.priority != priority).map_or(self.groups.len(), |offset| start + offset);
        self.groups.insert(
            start,
            Group {
                priority,
                activity,
                behaviors: Vec::new(),
            },
        );
        self.groups[start..=end].sort_by_key(|group| activity_bucket(group.activity));
        let offset = self.groups[start..=end].iter().position(|group| group.activity == activity);
        start + offset.expect("the group just inserted")
    }

    pub fn tick<C: BrainView + ?Sized>(&mut self, mob: &mut C)
    where
        B: Behavior<C>,
        S: Sensor<C>,
    {
        let cursor = match self.halted.take() {
            Some(cursor) => cursor,
            None => {
                mob.mind_mut().memories.forget_outdated();
                for slot in &mut self.sensors {
                    if slot.due::<C>() {
                        mob.update_sensor_ranges();
                        slot.sensor.sense(mob);
                    }
                }
                Cursor::Starting { group: 0, index: 0, retired: None }
            }
        };
        self.halted = self.run(mob, cursor);
    }

    pub fn halted(&self) -> bool {
        self.halted.is_some()
    }

    pub fn halt_settled(&mut self) {
        self.halted = Some(Cursor::Settled);
    }

    pub fn take_settled(&mut self) -> bool {
        let settled = matches!(self.halted, Some(Cursor::Settled));
        if settled {
            self.halted = None;
        }
        settled
    }

    fn run<C: BrainView + ?Sized>(&mut self, mob: &mut C, cursor: Cursor) -> Option<Cursor>
    where
        B: Behavior<C>,
    {
        let time = mob.game_time();
        let (pending, next) = match cursor {
            Cursor::Starting { group, index, retired } => {
                if let Some(halted) = self.start_from(mob, time, (group, index), retired) {
                    return Some(halted);
                }
                (self.running::<C>(), 0)
            }
            Cursor::Running { pending, next } => (pending, next),
            Cursor::Settled => return None,
        };
        for position in next..pending.len() {
            let (group, index) = pending[position];
            self.groups[group].behaviors[index].tick_or_stop(mob, time);
            if mob.take_brain_halt() {
                return Some(Cursor::Running { pending, next: position + 1 });
            }
        }
        None
    }

    fn start_from<C: BrainView + ?Sized>(&mut self, mob: &mut C, time: i64, (first_group, first_index): (usize, usize), mut retired: Option<Vec<Activity>>) -> Option<Cursor>
    where
        B: Behavior<C>,
    {
        for group_index in first_group..self.groups.len() {
            let activity = self.groups[group_index].activity;
            if !retired.as_ref().map_or_else(|| mob.mind().is_active(activity), |active| active.contains(&activity)) {
                continue;
            }
            let first = if group_index == first_group { first_index } else { 0 };
            for index in first..self.groups[group_index].behaviors.len() {
                if self.groups[group_index].behaviors[index].status() != Status::Stopped {
                    continue;
                }
                self.groups[group_index].behaviors[index].try_start(mob, time);
                if mob.take_brain_refresh() {
                    retired.get_or_insert_with(|| mob.mind().active_activities());
                    self.stop_all(mob);
                    mob.rebuild_brain();
                }
                if mob.take_brain_halt() {
                    return Some(Cursor::Starting { group: group_index, index: index + 1, retired });
                }
            }
        }
        None
    }

    pub fn stop_all<C: BrainView + ?Sized>(&mut self, mob: &mut C)
    where
        B: Behavior<C>,
    {
        let time = mob.game_time();
        for (group, index) in self.running::<C>() {
            self.groups[group].behaviors[index].do_stop(mob, time);
        }
    }

    fn running<C: ?Sized>(&self) -> Vec<(usize, usize)>
    where
        B: Behavior<C>,
    {
        let mut running = Vec::new();
        for (group_index, group) in self.groups.iter().enumerate() {
            for (index, behavior) in group.behaviors.iter().enumerate() {
                if behavior.status() == Status::Running {
                    running.push((group_index, index));
                }
            }
        }
        running
    }

    pub fn running_behaviors<C: ?Sized>(&self) -> impl Iterator<Item = &B>
    where
        B: Behavior<C>,
    {
        self.groups
            .iter()
            .flat_map(|group| group.behaviors.iter())
            .filter(|behavior| behavior.status() == Status::Running)
            .map(|behavior| &**behavior)
    }

    pub fn behaviors_mut(&mut self) -> impl Iterator<Item = &mut B> {
        self.groups.iter_mut().flat_map(|group| group.behaviors.iter_mut()).map(|behavior| &mut **behavior)
    }

    pub fn is_brain_dead(&self, mind: &Mind) -> bool {
        mind.memories.is_empty() && self.sensors.is_empty() && self.groups.is_empty()
    }
}
