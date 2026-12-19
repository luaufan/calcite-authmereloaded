use calcite_java::{
    JavaHash, OpenHashMap, block_pos_hash, collection_set_capacity, copied_capacity, grown_capacity, hash_map_order, hash_map_order_in,
};
use calcite_nbt::Compound;

#[derive(PartialEq, Eq)]
struct PosKey([i32; 3]);

impl JavaHash for PosKey {
    fn java_hash(&self) -> i32 {
        block_pos_hash(self.0)
    }
}

pub fn position(entity: &Compound) -> [i32; 3] {
    ["x", "y", "z"].map(|axis| entity.int(axis).unwrap_or(0))
}

struct Split<'a> {
    created: Vec<&'a Compound>,
    pending: Vec<&'a Compound>,
}

fn split<'a>(entities: &'a [Compound], created: &[[i32; 3]]) -> Split<'a> {
    let mut map: OpenHashMap<PosKey, ()> = OpenHashMap::default();
    for &pos in created {
        if entities.iter().any(|entity| position(entity) == pos) {
            map.insert(PosKey(pos), ());
        }
    }
    let created_order: Vec<&Compound> = map
        .iter()
        .filter_map(|(key, ())| entities.iter().find(|entity| position(entity) == key.0))
        .collect();
    let pending: Vec<&Compound> = entities.iter().filter(|entity| !created.contains(&position(entity))).collect();
    let hashes: Vec<i32> = pending.iter().map(|entity| block_pos_hash(position(entity))).collect();
    let pending = hash_map_order(&hashes).into_iter().map(|index| pending[index]).collect();
    Split { created: created_order, pending }
}

fn hashes(entities: &[&Compound]) -> Vec<i32> {
    entities.iter().map(|entity| block_pos_hash(position(entity))).collect()
}

pub fn full_order(entities: &[Compound], created: &[[i32; 3]]) -> Vec<Compound> {
    let Split { created, pending } = split(entities, created);
    let copied = hash_map_order_in(&hashes(&pending), copied_capacity(pending.len()));
    created.into_iter().chain(copied.into_iter().map(|index| pending[index])).cloned().collect()
}

pub fn save_order(entities: &[Compound], created: &[[i32; 3]]) -> Vec<Compound> {
    let Split { created, pending } = split(entities, created);
    let capacity = grown_capacity(collection_set_capacity(pending.len()), pending.len() + created.len());
    let inserted: Vec<&Compound> = pending.into_iter().chain(created).collect();
    hash_map_order_in(&hashes(&inserted), capacity).into_iter().map(|index| inserted[index].clone()).collect()
}
