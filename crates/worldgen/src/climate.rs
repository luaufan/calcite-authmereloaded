use std::cmp::Ordering;

use crate::biome::{Biome, biome};
use crate::definition::{CLIMATE_BIOMES, CLIMATE_PRESETS};

const QUANTIZATION_FACTOR: f32 = 10000.0;
const CHILDREN_PER_NODE: usize = 19;
const DIMENSIONS: usize = 7;

pub type Space = [[i64; 2]; DIMENSIONS];
pub type Target = [i64; DIMENSIONS];

pub fn quantize(value: f32) -> i64 {
    (value * QUANTIZATION_FACTOR) as i64
}

pub fn target(values: [f32; 6]) -> Target {
    let [temperature, humidity, continentalness, erosion, depth, weirdness] = values.map(quantize);
    [temperature, humidity, continentalness, erosion, depth, weirdness, 0]
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LastResult(Option<u32>);

enum Kind {
    Leaf(Biome),
    SubTree { start: u32, len: u32 },
}

struct Node {
    space: Space,
    kind: Kind,
}

const COMPACT_BOUND: i64 = 100_000;
const LEAF_FLAG: u32 = 1 << 31;

#[derive(Clone, Copy)]
struct CompactSpace {
    lo: [i32; 6],
    hi_m1: [i32; 6],
    offset_sq: i64,
    child_meta: u32,
}

impl CompactSpace {
    fn try_from(space: &Space, child: u32, is_leaf: bool) -> Option<CompactSpace> {
        if child >= LEAF_FLAG {
            return None;
        }
        let mut lo = [0i32; 6];
        let mut hi_m1 = [0i32; 6];
        for i in 0..6 {
            let a = space[i][0];
            let b = space[i][1];
            if a > b || a.unsigned_abs() > COMPACT_BOUND as u64 || b.unsigned_abs() > COMPACT_BOUND as u64 {
                return None;
            }
            lo[i] = a as i32;
            hi_m1[i] = (b - 1) as i32;
        }
        let d6 = parameter_distance(&space[6], 0);
        let child_meta = if is_leaf { child | LEAF_FLAG } else { child };
        Some(CompactSpace { lo, hi_m1, offset_sq: d6.wrapping_mul(d6), child_meta })
    }
}

pub struct ParameterList {
    nodes: Vec<Node>,
    children: Vec<u32>,
    child_spaces: Vec<Space>,
    compact_spaces: Option<Vec<CompactSpace>>,
    root: u32,
    possible: Vec<Biome>,
}

impl ParameterList {
    pub fn preset(name: &str) -> Option<ParameterList> {
        let biomes: Vec<Biome> = CLIMATE_BIOMES.iter().map(|name| biome(name)).collect();
        CLIMATE_PRESETS
            .iter()
            .find(|preset| preset.name == name)
            .map(|preset| ParameterList::new(preset.entries.iter().map(|entry| (entry.space, biomes[entry.biome as usize])).collect()))
    }

    pub fn new(entries: Vec<(Space, Biome)>) -> ParameterList {
        assert!(!entries.is_empty(), "Need at least one value to build the search tree.");
        let mut list = ParameterList {
            nodes: Vec::new(),
            children: Vec::new(),
            child_spaces: Vec::new(),
            compact_spaces: None,
            root: 0,
            possible: Vec::new(),
        };
        let leaves = entries.iter().map(|&(space, biome)| list.push(Node { space, kind: Kind::Leaf(biome) })).collect();
        list.root = list.build(leaves);
        for &(_, biome) in &entries {
            if !list.possible.contains(&biome) {
                list.possible.push(biome);
            }
        }
        list.nodes.shrink_to_fit();
        list.children.shrink_to_fit();
        list.child_spaces.shrink_to_fit();
        list.compact_spaces = list
            .child_spaces
            .iter()
            .zip(&list.children)
            .map(|(space, &child)| CompactSpace::try_from(space, child, matches!(list.nodes[child as usize].kind, Kind::Leaf(_))))
            .collect();
        list
    }

    pub fn possible_biomes(&self) -> &[Biome] {
        &self.possible
    }

    pub fn find(&self, target: &Target, last: &mut LastResult) -> Biome {
        let use_compact = self.compact_spaces.is_some()
            && target[6] == 0
            && target[0..6].iter().all(|&t| t.unsigned_abs() <= COMPACT_BOUND as u64);
        let min_possible = if use_compact {
            distance(self.space(self.root), target)
        } else {
            0
        };
        let (candidate, min_distance) = match last.0 {
            Some(leaf) => {
                let d = distance(self.space(leaf), target);
                if d <= min_possible {
                    return match self.nodes[leaf as usize].kind {
                        Kind::Leaf(biome) => biome,
                        Kind::SubTree { .. } => unreachable!("searches end on leaves"),
                    };
                }
                (Some(leaf), d)
            }
            None => (None, i64::MAX),
        };
        let (leaf, _) = if let Some(compact) = &self.compact_spaces
            && use_compact
        {
            let target6 = [
                target[0] as i32,
                target[1] as i32,
                target[2] as i32,
                target[3] as i32,
                target[4] as i32,
                target[5] as i32,
            ];
            self.search_compact(self.root, target6, compact, candidate, min_distance, min_possible)
        } else {
            self.search(self.root, target, candidate, min_distance)
        };
        let leaf = leaf.expect("the search tree always has a closest leaf");
        last.0 = Some(leaf);
        match self.nodes[leaf as usize].kind {
            Kind::Leaf(biome) => biome,
            Kind::SubTree { .. } => unreachable!("searches end on leaves"),
        }
    }

    fn push(&mut self, node: Node) -> u32 {
        self.nodes.push(node);
        (self.nodes.len() - 1) as u32
    }

    fn space(&self, node: u32) -> &Space {
        &self.nodes[node as usize].space
    }

    fn build(&mut self, mut children: Vec<u32>) -> u32 {
        assert!(!children.is_empty(), "Need at least one child to build a node");
        if children.len() == 1 {
            return children[0];
        }
        if children.len() <= CHILDREN_PER_NODE {
            children.sort_by_key(|&child| magnitude(self.space(child)));
            return self.subtree(&children);
        }
        let mut min_cost = i64::MAX;
        let mut min_dimension = 0;
        let mut min_buckets = Vec::new();
        for dimension in 0..DIMENSIONS {
            children.sort_by(|&a, &b| compare(self.space(a), self.space(b), dimension, false));
            let buckets: Vec<(Space, Vec<u32>)> = bucketize(&children)
                .into_iter()
                .map(|bucket| (self.bounds(&bucket), bucket))
                .collect();
            let total_cost = buckets
                .iter()
                .fold(0i64, |total, (space, _)| total.wrapping_add(cost(space)));
            if min_cost > total_cost {
                min_cost = total_cost;
                min_dimension = dimension;
                min_buckets = buckets;
            }
        }
        min_buckets.sort_by(|a, b| compare(&a.0, &b.0, min_dimension, true));
        let built: Vec<u32> = min_buckets
            .into_iter()
            .map(|(_, bucket)| self.build(bucket))
            .collect();
        self.subtree(&built)
    }

    fn subtree(&mut self, children: &[u32]) -> u32 {
        assert!(children.len() <= CHILDREN_PER_NODE, "buckets never hold more nodes than a subtree takes");
        let space = self.bounds(children);
        let start = self.children.len() as u32;
        self.children.extend_from_slice(children);
        for &child in children {
            self.child_spaces.push(*self.space(child));
        }
        self.push(Node {
            space,
            kind: Kind::SubTree {
                start,
                len: children.len() as u32,
            },
        })
    }

    fn bounds(&self, children: &[u32]) -> Space {
        assert!(!children.is_empty(), "SubTree needs at least one child");
        let mut bounds = *self.space(children[0]);
        for &child in &children[1..] {
            for (bound, parameter) in bounds.iter_mut().zip(self.space(child)) {
                *bound = [parameter[0].min(bound[0]), parameter[1].max(bound[1])];
            }
        }
        bounds
    }

    fn search(&self, node: u32, target: &Target, mut closest: Option<u32>, mut min_distance: i64) -> (Option<u32>, i64) {
        let Kind::SubTree { start, len } = self.nodes[node as usize].kind else {
            return (Some(node), distance(self.space(node), target));
        };
        let range = start as usize..(start + len) as usize;
        let children = &self.children[range.clone()];
        let spaces = &self.child_spaces[range];
        for (&child, space) in children.iter().zip(spaces) {
            let Some(child_distance) = distance_below(space, target, min_distance) else {
                continue;
            };
            match self.nodes[child as usize].kind {
                Kind::Leaf(_) => {
                    min_distance = child_distance;
                    closest = Some(child);
                    if min_distance == 0 {
                        return (closest, 0);
                    }
                }
                Kind::SubTree { .. } => {
                    let (leaf, leaf_distance) = self.search(child, target, closest, min_distance);
                    if leaf_distance < min_distance {
                        min_distance = leaf_distance;
                        closest = leaf;
                        if min_distance == 0 {
                            return (closest, 0);
                        }
                    }
                }
            }
        }
        (closest, min_distance)
    }

    fn search_compact(
        &self,
        node: u32,
        target: [i32; 6],
        compact: &[CompactSpace],
        mut closest: Option<u32>,
        mut min_distance: i64,
        min_possible: i64,
    ) -> (Option<u32>, i64) {
        let Kind::SubTree { start, len } = self.nodes[node as usize].kind else {
            let full_target = [
                i64::from(target[0]),
                i64::from(target[1]),
                i64::from(target[2]),
                i64::from(target[3]),
                i64::from(target[4]),
                i64::from(target[5]),
                0,
            ];
            return (Some(node), distance(self.space(node), &full_target));
        };
        let spaces = &compact[start as usize..(start + len) as usize];
        for space in spaces {
            let Some(child_distance) = distance_below_compact(space, target, min_distance) else {
                continue;
            };
            let meta = space.child_meta;
            let child = meta & !LEAF_FLAG;
            if meta & LEAF_FLAG != 0 {
                min_distance = child_distance;
                closest = Some(child);
                if min_distance <= min_possible {
                    return (closest, min_distance);
                }
            } else {
                let (leaf, leaf_distance) = self.search_compact(child, target, compact, closest, min_distance, min_possible);
                if leaf_distance < min_distance {
                    min_distance = leaf_distance;
                    closest = leaf;
                    if min_distance <= min_possible {
                        return (closest, min_distance);
                    }
                }
            }
        }
        (closest, min_distance)
    }
}

fn center(parameter: &[i64; 2], absolute: bool) -> i64 {
    let center = parameter[0].wrapping_add(parameter[1]) / 2;
    if absolute { center.wrapping_abs() } else { center }
}

fn magnitude(space: &Space) -> i64 {
    space
        .iter()
        .fold(0i64, |total, parameter| total.wrapping_add(center(parameter, true)))
}

fn compare(a: &Space, b: &Space, dimension: usize, absolute: bool) -> Ordering {
    (0..DIMENSIONS)
        .map(|offset| (dimension + offset) % DIMENSIONS)
        .map(|axis| center(&a[axis], absolute).cmp(&center(&b[axis], absolute)))
        .find(|ordering| ordering.is_ne())
        .unwrap_or(Ordering::Equal)
}

fn bucketize(nodes: &[u32]) -> Vec<Vec<u32>> {
    let exponent = (calcite_math::log(nodes.len() as f64 - 0.01) / calcite_math::log(CHILDREN_PER_NODE as f64)).floor();
    let expected = CHILDREN_PER_NODE.pow(exponent as u32);
    let mut buckets = Vec::new();
    let mut bucket = Vec::new();
    for &node in nodes {
        bucket.push(node);
        if bucket.len() >= expected {
            buckets.push(std::mem::take(&mut bucket));
        }
    }
    if !bucket.is_empty() {
        buckets.push(bucket);
    }
    buckets
}

fn cost(space: &Space) -> i64 {
    space.iter().fold(0i64, |total, parameter| {
        total.wrapping_add(parameter[1].wrapping_sub(parameter[0]).wrapping_abs())
    })
}

#[inline(always)]
pub(crate) fn parameter_distance(parameter: &[i64; 2], target: i64) -> i64 {
    let above = target.wrapping_sub(parameter[1]).wrapping_add(1);
    let below = parameter[0].wrapping_sub(target);
    if above > 0 { above } else { below.max(0) }
}

#[inline(always)]
fn distance(space: &Space, target: &Target) -> i64 {
    let mut total = 0i64;
    for i in 0..DIMENSIONS {
        let d = parameter_distance(&space[i], target[i]);
        total = total.wrapping_add(d.wrapping_mul(d));
    }
    total
}

#[inline(always)]
fn distance_below(space: &Space, target: &Target, limit: i64) -> Option<i64> {
    let mut total = 0i64;
    for i in 0..DIMENSIONS {
        let d = parameter_distance(&space[i], target[i]);
        total = total.wrapping_add(d.wrapping_mul(d));
        if total >= limit {
            return None;
        }
    }
    Some(total)
}

#[inline(always)]
fn distance_below_compact(space: &CompactSpace, target: [i32; 6], limit: i64) -> Option<i64> {
    let mut d = [0i32; 6];
    for i in 0..6 {
        let t = target[i];
        let above = t - space.hi_m1[i];
        let below = space.lo[i] - t;
        d[i] = above.max(below).max(0);
    }
    let mut total = space.offset_sq;
    for i in 0..6 {
        let v = i64::from(d[i]);
        total += v * v;
    }
    (total < limit).then_some(total)
}
