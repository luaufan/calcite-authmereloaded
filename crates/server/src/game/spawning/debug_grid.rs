use calcite_data::entity_types;
use calcite_nbt::Tag;

use crate::game::entities::mob::{self, baby_start_age, dragon, set_no_ai};
use crate::game::entities::{Behavior, Entity, create_entity};
use crate::world::SpawnedMobs;

const ENTITY_SPACING: i32 = 8;
const MOB_HEIGHT: f64 = 70.0;
const MOB_BABY_HEIGHT: f64 = 76.0;
const UNSET_ID: i32 = 0;
const PEACEFUL: u8 = 0;
const AGE: &str = "Age";
const AGE_LOCKED: &str = "AgeLocked";

pub fn spawn_debug_entities((chunk_x, chunk_z): (i32, i32), difficulty: u8) -> SpawnedMobs {
    let mut spawned = SpawnedMobs::default();
    for x in 0..16 {
        for z in 0..16 {
            let column = [(chunk_x << 4) + x, (chunk_z << 4) + z];
            if let Some(kind) = entity_type_for(column) {
                spawn_entity(&mut spawned, kind, column, difficulty);
            }
        }
    }
    spawned
}

fn grid_size() -> (i32, i32) {
    let count = entity_types().len() as f32;
    let width = count.sqrt().ceil() as i32;
    (width, (count / width as f32).ceil() as i32)
}

fn entity_type_for([x, z]: [i32; 2]) -> Option<usize> {
    let (x, z) = (x.wrapping_neg(), z.wrapping_neg());
    if x <= 0 || z <= 0 || x % ENTITY_SPACING != 0 || z % ENTITY_SPACING != 0 {
        return None;
    }
    let (x, z) = ((x - 1) / ENTITY_SPACING, (z - 1) / ENTITY_SPACING);
    let (width, height) = grid_size();
    if x >= width || z >= height {
        return None;
    }
    let index = x.wrapping_mul(width).wrapping_add(z).unsigned_abs() as usize;
    (index < entity_types().len()).then_some(index)
}

fn spawn_entity(spawned: &mut SpawnedMobs, kind: usize, [x, z]: [i32; 2], difficulty: u8) {
    let Some(entity) = create(spawned, kind, difficulty) else {
        return;
    };
    let grows = can_be_baby(&entity);
    add_entity(spawned, entity, [f64::from(x), MOB_HEIGHT, f64::from(z)]);
    if !grows {
        return;
    }
    if let Some(mut baby) = create(spawned, kind, difficulty) {
        lock_as_baby(&mut baby);
        add_entity(spawned, baby, [f64::from(x), MOB_BABY_HEIGHT, f64::from(z)]);
    }
}

fn create(spawned: &mut SpawnedMobs, kind: usize, difficulty: u8) -> Option<Entity> {
    if difficulty == PEACEFUL && !entity_types()[kind].peaceful {
        return None;
    }
    let entity = create_entity(kind, UNSET_ID)?;
    spawned.created += 1 + dragon::part_count(kind);
    Some(entity)
}

fn can_be_baby(entity: &Entity) -> bool {
    mob::state(entity).and_then(|mob| mob.kind.ageable()).is_some_and(|ageable| !ageable.never_baby)
}

fn lock_as_baby(entity: &mut Entity) {
    let Some(mut saved) = entity.save_alone() else {
        return;
    };
    saved.insert(AGE.to_owned(), Tag::Int(baby_start_age(entity.kind)));
    saved.insert(AGE_LOCKED.to_owned(), Tag::Byte(1));
    entity.load(&saved);
}

fn add_entity(spawned: &mut SpawnedMobs, mut entity: Entity, position: [f64; 3]) {
    entity.snap_to(position);
    entity.body.rotation[0] = 0.0;
    entity.invulnerable = true;
    entity.set_custom_name(Some(entity.type_description()));
    if matches!(entity.behavior, Behavior::Mob(_)) {
        set_no_ai(&mut entity.data, true);
    }
    spawned.tags.push(entity.save_alone().unwrap_or_default());
}
