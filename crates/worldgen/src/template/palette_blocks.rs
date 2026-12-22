use calcite_data::BlockState;

use super::BlockInfo;

pub(super) const NO_TAG: u16 = u16::MAX;

#[derive(Clone, Copy)]
pub(super) struct NearBlock {
    pos: [i16; 3],
    state: BlockState,
    tag: u16,
}

pub(super) enum PaletteBlocks {
    Near(Box<[NearBlock]>),
    Far(Box<[BlockInfo]>),
}

impl NearBlock {
    fn new(info: &BlockInfo) -> Option<NearBlock> {
        let [x, y, z] = info.pos;
        let pos = [i16::try_from(x).ok()?, i16::try_from(y).ok()?, i16::try_from(z).ok()?];
        Some(NearBlock { pos, state: info.state, tag: info.tag.unwrap_or(NO_TAG) })
    }

    fn info(self) -> BlockInfo {
        BlockInfo { pos: self.pos.map(i32::from), state: self.state, tag: (self.tag != NO_TAG).then_some(self.tag) }
    }
}

impl PaletteBlocks {
    pub(super) fn new(blocks: Vec<BlockInfo>) -> PaletteBlocks {
        match blocks.iter().map(NearBlock::new).collect::<Option<Box<[NearBlock]>>>() {
            Some(near) => PaletteBlocks::Near(near),
            None => PaletteBlocks::Far(blocks.into()),
        }
    }

    pub(super) fn len(&self) -> usize {
        match self {
            PaletteBlocks::Near(blocks) => blocks.len(),
            PaletteBlocks::Far(blocks) => blocks.len(),
        }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = BlockInfo> + '_ {
        let (near, far): (&[NearBlock], &[BlockInfo]) = match self {
            PaletteBlocks::Near(blocks) => (blocks, &[]),
            PaletteBlocks::Far(blocks) => (&[], blocks),
        };
        near.iter().map(|block| block.info()).chain(far.iter().copied())
    }
}
