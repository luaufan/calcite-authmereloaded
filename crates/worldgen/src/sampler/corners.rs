use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use crate::context::SamplerContext;
use crate::sampler::{NodeId, Program};
use crate::volume::Volume;

const KEPT_COLUMNS: usize = 1 << 16;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ColumnKey {
    input: NodeId,
    x: i32,
    z: i32,
    heights: [i32; 3],
}

#[derive(Default)]
pub(crate) struct CornerColumns {
    columns: HashMap<ColumnKey, Box<[f32]>>,
    order: VecDeque<ColumnKey>,
}

pub(crate) type SharedCorners = Arc<Mutex<CornerColumns>>;

impl CornerColumns {
    fn take_into(&self, key: ColumnKey, out: &mut [f32]) -> bool {
        match self.columns.get(&key) {
            Some(values) => {
                out.copy_from_slice(values);
                true
            }
            None => false,
        }
    }

    fn keep(&mut self, key: ColumnKey, values: &[f32]) {
        if self.columns.insert(key, values.into()).is_none() {
            self.order.push_back(key);
        }
        while self.order.len() > KEPT_COLUMNS {
            if let Some(oldest) = self.order.pop_front() {
                self.columns.remove(&oldest);
            }
        }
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
        if !line.clone().all(|(x, z)| kept.columns.contains_key(&self.key(x, z))) {
            return false;
        }
        line.for_each(|(x, z)| {
            kept.take_into(self.key(x, z), self.slice(values, x, z));
        });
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
