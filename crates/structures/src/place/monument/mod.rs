mod building;
mod layout;
mod rooms;
mod simple_rooms;

use calcite_data::BlockState;
use calcite_worldgen::template::TemplateLevel;

use crate::legacy::LegacyData;
use crate::piece::{Piece, PieceData};
use crate::place::builder::Builder;
use crate::place::frame::Frame;
use crate::place::Placing;
use crate::place::mobs::spawn_mob;
use calcite_worldgen::template::Spawning;
use calcite_worldgen::{block, state};
use layout::{ChildKind, regenerate};

pub use layout::Layout;

const ELDER_GUARDIAN: &str = "minecraft:elder_guardian";

pub struct Monument<'b, 'w, L: TemplateLevel> {
    pub b: &'b mut Builder<'w, L>,
    pub sea_level: i32,
}

pub fn gray() -> BlockState {
    state!("minecraft:prismarine")
}

pub fn light() -> BlockState {
    state!("minecraft:prismarine_bricks")
}

pub fn black() -> BlockState {
    state!("minecraft:dark_prismarine")
}

pub fn lamp() -> BlockState {
    state!("minecraft:sea_lantern")
}

fn water_state() -> BlockState {
    state!("minecraft:water")
}

fn kept(state: BlockState) -> bool {
    let block = state.block();
    block == block!("minecraft:ice")
        || block == block!("minecraft:packed_ice")
        || block == block!("minecraft:blue_ice")
        || block == water_state().block()
}

impl<L: TemplateLevel> Monument<'_, '_, L> {
    pub fn fill(&mut self, from: [i32; 3], to: [i32; 3], state: BlockState) {
        self.b.fill_with(from, to, state);
    }

    pub fn place(&mut self, state: BlockState, x: i32, y: i32, z: i32) {
        self.b.place(state, x, y, z);
    }

    pub fn water(&mut self, [x0, y0, z0]: [i32; 3], [x1, y1, z1]: [i32; 3]) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    let block = self.b.get(x, y, z);
                    if kept(block) {
                        continue;
                    }
                    if self.b.frame.world_y(y) >= self.sea_level && block != water_state() {
                        self.b.place(BlockState::AIR, x, y, z);
                    } else {
                        self.b.place(water_state(), x, y, z);
                    }
                }
            }
        }
    }

    pub fn fill_only(&mut self, [x0, y0, z0]: [i32; 3], [x1, y1, z1]: [i32; 3], state: BlockState) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if self.b.get(x, y, z) == water_state() {
                        self.b.place(state, x, y, z);
                    }
                }
            }
        }
    }

    pub fn floor(&mut self, x: i32, z: i32, down_opening: bool) {
        if !down_opening {
            self.fill([x, 0, z], [x + 7, 0, z + 7], gray());
            return;
        }
        self.fill([x, 0, z], [x + 2, 0, z + 7], gray());
        self.fill([x + 5, 0, z], [x + 7, 0, z + 7], gray());
        self.fill([x + 3, 0, z], [x + 4, 0, z + 2], gray());
        self.fill([x + 3, 0, z + 5], [x + 4, 0, z + 7], gray());
        self.fill([x + 3, 0, z + 2], [x + 4, 0, z + 2], light());
        self.fill([x + 3, 0, z + 5], [x + 4, 0, z + 5], light());
        self.fill([x + 2, 0, z + 3], [x + 2, 0, z + 4], light());
        self.fill([x + 5, 0, z + 3], [x + 5, 0, z + 4], light());
    }

    pub fn chunk_intersects(&self, x0: i32, z0: i32, x1: i32, z1: i32) -> bool {
        let frame = &self.b.frame;
        let [wx0, wz0] = [frame.world_x(x0, z0), frame.world_z(x0, z0)];
        let [wx1, wz1] = [frame.world_x(x1, z1), frame.world_z(x1, z1)];
        self.b.chunk.intersects_xz(wx0.min(wx1), wz0.min(wz1), wx0.max(wx1), wz0.max(wz1))
    }
}

pub fn spawn_elder<L: TemplateLevel>(b: &mut Builder<L>, entities: &mut Spawning, x: i32, y: i32, z: i32) {
    let pos = b.pos(x, y, z);
    if !b.chunk.is_inside(pos) {
        return;
    }
    spawn_mob((&mut *b.level, &mut *b.random), entities, ELDER_GUARDIAN, pos, true);
}

pub fn post_process<L: TemplateLevel>(piece: &mut Piece, chunk: [i32; 2], placing: &mut Placing<L>) {
    let frame = Frame::new(piece.bb, piece.orientation);
    if !matches!(piece.data, PieceData::Legacy(LegacyData::Monument(_))) {
        piece.data = PieceData::Legacy(LegacyData::Monument(Box::new(regenerate(placing.seed, chunk, &frame))));
    }
    let PieceData::Legacy(LegacyData::Monument(layout)) = &piece.data else {
        unreachable!("the monument building's layout was just stored");
    };
    let sea_level = placing.level.sea_level();
    {
        let mut b = Builder::new(&mut *placing.level, &mut *placing.random, placing.chunk_bb, frame);
        building::place(&mut Monument { b: &mut b, sea_level });
    }
    for child in &layout.children {
        if child.frame.bb.intersects(&placing.chunk_bb) {
            let mut b = Builder::new(&mut *placing.level, &mut *placing.random, placing.chunk_bb, child.frame);
            let mut m = Monument { b: &mut b, sea_level };
            let mut spawning = Spawning { entities: &mut *placing.entities, finalize: placing.finalize };
            place_child(&mut m, layout, child.kind, child.room, &mut spawning);
        }
    }
}

fn place_child<L: TemplateLevel>(
    m: &mut Monument<L>,
    layout: &Layout,
    kind: ChildKind,
    room: usize,
    entities: &mut Spawning,
) {
    match kind {
        ChildKind::Entry => rooms::entry(m, layout, room),
        ChildKind::Core => rooms::core(m),
        ChildKind::DoubleX => rooms::double_x(m, layout, room),
        ChildKind::DoubleXy => rooms::double_xy(m, layout, room),
        ChildKind::DoubleY => rooms::double_y(m, layout, room),
        ChildKind::DoubleYz => rooms::double_yz(m, layout, room),
        ChildKind::DoubleZ => rooms::double_z(m, layout, room),
        ChildKind::Simple { design } => simple_rooms::simple(m, layout, room, design),
        ChildKind::SimpleTop => simple_rooms::simple_top(m, layout, room),
        ChildKind::Wing { design } => simple_rooms::wing(m, design, entities),
        ChildKind::Penthouse => simple_rooms::penthouse(m, entities),
    }
}
