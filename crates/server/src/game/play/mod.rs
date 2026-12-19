mod advancements;
mod adventure;
mod demo;
mod advancing;
mod armor_wear;
mod shelf_use;
mod command_block_screen;
mod lifting;
mod vault_use;
mod block_triggers;
mod afflictions;
mod attack;
mod attribute_instance;
pub mod attributes;
mod anchor;
mod blasted;
mod falls;
mod bonemeal;
mod block_item;
mod block_use;
mod blocking;
mod held_sound;
mod breath;
mod camera;
pub mod body;
pub(in crate::game) mod breaking;
mod buckets;
mod mob_buckets;
mod chat;
mod chat_session;
mod chatting;
mod chest_vehicles;
mod chunks;
mod client_command;
mod collision;
mod combat;
mod combat_tracker;
mod containers;
mod damage;
mod death;
mod death_loot;
mod dimension;
mod effects;
mod enchanted_disk;
mod enchanted_location;
mod digging;
mod entity_data;
mod experience;
mod falling;
mod fall_on;
pub mod equipment;
mod food;
mod game_mode;
mod hazards;
mod inside;
mod igniting;
mod interaction;
mod inventory;
pub(in crate::game) mod item_use;
pub use item_use::{EntityRoom, UseAround};
mod items;
mod item_use_on;
mod join;
mod last_seen;
mod hanging;
mod leash_bind;
mod lectern;
mod level_info;
mod lunging;
mod locks;
mod kept_keys;
mod locator;
mod look;
mod inventory_tick;
mod maps;
mod mending;
mod mob_use;
mod omens;
pub(in crate::game) mod packet_report;
mod menu;
mod mining;
mod movement;
mod permissions;
mod pickup;
mod player_facts;
mod store_facts;
mod placing;
mod lodestone;
mod pouring;
mod debug_stick;
mod pose;
mod projectile_strikes;
mod protection;
mod portal;
mod recipe_book;
mod recipes;
mod reload;
mod relative;
mod respawn;
mod riding;
mod save;
mod shoulders;
mod post_effects;
pub use save::Attached;
mod scores;
mod selection;
mod shearing;
mod sleeping;
mod sight;
mod spawn_egg;
mod signs;
mod slots;
mod smash;
mod stat_counter;
mod stats;
mod struck;
mod steering;
mod suggestions;
mod swimming;
mod gliding;
mod synced;
mod swing;
mod teleport;
mod throttler;
mod tick;
pub use tick::Stage;
mod totem;
pub(in crate::game) mod vibrations;
mod warden;
mod timers;
mod transforming;
mod use_item;
mod used_on_block;
mod situated;
mod vitals;
mod waxing;
mod wear;

pub use advancements::{Broadcast, Hooked, Hurt, KillingBlow, PendingReward, PlayerAdvancements, advancement_name};
pub(in crate::game) use damage::player_pulse;
pub use breaking::{BlockDrop, item_name};
pub use transforming::{InteractDrop, chest_partner, optional_state, particle_event};
pub use advancing::Granting;
pub use combat::{Aim, Arena, Attackers, Culprit, DamageSource, Tamer, WORN_SLOTS};
pub use gliding::can_glide_using;
pub use enchanted_disk::{disk_positions, disk_reach, place_disk};
pub use enchanted_location::{Applied, Located, LootCheck, Stance, enchanted_particles, loaded_block, location_holds, modifier_id};
pub use enchanted_location::Grounds;
pub use damage::{catalyst_blow, catalyst_killer, living_killer, stat_amount};
pub use combat_tracker::{CombatTracker, Fall, FallLocation, Victim, localized_death_message};
pub use death::{Kill, team_color};
pub use dimension::{Arrival, Transition};
pub use crate::game::portal_process::PortalUse;
pub use maps::{MapCarrier, static_decorations};
pub use falling::{FORCED_PARTICLE_RANGE, PARTICLE_RANGE};
pub use effects::{Added, EffectInstance, Effects, INFINITE, effect_id};
pub use protection::after_protection;
pub use sight::Hearers;
pub use join::{chunk_of, pack_block_position, spawn_position};
pub use death_loot::DeathOrbs;
pub use locator::{LocatorIcon, read_locator_icon, write_locator_icon};
pub use look::look_rotation;
pub use adventure::predicates_allow;
pub use lunging::{IMPULSE_GRACE, look_transform};
pub use mob_use::MobUse;
pub use relative::Relatives;
pub use respawn::Rebirth;
pub use riding::Boarding;
pub use chest_vehicles::ChestVehicle;
pub use sight::{DirtyData, Emblem, Leaver, Live, Signal, Watcher, WaypointReceiver, WaypointSource};
pub use slots::SlotWrite;
pub use store_facts::{Leaving, StoreFacts, TeleportFacts};
pub use blocking::{Rebound, ShieldSound, angle_to, rebound, shove_from, zero_damage_blocked};
pub use held_sound::{HeldSound, equip_sound_on, held_equip_sound, held_sound};
pub use shoulders::ShoulderRespawn;
pub use struck::{Blow, Shove, Shoves, pushing};
pub use block_item::Used;
pub use signs::SignStep;
pub use attack::AttackRange;
pub use swing::{ATTACK_ANIMATION, MAIN_HAND, OFF_HAND, SwingAnimation, Swinging, animation_of};
pub use wear::{Wear, break_event};

