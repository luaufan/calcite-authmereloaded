use std::collections::{BTreeMap, VecDeque};

use calcite_random::LegacyRandom;
use calcite_worldgen::{HeightmapKind, names};

use crate::context::{Context, Dimension, Logged};
use crate::definition::{ElementDef, JigsawStructureDef, NameId, PoolId, Projection, empty_pool};
use crate::generate::Stub;
use crate::geometry::{BoundingBox, Rotation, step_y};
use crate::jigsaw::aliases::Aliases;
use crate::jigsaw::corners::meets_corner_constraint;
use crate::jigsaw::elements::{Jigsaw, bounding_box, ground_level_delta, max_size, pool, random_template, shuffled_jigsaws, shuffled_order, shuffled_templates};
use crate::jigsaw::free::FreeSpace;
use crate::jigsaw::{JigsawPiece, Junction, projection};
use crate::kind::PieceKind;
use crate::piece::{Piece, PieceData};

const EXPANSION_HACK_MAX_HEIGHT: i32 = 16;
const UNSET_HEIGHT: i32 = i32::MIN;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unplaced {
    Nothing,
    NoStartJigsaw,
}

#[derive(Clone, Copy)]
pub struct JigsawStart {
    pub start_pool: PoolId,
    pub start_jigsaw_name: Option<NameId>,
    pub max_depth: i32,
    pub use_expansion_hack: bool,
    pub project_start_to_heightmap: Option<HeightmapKind>,
    pub max_distance: [i32; 2],
    pub dimension_padding: Option<[i32; 2]>,
    pub apply_waterlogging: bool,
}

impl From<&JigsawStructureDef> for JigsawStart {
    fn from(def: &JigsawStructureDef) -> JigsawStart {
        JigsawStart {
            start_pool: def.start_pool,
            start_jigsaw_name: def.start_jigsaw_name,
            max_depth: def.max_depth,
            use_expansion_hack: def.use_expansion_hack,
            project_start_to_heightmap: def.project_start_to_heightmap,
            max_distance: def.max_distance,
            dimension_padding: def.dimension_padding,
            apply_waterlogging: def.apply_waterlogging,
        }
    }
}

struct State {
    piece: usize,
    free: usize,
    depth: i32,
}

struct Queue {
    queues: BTreeMap<i32, VecDeque<State>>,
}

impl Queue {
    fn add(&mut self, state: State, priority: i32) {
        self.queues.entry(priority).or_default().push_back(state);
    }

    fn next(&mut self) -> Option<State> {
        let (&priority, queue) = self.queues.iter_mut().rev().find(|(_, queue)| !queue.is_empty())?;
        let state = queue.pop_front();
        if self.queues[&priority].is_empty() {
            self.queues.remove(&priority);
        }
        state
    }
}

fn jigsaw(piece: &Piece) -> &JigsawPiece {
    match &piece.data {
        PieceData::Jigsaw(jigsaw) => jigsaw,
        _ => panic!("jigsaw structures hold only pool element pieces"),
    }
}

fn pool_piece(element: &'static ElementDef, position: [i32; 3], ground_level_delta: i32, rotation: Rotation, bb: BoundingBox, apply_waterlogging: bool) -> Piece {
    let mut piece = Piece::new(PieceKind::Jigsaw, 0, bb);
    piece.data = PieceData::Jigsaw(Box::new(JigsawPiece {
        element,
        position,
        rotation,
        ground_level_delta,
        junctions: Vec::new(),
        apply_waterlogging,
    }));
    piece
}

struct Placer<'d, 'r> {
    dimension: &'d Dimension<'d>,
    random: &'r mut LegacyRandom,
    logs: &'r mut Vec<Logged>,
    aliases: Aliases,
    max_depth: i32,
    expansion_hack: bool,
    apply_waterlogging: bool,
    pieces: Vec<Piece>,
    free: Vec<FreeSpace>,
    queue: Queue,
}

impl Placer<'_, '_> {
    fn expand_to(&self, jigsaws: &[Jigsaw], hack_box: &BoundingBox) -> i32 {
        jigsaws
            .iter()
            .map(|target| {
                if !hack_box.is_inside(target.front.relative(target.pos)) {
                    return 0;
                }
                let child = self.aliases.lookup(target.pool);
                let Some(child_pool) = pool(child) else {
                    return 0;
                };
                max_size(child).max(max_size(child_pool.fallback))
            })
            .max()
            .unwrap_or(0)
    }

