mod advancements;
mod blocks;
mod border;
mod boss_events;
mod chat;
mod combat;
mod clicks;
mod container;
mod debug;
mod entities;
mod entity;
mod explosion;
mod game_master;
mod input;
mod interaction;
mod join;
mod maps;
mod particles;
mod recipes;
mod requests;
mod scoreboard;
mod signing;
mod sound;
mod tags;
mod spawn;
mod statistics;
mod suggestions;
mod teams;
mod test_instances;
mod title;
mod tracking;

use calcite_data::packets::play::{clientbound, serverbound};

use crate::component::Component;
use crate::configuration::{ClientInformation, read_click_payload, read_client_information, read_resource_pack};
use crate::custom_payload::{self, Payload};
use crate::cookie;
use crate::inbound::{self, PacketError, Table};
use crate::reader::{DecodeError, MAX_STRING};
use crate::writer::{EncodeError, PacketWriter};
use chat::{read_chat, read_session, read_signed_command};
use combat::read_client_command;
use clicks::{read_bundle_item_selected, read_container_click, read_creative_slot, read_optional_id, read_place_recipe, read_player_action};
use input::{read_abilities, read_command, read_input, read_move, read_move_vehicle};
use game_master::{read_jigsaw_generate, read_set_command_block, read_set_command_minecart, read_set_jigsaw_block, read_set_structure_block, read_set_test_block};
use interaction::{read_attack, read_interact, read_pick_item_from_block, read_sign_update, read_use_item, read_use_item_on};
use requests::{read_block_entity_tag_query, read_change_difficulty, read_entity_tag_query, read_recipe_book_settings, read_seen_advancements, read_set_game_rule, read_edit_book};
use suggestions::read_command_suggestion;

pub use advancements::*;
pub use blocks::*;
pub use border::*;
pub use boss_events::*;
pub use chat::*;
pub use combat::*;
pub use clicks::*;
pub use container::*;
pub use debug::*;
pub use entities::*;
pub use entity::*;
pub use explosion::*;
pub use game_master::*;
pub use input::*;
pub use interaction::*;
pub use join::*;
pub use maps::*;
pub use particles::*;
pub use recipes::*;
pub use requests::{select_advancements_tab, tag_query};
pub use scoreboard::*;
pub use statistics::*;
pub use signing::*;
pub use sound::*;
pub use tags::*;
pub use spawn::*;
pub use suggestions::*;
pub use teams::*;
pub use test_instances::*;
pub use title::*;
pub use tracking::*;

const TABLE: Table = Table {
    state: "play",
    packets: &serverbound::BY_ID,
};

#[derive(Debug, Clone, PartialEq)]
pub enum Serverbound {
    AcceptTeleportation {
        id: i32,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
    },
    ChunkBatchReceived(f32),
    MovePlayer(MovePlayer),
    MoveVehicle(MoveVehicle),
    PaddleBoat {
        left: bool,
        right: bool,
    },
    SpectatorAction(Option<i32>),
    TeleportToEntity(u128),
    ClientTickEnd,
    PlayerLoaded,
    KeepAlive(i64),
    ClientInformation(ClientInformation),
    PlayerInput {
        shift: bool,
        flags: u8,
    },
    PlayerCommand(PlayerAction, i32),
    SetCarriedItem(i16),
    PlayerAbilities {
        flying: bool,
    },
    Chat(ChatMessage),
    ChatAck(i32),
    ChatCommand(String),
    ChatCommandSigned(SignedCommand),
    ChatSessionUpdate(ChatSession),
    CommandSuggestion {
        id: i32,
        command: String,
    },
    UnreadCommandSuggestion,
    Punch,
    ClientCommand(i32),
    ContainerClick(Box<ContainerClick>),
    ContainerClose(i32),
    ContainerButtonClick {
        container: i32,
        button: i32,
    },
    RenameItem(String),
    SelectTrade(i32),
    SetBeacon {
        primary: Option<i32>,
        secondary: Option<i32>,
    },
    ContainerSlotStateChanged {
        slot: i32,
        container: i32,
        enabled: bool,
    },
    SetCreativeModeSlot {
        slot: i16,
        item: Vec<u8>,
    },
    PlaceRecipe {
        container: i32,
        display: i32,
        use_max_items: bool,
    },
    Action(ActionRequest),
    UseItemOn(UseItemOnRequest),
    UseItem(UseItemRequest),
    PickItemFromBlock {
        pos: [i32; 3],
        include_data: bool,
    },
    Attack(i32),
    Interact(InteractRequest),
    SignUpdate {
        pos: [i32; 3],
        lines: Vec<String>,
        slot: i32,
    },
    BundleItemSelected {
        slot: i32,
        selected: i32,
    },
    SetCommandBlock(CommandBlockEdit),
    SetCommandMinecart {
        entity: i32,
        command: String,
        track_output: bool,
    },
    SetStructureBlock(Box<StructureBlockEdit>),
    TestInstanceBlockAction(Box<TestInstanceAction>),
    ChangeGameMode(u8),
    ChangeDifficulty(u8),
    LockDifficulty(bool),
    RecipeBookSettings {
        book: u8,
        open: bool,
        filtering: bool,
    },
    RecipeSeen(u32),
    SeenAdvancements(Option<String>),
    BlockEntityTagQuery {
        transaction: i32,
        pos: [i32; 3],
    },
    EntityTagQuery {
        transaction: i32,
        entity: i32,
    },
    SetGameRule(Vec<(usize, String)>),
    EditBook {
        slot: i32,
        pages: Vec<String>,
        title: Option<String>,
    },
    PickItemFromEntity {
        id: i32,
        include_data: bool,
    },
    ConfigurationAcknowledged,
    SetJigsawBlock(Box<JigsawEdit>),
    JigsawGenerate(JigsawGenerate),
    SetTestBlock {
        pos: [i32; 3],
        mode: u8,
        message: String,
    },
    DebugSubscriptionRequest(Vec<i32>),
    PingRequest(i64),
    CookieResponse,
    ResourcePack {
        id: u128,
        action: i32,
    },
    CustomPayload(Payload),
    Ignored,
}