use calcite_data::FluidType;
use crate::outbox::Outbox;
use calcite_data::game_rule_ids::SPECTATORS_GENERATE_CHUNKS;
use calcite_items::EquipmentSlot;
use calcite_java::character::utf16_len;
use calcite_protocol::Component;
use calcite_protocol::Property;
use calcite_protocol::configuration::ClientInformation;
use calcite_protocol::play::{self, PlayerAction, PlayerEntry, Serverbound};


use super::Shared;
use super::client_debug::ClientDebugInfo;
use super::component::{self, Decoding};
use super::filtering::Awaited;
use super::scoreboard::Scoreboard;
use super::keep_alive::KeepAlive;
use crate::config::Play;
use crate::log;
use crate::messages::{Profile, internal_exception};
use crate::game::auth::LoginState;
use attributes::Attributes;
use chunks::{ChunkView, view_distance};
use combat::Combat;
use entity_data::EntityData;
use equipment::Equipment;
use food::Food;
use interaction::{Interaction, digs};
use inventory::Inventory;
use menu::{Acting, Menus};
pub use menu::{GearChange, MountScreen, Outgoing};
use movement::{Moved, Movement, Step};
pub(in crate::game) use pose::Pose;
use recipe_book::RecipeBook;
use save::Carried;
use scores::Recorded;
use sight::Sight;
pub use stats::Custom;
use stats::{Gait, Stats, movement_stat};
use timers::Timers;
use vitals::{Abilities, Vitals};

use chatting::Chatting;
use suggestions::SuggestionRequests;
use attack::Attacking;
pub use chat_session::{Body, ChainProblem};
pub use chatting::{Followup, SignedCommandRequest, Spam};
pub use digging::DigStart;
pub use last_seen::SignatureBytes;
pub use suggestions::SuggestionRequest;
pub use join::{Newcomer, Present, place_new_player};
pub use scores::Scores;
pub use respawn::respawn_data;
pub use sleeping::{BedRest, rest_area};
pub use hanging::EntityPlan;
pub use leash_bind::LeashBind;
pub use placing::Nearby;

const SURVIVAL: u8 = 0;
const CREATIVE: u8 = 1;
const ADVENTURE: u8 = 2;
pub const SPECTATOR: u8 = 3;
pub(in crate::game) const GAME_MASTER_LEVEL: u8 = 2;
const HIDDEN_CHAT: i32 = 2;
const MILLIS_PER_MINUTE: u64 = 60_000;
const LANDED_DRIFT: f32 = 1.0e-5;
const HOTBAR_SIZE: i16 = 9;
const OFFHAND_SLOT: i32 = 40;
const MALFORMED_TEST_ACTION: &str = "io.netty.handler.codec.DecoderException: Failed to decode packet 'serverbound/minecraft:test_instance_block_action'";
const UNREQUESTED_CONFIGURATION: &str = "java.lang.IllegalStateException: Client acknowledged config, but none was requested";
const JUMP_EXHAUSTION: f32 = 0.05;
const SPRINT_JUMP_EXHAUSTION: f32 = 0.2;

pub enum Handled {
    Done,
    Moved([f64; 3]),
    Kicked(Component),
}

fn accepts_system_chat(information: &ClientInformation) -> bool {
    information.chat_visibility != HIDDEN_CHAT
}

