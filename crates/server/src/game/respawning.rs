use calcite_data::BlockState;
use calcite_random::RandomSource;

use super::play::Rebirth;
use super::sounds::{SoundEvent, sound_packet};
use super::{Game, Listener, Peer, send};
use crate::messages::ConnectionId;
use crate::physics::Dimensions;
use crate::world::World;
use crate::world::blocks::UPDATE_ALL;
use crate::world::interaction::SOUND_SOURCE_BLOCKS;
use crate::world::respawn::{Arrival, RespawnConfig, find_spawn_block, is_anchor};
use crate::world::spawn::{SpawnRule, find_spawn_now};

const SPECTATOR: u8 = 3;
const ANCHOR_DEPLETE: SoundEvent = SoundEvent {
    name: "minecraft:block.respawn_anchor.deplete",
    source: SOUND_SOURCE_BLOCKS,
};

pub(super) struct Destination {
    pub rebirth: Rebirth,
    depleted: Option<([i32; 3], BlockState)>,
}

impl Game {
    pub(super) fn respawn(&mut self, id: ConnectionId, now: u64) {
        let Some(player) = self.player(id) else {
            return;
        };
        let keep_all = player.has_won_game();
        if !keep_all && !player.wants_respawn() {
            return;
        }
        let size = player.standing_size(&self.shared);
        let old_level = player.level_index();
        let config = player.respawn_config();
        let rule = SpawnRule::of(self.shared.settings.default_game_mode);
        let mut destination = find_destination(&mut self.shared.world, config.as_ref(), size, rule, !keep_all);
        destination.rebirth.keep_all = keep_all;
        if let Some((position, state)) = destination.depleted {
            let level = destination.rebirth.level;
            self.shared.world.levels[level].set_block(position, state, UPDATE_ALL);
        }
        self.remove_body(id, !keep_all);
        destination.rebirth.restored_id = self.shared.next_entity_id();
        let mut others = Vec::new();
        let respawned = self.with_arena(id, &mut others, |player, arena| {
            player.end_credits();
            player.respawn(&destination.rebirth, now, arena);
        });
        if respawned.is_none() {
            return;
        }
        self.broadcast_from(id, &others);
        self.move_chunk_tickets(id);
        let Some(Peer {
            listener: Listener::Play(player),
            commands,
            ..
        }) = self.peers.get_mut(&id)
        else {
            return;
        };
        player.update_chunks(commands, &mut self.shared);
        self.joined.retain(|other| *other != id);
        self.joined.push(id);
        self.start_tracking(id);
        if let Some(uuid) = self.player(id).map(super::play::PlayListener::uuid) {
            self.rebind_kill_credits(uuid);
        }
        self.update_sleepers(old_level);
        self.update_sleepers(destination.rebirth.level);
        let Some(Peer {
            listener: Listener::Play(player),
            commands,
            ..
        }) = self.peers.get_mut(&id)
        else {
            return;
        };
        player.finish_respawn(commands, &self.shared);
        if keep_all {
            self.trigger_credits_return(id);
            return;
        }
        if let Some(config) = player.respawn_config()
            && let Some(level) = self.shared.world.level_index(&config.dimension)
            && is_anchor(self.shared.world.block_state(level, config.position))
        {
            let [x, y, z] = config.position.map(f64::from);
            let seed = self.shared.world.levels[destination.rebirth.level].random.next_long();
            send(commands, sound_packet(&ANCHOR_DEPLETE, [x, y, z], 1.0, 1.0, seed));
        }
        if self.shared.world.data.hardcore {
            self.set_game_mode(id, SPECTATOR);
        }
    }
}

pub(super) fn find_destination(world: &mut World, config: Option<&RespawnConfig>, size: Dimensions, rule: SpawnRule, consume: bool) -> Destination {
    let chosen = config.and_then(|config| Some((config, world.level_index(&config.dimension)?)));
    let Some((config, level)) = chosen else {
        return world_spawn(world, size, rule, false);
    };
    match find_spawn_block(world, level, config, consume, size) {
        Some(found) => Destination {
            rebirth: Rebirth {
                level,
                arrival: found.arrival,
                missing_block: false,
                keep_all: false,
                restored_id: 0,
            },
            depleted: found.depleted.map(|state| (config.position, state)),
        },
        None => world_spawn(world, size, rule, true),
    }
}

fn world_spawn(world: &mut World, size: Dimensions, rule: SpawnRule, missing_block: bool) -> Destination {
    let spawn = world.respawn_data.clone();
    let level = world.respawn_level();
    let position = find_spawn_now(world, level, (spawn.x, spawn.y, spawn.z), rule, &size);
    let block = position.map(|value| value.floor());
    Destination {
        rebirth: Rebirth {
            level,
            arrival: Arrival {
                position: [block[0] + 0.5, block[1], block[2] + 0.5],
                yaw: spawn.yaw,
                pitch: spawn.pitch,
            },
            missing_block,
            keep_all: false,
            restored_id: 0,
        },
        depleted: None,
    }
}
