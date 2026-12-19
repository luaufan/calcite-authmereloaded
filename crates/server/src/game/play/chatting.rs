use crate::outbox::Outbox;
use std::sync::Arc;

use calcite_nbt::Tag;
use calcite_protocol::play::{
    self, ChatMessage, ChatSession, FilterMask, InteractRequest, MoveVehicle, PackedSignature, PlayerChat, SignedCommand, UseItemOnRequest, UseItemRequest,
    key_payload,
};
use calcite_protocol::{Component, plain_text};


use super::advancements::Broadcast;
use super::menu::Outgoing;
use super::chat::{compound, text};
use super::chat_session::{Body, ChainProblem, MessageChain, expired, same_key};
use super::last_seen::{LastSeenValidator, SignatureBytes, SignatureCache};
use super::throttler::Throttler;
use super::{HIDDEN_CHAT, PlayListener, accepts_system_chat};
use crate::game::chat::{ChatTypeBinding, PlayerChatMessage, epoch_millis};
use crate::game::filtering::Awaited;
use crate::text_filter::FilteredText;
use crate::game::{Shared, send, translatable};
use crate::log;
use crate::messages::ConnectionId;

const FULL_CHAT: i32 = 0;
const MAX_TRACKED_MESSAGES: usize = 4096;
const SECTION_SIGN: u16 = 167;
const DELETE: u16 = 127;
const SPACE: u16 = 32;
const VALIDATION_EXCEPTION: &str = "net.minecraft.network.chat.LastSeenMessagesValidator$ValidationException";
const PROFILE_KEY_EXCEPTION: &str = "net.minecraft.world.entity.player.ProfilePublicKey$ValidationException";

pub enum Followup {
    Packet(Vec<u8>),
    Chat(PlayerChatMessage),
    Command(String),
    SignedCommand(SignedCommandRequest),
    Suggestions,
    Announce(Vec<Broadcast>),
    Replay(Vec<Outgoing>),
    MountGear(Vec<super::menu::GearChange>),
    UseItemOn { request: UseItemOnRequest, now: u64 },
    UseItem { request: UseItemRequest, now: u64 },
    PickBlock([i32; 3], bool),
    Respawn { now: u64 },
    Attack(i32),
    Interact(InteractRequest),
    MoveVehicle { request: MoveVehicle, now: u64 },
    Paddle([bool; 2]),
    Spectate(i32),
    TeleportToEntity(u128),
    Reel { hook: i32, slot: calcite_items::EquipmentSlot },
    BottleBreath { cloud: i32, used: calcite_items::ItemStack },
    EditCommandCart { entity: i32, command: String, track_output: bool },
    EditStructureBlock(Box<calcite_protocol::play::StructureBlockEdit>),
    TestInstanceAction(Box<calcite_protocol::play::TestInstanceAction>),
    ChangeGameMode(u8),
    ChangeDifficulty(u8),
    LockDifficulty(bool),
    BlockEntityTagQuery { transaction: i32, pos: [i32; 3] },
    EntityTagQuery { transaction: i32, entity: i32 },
    SetGameRules(Vec<(usize, String)>),
    EditBook { slot: usize, pages: Vec<FilteredText>, title: Option<FilteredText> },
    Chained,
    InitializeChat(ChatSession),
    Filter { texts: Vec<String>, awaited: Awaited },
    PickEntity { id: i32, include_data: bool },
    EditJigsaw(Box<calcite_protocol::play::JigsawEdit>),
    GenerateJigsaw(calcite_protocol::play::JigsawGenerate),
    EditTestBlock { pos: [i32; 3], mode: u8, message: String },
    DigStart(super::digging::DigStart),
}

impl Followup {
    pub fn is_server_task(&self) -> bool {
        matches!(self, Followup::Chat(_) | Followup::Command(_) | Followup::SignedCommand(_) | Followup::Suggestions | Followup::EditBook { .. } | Followup::Chained)
    }
}

pub enum Spam {
    Chat,
    Command,
}

pub struct SignedCommandRequest {
    pub command: String,
    pub timestamp: i64,
    pub salt: i64,
    pub arguments: Vec<(String, SignatureBytes)>,
    pub last_seen: Vec<SignatureBytes>,
}

struct Signing {
    session: ChatSession,
    chain: MessageChain,
}

pub struct Chatting {
    connection: ConnectionId,
    next_index: i32,
    chat_spam: Throttler,
    command_spam: Throttler,
    last_seen: LastSeenValidator,
    cache: SignatureCache,
    signing: Option<Signing>,
    shown: Option<ChatSession>,
}

