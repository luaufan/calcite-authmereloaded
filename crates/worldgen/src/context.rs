use std::ops::{Deref, DerefMut};

use crate::mth::block_key;
use crate::noise::NoiseScratch;
use crate::sampler::SharedCorners;
use crate::volume::Volume;

const REUSE_FACTOR: usize = 2;

pub trait ContextSampler {
    fn sample(&self, x: i32, y: i32, z: i32) -> f32;

    fn is_zero_in(&self, _volume: &Volume) -> bool {
        false
    }

    fn sample_volume(&self, out: &mut [f32], volume: &Volume) {
        let mut index = 0;
        for x in 0..volume.size_x {
            let block_x = volume.block_x(x);
            for z in 0..volume.size_z {
                let block_z = volume.block_z(z);
                for y in 0..volume.size_y {
                    out[index] = self.sample(block_x, volume.block_y(y), block_z);
                    index += 1;
                }
            }
        }
    }
}

pub trait DensityBlender {
    fn blend_density(&self, x: i32, y: i32, z: i32, density: f32) -> f32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    BlendAlpha,
    BlendOffset,
    Beardifier,
}

#[derive(Default)]
pub struct Buffer {
    data: Vec<f32>,
    len: usize,
}

impl Deref for Buffer {
    type Target = [f32];

    fn deref(&self) -> &[f32] {
        &self.data[..self.len]
    }
}

impl DerefMut for Buffer {
    fn deref_mut(&mut self) -> &mut [f32] {
        &mut self.data[..self.len]
    }
}

impl<'b> IntoIterator for &'b Buffer {
    type Item = &'b f32;
    type IntoIter = std::slice::Iter<'b, f32>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[derive(Default)]
pub struct BufferPool {
    buffers: Vec<Vec<f32>>,
}

impl BufferPool {
    fn take(&mut self, len: usize) -> Buffer {
        let mut best: Option<(usize, usize)> = None;
        let max_len = len.saturating_mul(REUSE_FACTOR);
        for (index, buffer) in self.buffers.iter().enumerate() {
            let blen = buffer.len();
            if blen == len {
                let data = self.buffers.swap_remove(index);
                return Buffer { data, len };
            }
            if blen > len && blen <= max_len && best.is_none_or(|(_, best_len)| blen < best_len) {
                best = Some((index, blen));
            }
        }
        let data = match best {
            Some((index, _)) => self.buffers.swap_remove(index),
            None => vec![0.0; len],
        };
        Buffer { data, len }
    }

    fn give(&mut self, buffer: Buffer) {
        self.buffers.push(buffer.data);
    }
}

struct CacheCell {
    volume: Option<Volume>,
    buffer: Option<Buffer>,
    value_key: i64,
    value: f32,
}

impl Default for CacheCell {
    fn default() -> CacheCell {
        CacheCell {
            volume: None,
            buffer: None,
            value_key: 0,
            value: f32::NAN,
        }
    }
}

#[derive(Default)]
pub struct SamplerContext<'a> {
    cells: Option<Vec<CacheCell>>,
    pool: BufferPool,
    masks: Vec<Vec<bool>>,
    pub(crate) spline_values: Vec<f32>,
    pub(crate) noise_scratch: NoiseScratch,
    blend_alpha: Option<&'a dyn ContextSampler>,
    blend_offset: Option<&'a dyn ContextSampler>,
    beardifier: Option<&'a dyn ContextSampler>,
    blender: Option<&'a dyn DensityBlender>,
    corners: Option<SharedCorners>,
    allow_skip_cache: bool,
}

