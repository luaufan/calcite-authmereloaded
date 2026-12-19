use std::cell::{Cell, RefCell};

use calcite_worldgen::template::{Bystanders, SpawnedEntity};

use super::jockeys::unridden;
use super::mob::Jockey;
use super::{Entities, LoadHost, load_tree_reporting, read_kind, report_problems, seat};
use crate::game::shared::{ProfileLookup, next_id};
use crate::game::value_input::Input;
use crate::game::{Game, Problems};
use crate::physics::Aabb;

const TEMPLATE_LOGGER: &str = "net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplate";

struct FreshIds<'a, 'b> {
    ids: &'a Cell<i32>,
    profiles: &'b RefCell<ProfileLookup<'a>>,
    ahead: Vec<i32>,
    constructed: bool,
}

impl<'a, 'b> FreshIds<'a, 'b> {
    fn new(ids: &'a Cell<i32>, profiles: &'b RefCell<ProfileLookup<'a>>, rider_first: bool, constructed: bool) -> FreshIds<'a, 'b> {
        let ahead = if rider_first {
            let rider = next_id(ids);
            vec![rider, next_id(ids)]
        } else {
            Vec::new()
        };
        FreshIds { ids, profiles, ahead, constructed }
    }
}

impl LoadHost for FreshIds<'_, '_> {
    fn next_id(&mut self) -> i32 {
        self.ahead.pop().unwrap_or_else(|| next_id(self.ids))
    }

    fn profile_id(&mut self, name: &str) -> Option<u128> {
        self.profiles.borrow_mut().profile_id(name)
    }

    fn constructs(&self) -> bool {
        self.constructed
    }
}

pub struct Arrivals<'a> {
    store: RefCell<&'a mut Entities>,
    ids: &'a Cell<i32>,
    profiles: RefCell<ProfileLookup<'a>>,
    joined: RefCell<Vec<i32>>,
    problems: RefCell<Problems>,
    difficulty: u8,
}

impl<'a> Arrivals<'a> {
    pub(in crate::game) fn into(store: &'a mut Entities, ids: &'a Cell<i32>, profiles: ProfileLookup<'a>, difficulty: u8) -> Arrivals<'a> {
        Arrivals {
            store: RefCell::new(store),
            ids,
            difficulty,
            profiles: RefCell::new(profiles),
            joined: RefCell::new(Vec::new()),
            problems: RefCell::new(Problems::new("")),
        }
    }

    pub fn joined(self) -> Vec<i32> {
        report_problems(TEMPLATE_LOGGER, &self.problems.into_inner());
        self.joined.into_inner()
    }
}

impl Bystanders for Arrivals<'_> {
    fn unridden(&self, kind: usize, [min, max]: [[f64; 3]; 2]) -> Option<i32> {
        unridden(&self.store.borrow(), kind, &Aabb::new(min, max))
    }

    fn join(&self, spawned: SpawnedEntity) -> Option<SpawnedEntity> {
        let SpawnedEntity { tag, vehicle, rider_first, constructed, .. } = spawned;
        let mut problems = self.problems.borrow_mut();
        let kind = read_kind(&mut Input::new(&tag, &mut problems))?;
        let mut tree = load_tree_reporting(kind, &tag, (None, &mut FreshIds::new(self.ids, &self.profiles, rider_first, constructed)), &mut problems, Some(self.difficulty))?;
        super::hanging::keep_placed_yaw(&mut tree[0], &tag);
        let mut store = self.store.borrow_mut();
        seat(&mut store, &mut tree[0], vehicle.map(Jockey::Existing));
        let mut joined = self.joined.borrow_mut();
        for entity in tree {
            joined.push(entity.id);
            store.insert(entity);
        }
        None
    }
}

impl Game {
    pub(in crate::game) fn admit_placed(&mut self, level: usize, joined: Vec<i32>) {
        for id in joined {
            let Some(mut entity) = self.entities[level].take(id) else {
                continue;
            };
            self.settle_admitted(level, &mut entity);
            let name = entity.definition().name;
            self.entities[level].restore(entity);
            self.resolve_arrived_display_text(level, id);
            if self.confirm_admitted(level, id, name) {
                self.start_admitted(level, id, None);
            }
        }
    }
}
