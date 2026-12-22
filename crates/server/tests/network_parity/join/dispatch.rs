
use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::play::{self, Position};
use calcite_protocol::Reader;

use crate::block_changes;
use crate::plant_ages;
use crate::combat;
use crate::command_order::{RULE_ENTRY, rule_usage, sorted_commands};
use crate::drops::{is_player, masked_add_entity, masked_drift, masked_scatter, spawned_kind, masked_entity_sound, masked_remove_entities, masked_sound, moved_entity, moves_item, removes_only_lightning};
use crate::mobs::{ambient_mob_sound, phase_timed_sound, scattered_particles};
use crate::map_data::masked_rotations;
use crate::records::masked_note;
use crate::respawn::masked_head;
use crate::explosions::masked_explode;
use crate::functions::masked_schedule;
use crate::login::sorted_tags;
use crate::enchantment_order::sorted_equipment;
use crate::normalize::{chunk, hex, masked_advancements, masked_chat, masked_login, read_varlong, spawn_dimension, follower_attributes, sorted_attributes, sorted_recipe_book, sorted_recipes};
use crate::summon::masked_summon;
use crate::tick::masked_timings;
use super::{Replies, Transcript};

const CHUNKS_PER_TICK: f32 = 25.0;
const LATENCY_ONLY: u8 = 0x10;
const RELATIVE_X: i32 = 1;
const RELATIVE_Y: i32 = 2;
const RELATIVE_Z: i32 = 4;
const RELATIVE_Y_ROT: i32 = 8;
const RELATIVE_X_ROT: i32 = 16;
const MAX_PITCH: f32 = 90.0;
const UUID_BYTES: usize = 16;

