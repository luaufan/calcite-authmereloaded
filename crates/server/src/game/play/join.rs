use crate::outbox::Outbox;
use std::net::SocketAddr;

use calcite_data::attribute_ids::{MAX_HEALTH, MOVEMENT_SPEED};
use calcite_data::game_rule_ids::{
    IMMEDIATE_RESPAWN, LIMITED_CRAFTING, REDUCED_DEBUG_INFO, SPECTATORS_GENERATE_CHUNKS,
};
use calcite_data::recipes;
use calcite_java::uuid::uuid_to_string;
use calcite_java::double_to_string;
use calcite_nbt::Tag;
use calcite_protocol::{Component, Property, plain_text};
use calcite_protocol::play::{self, Login, PlayerEntry, Position};
use calcite_world::{Spawn, load_advancements};


use super::advancements::{Broadcast, InventoryContents, PlayerAdvancements};
use super::relative::Relatives;
use super::scores::Recorded;
use crate::game::boss_bars::{BossBars, Viewer};
use crate::game::scoreboard::Scoreboard;
use super::attributes::Attributes;
use super::body::Body;
use super::chunks::{ChunkView, view_distance};
use super::level_info::{common_spawn_info, send_level_info, send_spawn_packet};
use super::entity_data::EntityData;
use super::equipment::Equipment;
use super::food::Food;
use super::inventory::Inventory;
use super::menu::Menus;
use super::movement::Movement;
use super::permissions::send_permission_level;
use super::recipe_book::RecipeBook;
use super::save::Carried;
use super::stats::Stats;
use super::timers::Timers;
use super::vitals::{Abilities, Vitals};
use super::chat::joined_message;
use super::combat::Combat;
use super::chatting::Chatting;
use super::suggestions::SuggestionRequests;
use super::sight::Sight;
use super::swing::Swinging;
use super::{PlayListener, SPECTATOR};
use crate::game::configuration::Joining;
use crate::game::keep_alive::KeepAlive;
use crate::world::chunk_map::PlayerId;
use crate::game::{Shared, send};
use crate::log;
use crate::messages::ConnectionId;

const FIRST_TELEPORT: i32 = 1;
const GAME_TYPES: i32 = 4;

pub struct Placed {
    pub player: PlayListener,
    pub own_info: Vec<u8>,
    pub joined: Tag,
}

pub struct Present<'a> {
    pub others: &'a [PlayerEntry<'a>],
    pub scoreboard: &'a Scoreboard,
}

pub struct Newcomer {
    pub connection: ConnectionId,
    pub address: SocketAddr,
    pub entity_id: i32,
    pub transferred: bool,
    pub authenticated: bool,
    pub skin: Option<Vec<Property>>,
}