const GAME_MODE_COUNT: u8 = 4;

impl Serverbound {
    pub fn decode(body: &[u8]) -> Result<Serverbound, PacketError> {
        inbound::decode(body, &TABLE, |id, reader| match id {
            serverbound::ACCEPT_TELEPORTATION => Ok(Serverbound::AcceptTeleportation {
                id: reader.varint()?,
                x: reader.f64()?,
                y: reader.f64()?,
                z: reader.f64()?,
                yaw: reader.f32()?,
                pitch: reader.f32()?,
            }),
            serverbound::CHUNK_BATCH_RECEIVED => Ok(Serverbound::ChunkBatchReceived(reader.f32()?)),
            serverbound::MOVE_PLAYER_POS => read_move(reader, true, false),
            serverbound::MOVE_PLAYER_POS_ROT => read_move(reader, true, true),
            serverbound::MOVE_PLAYER_ROT => read_move(reader, false, true),
            serverbound::MOVE_PLAYER_STATUS_ONLY => read_move(reader, false, false),
            serverbound::MOVE_VEHICLE => read_move_vehicle(reader),
            serverbound::PADDLE_BOAT => Ok(Serverbound::PaddleBoat { left: reader.bool()?, right: reader.bool()? }),
            serverbound::SPECTATOR_ACTION => {
                let raw = reader.varint()?;
                Ok(Serverbound::SpectatorAction((raw != 0).then(|| raw.wrapping_sub(1))))
            }
            serverbound::TELEPORT_TO_ENTITY => Ok(Serverbound::TeleportToEntity(reader.uuid()?)),
            serverbound::CLIENT_TICK_END => Ok(Serverbound::ClientTickEnd),
            serverbound::PLAYER_LOADED => Ok(Serverbound::PlayerLoaded),
            serverbound::KEEP_ALIVE => Ok(Serverbound::KeepAlive(reader.i64()?)),
            serverbound::CLIENT_INFORMATION => Ok(Serverbound::ClientInformation(
                read_client_information(reader)?,
            )),
            serverbound::PLAYER_INPUT => read_input(reader),
            serverbound::PLAYER_COMMAND => read_command(reader),
            serverbound::SET_CARRIED_ITEM => Ok(Serverbound::SetCarriedItem(reader.u16()? as i16)),
            serverbound::PLAYER_ABILITIES => read_abilities(reader),
            serverbound::CHAT => read_chat(reader),
            serverbound::CHAT_ACK => Ok(Serverbound::ChatAck(reader.varint()?)),
            serverbound::CHAT_COMMAND => Ok(Serverbound::ChatCommand(reader.utf(MAX_STRING)?)),
            serverbound::CHAT_COMMAND_SIGNED => read_signed_command(reader),
            serverbound::CHAT_SESSION_UPDATE => read_session(reader),
            serverbound::COMMAND_SUGGESTION => read_command_suggestion(reader),
            serverbound::PUNCH => Ok(Serverbound::Punch),
            serverbound::CLIENT_COMMAND => read_client_command(reader),
            serverbound::CONTAINER_CLICK => read_container_click(reader),
            serverbound::CONTAINER_CLOSE => Ok(Serverbound::ContainerClose(reader.varint()?)),
            serverbound::CONTAINER_BUTTON_CLICK => Ok(Serverbound::ContainerButtonClick {
                container: reader.varint()?,
                button: reader.varint()?,
            }),
            serverbound::RENAME_ITEM => Ok(Serverbound::RenameItem(reader.utf(MAX_STRING)?)),
            serverbound::SELECT_TRADE => Ok(Serverbound::SelectTrade(reader.varint()?)),
            serverbound::SET_BEACON => Ok(Serverbound::SetBeacon {
                primary: read_optional_id(reader)?,
                secondary: read_optional_id(reader)?,
            }),
            serverbound::CONTAINER_SLOT_STATE_CHANGED => Ok(Serverbound::ContainerSlotStateChanged {
                slot: reader.varint()?,
                container: reader.varint()?,
                enabled: reader.bool()?,
            }),
            serverbound::SET_CREATIVE_MODE_SLOT => read_creative_slot(reader),
            serverbound::PLACE_RECIPE => read_place_recipe(reader),
            serverbound::PLAYER_ACTION => read_player_action(reader),
            serverbound::USE_ITEM_ON => read_use_item_on(reader),
            serverbound::USE_ITEM => read_use_item(reader),
            serverbound::PICK_ITEM_FROM_BLOCK => read_pick_item_from_block(reader),
            serverbound::ATTACK => read_attack(reader),
            serverbound::INTERACT => read_interact(reader),
            serverbound::SIGN_UPDATE => read_sign_update(reader),
            serverbound::BUNDLE_ITEM_SELECTED => read_bundle_item_selected(reader),
            serverbound::SET_COMMAND_BLOCK => read_set_command_block(reader),
            serverbound::SET_COMMAND_MINECART => read_set_command_minecart(reader),
            serverbound::SET_STRUCTURE_BLOCK => read_set_structure_block(reader),
            serverbound::TEST_INSTANCE_BLOCK_ACTION => test_instances::read_test_instance_block_action(reader),
            serverbound::CHANGE_GAME_MODE => {
                let id = reader.varint()?;
                Ok(Serverbound::ChangeGameMode(u8::try_from(id).ok().filter(|&mode| mode < GAME_MODE_COUNT).unwrap_or(0)))
            }
            serverbound::CHANGE_DIFFICULTY => read_change_difficulty(reader),
            serverbound::LOCK_DIFFICULTY => Ok(Serverbound::LockDifficulty(reader.bool()?)),
            serverbound::RECIPE_BOOK_CHANGE_SETTINGS => read_recipe_book_settings(reader),
            serverbound::RECIPE_BOOK_SEEN_RECIPE => Ok(Serverbound::RecipeSeen(reader.varint()? as u32)),
            serverbound::SEEN_ADVANCEMENTS => read_seen_advancements(reader),
            serverbound::BLOCK_ENTITY_TAG_QUERY => read_block_entity_tag_query(reader),
            serverbound::ENTITY_TAG_QUERY => read_entity_tag_query(reader),
            serverbound::SET_GAME_RULE => read_set_game_rule(reader),
            serverbound::EDIT_BOOK => read_edit_book(reader),
            serverbound::CONFIGURATION_ACKNOWLEDGED => Ok(Serverbound::ConfigurationAcknowledged),
            serverbound::SET_JIGSAW_BLOCK => read_set_jigsaw_block(reader),
            serverbound::JIGSAW_GENERATE => read_jigsaw_generate(reader),
            serverbound::SET_TEST_BLOCK => read_set_test_block(reader),
            serverbound::DEBUG_SUBSCRIPTION_REQUEST => debug::read_debug_subscription_request(reader),
            serverbound::PICK_ITEM_FROM_ENTITY => Ok(Serverbound::PickItemFromEntity { id: reader.varint()?, include_data: reader.bool()? }),
            serverbound::PING_REQUEST => Ok(Serverbound::PingRequest(reader.i64()?)),
            serverbound::COOKIE_RESPONSE => {
                cookie::read_response(reader)?;
                Ok(Serverbound::CookieResponse)
            }
            serverbound::RESOURCE_PACK => {
                let (id, action) = read_resource_pack(reader)?;
                Ok(Serverbound::ResourcePack { id, action })
            }
            serverbound::CUSTOM_PAYLOAD => Ok(Serverbound::CustomPayload(custom_payload::read(reader)?)),
            serverbound::PONG => {
                reader.i32()?;
                Ok(Serverbound::Ignored)
            }
            serverbound::CUSTOM_CLICK_ACTION => {
                reader.identifier()?;
                read_click_payload(reader)?;
                Ok(Serverbound::Ignored)
            }
            _ => Err(DecodeError::UnknownPacket(id)),
        })
    }
}

