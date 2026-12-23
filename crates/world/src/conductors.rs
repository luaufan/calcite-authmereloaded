use calcite_data::BlockState;

use crate::chunk::{Section, state};
use crate::container::{Container, Palette};

#[derive(Clone, Copy, Default)]
pub(crate) struct Conductors {
    conducting: u16,
    open: u16,
}

impl Conductors {
    pub(crate) fn of(blocks: &Container) -> Conductors {
        let mut conductors = Conductors::default();
        match blocks.palette() {
            Palette::Single(value) => conductors.learn(0, state(value)),
            Palette::Indirect(entries) => {
                for (id, value) in (0..u16::BITS).zip(entries.iter()) {
                    conductors.learn(id, state(value));
                }
            }
            Palette::Global => {}
        }
        conductors
    }

    pub(crate) fn learn(&mut self, id: u32, placed: BlockState) {
        if placed.has_dynamic_shape() {
            return;
        }
        let known = if placed.is_redstone_conductor() { &mut self.conducting } else { &mut self.open };
        *known |= 1u16.checked_shl(id).unwrap_or(0);
    }

    fn fill(self, blocks: &Container) -> bool {
        match blocks.palette() {
            Palette::Single(_) => self.conducting == 1,
            Palette::Indirect(entries) => entries.len() <= u16::BITS as usize && self.conducting.count_ones() as usize == entries.len(),
            Palette::Global => false,
        }
    }

    fn at(self, id: u32) -> Option<bool> {
        let bit = 1u16.checked_shl(id)?;
        (self.conducting & bit != 0).then_some(true).or_else(|| (self.open & bit != 0).then_some(false))
    }
}

impl Section {
    pub fn conducts_redstone(&self, index: usize) -> Option<bool> {
        let conductors = self.ticking_ids.conductors;
        if matches!(self.blocks.palette(), Palette::Global) {
            return None;
        }
        if conductors.fill(&self.blocks) {
            return Some(true);
        }
        conductors.at(self.blocks.id_at(index))
    }
}

#[cfg(test)]
mod tests {
    use calcite_data::BlockState;

    use crate::chunk::{Section, state};
    use crate::container::Container;

    fn agrees(section: &Section) -> usize {
        (0..4096)
            .filter(|&index| {
                let state = state(section.blocks.get(index));
                let answer = section.conducts_redstone(index);
                assert!(answer.is_none_or(|conducts| !state.has_dynamic_shape() && conducts == state.is_redstone_conductor()));
                answer.is_some()
            })
            .count()
    }

    #[test]
    fn a_known_answer_is_the_blocks_own() {
        let mut section = Section::new(Container::single(1), Container::single(0));
        assert_eq!(agrees(&section), 4096);
        section.set_block([1, 2, 3], BlockState::from_id(0).expect("air"));
        assert_eq!(agrees(&section), 4096);
        let count = u16::try_from(BlockState::count()).expect("states fit in 16 bits");
        for step in 0..600u16 {
            let slot = usize::from(step) * 7 % 4096;
            section.set_block([slot & 15, slot >> 8, slot >> 4 & 15], BlockState::from_id(step.wrapping_mul(51) % count).expect("a state"));
            if step % 5 == 0 {
                agrees(&section);
            }
        }
        section.fill_layer(4, BlockState::from_id(1).expect("stone"));
        agrees(&section);
    }
}
