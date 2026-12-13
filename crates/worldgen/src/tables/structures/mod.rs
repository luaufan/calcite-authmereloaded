mod kinds;
mod pools;
mod sets;

pub use pools::{element, saved_element};

use std::collections::HashMap;

use calcite_registries::LoadedRegistry;
use calcite_registries::value::Value;

use crate::biome::Biome;
use crate::definition::DefId;
use crate::names::{NameId, intern};
use crate::structure_defs::{BiomeSetDef, ElementDef, PoolDef, StructureDef, StructureSetDef};
use crate::tables::density::Density;
use crate::tables::features::Features;
use crate::tables::leak;

pub struct StructureTables {
    pub structures: Vec<StructureDef>,
    pub sets: Vec<StructureSetDef>,
    pub pools: Vec<PoolDef>,
    pub pool_index: HashMap<NameId, usize>,
    pub pool_names: Vec<NameId>,
    pub corner_functions: Vec<DefId>,
}

pub struct StructureSources<'r> {
    pub structures: &'r LoadedRegistry,
    pub sets: &'r LoadedRegistry,
    pub pools: &'r LoadedRegistry,
    pub biomes: &'r LoadedRegistry,
}

pub struct Structures<'r, 'b, 'f> {
    features: &'b mut Features<'r, 'f>,
    density: &'b mut Density<'r>,
    structure_ids: HashMap<&'r str, u16>,
    set_ids: HashMap<&'r str, u16>,
    biome_ids: HashMap<&'r str, Biome>,
    pools: Vec<PoolDef>,
    pool_index: HashMap<NameId, usize>,
    structures: Vec<StructureDef>,
}

fn ids(registry: &LoadedRegistry) -> HashMap<&str, u16> {
    registry.entries.iter().enumerate().map(|(index, entry)| (entry.id.as_str(), index as u16)).collect()
}

fn collect_corner_functions(element: &ElementDef, functions: &mut Vec<DefId>) {
    if let ElementDef::List { elements, .. } = element {
        elements.iter().for_each(|inner| collect_corner_functions(inner, functions));
    }
    for predicate in element.corner_constraint().and_then(|constraint| constraint.predicates).unwrap_or_default() {
        if !functions.contains(&predicate.function) {
            functions.push(predicate.function);
        }
    }
}

pub fn structure_tables<'r>(sources: StructureSources<'r>, features: &mut Features<'r, '_>, density: &mut Density<'r>) -> StructureTables {
    let mut builder = Structures {
        features,
        density,
        structure_ids: ids(sources.structures),
        set_ids: ids(sources.sets),
        biome_ids: ids(sources.biomes),
        pools: Vec::new(),
        pool_index: HashMap::new(),
        structures: Vec::new(),
    };
    for entry in &sources.pools.entries {
        builder.pool_index.insert(intern(&entry.id), usize::MAX);
    }
    for entry in &sources.pools.entries {
        builder.named_pool(&entry.id, &entry.value);
    }
    for entry in &sources.structures.entries {
        let structure = builder.structure(&entry.id, &entry.value);
        builder.structures.push(structure);
    }
    let sets = sources.sets.entries.iter().map(|entry| builder.set(&entry.id, &entry.value)).collect();
    let pool_names = sources.pools.entries.iter().map(|entry| intern(&entry.id)).collect();
    let mut corner_functions = Vec::new();
    for element in builder.pools.iter().flat_map(|pool| pool.elements) {
        collect_corner_functions(element, &mut corner_functions);
    }
    StructureTables { structures: builder.structures, sets, pools: builder.pools, pool_index: builder.pool_index, pool_names, corner_functions }
}

impl Structures<'_, '_, '_> {
    fn biome_set(&self, value: &Value) -> BiomeSetDef {
        match value {
            Value::TagSet(tag) => BiomeSetDef::Tag(leak::text(tag)),
            listed => BiomeSetDef::List(leak::slice(
                listed.items().iter().map(|item| *self.biome_ids.get(item.text()).unwrap_or_else(|| panic!("the biome {} is bound", item.text()))).collect(),
            )),
        }
    }
}