pub fn place_new_player(
    joining: Joining,
    newcomer: Newcomer,
    present: Present,
    now: u64,
    commands: &Outbox,
    shared: &mut Shared,
) -> Placed {
    let Joining {
        profile,
        spawn,
        information,
        latency,
        debug,
    } = joining;
    let Newcomer { connection, address, entity_id, transferred, authenticated, skin } = newcomer;
    let uuid = uuid_to_string(profile.id);
    let mut stats = Stats::load(&shared.world.dir, &uuid, &profile.name);
    let advancements = match load_advancements(&shared.world.dir, &uuid) {
        Ok(file) => PlayerAdvancements::load(file),
        Err(error) => {
            log::error(&error.to_string());
            PlayerAdvancements::load(None)
        }
    };
    let old_name = shared.user_cache.remember(&profile);
    let [x, y, z] = spawn.position;
    log::info(&format!(
        "{}[{}] logged in with entity id {entity_id} at ({}, {}, {})",
        profile.name,
        log::loggable_address(address, shared.properties.log_ips),
        double_to_string(x),
        double_to_string(y),
        double_to_string(z)
    ));
    let properties = &shared.properties;
    let world = &shared.world;
    let saved_game_type = spawn
        .saved
        .as_ref()
        .and_then(|saved| saved.game_type)
        .map(|id| {
            if (0..GAME_TYPES).contains(&id) {
                id as u8
            } else {
                0
            }
        });
    let default_game_mode = shared.settings.default_game_mode;
    let game_mode = if properties.force_game_mode {
        default_game_mode
    } else {
        saved_game_type.unwrap_or(default_game_mode)
    };
    let previous_game_mode = spawn
        .saved
        .as_ref()
        .and_then(|saved| saved.previous_game_type)
        .map(|id| if (0..GAME_TYPES).contains(&id) { id } else { 0 });
    let mut random = player_random(entity_id);
    let mut carried = Carried::load(spawn.saved.as_ref(), previous_game_mode, &mut random);
    let effects = PlayListener::take_saved_effects(carried.kept_mut());
    let combat = Combat::load(spawn.saved.as_ref(), carried.kept_mut());
    let levels: Vec<&str> = world
        .levels
        .iter()
        .map(|level| level.name.as_str())
        .collect();
    let login = Login {
        entity_id,
        hardcore: world.data.hardcore,
        levels: &levels,
        max_players: properties.max_players,
        view_distance: properties.view_distance,
        simulation_distance: properties.simulation_distance,
        reduced_debug_info: world.rules.boolean(REDUCED_DEBUG_INFO),
        show_death_screen: !world.rules.boolean(IMMEDIATE_RESPAWN),
        limited_crafting: world.rules.boolean(LIMITED_CRAFTING),
        spawn: common_spawn_info(world, spawn.level, (game_mode, previous_game_mode), combat.last_death.as_ref(), 0),
        online_mode: properties.online_mode,
        enforces_secure_chat: shared.services.enforces_secure_profile(properties),
    };
    send_spawn_packet(commands, play::login(&login), "login");
    send(
        commands,
        play::change_difficulty(shared.difficulty(), world.data.difficulty_locked),
    );
    let play_settings = &shared.settings.play;
    let saved = spawn.saved.as_ref();
    let mut attributes = Attributes::load(saved.map_or(&[], |saved| saved.attributes.as_slice()));
    let abilities = Abilities::load(
        saved.and_then(|saved| saved.abilities.as_ref()),
        game_mode,
        play_settings,
    );
    if saved.is_some() {
        attributes.set_base(MOVEMENT_SPEED, f64::from(abilities.walking_speed));
    }
    let mut entity_data = EntityData::default();
    entity_data.set_client_options(&information);
    if let Some(saved) = saved {
        entity_data.load_entity_flags(saved);
    }
    let vitals = Vitals::load(saved, attributes.value(MAX_HEALTH) as f32, &mut entity_data);
    let food = Food::load(saved, play_settings);
    let timers = Timers::load(saved, &mut entity_data);
    let inventory = Inventory::load(saved);
    send(commands, abilities.packet());
    send(commands, play::set_held_slot(inventory.selected_slot()));
    send(commands, play::update_recipes(&recipes().update_recipes));
    send_permission_level(commands, entity_id, shared.players.op_level(profile.id));
    stats.mark_all_dirty();
    let recipe_book = RecipeBook::load(
        spawn
            .saved
            .as_ref()
            .and_then(|saved| saved.recipe_book.as_ref()),
    );
    for packet in recipe_book.initial_packets() {
        send(commands, packet);
    }
    for packet in present.scoreboard.join_packets() {
        send(commands, packet);
    }
    let joined = joined_message(&profile, old_name.as_deref(), present.scoreboard.team_of(&profile.name));
    log::info(&format!("System chat: {}", plain_text(&joined)));
    send(
        commands,
        play::player_position(
            FIRST_TELEPORT,
            &Position {
                x,
                y,
                z,
                yaw: spawn.yaw,
                pitch: spawn.pitch,
                relatives: Relatives::NONE.bits(),
            },
        ),
    );
    if !transferred {
        send(
            commands,
            play::server_data(
                &Component::Text(properties.motd.clone()),
                shared.favicon.as_deref(),
            ),
        );
    }
    send(
        commands,
        play::player_info_add(present.others).expect("player names are short"),
    );
    let own_entry = PlayerEntry {
        id: profile.id,
        name: &profile.name,
        properties: skin.as_deref().unwrap_or(&profile.properties),
        chat_session: None,
        game_type: i32::from(game_mode),
        latency,
        skin_parts: information.model_customisation,
    };
    let own_info = play::player_info_add(&[own_entry]).expect("player names are short");
    send(commands, own_info.clone());
    send_level_info(commands, shared, spawn.level);
    let distance = view_distance(information.view_distance, properties.view_distance);
    let mut chunks = ChunkView::new(&shared.settings.play);
    let center = chunk_of(spawn.position);
    let ignored = game_mode == SPECTATOR && !shared.world.rules.boolean(SPECTATORS_GENERATE_CHUNKS);
    let chunk_map = &mut shared.world.levels[spawn.level].chunk_map;
    chunk_map.add_player(entity_id as PlayerId, center, ignored);
    chunks.update(&shared.world, spawn.level, (center, distance), true, commands);
    let menus = Menus::new(&inventory, &shared.world.levels[spawn.level]);
    let mut body = Body::load(spawn.position, [spawn.yaw, spawn.pitch], spawn.saved.as_ref());
    body.delta = [0.0; 3];
    let listener = PlayListener {
        pulse: 0,
        inside_outcomes: Vec::new(),
        levitation_start: None,
        falls: super::falls::Falls::default(),
        profile,
        login: crate::game::auth::LoginState::new(authenticated || !shared.properties.auth_enabled),
        skin,
        entity_id,
        level: spawn.level,
        game_mode,
        information,
        keep_alive: KeepAlive::new(now, latency),
        movement: Movement::new(body, FIRST_TELEPORT),
        last_action: now,
        packet_failed: false,
        debug,
        last_input: 0,
        store_facts: super::StoreFacts::default(),
        chunks,
        recipe_book,
        advancements,
        dimension_scale: attributes.scale(),
        attributes,
        abilities,
        entity_data,
        vitals,
        inventory,
        menus,
        random,
        equipment: Equipment::new(),
        sight: Sight::default(),
        food,
        stats,
        recorded: Recorded::default(),
        timers,
        carried,
        chatting: Chatting::new(connection),
        suggestions: SuggestionRequests::default(),
        debug_subscriptions: Vec::new(),
        swinging: Swinging::default(),
        attacking: Default::default(),
        effects,
        combat,
        interaction: Default::default(),
        demo: shared.settings.demo.then(Default::default),
        item_use: Default::default(),
        fishing: None,
        located: Default::default(),
        extra_fall_particles: false,
        life: 0,
        camera: None,
        vehicle: None,
        vehicle_watch: Default::default(),
        vehicle_reset_at: 0,
        portaling: Default::default(),
    };
    Placed {
        player: listener,
        own_info,
        joined,
    }
}