pub fn play_packet(
    client: &mut dyn Replies,
    id: i32,
    packet: &[u8],
    mut reader: Reader,
    transcript: &mut Transcript,
) -> bool {
    transcript.record_play(packet);
    if id == play_out::LOGIN || id == play_out::RESPAWN {
        transcript.dimension = spawn_dimension(id, Reader::new(packet));
    }
    if id == play_out::LIGHT_UPDATE && transcript.drop_unsettled_light(Reader::new(packet)) {
        return false;
    }
    if id == play_out::LIGHT_UPDATE && transcript.fold_same_step_light(Reader::new(packet)) {
        return false;
    }
    if block_changes::is_block_change(id) {
        if transcript.hide_blocks {
            return false;
        }
        let unaged = if transcript.mask_plant_ages { plant_ages::masked(packet) } else { None };
        let unaged = match transcript.mask_spawn_times {
            true => crate::spawn_times::masked(unaged.as_deref().unwrap_or(packet)).or(unaged),
            false => unaged,
        };
        if let Some(unaged) = unaged {
            let mut reader = Reader::new(&unaged);
            reader.varint().expect("packet id");
            match &mut transcript.burst_blocks {
                Some(blocks) => blocks.extend(block_changes::blocks(id, &unaged, reader)),
                None => block_changes::insert(&mut transcript.packets, id, &unaged, reader),
            }
            return true;
        }
        match &mut transcript.burst_blocks {
            Some(blocks) if id != play_out::LIGHT_UPDATE => blocks.extend(block_changes::blocks(id, packet, reader)),
            _ => block_changes::insert(&mut transcript.packets, id, packet, reader),
        }
        return true;
    }
    if id == play_out::TICKING_STEP {
        transcript.stepping.ticking_step();
    }
    let shown = match id {
        play_out::KEEP_ALIVE => {
            let challenge = reader.i64().expect("challenge");
            client.reply(&play::keep_alive_reply(challenge));
            return false;
        }
        play_out::CHUNK_BATCH_START => {
            transcript.batch.clear();
            return false;
        }
        play_out::SET_CHUNK_CACHE_CENTER => {
            transcript.center = (reader.varint().expect("center x"), reader.varint().expect("center z"));
            hex(packet)
        }
        play_out::DEBUG_SAMPLE => {
            let dimensions = reader.varint().expect("sample length");
            reader.bytes(dimensions as usize * 8).expect("sample values");
            let shown = format!("debug_sample {} {dimensions}", reader.varint().expect("sample type"));
            let step = transcript.packets.iter().rposition(|entry| entry.starts_with("step ")).map_or(0, |index| index + 1);
            if transcript.packets[step..].contains(&shown) {
                return false;
            }
            shown
        }
        play_out::PLAYER_INFO_UPDATE if packet.get(1) == Some(&LATENCY_ONLY) => return false,
        play_out::PLAYER_INFO_UPDATE => hex(&crate::player_info::without_latency(packet)),
        play_out::CHUNK_BATCH_FINISHED => {
            client.reply(&play::chunk_batch_received(CHUNKS_PER_TICK));
            if !transcript.chunk_order {
                return false;
            }
            batch_order(transcript)
        }
        play_out::LEVEL_CHUNK_WITH_LIGHT => {
            let (position, mut chunk) = chunk(reader);
            if transcript.unsettled_light(position) {
                chunk.light = String::new();
            }
            transcript.chunks.insert(position, chunk);
            let step = transcript.current_step();
            transcript.chunk_steps.insert(position, step);
            transcript.batch.push(position);
            if transcript.confirm_on_chunk == Some(position)
                && let Some(accept) = transcript.unconfirmed_teleport.take()
            {
                client.reply(&accept);
                transcript.confirm_on_chunk = None;
            }
            return true;
        }
        play_out::PLAYER_POSITION => {
            let teleport = reader.varint().expect("teleport id");
            let mut values = [0.0; 6];
            for value in &mut values {
                *value = reader.f64().expect("position and movement");
            }
            let change = Position {
                x: values[0],
                y: values[1],
                z: values[2],
                yaw: reader.f32().expect("yaw"),
                pitch: reader.f32().expect("pitch"),
                relatives: reader.i32().expect("relative flags"),
            };
            let earlier = transcript.teleport.as_ref().map(|(_, position)| position);
            let position = resolve_teleport(earlier, &change);
            let accept = play::accept_teleportation(teleport, &position);
            if transcript.confirm_teleports && earlier.is_some() && transcript.confirm_on_chunk.is_none() {
                client.reply(&accept);
            } else {
                transcript.unconfirmed_teleport = Some(accept);
            }
            transcript.teleport = Some((teleport, position));
            hex(packet)
        }
        play_out::SET_TIME => {
            transcript.time_syncs += 1;
            transcript.stepping.time_sync(reader.i64().expect("game time"));
            let count = reader.varint().expect("clock count");
            if count == 0 {
                return false;
            }
            let mut clocks: Vec<String> = (0..count)
                .map(|_| {
                    let clock = reader.varint().expect("clock id");
                    read_varlong(&mut reader);
                    let partial = reader.i32().expect("partial tick");
                    let rate = reader.i32().expect("rate");
                    format!("{clock}:{partial:x}:{rate:x}")
                })
                .collect();
            clocks.sort();
            format!("set_time clocks {}", clocks.join(","))
        }
        play_out::LOGIN => masked_login(packet, reader),
        play_out::UPDATE_ATTRIBUTES if transcript.mask_hatched => match follower_attributes(reader) {
            Some(shown) => shown,
            None => return false,
        },
        play_out::UPDATE_ATTRIBUTES => sorted_attributes(reader),
        play_out::UPDATE_RECIPES => sorted_recipes(reader),
        play_out::UPDATE_TAGS => format!("update_tags {}", hex(&sorted_tags(packet))),
        play_out::RECIPE_BOOK_ADD => sorted_recipe_book(packet, reader),
        play_out::COMMANDS => sorted_commands(reader),
        play_out::AWARD_STATS => crate::statistics::masked_stats(reader),
        play_out::GAME_RULE_VALUES => crate::statistics::sorted_rule_values(reader),
        play_out::SYSTEM_CHAT if transcript.hide_system_chat => return false,
        play_out::SYSTEM_CHAT => {
            let chat = reader.rest();
            masked_timings(chat)
                .or_else(|| crate::run_times::masked_run_times(chat))
                .or_else(|| masked_summon(chat))
                .or_else(|| masked_schedule(chat))
                .unwrap_or_else(|| rule_usage(packet, Reader::new(chat)))
        }
        play_out::ENTITY_EVENT if crate::squids::pulse(packet, transcript) => return false,
        play_out::SET_EQUIPMENT | play_out::SET_ENTITY_DATA if transcript.hide_mover_gear && transcript.hidden_movers.contains(&moved_entity(packet)) => return false,
        play_out::ENTITY_EVENT | play_out::SET_ENTITY_DATA => {
            if id == play_out::SET_ENTITY_DATA
                && !transcript.defer_confirmation
                && transcript.confirm_on_chunk.is_none()
                && let Some(accept) = transcript.unconfirmed_teleport.take()
            {
                client.reply(&accept);
                client.reply(&play::player_loaded());
            }
            if id == play_out::ENTITY_EVENT {
                reader.i32().expect("entity id");
            } else {
                reader.varint().expect("entity id");
            }
            if id == play_out::SET_ENTITY_DATA {
                let shown = if transcript.mask_hatched { crate::spawn_eggs::masked_hatched_data(reader.rest()) } else { combat::entity_data(reader.rest()) };
                if transcript.mask_hatched && shown.is_empty() {
                    return false;
                }
                let shown = match transcript.masked_data {
                    Some(index) => mask_data_entry(&shown, index),
                    None => shown,
                };
                let shown = drop_data_entries(shown, &transcript.dropped_data);
                let Some(shown) = crate::refreshed::without_particles(shown, transcript.refreshed_effect) else {
                    return false;
                };
                format!("{id:02x} entity {shown}")
            } else {
                format!("{id:02x} entity {}", hex(reader.rest()))
            }
        }
        id if crate::refreshed::hides_effect(id, packet, transcript.refreshed_effect) => return false,
        play_out::PLAYER_COMBAT_END if transcript.hide_combat_end => return false,
        id if combat::handles(id) => combat::shown(id, reader),
        play_out::UPDATE_ADVANCEMENTS => masked_advancements(reader),
        play_out::CONTAINER_SET_SLOT | play_out::CONTAINER_SET_CONTENT => {
            reader.varint().expect("container id");
            transcript.state_id = reader.varint().expect("state id");
            hex(packet)
        }
        play_out::OPEN_SCREEN => {
            transcript.container = reader.varint().expect("container id");
            let kind = reader.varint().expect("menu type");
            match crate::summon::masked_entity_title(reader.rest()) {
                Some(title) => format!("open_screen {} {kind} entity uuid masked {title}", transcript.container),
                None => hex(packet),
            }
        }
        play_out::BLOCK_EVENT => {
            let position = reader.bytes(8).expect("block event position").to_vec();
            let event = reader.rest().to_vec();
            if transcript.block_events.insert(position, event.clone()).as_ref() == Some(&event) {
                return false;
            }
            hex(packet)
        }
        play_out::MOVE_ENTITY_POS
        | play_out::MOVE_ENTITY_POS_ROT
        | play_out::MOVE_ENTITY_ROT
        | play_out::ENTITY_POSITION_SYNC
        | play_out::SET_ENTITY_MOTION
            if !transcript.exact_items && moves_item(packet, &transcript.item_entities) =>
        {
            return false;
        }
        play_out::MOVE_ENTITY_POS
        | play_out::MOVE_ENTITY_POS_ROT
        | play_out::MOVE_ENTITY_ROT
        | play_out::ENTITY_POSITION_SYNC
        | play_out::SET_ENTITY_MOTION
        | play_out::MOVE_MINECART_ALONG_TRACK
            if transcript.hidden_movers.contains(&moved_entity(packet)) =>
        {
            if id != play_out::SET_ENTITY_MOTION && id != play_out::MOVE_MINECART_ALONG_TRACK {
                transcript.places.moved(id, packet);
            }
            return false;
        }
        play_out::MOVE_ENTITY_POS
        | play_out::MOVE_ENTITY_POS_ROT
        | play_out::MOVE_ENTITY_ROT
        | play_out::ENTITY_POSITION_SYNC => match transcript.places.moved(id, packet) {
            Some(shown) => shown,
            None => return false,
        },
        play_out::TELEPORT_ENTITY => {
            transcript.places.teleported(packet);
            hex(packet)
        }
        play_out::BOSS_EVENT => {
            reader.uuid().expect("boss bar uuid");
            let masked = crate::withers::masked_boss_bar(reader.rest());
            masked.unwrap_or_else(|| format!("boss_event {}", hex(reader.rest())))
        }
        play_out::LEVEL_PARTICLES if transcript.mask_trails && crate::creakings::masked_trail(packet).is_some() => crate::creakings::masked_trail(packet).unwrap_or_default(),
        play_out::LEVEL_PARTICLES if crate::squids::inked(packet).is_some() => crate::squids::inked(packet).unwrap_or_default(),
        play_out::LEVEL_PARTICLES if scattered_particles(packet).is_some() => scattered_particles(packet).unwrap_or_default(),
        play_out::SET_PLAYER_TEAM if transcript.mask_team_members && crate::block_hits::masked_members(packet).is_some() => crate::block_hits::masked_members(packet).unwrap_or_default(),
        play_out::SOUND if (!transcript.exact_pitches && ambient_mob_sound(packet)) || phase_timed_sound(packet) => return false,
        play_out::SOUND => masked_sound(packet, reader, transcript.exact_pitches),
        play_out::EXPLODE => masked_explode(packet, reader),
        play_out::LEVEL_EVENT if transcript.mask_plant_ages => hex(&plant_ages::masked_event(packet).unwrap_or_else(|| packet.to_vec())),
        play_out::LEVEL_PARTICLES if transcript.mask_note_colors => masked_note(reader).unwrap_or_else(|| hex(packet)),
        play_out::SOUND_ENTITY => masked_entity_sound(packet, reader, transcript.exact_pitches),
        play_out::MAP_ITEM_DATA if transcript.mask_map_rotations => masked_rotations(reader).unwrap_or_else(|| hex(packet)),
        play_out::ADD_ENTITY if transcript.scattered_kinds.contains(&spawned_kind(packet)) => {
            note_spawned(transcript, packet);
            masked_scatter(packet)
        }
        play_out::ADD_ENTITY if transcript.drifting_kinds.contains(&spawned_kind(packet)) => {
            note_spawned(transcript, packet);
            masked_drift(packet)
        }
        play_out::ADD_ENTITY if transcript.mask_player_heads || transcript.mask_mob_heads || transcript.mask_hatched => {
            note_spawned(transcript, packet);
            let every = (transcript.mask_mob_heads || transcript.mask_hatched, transcript.mask_hatched);
            if transcript.mask_hatched && !is_player(spawned_kind(packet)) {
                transcript.hatched_heads.insert(moved_entity(packet));
            }
            let drops = transcript.drops();
            masked_head(packet, reader, (&mut transcript.item_entities, &mut transcript.fresh_heads), drops, every)
        }
        play_out::ADD_ENTITY => {
            note_spawned(transcript, packet);
            let drops = transcript.drops();
            masked_add_entity(packet, reader, (&mut transcript.item_entities, &mut transcript.fresh_heads), drops)
        }
        play_out::SET_EQUIPMENT if transcript.mask_equipment => format!("set_equipment {} masked", moved_entity(packet)),
        play_out::SET_EQUIPMENT => sorted_equipment(packet).unwrap_or_else(|| hex(packet)),
        play_out::ROTATE_HEAD if transcript.mask_player_heads => return false,
        play_out::ROTATE_HEAD if transcript.hidden_movers.contains(&moved_entity(packet)) => return false,
        play_out::ROTATE_HEAD if transcript.fresh_heads.remove(&moved_entity(packet)) => return false,
        play_out::ROTATE_HEAD if transcript.hatched_heads.contains(&moved_entity(packet)) => return false,
        play_out::REMOVE_ENTITIES if removes_only_lightning(packet, &transcript.spawned) => return false,
        play_out::REMOVE_ENTITIES => masked_remove_entities(packet, reader, &transcript.item_entities),
        play_out::PLAYER_CHAT if transcript.hide_player_chat => return false,
        play_out::PLAYER_CHAT => {
            let (shown, signature) = masked_chat(reader);
            transcript.signatures.extend(signature);
            shown
        }
        _ => hex(packet),
    };
    if let Some(prefix) = [RULE_ENTRY, combat::REMOVED_EFFECT].into_iter().find(|prefix| shown.starts_with(prefix)) {
        let run = transcript
            .packets
            .iter()
            .rposition(|entry| !entry.starts_with(prefix))
            .map_or(0, |index| index + 1);
        let position = run + transcript.packets[run..].partition_point(|entry| *entry < shown);
        transcript.packets.insert(position, shown);
        return true;
    }
    transcript.packets.push(shown);
    true
}