impl Chatting {
    pub fn new(connection: ConnectionId) -> Chatting {
        Chatting {
            connection,
            next_index: 0,
            chat_spam: Throttler::default(),
            command_spam: Throttler::default(),
            last_seen: LastSeenValidator::default(),
            cache: SignatureCache::default(),
            signing: None,
            shown: None,
        }
    }

    pub fn tick(&mut self) {
        self.chat_spam.tick();
        self.command_spam.tick();
    }

    pub fn spam_exceeded(&mut self, spam: Spam, threshold_seconds: i32) -> bool {
        let throttler = match spam {
            Spam::Chat => &mut self.chat_spam,
            Spam::Command => &mut self.command_spam,
        };
        throttler.increment();
        !throttler.under_threshold(threshold_seconds)
    }

    pub fn session(&self) -> Option<&ChatSession> {
        self.shown.as_ref().filter(|session| !expired(session, epoch_millis()))
    }
}

impl PlayListener {
    pub fn chat(
        &mut self,
        message: ChatMessage,
        now: u64,
        commands: &Outbox,
        shared: &Shared,
        followups: &mut Vec<Followup>,
    ) -> Option<Component> {
        let last_seen = match self.chatting.last_seen.apply_update(&message.last_seen) {
            Ok(last_seen) => last_seen,
            Err(problem) => {
                return Some(self.validation_failed("Failed to validate message acknowledgements", &problem));
            }
        };
        if illegal(&message.message) {
            return Some(translatable("multiplayer.disconnect.illegal_characters"));
        }
        if self.information.chat_visibility == HIDDEN_CHAT {
            send(commands, play::system_chat(&red("chat.disabled.options"), false));
            return None;
        }
        self.last_action = now;
        let body = Body {
            content: &message.message,
            timestamp: message.timestamp,
            salt: message.salt,
            last_seen: &last_seen,
        };
        let signature = message.signature.map(|signature| Arc::new(*signature));
        match self.unpack(signature, &body, shared) {
            Ok(unpacked) => followups.push(Followup::Chat(unpacked)),
            Err(problem) => self.report_decode_failure(&problem, commands),
        }
        None
    }

    pub fn chat_command(&mut self, command: String, now: u64, followups: &mut Vec<Followup>) -> Option<Component> {
        if illegal(&command) {
            return Some(translatable("multiplayer.disconnect.illegal_characters"));
        }
        self.last_action = now;
        followups.push(Followup::Command(command));
        None
    }

    pub fn chat_command_signed(
        &mut self,
        command: SignedCommand,
        now: u64,
        followups: &mut Vec<Followup>,
    ) -> Option<Component> {
        let last_seen = match self.chatting.last_seen.apply_update(&command.last_seen) {
            Ok(last_seen) => last_seen,
            Err(problem) => {
                return Some(self.validation_failed("Failed to validate message acknowledgements", &problem));
            }
        };
        if illegal(&command.command) {
            return Some(translatable("multiplayer.disconnect.illegal_characters"));
        }
        self.last_action = now;
        followups.push(Followup::SignedCommand(SignedCommandRequest {
            command: command.command,
            timestamp: command.timestamp,
            salt: command.salt,
            arguments: command
                .arguments
                .into_iter()
                .map(|(name, signature)| (name, Arc::new(*signature)))
                .collect(),
            last_seen,
        }));
        None
    }

    pub fn unpack(
        &mut self,
        signature: Option<SignatureBytes>,
        body: &Body,
        shared: &Shared,
    ) -> Result<PlayerChatMessage, ChainProblem> {
        let now = epoch_millis();
        let Some(signing) = &mut self.chatting.signing else {
            if shared.services.enforces_secure_profile(&shared.properties) {
                return Err(ChainProblem::MissingProfileKey);
            }
            return Ok(PlayerChatMessage::unsigned(self.profile.id, body.content.to_owned()));
        };
        let index = signing
            .chain
            .unpack(&signing.session, signature.as_ref(), body, now)?;
        let message = PlayerChatMessage {
            sender: self.profile.id,
            index,
            signature,
            content: body.content.to_owned(),
            timestamp: body.timestamp,
            salt: body.salt,
            last_seen: body.last_seen.to_vec(),
            unsigned_content: None,
            filter_mask: FilterMask::PassThrough,
        };
        if message.expired(now) {
            log::warn(&format!(
                "Received expired chat: '{}'. Is the client/server system time unsynchronized?",
                message.content
            ));
        }
        Ok(message)
    }