pub fn pong_response(time: i64) -> Vec<u8> {
    PacketWriter::new(clientbound::PONG_RESPONSE).i64(time).finish()
}

pub fn keep_alive(id: i64) -> Vec<u8> {
    PacketWriter::new(clientbound::KEEP_ALIVE).i64(id).finish()
}

pub fn keep_alive_reply(id: i64) -> Vec<u8> {
    PacketWriter::new(serverbound::KEEP_ALIVE).i64(id).finish()
}

pub fn disconnect(reason: &Component) -> Vec<u8> {
    PacketWriter::new(clientbound::DISCONNECT)
        .nbt(&reason.to_nbt())
        .finish()
}

pub fn system_chat(content: &calcite_nbt::Tag, overlay: bool) -> Vec<u8> {
    checked_system_chat(content, overlay).expect("constant messages hold no string over 65,535 bytes")
}

pub fn checked_system_chat(content: &calcite_nbt::Tag, overlay: bool) -> Result<Vec<u8>, EncodeError> {
    Ok(PacketWriter::new(clientbound::SYSTEM_CHAT)
        .checked_nbt(content)?
        .bool(overlay)
        .finish())
}

pub fn low_disk_space_warning() -> Vec<u8> {
    PacketWriter::new(clientbound::LOW_DISK_SPACE_WARNING).finish()
}

