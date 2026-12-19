use crate::hash::NodeMap;
use crate::pos::{section_node, section_x, section_y, section_z};

const NEIGHBORHOOD: usize = 27;
const GROUP_BITS: i32 = 6;
const GROUP_MASK: i32 = (1 << GROUP_BITS) - 1;
pub(crate) const ALL_NEIGHBORS: u32 = (1 << NEIGHBORHOOD) - 1;
static EDGE_MASKS: [u32; NEIGHBORHOOD] = edge_masks();

#[inline(always)]
pub(crate) fn edge_mask(index: usize) -> u32 {
    EDGE_MASKS[edge_case(index) * 9 + edge_case(index >> 8) * 3 + edge_case(index >> 4)]
}

#[derive(Default)]
pub(crate) struct AffectedSections(NodeMap<u64>);

impl AffectedSections {
    pub(crate) fn mark(&mut self, section: i64, mask: u32) {
        let (x, y, z) = (section_x(section), section_y(section), section_z(section));
        for dx in 0..3_i32 {
            for dz in 0..3_i32 {
                let shift = dx * 9 + dz;
                let bits = (mask >> shift & 1) | (mask >> (shift + 3) & 1) << 1 | (mask >> (shift + 6) & 1) << 2;
                if bits == 0 {
                    continue;
                }
                let (column_x, column_z) = (x + dx - 1, z + dz - 1);
                if (y - 1) >> GROUP_BITS == (y + 1) >> GROUP_BITS {
                    let key = section_node(column_x, (y - 1) >> GROUP_BITS, column_z);
                    *self.0.entry(key).or_insert(0) |= u64::from(bits) << ((y - 1) & GROUP_MASK);
                    continue;
                }
                for dy in 0..3 {
                    if bits >> dy & 1 != 0 {
                        let section_y = y + dy - 1;
                        let key = section_node(column_x, section_y >> GROUP_BITS, column_z);
                        *self.0.entry(key).or_insert(0) |= 1 << (section_y & GROUP_MASK);
                    }
                }
            }
        }
    }

    pub(crate) fn take(&mut self) -> Vec<i64> {
        let mut sections = Vec::new();
        for (key, mut word) in self.0.drain() {
            let base = section_y(key) << GROUP_BITS;
            while word != 0 {
                let bit = word.trailing_zeros() as i32;
                word &= word - 1;
                sections.push(section_node(section_x(key), base + bit, section_z(key)));
            }
        }
        sections
    }
}

#[inline(always)]
fn edge_case(coordinate: usize) -> usize {
    match coordinate & 15 {
        0 => 1,
        15 => 2,
        _ => 0,
    }
}

const fn edge_masks() -> [u32; NEIGHBORHOOD] {
    let ranges = [(1, 1), (0, 1), (1, 2)];
    let mut masks = [0; NEIGHBORHOOD];
    let mut case = 0;
    while case < NEIGHBORHOOD {
        let (x, y, z) = (ranges[case / 9], ranges[case / 3 % 3], ranges[case % 3]);
        let mut dx = x.0;
        while dx <= x.1 {
            let mut dy = y.0;
            while dy <= y.1 {
                let mut dz = z.0;
                while dz <= z.1 {
                    masks[case] |= 1 << (dx * 9 + dy * 3 + dz);
                    dz += 1;
                }
                dy += 1;
            }
            dx += 1;
        }
        case += 1;
    }
    masks
}
