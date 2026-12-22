use calcite_data::{entity_type_id, tags};
use calcite_items::encode_component;
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::components::{Collected, ItemView, id, read};
use super::{Data, Pos, ReleaseStatus, type_name};
use crate::game::entities::load_codecs::block_pos;
use crate::world::Level;

const BEEHIVE: &str = "minecraft:beehive";
const BEES: &str = "bees";
const BEES_COMPONENT: &str = "minecraft:bees";
const FLOWER_POS: &str = "flower_pos";
const BEE: &str = "minecraft:bee";
const MIN_TICKS_IN_HIVE: i32 = 600;
const ENTITY_DATA: &str = "entity_data";
const ENTITY_TYPES: &str = "minecraft:entity_type";
const INHABITORS: &str = "minecraft:beehive_inhabitors";
const FIRE: &str = "minecraft:fire";
const MAX_OCCUPANTS: usize = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beehive {
    pub bees: Vec<Tag>,
    pub flower_pos: Option<Pos>,
}

impl Beehive {
    pub fn load(tag: &Compound) -> Beehive {
        let bees = match tag.get(BEES).and_then(|bees| read(BEES_COMPONENT, bees)).map(|bees| encode_component(id(BEES_COMPONENT), &bees)) {
            Some(Tag::List(bees)) => bees,
            _ => Vec::new(),
        };
        let flower_pos = tag.get(FLOWER_POS).and_then(|pos| block_pos(pos).result_or_partial());
        Beehive { bees, flower_pos }
    }

    pub fn apply_implicit(&mut self, view: &mut ItemView) {
        self.bees = match view.get_tag(BEES_COMPONENT) {
            Some(Tag::List(bees)) => bees,
            _ => Vec::new(),
        };
    }

    pub fn collect_implicit(&self, out: &mut Collected) {
        out.set(BEES_COMPONENT, read(BEES_COMPONENT, &Tag::List(self.bees.clone())));
    }

    pub fn save(&self, tag: &mut Compound) {
        tag.insert(BEES.to_owned(), Tag::List(self.bees.clone()));
        if let Some(pos) = self.flower_pos {
            tag.insert(FLOWER_POS.to_owned(), Tag::IntArray(pos.to_vec()));
        }
    }
}

pub(super) fn inhabitor(bee: &Tag) -> Option<&Compound> {
    let Tag::Compound(bee) = bee else {
        return None;
    };
    let data = bee.compound(ENTITY_DATA)?;
    let kind = data.string("id").and_then(entity_type_id)?;
    tags().get(ENTITY_TYPES, INHABITORS).is_some_and(|types| types.contains(&(kind as u32))).then_some(data)
}

pub(in crate::world) fn occupant(ticks_in_hive: i32) -> Tag {
    let mut entity_data = Compound::new();
    entity_data.insert("id".to_owned(), Tag::String(BEE.to_owned()));
    let mut bee = Compound::new();
    bee.insert("entity_data".to_owned(), Tag::Compound(entity_data));
    bee.insert("ticks_in_hive".to_owned(), Tag::Int(ticks_in_hive));
    bee.insert("min_ticks_in_hive".to_owned(), Tag::Int(MIN_TICKS_IN_HIVE));
    Tag::Compound(bee)
}

pub struct HiveRoom {
    pub occupants: usize,
    pub near_fire: bool,
}

impl Level {
    pub fn hive_room(&self, pos: Pos) -> Option<HiveRoom> {
        let Some(Data::Beehive(hive)) = self.block_entity(pos).map(|entity| &entity.data) else {
            return None;
        };
        Some(HiveRoom { occupants: hive.bees.len(), near_fire: self.fire_nearby(pos) })
    }

    fn fire_nearby(&self, [x, y, z]: Pos) -> bool {
        (-1..=1).any(|dx| (-1..=1).any(|dy| (-1..=1).any(|dz| self.block([x + dx, y + dy, z + dz]).block().name() == FIRE)))
    }

    pub(in crate::world) fn is_beehive(&self, pos: Pos) -> bool {
        self.block_entity(pos).is_some_and(|entity| type_name(entity.kind) == BEEHIVE)
    }

    pub fn beehive_bees(&self, pos: Pos) -> Option<usize> {
        match self.block_entity(pos).map(|entity| &entity.data) {
            Some(Data::Beehive(hive)) => Some(hive.bees.len()),
            _ => None,
        }
    }

    pub(in crate::world) fn beehive_has_bees(&self, pos: Pos) -> bool {
        matches!(self.block_entity(pos).map(|entity| &entity.data), Some(Data::Beehive(hive)) if !hive.bees.is_empty())
    }

    pub(in crate::world) fn release_hive_beside_fire(&mut self, pos: Pos) {
        if self.is_beehive(pos) && self.fire_nearby(pos) {
            self.empty_hive(pos);
        }
    }

    pub(in crate::world) fn empty_hive(&mut self, pos: Pos) {
        let state = self.block(pos);
        self.release_hive(pos, state, ReleaseStatus::Emergency, None);
    }

    pub fn hive_has_room(&self, pos: Pos) -> bool {
        matches!(self.block_entity(pos).map(|entity| &entity.data), Some(Data::Beehive(hive)) if hive.bees.len() < MAX_OCCUPANTS)
    }

    pub fn add_occupant(&mut self, pos: Pos, occupant: Tag, flower: Option<Pos>) -> bool {
        let Some(Data::Beehive(hive)) = self.block_entity(pos).map(|entity| &entity.data) else {
            return false;
        };
        if hive.bees.len() >= MAX_OCCUPANTS {
            return false;
        }
        let takes_flower = flower.is_some() && (hive.flower_pos.is_none() || self.random.next_boolean());
        if let Some(Data::Beehive(hive)) = self.block_entity_mut(pos).map(|entity| &mut entity.data) {
            hive.bees.push(occupant);
            if takes_flower && let Some(flower) = flower {
                hive.flower_pos = Some(flower);
            }
        }
        true
    }

    pub(in crate::world) fn store_bee(&mut self, pos: Pos, ticks_in_hive: i32) {
        if let Some(Data::Beehive(hive)) = self.block_entity_mut(pos).map(|entity| &mut entity.data) {
            hive.bees.push(occupant(ticks_in_hive));
        }
    }

    #[cfg(test)]
    pub(in crate::world) fn beehives(&self) -> Vec<(Pos, Vec<(i32, i32)>)> {
        let int = |bee: &Compound, key: &str| bee.get(key).and_then(Tag::int_value).unwrap_or(0);
        self.chunks
            .values()
            .flat_map(|slot| slot.entities.iter())
            .filter_map(|entity| match &entity.data {
                Data::Beehive(hive) => Some((entity.pos, hive)),
                _ => None,
            })
            .map(|(pos, hive)| {
                let bees = hive
                    .bees
                    .iter()
                    .filter_map(|bee| match bee {
                        Tag::Compound(bee) => Some((int(bee, "ticks_in_hive"), int(bee, "min_ticks_in_hive"))),
                        _ => None,
                    })
                    .collect();
                (pos, bees)
            })
            .collect()
    }
}
