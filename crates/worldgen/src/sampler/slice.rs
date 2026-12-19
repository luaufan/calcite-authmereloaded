use crate::context::SamplerContext;
use crate::sampler::volume::fill_column;
use crate::sampler::{NodeId, Program};
use crate::volume::Volume;

impl Program {
    pub(crate) fn slice_x(&self, ctx: &mut SamplerContext, input: NodeId, slice: i32, out: &mut [f32], volume: &Volume) {
        if volume.size_x == 1 && volume.min_x == slice {
            return self.sample_volume(ctx, input, out, volume);
        }
        let sliced = Volume {
            size_x: 1,
            min_x: slice,
            ..*volume
        };
        let mut values = ctx.take(sliced.len());
        self.sample_volume(ctx, input, &mut values, &sliced);
        let plane = sliced.len();
        for start in (0..out.len()).step_by(plane) {
            out[start..start + plane].copy_from_slice(&values[..plane]);
        }
        ctx.give(values);
    }

    pub(crate) fn slice_y(&self, ctx: &mut SamplerContext, input: NodeId, slice: i32, out: &mut [f32], volume: &Volume) {
        if volume.size_y == 1 && volume.min_y == slice {
            return self.sample_volume(ctx, input, out, volume);
        }
        let sliced = Volume {
            size_y: 1,
            min_y: slice,
            ..*volume
        };
        let mut values = ctx.take(sliced.len());
        self.sample_volume(ctx, input, &mut values, &sliced);
        for z in 0..volume.size_z {
            for x in 0..volume.size_x {
                fill_column(out, volume, x, z, values[sliced.index(x, 0, z)]);
            }
        }
        ctx.give(values);
    }

    pub(crate) fn slice_z(&self, ctx: &mut SamplerContext, input: NodeId, slice: i32, out: &mut [f32], volume: &Volume) {
        if volume.size_z == 1 && volume.min_z == slice {
            return self.sample_volume(ctx, input, out, volume);
        }
        let sliced = Volume {
            size_z: 1,
            min_z: slice,
            ..*volume
        };
        let mut values = ctx.take(sliced.len());
        self.sample_volume(ctx, input, &mut values, &sliced);
        let column = volume.size_y as usize;
        for (x, values) in values.chunks_exact(column).enumerate() {
            for z in 0..volume.size_z {
                let start = volume.index(x as i32, 0, z);
                out[start..start + column].copy_from_slice(values);
            }
        }
        ctx.give(values);
    }

    pub(crate) fn slice_xz(
        &self,
        ctx: &mut SamplerContext,
        input: NodeId,
        [slice_x, slice_z]: [i32; 2],
        out: &mut [f32],
        volume: &Volume,
    ) {
        if volume.size_x == 1 && volume.size_z == 1 && volume.min_x == slice_x && volume.min_z == slice_z {
            return self.sample_volume(ctx, input, out, volume);
        }
        let sliced = Volume {
            size_x: 1,
            size_z: 1,
            min_x: slice_x,
            min_z: slice_z,
            ..*volume
        };
        let mut values = ctx.take(sliced.len());
        self.sample_volume(ctx, input, &mut values, &sliced);
        let column = volume.size_y as usize;
        for col in out.chunks_exact_mut(column) {
            col.copy_from_slice(&values);
        }
        ctx.give(values);
    }
}
