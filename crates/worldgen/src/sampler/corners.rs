use std::sync::{Arc, Mutex};

use crate::context::SamplerContext;
use crate::sampler::{NodeId, Program};
use crate::volume::Volume;

const KEPT_COLUMNS: usize = 1 << 16;
const END: u32 = u32::MAX;
const MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;

#[derive(Clone, Copy, PartialEq, Eq)]
struct ColumnKey {
    input: NodeId,
    x: i32,
    z: i32,
    heights: [i32; 3],
}

impl ColumnKey {
    fn chain(&self) -> usize {
        let [min_y, size_y, step_y] = self.heights;
        let mixed = [self.x, self.z, min_y, size_y, step_y].into_iter().fold(u64::from(self.input), |hash, value| {
            let mixed = (hash ^ u64::from(value as u32)).wrapping_mul(MULTIPLIER);
            mixed ^ mixed >> 32
        });
        mixed as usize % KEPT_COLUMNS
    }
}

struct KeptColumn {
    key: ColumnKey,
    next: u32,
    values: Box<[f32]>,
}

#[derive(Default)]
pub(crate) struct CornerColumns {
    columns: Vec<KeptColumn>,
    chains: Vec<u32>,
    oldest: usize,
}

pub(crate) type SharedCorners = Arc<Mutex<CornerColumns>>;

impl CornerColumns {
    fn find(&self, key: &ColumnKey) -> Option<usize> {
        let mut at = *self.chains.get(key.chain())?;
        while at != END {
            let column = &self.columns[at as usize];
            if column.key == *key {
                return Some(at as usize);
            }
            at = column.next;
        }
        None
    }

    fn keep(&mut self, key: ColumnKey, values: &[f32]) {
        if let Some(at) = self.find(&key) {
            self.columns[at].values.copy_from_slice(values);
            return;
        }
        if self.chains.is_empty() {
            self.chains = vec![END; KEPT_COLUMNS];
        }
        let at = if self.columns.len() < KEPT_COLUMNS {
            self.columns.push(KeptColumn { key, next: END, values: values.into() });
            self.columns.len() - 1
        } else {
            let at = self.oldest;
            self.oldest = (at + 1) % KEPT_COLUMNS;
            self.unchain(at);
            let column = &mut self.columns[at];
            column.key = key;
            if column.values.len() == values.len() {
                column.values.copy_from_slice(values);
            } else {
                column.values = values.into();
            }
            at
        };
        let first = &mut self.chains[key.chain()];
        self.columns[at].next = std::mem::replace(first, at as u32);
    }

    fn unchain(&mut self, at: usize) {
        let KeptColumn { key, next, .. } = self.columns[at];
        let chain = key.chain();
        if self.chains[chain] as usize == at {
            self.chains[chain] = next;
            return;
        }
        let mut before = self.chains[chain] as usize;
        while self.columns[before].next as usize != at {
            before = self.columns[before].next as usize;
        }
        self.columns[before].next = next;
    }
}

struct Columns<'v> {
    input: NodeId,
    volume: &'v Volume,
}

impl Columns<'_> {
    fn key(&self, x: i32, z: i32) -> ColumnKey {
        let volume = self.volume;
        ColumnKey { input: self.input, x: volume.block_x(x), z: volume.block_z(z), heights: [volume.min_y, volume.size_y, volume.step_y] }
    }

    fn slice<'b>(&self, values: &'b mut [f32], x: i32, z: i32) -> &'b mut [f32] {
        let start = self.volume.index(x, 0, z);
        &mut values[start..start + self.volume.size_y as usize]
    }

    fn take_line(&self, kept: &CornerColumns, values: &mut [f32], line: impl Iterator<Item = (i32, i32)> + Clone) -> bool {
        let find = |(x, z)| kept.find(&self.key(x, z)).map(|at| (x, z, at));
        if !line.clone().all(|column| find(column).is_some()) {
            return false;
        }
        for (x, z, at) in line.filter_map(find) {
            self.slice(values, x, z).copy_from_slice(&kept.columns[at].values);
        }
        true
    }
}

impl Program {
    pub(crate) fn sample_corners(&self, ctx: &mut SamplerContext, input: NodeId, out: &mut [f32], volume: &Volume) {
        let shared = ctx.shared_corners().filter(|_| volume.size_x > 1 && volume.size_z > 1 && !self.reads_context(ctx, input, volume));
        let Some(shared) = shared else {
            return self.sample_volume(ctx, input, out, volume);
        };
        let columns = Columns { input, volume };
        let (size_x, size_z) = (volume.size_x, volume.size_z);
        let (west, north) = {
            let kept = shared.lock().expect("no thread panics holding the corners");
            let west = columns.take_line(&kept, out, (0..size_z).map(|z| (0, z)));
            let north = columns.take_line(&kept, out, (0..size_x).map(|x| (x, 0)));
            (i32::from(west), i32::from(north))
        };
        if west == 0 && north == 0 {
            self.sample_volume(ctx, input, out, volume);
        } else {
            let rest = Volume::stepped(
                [size_x - west, volume.size_y, size_z - north],
                [volume.block_x(west), volume.min_y, volume.block_z(north)],
                [volume.step_x, volume.step_y, volume.step_z],
            );
            let mut values = ctx.take(rest.len());
            self.sample_volume(ctx, input, &mut values, &rest);
            let height = volume.size_y as usize;
            for x in 0..rest.size_x {
                for z in 0..rest.size_z {
                    let from = rest.index(x, 0, z);
                    columns.slice(out, x + west, z + north).copy_from_slice(&values[from..from + height]);
                }
            }
            ctx.give(values);
        }
        let mut kept = shared.lock().expect("no thread panics holding the corners");
        for z in 0..size_z {
            kept.keep(columns.key(size_x - 1, z), columns.slice(out, size_x - 1, z));
        }
        for x in 0..size_x - 1 {
            kept.keep(columns.key(x, size_z - 1), columns.slice(out, x, size_z - 1));
        }
    }
}
