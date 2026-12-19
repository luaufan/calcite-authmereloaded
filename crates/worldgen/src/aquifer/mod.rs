mod fluid;
mod noise_based;

use calcite_data::BlockState;

use crate::compile::Function;
use crate::context::SamplerContext;
use crate::random_state::RandomState;
use crate::volume::Volume;

pub use fluid::{FluidPicker, FluidStatus};
use noise_based::NoiseBasedAquifer;

pub enum Aquifer {
    Disabled(FluidPicker),
    NoiseBased(Box<NoiseBasedAquifer>),
}

impl Aquifer {
    pub fn new(state: &RandomState, ctx: &mut SamplerContext, picker: FluidPicker, volume: &Volume) -> Aquifer {
        match state.aquifers() {
            None => Aquifer::Disabled(picker),
            Some(&functions) => Aquifer::NoiseBased(Box::new(NoiseBasedAquifer::new(state, ctx, functions, picker, volume))),
        }
    }

    #[inline]
    pub fn compute_substance(
        &mut self,
        state: &RandomState,
        ctx: &mut SamplerContext,
        [x, y, z]: [i32; 3],
        density: f64,
    ) -> Option<BlockState> {
        match self {
            Aquifer::Disabled(_) if density > 0.0 => None,
            Aquifer::Disabled(picker) => Some(picker.compute_fluid(x, y, z).at(y)),
            Aquifer::NoiseBased(aquifer) => aquifer.compute_substance(&mut Samplers { state, ctx }, [x, y, z], density),
        }
    }

    #[inline]
    pub fn air_above_y(&self) -> i32 {
        match self {
            Aquifer::Disabled(picker) => picker.air_above_y(),
            Aquifer::NoiseBased(aquifer) => aquifer.air_above_y(),
        }
    }

    #[inline]
    pub fn should_schedule_fluid_update(&self) -> bool {
        match self {
            Aquifer::Disabled(_) => false,
            Aquifer::NoiseBased(aquifer) => aquifer.should_schedule_fluid_update(),
        }
    }

    #[inline]
    pub fn fill_column(
        &mut self,
        state: &RandomState,
        ctx: &mut SamplerContext,
        [x, min_y, z]: [i32; 3],
        step_y: i32,
        densities: &[f32],
        blocks: &mut [Option<BlockState>],
        fluid_updates: &mut [bool],
    ) {
        match self {
            Aquifer::Disabled(picker) => {
                for (i, &d) in densities.iter().enumerate() {
                    if d > 0.0 {
                        blocks[i] = None;
                    } else {
                        let y = min_y.wrapping_add((i as i32).wrapping_mul(step_y));
                        blocks[i] = Some(picker.compute_fluid(x, y, z).at(y));
                    }
                    fluid_updates[i] = false;
                }
            }
            Aquifer::NoiseBased(aquifer) => {
                aquifer.fill_column(&mut Samplers { state, ctx }, [x, min_y, z], step_y, densities, blocks, fluid_updates);
            }
        }
    }
}

struct Samplers<'s, 'c, 'a> {
    state: &'s RandomState,
    ctx: &'c mut SamplerContext<'a>,
}

impl Samplers<'_, '_, '_> {
    fn sample(&mut self, function: Function, x: i32, y: i32, z: i32) -> f32 {
        self.state.sample(self.ctx, function, x, y, z)
    }
}

