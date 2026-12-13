use calcite_data::game_rule_ids::ALLOW_ENTERING_NETHER_USING_PORTALS;
use calcite_nbt::Compound;
use calcite_world::HeightmapKind;

use super::Game;
use super::entities::{Arriving, Crossing};
use super::play::Relatives;
use super::portal_process::PortalUse;
use crate::world::World;
use crate::world::blocks::Pos;
use crate::world::end_platform::END_SPAWN_POINT;
use crate::world::portal_exit::Traveler;
use crate::world::portal_kind::{END, NETHER, PortalKind};

const WEST: f32 = 90.0;
const PORTAL_TICKET_RADIUS: u8 = 3;

pub struct Destination {
    pub crossing: Crossing,
    pub ticket: Option<Pos>,
    pub built_platform: bool,
}

pub struct Departure {
    pub destination: Destination,
    pub tag: Compound,
    pub place: ([f64; 3], [f32; 2]),
}

pub enum Portaled {
    Within(Option<Vec<u8>>),
    Across(Departure),
}

fn bottom_center([x, y, z]: Pos) -> [f64; 3] {
    [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5]
}

pub fn destination(world: &mut World, level: usize, traveler: &Traveler, used: PortalUse, pearl: bool) -> Option<Destination> {
    let destination = match used.kind {
        PortalKind::Nether => nether_exit(world, level, traveler),
        PortalKind::End => end_exit(world, level),
        PortalKind::Gateway => gateway_exit(world, level, used.entry, pearl),
    }?;
    let barred = world.levels[destination.crossing.level].name == NETHER && !world.rules.boolean(ALLOW_ENTERING_NETHER_USING_PORTALS);
    (!barred).then_some(destination)
}

fn nether_exit(world: &mut World, level: usize, traveler: &Traveler) -> Option<Destination> {
    let exit = world.nether_exit(level, traveler)?;
    let relatives = Relatives::DELTA.union(Relatives::ROTATION);
    let arriving = Arriving::Portal { ticket: exit.ticket };
    let crossing = Crossing { level: exit.level, position: exit.position, rotation: [exit.y_turn, 0.0], relatives, arriving };
    Some(Destination { crossing, ticket: exit.ticket, built_platform: false })
}

fn end_exit(world: &mut World, level: usize) -> Option<Destination> {
    if world.levels[level].name != END {
        let to = world.level_index(END)?;
        let [x, y, z] = END_SPAWN_POINT;
        world.create_end_platform(to, [x, y - 1, z]);
        let relatives = Relatives::DELTA.union(Relatives::rotation(false, true));
        let arriving = Arriving::Portal { ticket: None };
        let crossing = Crossing { level: to, position: bottom_center(END_SPAWN_POINT), rotation: [WEST, 0.0], relatives, arriving };
        return Some(Destination { crossing, ticket: None, built_platform: true });
    }
    let spawn = &world.respawn_data;
    let (dimension, [x, z], rotation) = (spawn.dimension.clone(), [spawn.x, spawn.z], [spawn.yaw, spawn.pitch]);
    let to = world.level_index(&dimension)?;
    world.load_full_now(to, &[(x >> 4, z >> 4)]);
    let height = world.levels[to].height(HeightmapKind::MotionBlockingNoLeaves, x, z);
    let relatives = Relatives::DELTA.union(Relatives::ROTATION);
    let arriving = Arriving::Portal { ticket: None };
    let crossing = Crossing { level: to, position: bottom_center([x, height, z]), rotation, relatives, arriving };
    Some(Destination { crossing, ticket: None, built_platform: false })
}

fn gateway_exit(world: &mut World, level: usize, entry: Pos, pearl: bool) -> Option<Destination> {
    world.search_gateway_exit(level, entry);
    let position = world.levels[level].gateway_destination(entry)?;
    let relatives = if pearl { Relatives::NONE } else { Relatives::DELTA.union(Relatives::ROTATION) };
    let arriving = Arriving::Portal { ticket: None };
    let crossing = Crossing { level, position, rotation: [0.0, 0.0], relatives, arriving };
    Some(Destination { crossing, ticket: None, built_platform: false })
}

impl Game {
    pub(in crate::game) fn finish_portal_use(&mut self, level: usize, id: i32, portaled: Portaled) -> bool {
        self.add_all_worldgen_entities();
        match portaled {
            Portaled::Within(packet) => {
                self.entities[level].stop_riding(id);
                self.release_trading_player(level, id);
                if let Some(packet) = packet {
                    self.send_to_entity_trackers(level, id, &packet);
                }
                self.place_entity_portal_ticket(level, id, None);
                false
            }
            Portaled::Across(Departure { destination, tag, place }) => {
                let to = destination.crossing.level;
                if destination.built_platform {
                    self.send_level_events(to);
                }
                match self.move_departed_across(level, id, &destination.crossing, (tag, place)) {
                    Some(moved) => {
                        self.place_entity_portal_ticket(to, moved, destination.ticket);
                        self.finish_entity_teleport(to, moved);
                    }
                    None => self.discard_entity(level, id),
                }
                true
            }
        }
    }

    pub(in crate::game) fn place_entity_portal_ticket(&mut self, level: usize, id: i32, at: Option<Pos>) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let [x, _, z] = at.unwrap_or(entity.body.block_position());
        self.shared.world.levels[level].chunk_map.add_ticket_with_radius((x >> 4, z >> 4), crate::world::chunk_map::KINDS.portal, PORTAL_TICKET_RADIUS);
    }
}
