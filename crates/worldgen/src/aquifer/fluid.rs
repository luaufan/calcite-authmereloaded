use calcite_data::{Block, BlockState};

const LAVA_LEVEL: i32 = -54;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FluidStatus {
    pub level: i32,
    pub fluid: BlockState,
}

impl FluidStatus {
    pub fn at(self, y: i32) -> BlockState {
        if y < self.level { self.fluid } else { BlockState::AIR }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FluidPicker {
    pub lava: Block,
    pub water: Block,
    lava_status: FluidStatus,
    sea_status: FluidStatus,
}

impl FluidPicker {
    pub fn new(sea_level: i32, default_fluid: BlockState) -> FluidPicker {
        let lava = Block::from_name("minecraft:lava").expect("lava is a block");
        FluidPicker {
            lava,
            water: Block::from_name("minecraft:water").expect("water is a block"),
            lava_status: FluidStatus {
                level: LAVA_LEVEL,
                fluid: lava.default_state(),
            },
            sea_status: FluidStatus {
                level: sea_level,
                fluid: default_fluid,
            },
        }
    }

    #[inline]
    pub fn compute_fluid(&self, _x: i32, y: i32, _z: i32) -> FluidStatus {
        if y < LAVA_LEVEL.min(self.sea_status.level) {
            self.lava_status
        } else {
            self.sea_status
        }
    }

    #[inline]
    pub fn air_above_y(&self) -> i32 {
        self.sea_status.level.max(LAVA_LEVEL) - 1
    }

    #[inline]
    pub fn lava_state(&self) -> BlockState {
        self.lava_status.fluid
    }
}