impl PlayListener {
    pub fn finish_placing(
        &mut self,
        commands: &Outbox,
        shared: &Shared,
        board: &Scoreboard,
        boss_bars: &mut BossBars,
        connection: ConnectionId,
    ) -> Vec<Broadcast> {
        let mut bars = Vec::new();
        let viewer = Viewer {
            connection,
            uuid: self.profile.id,
        };
        boss_bars.player_joined(viewer, &mut bars);
        for (_, packet) in bars {
            send(commands, packet);
        }
        for packet in self.active_effect_packets() {
            send(commands, packet);
        }
        send(commands, self.carried.post_effects_packet());
        let mut announcements = Vec::new();
        let stacks = self.inventory.container_stacks();
        let inventory = InventoryContents { stacks: &stacks, size: self.inventory.container_size() };
        let changed = self.menus.inventory_items();
        let (advancements, mut rewards) = self.rewards(commands, shared, board, &mut announcements);
        for stack in &changed {
            advancements.inventory_changed(&inventory, stack, &mut rewards);
        }
        send(commands, self.inventory_content_packet(shared));
        announcements
    }
}

pub fn spawn_position(spawn: &Spawn) -> Vec<u8> {
    play::set_default_spawn_position(
        &spawn.dimension,
        pack_block_position(spawn.x, spawn.y, spawn.z),
        spawn.yaw,
        spawn.pitch,
    )
    .expect("dimension names fit a packet")
}

pub fn pack_block_position(x: i32, y: i32, z: i32) -> i64 {
    ((i64::from(x) & 0x3ff_ffff) << 38)
        | ((i64::from(z) & 0x3ff_ffff) << 12)
        | (i64::from(y) & 0xfff)
}

pub fn chunk_of(position: [f64; 3]) -> (i32, i32) {
    (
        (position[0].floor() as i32) >> 4,
        (position[2].floor() as i32) >> 4,
    )
}

fn player_random(entity_id: i32) -> calcite_random::LegacyRandom {
    let mut random = calcite_random::LegacyRandom::new(calcite_random::unique_seed());
    calcite_random::seed_entity(&mut random, entity_id);
    calcite_random::RandomSource::next_float(&mut random);
    random
}