fn mask_data_entry(shown: &str, index: u8) -> String {
    let prefix = format!("{index}=");
    shown
        .split(' ')
        .map(|entry| if entry.starts_with(&prefix) { format!("{prefix}masked") } else { entry.to_owned() })
        .collect::<Vec<_>>()
        .join(" ")
}

fn drop_data_entries(shown: String, indices: &[u8]) -> String {
    if indices.is_empty() {
        return shown;
    }
    let prefixes: Vec<String> = indices.iter().map(|index| format!("{index}=")).collect();
    shown.split(' ').filter(|entry| !prefixes.iter().any(|prefix| entry.starts_with(prefix))).collect::<Vec<_>>().join(" ")
}

fn resolve_teleport(earlier: Option<&Position>, change: &Position) -> Position {
    let flag = |bit: i32| change.relatives & bit != 0;
    let base = |bit: i32, value: fn(&Position) -> f64| earlier.filter(|_| flag(bit)).map_or(0.0, value);
    let turn = |bit: i32, value: fn(&Position) -> f32| earlier.filter(|_| flag(bit)).map_or(0.0, value);
    Position {
        x: base(RELATIVE_X, |position| position.x) + change.x,
        y: base(RELATIVE_Y, |position| position.y) + change.y,
        z: base(RELATIVE_Z, |position| position.z) + change.z,
        yaw: turn(RELATIVE_Y_ROT, |position| position.yaw) + change.yaw,
        pitch: (turn(RELATIVE_X_ROT, |position| position.pitch) + change.pitch).clamp(-MAX_PITCH, MAX_PITCH),
        relatives: 0,
    }
}

fn note_spawned(transcript: &mut Transcript, packet: &[u8]) {
    let mut spawned = Reader::new(packet);
    spawned.varint().expect("packet id");
    let entity = spawned.varint().expect("entity id");
    spawned.bytes(UUID_BYTES).expect("entity uuid");
    let kind = spawned.varint().expect("entity type");
    transcript.spawned.push((entity, kind));
    if transcript.hidden_mover_kinds.contains(&kind) {
        transcript.hidden_movers.push(entity);
    }
    transcript.places.spawned(packet);
}

fn batch_order(transcript: &mut Transcript) -> String {
    let (center_x, center_z) = transcript.center;
    let distance = |&(x, z): &(i32, i32)| {
        let (dx, dz) = (i64::from(x - center_x), i64::from(z - center_z));
        dx * dx + dz * dz
    };
    let mut batch = std::mem::take(&mut transcript.batch);
    let sorted = batch.windows(2).all(|pair| distance(&pair[0]) <= distance(&pair[1]));
    batch.sort_by_key(|position| (distance(position), *position));
    let positions: Vec<String> = batch.iter().map(|(x, z)| format!("{x},{z}")).collect();
    format!("chunk batch nearest first {sorted}: {}", positions.join(" "))
}