    fn try_placing_children(&mut self, source: usize, context_free: usize, depth: i32) {
        let source_piece = jigsaw(&self.pieces[source]);
        let source_element = source_piece.element;
        let source_position = source_piece.position;
        let source_rotation = source_piece.rotation;
        let source_ground_level_delta = source_piece.ground_level_delta;
        let source_projection = projection(source_element);
        let source_rigid = source_projection == Projection::Rigid;
        let source_bb = self.pieces[source].bb;
        let source_box_y = source_bb.min_y;
        let mut source_free: Option<usize> = None;
        let source_jigsaws = shuffled_jigsaws(source_element, source_position, source_rotation, self.random);
        let mut order = Vec::new();
        'jigsaws: for source_jigsaw in source_jigsaws {
            let direction = source_jigsaw.front;
            let source_pos = source_jigsaw.pos;
            let target_pos = direction.relative(source_pos);
            let source_local_y = source_pos[1] - source_box_y;
            let mut base_height = UNSET_HEIGHT;
            let pool_id = self.aliases.lookup(source_jigsaw.pool);
            let Some(target_pool) = pool(pool_id).filter(|found| !found.templates.is_empty() || pool_id == empty_pool()) else {
                self.logs.push(Logged::Warn(format!("Empty or non-existent pool: {}", names::name(pool_id))));
                continue;
            };
            let fallback = pool(target_pool.fallback).expect("fallbacks are defined pools");
            if fallback.templates.is_empty() && target_pool.fallback != empty_pool() {
                self.logs.push(Logged::Warn(format!("Empty or non-existent fallback pool: {}", names::name(target_pool.fallback))));
                continue;
            }
            let children_free = if source_bb.is_inside(target_pos) {
                *source_free.get_or_insert_with(|| {
                    self.free.push(FreeSpace::of(&source_bb));
                    self.free.len() - 1
                })
            } else {
                context_free
            };
            let mut targets = Vec::new();
            if depth != self.max_depth {
                targets.extend(shuffled_templates(target_pool, self.random));
            }
            targets.extend(shuffled_templates(fallback, self.random));
            let placement_priority = source_jigsaw.placement_priority;
            for target_element in targets {
                if matches!(target_element, ElementDef::Empty) {
                    break;
                }
                for target_rotation in Rotation::shuffled(self.random) {
                    let target_jigsaws = shuffled_order(target_element, [0; 3], target_rotation, self.random, &mut order);
                    let hack_box = bounding_box(target_element, [0; 3], target_rotation);
                    let expand_to = if self.expansion_hack && hack_box.y_span() <= EXPANSION_HACK_MAX_HEIGHT {
                        self.expand_to(&target_jigsaws, &hack_box)
                    } else {
                        0
                    };
                    for &index in &order {
                        let target_jigsaw = &target_jigsaws[usize::from(index)];
                        if !source_jigsaw.can_attach(target_jigsaw) {
                            continue;
                        }
                        let target_local = target_jigsaw.pos;
                        let raw_position = [target_pos[0] - target_local[0], target_pos[1] - target_local[1], target_pos[2] - target_local[2]];
                        let raw_bb = bounding_box(target_element, raw_position, target_rotation);
                        let raw_y = raw_bb.min_y;
                        let target_projection = projection(target_element);
                        let target_rigid = target_projection == Projection::Rigid;
                        let target_local_y = target_local[1];
                        let delta_y = source_local_y - target_local_y + step_y(direction);
                        let target_box_y = if source_rigid && target_rigid {
                            source_box_y + delta_y
                        } else {
                            if base_height == UNSET_HEIGHT {
                                base_height = self.dimension.base_height(source_pos[0], source_pos[2], HeightmapKind::WorldSurfaceWg);
                            }
                            base_height - target_local_y
                        };
                        let y_offset = target_box_y - raw_y;
                        let mut target_bb = raw_bb.moved(0, y_offset, 0);
                        let target_position = [raw_position[0], raw_position[1] + y_offset, raw_position[2]];
                        if expand_to > 0 {
                            let size = (expand_to + 1).max(target_bb.max_y - target_bb.min_y);
                            let top = BoundingBox::at([target_bb.min_x, target_bb.min_y + size, target_bb.min_z]);
                            target_bb.encapsulate(&top);
                        }
                        if !self.free[children_free].fits(&target_bb) {
                            continue;
                        }
                        let target_ground_level_delta = if target_rigid {
                            source_ground_level_delta - delta_y
                        } else {
                            ground_level_delta(target_element)
                        };
                        if !meets_corner_constraint(self.dimension, target_element, &target_bb) {
                            continue;
                        }
                        self.free[children_free].remove(target_bb);
                        let mut target_piece = pool_piece(
                            target_element,
                            target_position,
                            target_ground_level_delta,
                            target_rotation,
                            target_bb,
                            self.apply_waterlogging,
                        );
                        let junction_y = if source_rigid {
                            source_box_y + source_local_y
                        } else if target_rigid {
                            target_box_y + target_local_y
                        } else {
                            if base_height == UNSET_HEIGHT {
                                base_height = self.dimension.base_height(source_pos[0], source_pos[2], HeightmapKind::WorldSurfaceWg);
                            }
                            base_height + delta_y / 2
                        };
                        if let PieceData::Jigsaw(source_data) = &mut self.pieces[source].data {
                            source_data.junctions.push(Junction {
                                source_x: target_pos[0],
                                source_ground_y: junction_y - source_local_y + source_ground_level_delta,
                                source_z: target_pos[2],
                                delta_y,
                                dest_projection: target_projection,
                            });
                        }
                        if let PieceData::Jigsaw(target_data) = &mut target_piece.data {
                            target_data.junctions.push(Junction {
                                source_x: source_pos[0],
                                source_ground_y: junction_y - target_local_y + target_ground_level_delta,
                                source_z: source_pos[2],
                                delta_y: -delta_y,
                                dest_projection: source_projection,
                            });
                        }
                        self.pieces.push(target_piece);
                        if depth < self.max_depth {
                            let state = State { piece: self.pieces.len() - 1, free: children_free, depth: depth + 1 };
                            self.queue.add(state, placement_priority);
                        }
                        continue 'jigsaws;
                    }
                }
            }
        }
    }
}

