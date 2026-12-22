use calcite_data::BlockState;

use crate::chunk::state;
use crate::container::{Container, Palette};

#[derive(Clone, Copy, Default)]
pub(crate) struct TickingIds(u64);

impl TickingIds {
    pub(crate) fn of(blocks: &Container) -> TickingIds {
        let ids = match &blocks.palette {
            Palette::Single(value) => u64::from(state(*value).is_randomly_ticking()),
            Palette::Indirect(entries) => entries
                .iter()
                .take(u64::BITS as usize)
                .enumerate()
                .fold(0, |ids, (id, &value)| ids | u64::from(state(value).is_randomly_ticking()) << id),
            Palette::Global => u64::MAX,
        };
        TickingIds(ids)
    }

    pub(crate) fn placed(&mut self, blocks: &Container, bits_before: u8, index: usize, placed: BlockState) {
        if blocks.bits != bits_before {
            *self = TickingIds::of(blocks);
        } else if placed.is_randomly_ticking() {
            self.0 |= 1u64.checked_shl(blocks.id_at(index)).unwrap_or(0);
        }
    }

    #[inline]
    pub(crate) fn may_tick(self, id: u32) -> bool {
        id >= u64::BITS || self.0 >> id & 1 != 0
    }
}
