use std::collections::HashMap;

use calcite_registries::LoadedRegistry;
use calcite_registries::codecs::block_states::state;
use calcite_registries::value::Value;

use crate::tables::features::{block_set, heightmap, rule_test};
use crate::tables::values::int_def;
use crate::template::processor::Processor;
use crate::template::processor::rules::{Modifier, PosTest, Rule};

const PROCESSOR_LISTS: &str = "minecraft:worldgen/processor_list";

pub struct Processors<'r> {
    ids: HashMap<&'r str, u16>,
    pub lists: Vec<Vec<Processor>>,
}

impl<'r> Processors<'r> {
    pub fn new(registry: &'r LoadedRegistry) -> Processors<'r> {
        Processors {
            ids: registry.entries.iter().enumerate().map(|(index, entry)| (entry.id.as_str(), index as u16)).collect(),
            lists: registry.entries.iter().map(|entry| list(&entry.value)).collect(),
        }
    }

    pub fn installed(taken: usize) -> Processors<'static> {
        Processors {
            ids: calcite_data::world_registry_entries(PROCESSOR_LISTS).iter().enumerate().map(|(index, id)| (*id, index as u16)).collect(),
            lists: (0..taken).map(|_| Vec::new()).collect(),
        }
    }

    pub fn list(&mut self, value: &Value) -> u16 {
        match value {
            Value::Reference(id) => *self.ids.get(id.as_str()).unwrap_or_else(|| panic!("the processor list {id} is bound")),
            Value::Inline(direct) => {
                self.lists.push(list(direct));
                (self.lists.len() - 1) as u16
            }
            other => panic!("a processor list is a reference or inline, not {other:?}"),
        }
    }
}

fn list(value: &Value) -> Vec<Processor> {
    value.items().iter().map(processor).collect()
}

fn processor(value: &Value) -> Processor {
    let (kind, body) = value.case();
    match kind {
        0 => Processor::Blackstone,
        1 => Processor::BlockAge { mossiness: body.at(0).float() },
        2 => Processor::Ignore(body.at(0).items().iter().map(|item| state(item).block()).collect()),
        3 => Processor::BlockRot { rottable: body.field(0).map(block_set), integrity: body.at(1).float() },
        4 => Processor::Capped { delegate: Box::new(processor(body.at(0))), limit: int_def(body.at(1)) },
        5 => Processor::Gravity { heightmap: heightmap(body.at(0)), offset: body.at(1).int() },
        6 => Processor::JigsawReplacement,
        7 => Processor::LavaSubmerged,
        8 => Processor::Nop,
        9 => Processor::Protected(block_set(body.at(0))),
        _ => Processor::Rule(body.at(0).items().iter().map(rule).collect()),
    }
}

fn rule(value: &Value) -> Rule {
    Rule {
        input: rule_test(value.at(0)),
        location: rule_test(value.at(1)),
        position: position_test(value.at(2)),
        output: state(value.at(3)),
        modifier: modifier(value.at(4)),
    }
}

fn position_test(value: &Value) -> PosTest {
    let (kind, body) = value.case();
    let (min_chance, max_chance, min_dist, max_dist) = match kind {
        0 => return PosTest::Always,
        _ => (body.at(0).float(), body.at(1).float(), body.at(2).int(), body.at(3).int()),
    };
    match kind {
        1 => PosTest::Linear { min_chance, max_chance, min_dist, max_dist },
        _ => {
            let axis = match body.at(4).text() {
                "x" => 0,
                "y" => 1,
                _ => 2,
            };
            PosTest::AxisAligned { min_chance, max_chance, min_dist, max_dist, axis }
        }
    }
}

fn modifier(value: &Value) -> Modifier {
    let (kind, body) = value.case();
    match kind {
        0 => Modifier::Clear,
        1 => Modifier::Passthrough,
        2 => match body.at(0).nbt() {
            calcite_nbt::Tag::Compound(tag) => Modifier::AppendStatic(tag.clone()),
            other => panic!("append_static data is a compound, not {other}"),
        },
        _ => Modifier::AppendLoot(crate::tables::leak::text(body.at(0).text())),
    }
}
