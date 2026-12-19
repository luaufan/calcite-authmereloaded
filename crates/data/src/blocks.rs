use std::sync::LazyLock;

use crate::generated::{BLOCKS, PROPERTIES, STATE_TO_BLOCK};
use crate::name_hash::NameMap;

static BLOCKS_BY_NAME: LazyLock<NameMap<u16>> =
    LazyLock::new(|| BLOCKS.iter().enumerate().map(|(id, block)| (block.name, id as u16)).collect());

pub(crate) struct PropertyDefinition {
    pub(crate) name: &'static str,
    pub(crate) values: &'static [&'static str],
}

pub(crate) struct BlockDefinition {
    pub(crate) name: &'static str,
    pub(crate) first_state: u16,
    pub(crate) state_count: u16,
    pub(crate) default_state: u16,
    pub(crate) properties: &'static [(u16, u16)],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Property(u16);

impl Property {
    pub fn name(self) -> &'static str {
        PROPERTIES[usize::from(self.0)].name
    }

    pub fn values(self) -> &'static [&'static str] {
        PROPERTIES[usize::from(self.0)].values
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Block(u16);

impl Block {
    pub const fn from_report_id(id: u16) -> Block {
        Block(id)
    }

    pub fn count() -> usize {
        BLOCKS.len()
    }

    pub fn from_id(id: u16) -> Option<Block> {
        (usize::from(id) < BLOCKS.len()).then_some(Block(id))
    }

    pub fn from_name(name: &str) -> Option<Block> {
        BLOCKS_BY_NAME.get(name).map(|&id| Block(id))
    }

    pub fn id(self) -> u16 {
        self.0
    }

    pub fn name(self) -> &'static str {
        self.definition().name
    }

    pub fn default_state(self) -> BlockState {
        BlockState(self.definition().default_state)
    }

    pub fn first_state(self) -> BlockState {
        BlockState(self.definition().first_state)
    }

    pub fn state_count(self) -> u16 {
        self.definition().state_count
    }

    pub fn properties(self) -> impl Iterator<Item = Property> {
        self.definition()
            .properties
            .iter()
            .map(|&(property, _)| Property(property))
    }

    pub fn property(self, name: &str) -> Option<Property> {
        self.properties().find(|property| property.name() == name)
    }

    pub fn with_properties_of(self, source: BlockState) -> BlockState {
        source.block().properties().fold(self.default_state(), |state, property| {
            source
                .value(property)
                .and_then(|value| state.with(property, value))
                .unwrap_or(state)
        })
    }

    fn definition(self) -> &'static BlockDefinition {
        &BLOCKS[usize::from(self.0)]
    }

    fn stride(self, property: Property) -> Option<u16> {
        self.definition()
            .properties
            .iter()
            .find(|&&(candidate, _)| candidate == property.0)
            .map(|&(_, stride)| stride)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockState(u16);

impl BlockState {
    pub const AIR: BlockState = BlockState(0);

    pub const fn from_report_id(id: u16) -> BlockState {
        BlockState(id)
    }

    pub fn count() -> usize {
        STATE_TO_BLOCK.len()
    }

    #[inline]
    pub fn from_id(id: u16) -> Option<BlockState> {
        (usize::from(id) < STATE_TO_BLOCK.len()).then_some(BlockState(id))
    }

    #[inline]
    pub fn id(self) -> u16 {
        self.0
    }

    #[inline]
    pub fn block(self) -> Block {
        Block(STATE_TO_BLOCK[usize::from(self.0)])
    }

    #[inline]
    pub fn value(self, property: Property) -> Option<usize> {
        let block = self.block();
        let stride = block.stride(property)?;
        let offset = self.0 - block.definition().first_state;
        Some(usize::from(offset / stride) % property.values().len())
    }

    #[inline]
    pub fn with(self, property: Property, value: usize) -> Option<BlockState> {
        let current = self.value(property)?;
        if value >= property.values().len() {
            return None;
        }
        let stride = usize::from(self.block().stride(property)?);
        let id = usize::from(self.0) - current * stride + value * stride;
        Some(BlockState(id as u16))
    }

    pub fn with_properties_of(self, source: BlockState) -> BlockState {
        source.block().properties().fold(self, |state, property| {
            let own = state.block().property(property.name()).filter(|own| own.values() == property.values());
            match (own, source.value(property)) {
                (Some(own), Some(value)) => state.with(own, value).unwrap_or(state),
                _ => state,
            }
        })
    }

    pub fn with_named(self, property: &str, value: &str) -> Option<BlockState> {
        let property = self.block().property(property)?;
        let value = property
            .values()
            .iter()
            .position(|candidate| *candidate == value)?;
        self.with(property, value)
    }
}