fn too_close_to_limits(dimension: &Dimension, padding: Option<[i32; 2]>, bb: &BoundingBox) -> bool {
    let Some([bottom, top]) = padding else {
        return false;
    };
    bb.min_y < dimension.min_y + bottom || bb.max_y > dimension.max_y() - top
}

pub fn add_pieces<'g>(ctx: &mut Context, def: JigsawStart, position: [i32; 3], aliases: Aliases) -> Result<Stub<'g>, Unplaced> {
    let center_rotation = Rotation::random(&mut ctx.random);
    let start_pool = aliases.lookup(def.start_pool);
    let center_pool = pool(start_pool).or_else(|| pool(def.start_pool)).expect("the start pool is defined");
    let center_element = random_template(center_pool, &mut ctx.random);
    if matches!(center_element, ElementDef::Empty) {
        return Err(Unplaced::Nothing);
    }
    let anchored = match def.start_jigsaw_name {
        Some(name) => {
            let jigsaws = shuffled_jigsaws(center_element, position, center_rotation, &mut ctx.random);
            let Some(anchor) = jigsaws.iter().find(|jigsaw| jigsaw.name == Some(name)) else {
                ctx.logs.push(Logged::Error(format!("No starting jigsaw {} found in start pool {}", names::name(name), names::name(def.start_pool))));
                return Err(Unplaced::NoStartJigsaw);
            };
            anchor.pos
        }
        None => position,
    };
    let local_anchor = [anchored[0] - position[0], anchored[1] - position[1], anchored[2] - position[2]];
    let adjusted = [position[0] - local_anchor[0], position[1] - local_anchor[1], position[2] - local_anchor[2]];
    let center_delta = ground_level_delta(center_element);
    let bb = bounding_box(center_element, adjusted, center_rotation);
    let mut center = pool_piece(center_element, adjusted, center_delta, center_rotation, bb, def.apply_waterlogging);
    let center_x = (bb.max_x + bb.min_x) / 2;
    let center_z = (bb.max_z + bb.min_z) / 2;
    let dimension = ctx.dimension;
    let bottom_y = match def.project_start_to_heightmap {
        None => adjusted[1],
        Some(kind) => {
            if !ctx.could_structure_exist_in_column(center_x, center_z, dimension.min_y, dimension.max_y()) {
                return Err(Unplaced::Nothing);
            }
            position[1] + dimension.base_height(center_x, center_z, kind)
        }
    };
    center.move_by(0, bottom_y - (bb.min_y + center_delta), 0);
    let center_bb = center.bb;
    if too_close_to_limits(dimension, def.dimension_padding, &center_bb) || !meets_corner_constraint(dimension, center_element, &center_bb) {
        return Err(Unplaced::Nothing);
    }
    let center_y = bottom_y + local_anchor[1];
    Ok(Stub::new([center_x, center_y, center_z], move |ctx| {
        let mut pieces = vec![center];
        if def.max_depth <= 0 {
            return pieces;
        }
        let [horizontal, vertical] = def.max_distance;
        let padding = def.dimension_padding.unwrap_or([0, 0]);
        let dimension = ctx.dimension;
        let mut free = FreeSpace::new(
            [center_x - horizontal, (center_y - vertical).max(dimension.min_y + padding[0]), center_z - horizontal],
            [
                center_x + horizontal + 1,
                (center_y + vertical + 1).min(dimension.max_y() + 1 - padding[1]),
                center_z + horizontal + 1,
            ],
        );
        free.remove(center_bb);
        let mut placer = Placer {
            dimension,
            random: &mut ctx.random,
            logs: &mut ctx.logs,
            aliases,
            max_depth: def.max_depth,
            expansion_hack: def.use_expansion_hack,
            apply_waterlogging: def.apply_waterlogging,
            pieces: std::mem::take(&mut pieces),
            free: vec![free],
            queue: Queue { queues: BTreeMap::new() },
        };
        placer.try_placing_children(0, 0, 0);
        while let Some(state) = placer.queue.next() {
            placer.try_placing_children(state.piece, state.free, state.depth);
        }
        placer.pieces
    }))
}