impl<'a> SamplerContext<'a> {
    pub fn uncached() -> SamplerContext<'a> {
        SamplerContext::default()
    }

    pub fn cached() -> SamplerContext<'a> {
        SamplerContext::cached_in(BufferPool::default())
    }

    pub fn cached_in(pool: BufferPool) -> SamplerContext<'a> {
        SamplerContext {
            cells: Some(Vec::new()),
            pool,
            ..SamplerContext::default()
        }
    }

    pub fn into_pool(mut self) -> BufferPool {
        for cell in self.cells.take().into_iter().flatten() {
            if let Some(buffer) = cell.buffer {
                self.pool.give(buffer);
            }
        }
        self.pool
    }

    pub fn set_blending(
        &mut self,
        blender: &'a dyn DensityBlender,
        alpha: &'a dyn ContextSampler,
        offset: &'a dyn ContextSampler,
    ) {
        self.blender = Some(blender);
        self.blend_alpha = Some(alpha);
        self.blend_offset = Some(offset);
    }

    pub fn set_blend_samplers(&mut self, alpha: &'a dyn ContextSampler, offset: &'a dyn ContextSampler) {
        self.blend_alpha = Some(alpha);
        self.blend_offset = Some(offset);
    }

    pub fn set_beardifier(&mut self, beardifier: &'a dyn ContextSampler) {
        self.beardifier = Some(beardifier);
    }

    pub(crate) fn field(&self, field: Field) -> Option<&'a dyn ContextSampler> {
        match field {
            Field::BlendAlpha => self.blend_alpha,
            Field::BlendOffset => self.blend_offset,
            Field::Beardifier => self.beardifier,
        }
    }

    pub(crate) fn share_corners(&mut self, corners: SharedCorners) {
        self.corners = Some(corners);
    }

    pub(crate) fn shared_corners(&self) -> Option<SharedCorners> {
        self.corners.clone()
    }

    pub(crate) fn blender(&self) -> Option<&'a dyn DensityBlender> {
        self.blender
    }

    pub(crate) fn take(&mut self, len: usize) -> Buffer {
        self.pool.take(len)
    }

    pub(crate) fn give(&mut self, buffer: Buffer) {
        self.pool.give(buffer);
    }

    pub(crate) fn take_mask(&mut self, len: usize) -> Vec<bool> {
        let index = self
            .masks
            .iter()
            .position(|mask| mask.len() == len)
            .or_else(|| self.masks.iter().position(|mask| mask.capacity() >= len));
        let mut mask = match index {
            Some(i) => self.masks.swap_remove(i),
            None => self.masks.pop().unwrap_or_default(),
        };
        if mask.len() != len {
            mask.resize(len, false);
        }
        mask
    }

    pub(crate) fn give_mask(&mut self, mask: Vec<bool>) {
        self.masks.push(mask);
    }

    pub(crate) fn caches_enabled(&self) -> bool {
        self.cells.is_some()
    }

    pub(crate) fn set_allow_skip_cache(&mut self, allow: bool) {
        self.allow_skip_cache = allow;
    }

    #[inline(always)]
    pub(crate) fn may_skip_cache(&self) -> bool {
        self.allow_skip_cache || self.cells.is_none()
    }

    fn cell(&mut self, id: u32) -> &mut CacheCell {
        let cells = self.cells.as_mut().expect("caches are enabled");
        let id = id as usize;
        if id >= cells.len() {
            cells.resize_with(id + 1, CacheCell::default);
        }
        &mut cells[id]
    }

    pub(crate) fn volumes_cover(&self, x: i32, z: i32) -> bool {
        self.cells
            .iter()
            .flatten()
            .filter_map(|cell| cell.volume)
            .any(|volume| (volume.min_x..=volume.max_x()).contains(&x) && (volume.min_z..=volume.max_z()).contains(&z))
    }

    pub(crate) fn cached_value(&mut self, id: u32, x: i32, y: i32, z: i32) -> Option<f32> {
        let key = block_key(x, y, z);
        let cell = self.cell(id);
        if cell.value_key == key && !cell.value.is_nan() {
            return Some(cell.value);
        }
        let volume = cell.volume?;
        let buffer = cell.buffer.as_ref()?;
        volume.index_of_block(x, y, z).map(|index| buffer[index])
    }

    pub(crate) fn store_value(&mut self, id: u32, x: i32, y: i32, z: i32, value: f32) {
        let cell = self.cell(id);
        cell.value_key = block_key(x, y, z);
        cell.value = value;
    }

    pub(crate) fn holds_volume(&mut self, id: u32, volume: &Volume) -> bool {
        self.cell(id).volume == Some(*volume)
    }

    pub(crate) fn begin_volume(&mut self, id: u32, volume: &Volume) -> Buffer {
        let cell = self.cell(id);
        let old = cell.buffer.take();
        cell.volume = Some(*volume);
        if let Some(old) = old {
            self.give(old);
        }
        self.take(volume.len())
    }

    pub(crate) fn finish_volume(&mut self, id: u32, buffer: Buffer) {
        self.cell(id).buffer = Some(buffer);
    }

    pub(crate) fn copy_volume(&mut self, id: u32, out: &mut [f32]) {
        let buffer = self.cell(id).buffer.as_ref().expect("the cache holds a volume");
        out.copy_from_slice(buffer);
    }
}
