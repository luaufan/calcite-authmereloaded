use std::collections::HashMap;
use std::sync::LazyLock;

use calcite_data::{Block, Direction};
use calcite_random::LegacyRandom;
use calcite_world::HeightmapKind;
use calcite_worldgen::feature::named_feature;

use super::{Level, Slot, World};
use super::block_entities::type_name;
use super::blocks::{Pos, named};

const EXIT_PATTERN: [[&str; 7]; 5] = [
    ["       ", "       ", "       ", "   #   ", "       ", "       ", "       "],
    ["       ", "       ", "       ", "   #   ", "       ", "       ", "       "],
    ["       ", "       ", "       ", "   #   ", "       ", "       ", "       "],
    ["  ###  ", " #   # ", "#     #", "#  #  #", "#     #", " #   # ", "  ###  "],
    ["       ", "  ###  ", " ##### ", " ##### ", " ##### ", "  ###  ", "       "],
];
const PATTERN_SPAN: i32 = 7;
const PORTAL_CENTER: [i32; 3] = [3, 3, 3];
const ARENA_CHUNKS: i32 = 8;
const LOWEST_BEDROCK_STEP: i32 = 63;
const END_PORTAL: &str = "minecraft:end_portal";
const INACTIVE_PODIUM: &str = "minecraft:end_podium_inactive";
const ACTIVE_PODIUM: &str = "minecraft:end_podium_active";
const PATTERN_DEPTH: i32 = 5;
const DIRECTIONS: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];

static BEDROCK: LazyLock<Block> = LazyLock::new(|| named("minecraft:bedrock"));
static PORTAL: LazyLock<Block> = LazyLock::new(|| named(END_PORTAL));
static END_STONE: LazyLock<Block> = LazyLock::new(|| named("minecraft:end_stone"));

#[derive(Clone, Copy, Debug)]
pub struct PortalMatch {
    corner: Pos,
    forwards: Direction,
    up: Direction,
}

impl PortalMatch {
    pub fn center(self) -> Pos {
        translate(self.corner, self.forwards, self.up, PORTAL_CENTER)
    }

    fn blocks(self) -> impl Iterator<Item = Pos> {
        (0..PATTERN_SPAN).flat_map(move |x| (0..PATTERN_SPAN).flat_map(move |y| (0..PATTERN_DEPTH).map(move |z| translate(self.corner, self.forwards, self.up, [x, y, z]))))
    }
}

fn cross([ax, ay, az]: [i32; 3], [bx, by, bz]: [i32; 3]) -> [i32; 3] {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

fn translate(origin: Pos, forwards: Direction, up: Direction, [right, down, ahead]: [i32; 3]) -> Pos {
    let forward = forwards.offset();
    let upward = up.offset();
    let side = cross(forward, upward);
    std::array::from_fn(|axis| origin[axis] + upward[axis] * -down + side[axis] * right + forward[axis] * ahead)
}

struct Reads<'l> {
    level: &'l mut Level,
    cache: HashMap<Pos, bool>,
}

impl Reads<'_> {
    fn is_bedrock(&mut self, pos: Pos) -> bool {
        if let Some(&known) = self.cache.get(&pos) {
            return known;
        }
        let bedrock = self.level.has_chunk_at(pos) && self.level.block(pos).block() == *BEDROCK;
        self.cache.insert(pos, bedrock);
        bedrock
    }

    fn matches(&mut self, origin: Pos, forwards: Direction, up: Direction) -> bool {
        for x in 0..PATTERN_SPAN {
            for y in 0..PATTERN_SPAN {
                for (z, aisle) in EXIT_PATTERN.iter().enumerate() {
                    let wants_bedrock = aisle[y as usize].as_bytes()[x as usize] == b'#';
                    if wants_bedrock && !self.is_bedrock(translate(origin, forwards, up, [x, y, z as i32])) {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn find(&mut self, origin: Pos) -> Option<PortalMatch> {
        for dz in 0..PATTERN_SPAN {
            for dy in 0..PATTERN_SPAN {
                for dx in 0..PATTERN_SPAN {
                    let corner = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    for forwards in DIRECTIONS {
                        for up in DIRECTIONS.into_iter().filter(|&up| up != forwards && up != forwards.opposite()) {
                            if self.matches(corner, forwards, up) {
                                return Some(PortalMatch { corner, forwards, up });
                            }
                        }
                    }
                }
            }
        }
        None
    }
}

impl World {
    pub fn load_arena_for_portal_scan(&mut self, level: usize) {
        for x in -ARENA_CHUNKS..=ARENA_CHUNKS {
            for z in -ARENA_CHUNKS..=ARENA_CHUNKS {
                if self.levels[level].portal_entities_in((x, z)).is_none() {
                    self.load_full_now(level, &[(x, z)]);
                }
                if self.levels[level].portal_entities_in((x, z)).is_some_and(|portals| !portals.is_empty()) {
                    return;
                }
            }
        }
    }
}

impl Level {
    fn portal_entities_in(&self, chunk: (i32, i32)) -> Option<Vec<Pos>> {
        match self.chunks.get(&chunk) {
            Some(Slot { entities, .. }) => Some(entities.iter().filter(|entity| type_name(entity.kind) == END_PORTAL).map(|entity| entity.pos).collect()),
            _ => None,
        }
    }

    pub(in crate::world) fn arena_portal_entities(&self) -> Vec<Pos> {
        let mut portals = Vec::new();
        for x in -ARENA_CHUNKS..=ARENA_CHUNKS {
            for z in -ARENA_CHUNKS..=ARENA_CHUNKS {
                portals.extend(self.portal_entities_in((x, z)).unwrap_or_default());
            }
        }
        portals
    }

    pub(in crate::world) fn find_exit_portal(&mut self, podium: Pos) -> Option<PortalMatch> {
        let portals = self.arena_portal_entities();
        let mut reads = Reads { level: self, cache: HashMap::new() };
        for portal in portals {
            if let Some(found) = reads.find(portal) {
                return Some(found);
            }
        }
        let top = reads.level.height(HeightmapKind::MotionBlocking, podium[0], podium[2]);
        let min_y = reads.level.min_y();
        (min_y..=top).rev().find_map(|y| reads.find([podium[0], y, podium[2]]))
    }

    pub(in crate::world) fn exit_portal_location(&mut self, podium: Pos) -> Pos {
        let mut location = [podium[0], self.height(HeightmapKind::MotionBlockingNoLeaves, podium[0], podium[2]) - 1, podium[2]];
        while self.block(location).block() == *BEDROCK && location[1] > LOWEST_BEDROCK_STEP {
            location[1] -= 1;
        }
        [location[0], location[1].max(self.min_y() + 1), location[2]]
    }

    pub fn clear_exit_portal(&mut self, portal: PortalMatch) {
        let end_stone = END_STONE.default_state();
        for pos in portal.blocks() {
            let block = self.block(pos).block();
            if block == *BEDROCK || block == *PORTAL {
                self.set_block(pos, end_stone, super::blocks::UPDATE_ALL);
            }
        }
    }

    pub(in crate::world) fn place_exit_portal(&mut self, location: Pos, active: bool) {
        let name = if active { ACTIVE_PODIUM } else { INACTIVE_PODIUM };
        let feature = named_feature(name).expect("both end podiums are configured features");
        let mut random = LegacyRandom::new(0);
        self.with_own_random(&mut random, |level, random| calcite_worldgen::feature::place_on_any_level(feature, level, random, location));
    }
}