pub struct PlayListener {
    pub profile: Profile,
    pub(in crate::game) login: LoginState,
    pub(in crate::game) skin: Option<Vec<Property>>,
    demo: Option<demo::Demo>,
    entity_id: i32,
    level: usize,
    pub game_mode: u8,
    information: ClientInformation,
    keep_alive: KeepAlive,
    movement: Movement,
    last_action: u64,
    packet_failed: bool,
    debug: ClientDebugInfo,
    last_input: u8,
    store_facts: StoreFacts,
    chunks: ChunkView,
    recipe_book: RecipeBook,
    advancements: PlayerAdvancements,
    attributes: Attributes,
    dimension_scale: f32,
    abilities: Abilities,
    entity_data: EntityData,
    vitals: Vitals,
    inventory: Inventory,
    menus: Menus,
    random: calcite_random::LegacyRandom,
    equipment: Equipment,
    sight: Sight,
    food: Food,
    stats: Stats,
    recorded: Recorded,
    timers: Timers,
    inside_outcomes: Vec<crate::game::inside::Outcome>,
    levitation_start: Option<([f64; 3], i32)>,
    falls: falls::Falls,
    carried: Carried,
    chatting: Chatting,
    suggestions: SuggestionRequests,
    debug_subscriptions: Vec<i32>,
    swinging: Swinging,
    attacking: Attacking,
    effects: Effects,
    combat: Combat,
    interaction: Interaction,
    item_use: item_use::ItemUse,
    camera: Option<crate::game::commands::Target>,
    vehicle: Option<i32>,
    vehicle_watch: steering::VehicleWatch,
    vehicle_reset_at: i32,
    portaling: portal::Portaling,
    pub(in crate::game) fishing: Option<i32>,
    life: u32,
    located: enchanted_location::Located,
    extra_fall_particles: bool,
    pulse: u32,
}

impl PlayListener {
    pub fn allows_listing(&self) -> bool {
        self.information.allows_listing
    }