    pub fn show_chat_session(&mut self, session: ChatSession) -> Vec<u8> {
        self.chatting.shown = Some(session);
        play::player_info_initialize_chat(self.profile.id, self.chatting.session())
    }

    pub fn break_chain(&mut self) {
        if let Some(signing) = &mut self.chatting.signing {
            signing.chain.set_broken();
        }
    }

    pub fn report_decode_failure(&self, problem: &ChainProblem, commands: &Outbox) {
        log::warn(&format!(
            "Failed to update secure chat state for {}: '{}'",
            self.profile.name,
            plain_text(&translatable(problem.key()).to_nbt())
        ));
        if accepts_system_chat(&self.information) {
            send(commands, play::system_chat(&red(problem.key()), false));
        }
    }

    pub fn chat_ack(&mut self, offset: i32) -> Option<Component> {
        let problem = self.chatting.last_seen.apply_offset(offset).err()?;
        Some(self.validation_failed("Failed to validate message acknowledgement offset", &problem))
    }

    fn validation_failed(&self, what: &str, problem: &str) -> Component {
        log::error_from(
            &log::network_thread(self.chatting.connection),
            &format!("{what} from {}\n{VALIDATION_EXCEPTION}: {problem}", self.profile.name),
        );
        translatable("multiplayer.disconnect.chat_validation_failed")
    }

    pub fn update_session(
        &mut self,
        session: ChatSession,
        shared: &Shared,
        followups: &mut Vec<Followup>,
    ) -> Option<Component> {
        if let Some(old) = &self.chatting.signing {
            if same_key(&old.session, &session) {
                return None;
            }
            if session.expires_at < old.session.expires_at {
                return Some(translatable("multiplayer.disconnect.expired_public_key"));
            }
        }
        let payload = key_payload(self.profile.id, &session);
        match shared
            .services
            .validate_profile_key(&payload, &session.key_signature)
        {
            None => {
                log::warn(&format!(
                    "Ignoring chat session from {} due to missing Services public key",
                    self.profile.name
                ));
                None
            }
            Some(false) => {
                let reason = translatable("multiplayer.disconnect.invalid_public_key_signature");
                log::error(&format!(
                    "Failed to validate profile key\n{PROFILE_KEY_EXCEPTION}: {}",
                    reason.plain_text()
                ));
                Some(reason)
            }
            Some(true) => {
                self.chatting.signing = Some(Signing {
                    chain: MessageChain::new(self.profile.id, session.session_id),
                    session: session.clone(),
                });
                followups.push(Followup::InitializeChat(session));
                None
            }
        }
    }

    pub fn receive_chat(
        &mut self,
        chat: &PlayerChatMessage,
        binding: &ChatTypeBinding,
        filtered: bool,
        commands: &Outbox,
    ) -> Option<Component> {
        if self.information.chat_visibility != FULL_CHAT {
            return None;
        }
        if chat.is_system() {
            send(commands, play::disguised_chat(&chat.decorated_content(), &binding.packet()));
            return None;
        }
        let filter_mask = if filtered { &chat.filter_mask } else { &FilterMask::PassThrough };
        if filter_mask.is_fully_filtered() {
            return None;
        }
        let packed: Vec<PackedSignature> = chat
            .last_seen
            .iter()
            .map(|signature| match self.chatting.cache.pack(signature) {
                Some(id) => PackedSignature::Cached(id),
                None => PackedSignature::Full(signature),
            })
            .collect();
        let packet = play::player_chat(&PlayerChat {
            global_index: self.chatting.next_index,
            sender: chat.sender,
            index: chat.index,
            signature: chat.signature.as_deref(),
            content: &chat.content,
            timestamp: chat.timestamp,
            salt: chat.salt,
            last_seen: &packed,
            unsigned_content: chat.unsigned_content.as_ref(),
            filter_mask,
            chat_type: &binding.packet(),
        })
        .expect("chat and message arguments share the length limit");
        self.chatting.next_index += 1;
        send(commands, packet);
        let signature = chat.signature.as_ref()?;
        self.chatting.cache.push(&chat.last_seen, signature);
        self.chatting.last_seen.add_pending(signature);
        (self.chatting.last_seen.tracked_count() > MAX_TRACKED_MESSAGES)
            .then(|| translatable("multiplayer.disconnect.too_many_pending_chats"))
    }
}

fn red(key: &str) -> Tag {
    compound(vec![("translate", text(key)), ("color", text("red"))])
}

fn illegal(message: &str) -> bool {
    message
        .encode_utf16()
        .any(|unit| unit == SECTION_SIGN || unit < SPACE || unit == DELETE)
}