pub fn chunk_batch_start() -> Vec<u8> {
    PacketWriter::new(clientbound::CHUNK_BATCH_START).finish()
}

pub fn chunk_batch_finished(count: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::CHUNK_BATCH_FINISHED)
        .varint(count)
        .finish()
}

pub fn chunk_batch_received(rate: f32) -> Vec<u8> {
    PacketWriter::new(serverbound::CHUNK_BATCH_RECEIVED)
        .f32(rate)
        .finish()
}

pub fn set_chunk_cache_radius(radius: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::SET_CHUNK_CACHE_RADIUS).varint(radius).finish()
}

pub fn set_simulation_distance(distance: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::SET_SIMULATION_DISTANCE).varint(distance).finish()
}

pub fn set_chunk_cache_center(x: i32, z: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::SET_CHUNK_CACHE_CENTER)
        .varint(x)
        .varint(z)
        .finish()
}

pub fn set_time(game_time: i64, clocks: &[ClockUpdate]) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::SET_TIME);
    packet.i64(game_time).varint(clocks.len() as i32);
    for clock in clocks {
        packet
            .varint(clock.id)
            .varlong(clock.total_ticks)
            .f32(clock.partial_tick)
            .f32(clock.rate);
    }
    packet.finish()
}

pub struct ClockUpdate {
    pub id: i32,
    pub total_ticks: i64,
    pub partial_tick: f32,
    pub rate: f32,
}

pub fn forget_level_chunk(x: i32, z: i32) -> Vec<u8> {
    let packed = (i64::from(x) & 0xffff_ffff) | (i64::from(z) << 32);
    PacketWriter::new(clientbound::FORGET_LEVEL_CHUNK)
        .i64(packed)
        .finish()
}

pub fn accept_teleportation(id: i32, position: &Position) -> Vec<u8> {
    PacketWriter::new(serverbound::ACCEPT_TELEPORTATION)
        .varint(id)
        .f64(position.x)
        .f64(position.y)
        .f64(position.z)
        .f32(position.yaw)
        .f32(position.pitch)
        .finish()
}

pub fn block_update(position: i64, state: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::BLOCK_UPDATE)
        .i64(position)
        .varint(state)
        .finish()
}

pub fn add_transient_block(position: i64, state: i32) -> Vec<u8> {
    PacketWriter::new(clientbound::ADD_TRANSIENT_BLOCK)
        .i64(position)
        .varint(state)
        .finish()
}

pub fn transfer(host: &str, port: i32) -> Result<Vec<u8>, EncodeError> {
    const NO_PROPERTIES: i32 = 0;
    Ok(PacketWriter::new(clientbound::TRANSFER).utf(host, MAX_STRING)?.varint(port).varint(NO_PROPERTIES).finish())
}

pub fn player_loaded() -> Vec<u8> {
    PacketWriter::new(serverbound::PLAYER_LOADED).finish()
}