    pub fn entry(&self) -> PlayerEntry<'_> {
        PlayerEntry {
            id: self.profile.id,
            name: &self.profile.name,
            properties: self.skin.as_deref().unwrap_or(&self.profile.properties),
            chat_session: self.chatting.session(),
            game_type: i32::from(self.game_mode),
            latency: self.keep_alive.latency,
            skin_parts: self.entity_data.skin_parts(),
        }
    }

    pub fn left_message(&self, board: &Scoreboard) -> calcite_nbt::Tag {
        chat::left_message(&self.profile, board.team_of(&self.profile.name))
    }

    pub fn display_name(&self, board: &Scoreboard) -> calcite_nbt::Tag {
        chat::display_name(&self.profile, board.team_of(&self.profile.name))
    }

    pub fn display_component(&self, board: &Scoreboard) -> crate::game::component::Component {
        chat::display_component(&self.profile, board.team_of(&self.profile.name))
    }

    pub fn entity_id(&self) -> i32 {
        self.entity_id
    }

    pub fn take_ready_suggestions(&mut self) -> Option<SuggestionRequest> {
        self.suggestions.take_ready()
    }

    pub fn take_scheduled_suggestions(&mut self) -> Option<SuggestionRequest> {
        self.suggestions.take_scheduled()
    }

    pub fn can_use_game_master_blocks(&self, shared: &Shared) -> bool {
        self.abilities.instabuild() && shared.players.op_level(self.profile.id) >= GAME_MASTER_LEVEL
    }

    pub fn spam_exceeded(&mut self, spam: Spam, threshold_seconds: i32) -> bool {
        self.chatting.spam_exceeded(spam, threshold_seconds)
    }

    pub fn latency(&self) -> i32 {
        self.keep_alive.latency
    }

    pub fn accepts_system_chat(&self) -> bool {
        accepts_system_chat(&self.information)
    }

    pub fn text_filtering(&self) -> bool {
        self.information.text_filtering
    }

    pub fn handle(
        &mut self,
        packet: Serverbound,
        now: u64,
        commands: &Outbox,
        shared: &mut Shared,
        followups: &mut Vec<Followup>,
        (scores, obstacles): (&mut Scores, &[crate::physics::Aabb]),
    ) -> Handled {
        let moved = match packet {
            Serverbound::AcceptTeleportation {
                id,
                x,
                y,
                z,
                yaw,
                pitch,
            } => {
                let step = self.situated_loading(shared, commands, |movement, situation| {
                    movement.accept_teleport(situation, id, [x, y, z], [yaw, pitch])
                });
                let moved = self.finish_step(step, shared, commands, scores);
                self.play_splash(shared);
                moved
            }
            Serverbound::MovePlayer(request) => {
                let step = self.situated_loading(shared, commands, |movement, situation| movement.handle(situation, &request));
                let moved = self.finish_step(step, shared, commands, scores);
                self.play_splash(shared);
                moved
            }
            Serverbound::PaddleBoat { left, right } => {
                followups.push(Followup::Paddle([left, right]));
                Ok(Moved::Stayed)
            }
            Serverbound::SpectatorAction(entity) => {
                if self.movement.client_loaded() && self.is_spectator() {
                    self.last_action = now;
                    followups.extend(entity.map(Followup::Spectate));
                }
                Ok(Moved::Stayed)
            }
            Serverbound::TeleportToEntity(uuid) => {
                followups.push(Followup::TeleportToEntity(uuid));
                Ok(Moved::Stayed)
            }
            Serverbound::MoveVehicle(request) => self.vehicle_move_wanted(&request, shared, commands).map(|wanted| {
                if wanted {
                    followups.push(Followup::MoveVehicle { request, now });
                }
                Moved::Stayed
            }),
            Serverbound::ClientTickEnd => {
                self.movement.client_tick_ended();
                Ok(Moved::Stayed)
            }
            Serverbound::PlayerLoaded => {
                self.movement.mark_client_loaded();
                Ok(Moved::Stayed)
            }
            Serverbound::ChunkBatchReceived(rate) => {
                self.chunks.acknowledged(rate, &shared.settings.play);
                Ok(Moved::Stayed)
            }
            Serverbound::KeepAlive(id) => match self.keep_alive.answered(id, now, shared.players.is_owner(self.profile.id)) {
                Some(reason) => Err(reason),
                None => Ok(Moved::Stayed),
            },
            Serverbound::ClientInformation(information) => {
                self.update_options(information, followups);
                Ok(Moved::Stayed)
            }
            Serverbound::PlayerInput { shift, flags } => {
                self.last_input = flags;
                if self.movement.client_loaded() {
                    self.last_action = now;
                    self.entity_data.set_shift_key_down(shift);
                }
                Ok(Moved::Stayed)
            }
            Serverbound::PlayerCommand(action, data) => {
                self.player_command(action, data, now, &shared.settings.play);
                Ok(Moved::Stayed)
            }
            Serverbound::SetCarriedItem(slot) => {
                let changes = i32::from(slot) != self.inventory.selected_slot();
                if (0..HOTBAR_SIZE).contains(&slot) && changes && self.used_item_hand() == EquipmentSlot::MainHand {
                    self.stop_using_item();
                }
                if self.inventory.select(slot) {
                    self.last_action = now;
                } else {
                    log::warn(&format!(
                        "{} tried to set an invalid carried item",
                        self.profile.name
                    ));
                }
                Ok(Moved::Stayed)
            }
            Serverbound::PlayerAbilities { flying } => {
                self.abilities.request_flying(flying);
                Ok(Moved::Stayed)
            }
            Serverbound::Chat(message) => match self.chat(message, now, commands, shared, followups) {
                Some(reason) => Err(reason),
                None => Ok(Moved::Stayed),
            },
            Serverbound::ChatAck(offset) => match self.chat_ack(offset) {
                Some(reason) => Err(reason),
                None => Ok(Moved::Stayed),
            },
            Serverbound::ChatSessionUpdate(session) => {
                match self.update_session(session, shared, followups) {
                    Some(reason) => Err(reason),
                    None => Ok(Moved::Stayed),
                }
            }
            Serverbound::ChatCommand(command) => match self.chat_command(command, now, followups) {
                Some(reason) => Err(reason),
                None => Ok(Moved::Stayed),
            },
            Serverbound::ChatCommandSigned(command) => match self.chat_command_signed(command, now, followups) {
                Some(reason) => Err(reason),
                None => Ok(Moved::Stayed),
            },
            Serverbound::CommandSuggestion { id, command } => {
                let chat_only = !self.can_use_game_master_blocks(shared);
                if !(chat_only && utf16_len(&command) > play::CHAT_ONLY_SUGGESTION_COMMAND)
                    && self.suggestions.request(SuggestionRequest { id, command })
                {
                    followups.push(Followup::Suggestions);
                }
                Ok(Moved::Stayed)
            }
            Serverbound::UnreadCommandSuggestion => match self.can_use_game_master_blocks(shared) {
                true => Err(crate::messages::internal_exception(&play::unread_suggestion_failure())),
                false => Ok(Moved::Stayed),
            },
            Serverbound::ChangeGameMode(mode) => {
                followups.push(Followup::ChangeGameMode(mode));
                Ok(Moved::Stayed)
            }
            Serverbound::ChangeDifficulty(difficulty) => {
                followups.push(Followup::ChangeDifficulty(difficulty));
                Ok(Moved::Stayed)
            }
            Serverbound::LockDifficulty(locked) => {
                followups.push(Followup::LockDifficulty(locked));
                Ok(Moved::Stayed)
            }
            Serverbound::DebugSubscriptionRequest(subscriptions) => {
                self.debug_subscriptions = subscriptions;
                Ok(Moved::Stayed)
            }
            Serverbound::BlockEntityTagQuery { transaction, pos } => {
                followups.push(Followup::BlockEntityTagQuery { transaction, pos });
                Ok(Moved::Stayed)
            }
            Serverbound::EntityTagQuery { transaction, entity } => {
                followups.push(Followup::EntityTagQuery { transaction, entity });
                Ok(Moved::Stayed)
            }
            Serverbound::EditBook { slot, pages, title } => {
                if (0..HOTBAR_SIZE as i32).contains(&slot) || slot == OFFHAND_SLOT {
                    let titled = title.is_some();
                    let texts = title.into_iter().chain(pages).collect();
                    followups.push(Followup::Filter { texts, awaited: Awaited::Book { slot: slot as usize, titled } });
                }
                Ok(Moved::Stayed)
            }
            Serverbound::ConfigurationAcknowledged => Err(internal_exception(UNREQUESTED_CONFIGURATION)),
            Serverbound::SetJigsawBlock(edit) => {
                followups.push(Followup::EditJigsaw(edit));
                Ok(Moved::Stayed)
            }
            Serverbound::JigsawGenerate(generate) => {
                followups.push(Followup::GenerateJigsaw(generate));
                Ok(Moved::Stayed)
            }
            Serverbound::SetTestBlock { pos, mode, message } => {
                followups.push(Followup::EditTestBlock { pos, mode, message });
                Ok(Moved::Stayed)
            }
            Serverbound::PickItemFromEntity { id, include_data } => {
                followups.push(Followup::PickEntity { id, include_data });
                Ok(Moved::Stayed)
            }
            Serverbound::SetGameRule(entries) => {
                followups.push(Followup::SetGameRules(entries));
                Ok(Moved::Stayed)
            }
            Serverbound::RecipeBookSettings { book, open, filtering } => {
                self.recipe_book.set_book_setting(book, open, filtering);
                Ok(Moved::Stayed)
            }
            Serverbound::RecipeSeen(display) => {
                let data = calcite_data::recipes();
                if let Some(recipe) = data.recipe_of_display(display) {
                    self.recipe_book.remove_highlight(&data.recipe(recipe).name);
                }
                Ok(Moved::Stayed)
            }
            Serverbound::SeenAdvancements(tab) => {
                if let Some(packet) = tab.and_then(|tab| self.advancements.open_tab(&tab)) {
                    crate::game::send(commands, packet);
                }
                Ok(Moved::Stayed)
            }
            Serverbound::Punch => {
                self.punch(now);
                self.reset_attack_strength();
                Ok(Moved::Stayed)
            }
            Serverbound::Action(request) if digs(request.action) => {
                self.player_action(&request, now, commands, shared, scores, followups);
                Ok(Moved::Stayed)
            }
            Serverbound::UseItemOn(_)
            | Serverbound::UseItem(_)
            | Serverbound::PickItemFromBlock { .. }
            | Serverbound::Attack(_)
            | Serverbound::Interact(_) => {
                self.interact(packet, now, followups);
                Ok(Moved::Stayed)
            }
            Serverbound::SetCommandBlock(edit) => {
                self.edit_command_block(edit, commands, shared);
                Ok(Moved::Stayed)
            }
            Serverbound::SetCommandMinecart { entity, command, track_output } => {
                followups.push(Followup::EditCommandCart { entity, command, track_output });
                Ok(Moved::Stayed)
            }
            Serverbound::SignUpdate { pos, lines, slot } => {
                let texts = lines.iter().map(|line| signs::strip_formatting(line)).collect();
                followups.push(Followup::Filter { texts, awaited: Awaited::Sign { pos, slot, now } });
                Ok(Moved::Stayed)
            }
            packet @ (Serverbound::ContainerClick(_)
            | Serverbound::ContainerClose(_)
            | Serverbound::SetCreativeModeSlot { .. }
            | Serverbound::PlaceRecipe { .. }
            | Serverbound::ContainerButtonClick { .. }
            | Serverbound::RenameItem(_)
            | Serverbound::SelectTrade(_)
            | Serverbound::SetBeacon { .. }
            | Serverbound::ContainerSlotStateChanged { .. }
            | Serverbound::BundleItemSelected { .. }
            | Serverbound::Action(_)) => {
                let local = Outbox::new();
                let level = self.level;
                let mut acting = Acting::new(&local, true, shared, scores, level);
                let handled = self.handle_menu(packet, now, &mut acting);
                acting.finish(followups);
                handled.map(|()| Moved::Stayed)
            }
            Serverbound::ClientCommand(action) => {
                self.last_action = now;
                match action {
                    play::PERFORM_RESPAWN => followups.push(Followup::Respawn { now }),
                    play::REQUEST_STATS => self.send_stats(commands),
                    play::REQUEST_GAME_RULE_VALUES => self.send_game_rule_values(commands, shared),
                    _ => {}
                }
                Ok(Moved::Stayed)
            }
            Serverbound::SetStructureBlock(edit) => {
                followups.push(Followup::EditStructureBlock(edit));
                Ok(Moved::Stayed)
            }
            Serverbound::TestInstanceBlockAction(action) => {
                let message = action.error_message.as_ref();
                if message.is_some_and(|message| component::decode(&Decoding::new(), message).into_result().is_err()) {
                    Err(internal_exception(MALFORMED_TEST_ACTION))
                } else {
                    followups.push(Followup::TestInstanceAction(action));
                    Ok(Moved::Stayed)
                }
            }
            Serverbound::ResourcePack { id, action } => match super::configuration::rejected_pack(&self.profile.name, id, action, shared) {
                Some(reason) => Err(reason),
                None => Ok(Moved::Stayed),
            },
            Serverbound::CustomPayload(payload) => {
                if let Err(failure) = self.debug.receive(&payload) {
                    self.fail_packet(&failure.packet, &failure.exception);
                }
                Ok(Moved::Stayed)
            }
            Serverbound::PingRequest(_) | Serverbound::CookieResponse | Serverbound::Ignored => Ok(Moved::Stayed),
        };
        if matches!(moved, Ok(Moved::Stayed)) {
            self.land_pending(&mut Grounds { commands, shared, scores, obstacles });
        }
        match moved {
            Err(reason) => Handled::Kicked(reason),
            Ok(Moved::Stayed) => Handled::Done,
            Ok(Moved::Accepted { active, delta }) => {
                if active {
                    self.last_action = now;
                }
                Handled::Moved(delta)
            }
        }
    }

    fn finish_step(&mut self, step: Result<Step, Component>, shared: &mut Shared, commands: &Outbox, scores: &mut Scores) -> Result<Moved, Component> {
        match step? {
            Step::Moved(moved) => Ok(moved),
            Step::Jumped(stride) => {
                self.award_jump(commands, scores);
                Ok(self.situated_loading(shared, commands, |movement, situation| movement.stride(situation, &stride)))
            }
        }
    }

    fn award_jump(&mut self, commands: &Outbox, scores: &mut Scores) {
        self.award_stat(Custom::Jump, 1, commands, scores);
        let exhaustion = if self.entity_data.sprinting() {
            SPRINT_JUMP_EXHAUSTION
        } else {
            JUMP_EXHAUSTION
        };
        self.food
            .cause_exhaustion(exhaustion, self.abilities.invulnerable());
    }

    pub fn award_movement(&mut self, delta: [f64; 3], commands: &Outbox, shared: &Shared, scores: &mut Scores) {
        let on_ground = self.movement.body.on_ground;
        let landed_in_liquid = self.movement.body.delta[1] < f64::from(LANDED_DRIFT) && (self.in_water() || self.in_lava());
        let (swimming, eyes_in_water, in_water) = (self.is_swimming(), self.movement.wetness.contact.eyes_in(FluidType::is_water), self.in_water());
        let asked = !(on_ground || landed_in_liquid) || delta != [0.0; 3] && !(swimming || eyes_in_water || in_water);
        let climbing = asked && self.situated(shared, commands, |movement, situation| movement.body.on_climbable(&situation.place, &situation.physique));
        let gait = Gait {
            on_ground,
            sprinting: self.entity_data.sprinting(),
            crouching: self.entity_data.pose() == Pose::Crouching,
            fall_flying: self.entity_data.fall_flying(),
            swimming,
            eyes_in_water,
            in_water,
            climbing,
        };
        if gait.on_ground || landed_in_liquid || climbing || self.game_mode == SPECTATOR || gait.fall_flying || self.entity_data.spin_attack() {
            self.try_reset_impulse();
        }
        let stat = movement_stat(delta, &gait);
        if let Some((stat, distance, exhaustion)) = stat {
            self.award_stat(stat, distance, commands, scores);
            if let Some(exhaustion) = exhaustion {
                self.food
                    .cause_exhaustion(exhaustion, self.abilities.invulnerable());
            }
        }
    }

    fn update_options(&mut self, information: ClientInformation, followups: &mut Vec<Followup>) {
        let had_hat = play::shows_hat(self.entity_data.skin_parts());
        self.entity_data.set_client_options(&information);
        self.information = information;
        let has_hat = play::shows_hat(self.entity_data.skin_parts());
        if has_hat != had_hat {
            followups.push(Followup::Packet(play::player_info_hat(self.profile.id, has_hat)));
        }
    }

    fn player_command(&mut self, action: PlayerAction, data: i32, now: u64, settings: &Play) {
        if !self.movement.client_loaded() {
            return;
        }
        self.last_action = now;
        match action {
            PlayerAction::StartSprinting => self.set_sprinting(true, settings),
            PlayerAction::StopSprinting => self.set_sprinting(false, settings),
            PlayerAction::StartFallFlying => self.try_to_start_fall_flying(),
            PlayerAction::StopSleeping => {
                if self.is_sleeping() {
                    self.signal(Signal::WakeUp { forceful: false, risen: false });
                }
            }
            PlayerAction::StartRidingJump => self.signal(Signal::RidingJump(data)),
            PlayerAction::OpenInventory => self.signal(Signal::OpenVehicleInventory),
            PlayerAction::StopRidingJump => {}
        }
    }

    fn set_sprinting(&mut self, sprinting: bool, settings: &Play) {
        self.entity_data.set_sprinting_flag(sprinting);
        self.attributes
            .set_sprinting(sprinting, settings.sprint_speed_bonus);
    }

    pub fn update_chunks(&mut self, commands: &Outbox, shared: &mut Shared) -> bool {
        if self.combat.removed {
            return false;
        }
        let distance = view_distance(self.information.view_distance, shared.properties.view_distance);
        let center = chunk_of(self.movement.body.position);
        let alive = self.is_alive();
        self.chunks.update(&shared.world, self.level, (center, distance), alive, commands)
    }

    pub fn chunk_map_entry(&self, shared: &Shared) -> ((i32, i32), bool) {
        let generates = shared.world.rules.boolean(SPECTATORS_GENERATE_CHUNKS);
        (chunk_of(self.movement.body.position), self.is_spectator() && !generates)
    }

    pub fn chunk_ready(&mut self, chunk: (i32, i32)) {
        self.chunks.chunk_ready(chunk);
    }

    pub fn send_chunks(&mut self, commands: &Outbox, shared: &mut Shared, sent: &mut dyn FnMut((i32, i32))) {
        self.chunks.send_next(
            &mut shared.world,
            self.level,
            chunk_of(self.movement.body.position),
            commands,
            sent,
        );
    }

    pub fn tracked_chunks(&self) -> Vec<(i32, i32)> {
        self.chunks.tracked()
    }

    pub fn debug_subscriptions(&self, shared: &Shared) -> &[i32] {
        if shared.players.is_op(self.profile.id) { &self.debug_subscriptions } else { &[] }
    }
}
