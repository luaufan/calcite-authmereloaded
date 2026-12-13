use crate::outbox::Outbox;
use std::mem;
use crate::world::game_events::Context;
use std::sync::LazyLock;

use calcite_data::attribute_ids::{
    MAX_ABSORPTION, MAX_HEALTH, SCALE, WAYPOINT_RECEIVE_RANGE, WAYPOINT_TRANSMIT_RANGE,
};
use calcite_protocol::play;
use calcite_random::RandomSource;


use super::body::{Footstep, Motion, bounce_sound};
use super::advancements::Broadcast;
use super::breaking::BlockDrop;
use super::chunks::{View, view_distance};
use super::death::Kill;
use super::equipment::pairing_packet;
use super::locator::LocatorIcon;
use super::menu::Drop;
use super::{CREATIVE, PlayListener, SPECTATOR};
use crate::game::entities::Entity;
use crate::game::send;
use crate::game::scoreboard::Scoreboard;
use crate::game::tracking::Subject;
use crate::world::beacon::BeaconEvent;
use crate::world::crafter::Crafted;
use crate::world::blocks::Pos;
use crate::world::drops::ItemDrop;
use crate::world::falling::Fall;
use crate::world::tnt::Primed;
use crate::world::dispensing::DispenseRequest;
use crate::game::explosion::Explosion;
use crate::world::interaction::Experience;

const SWIM_PITCH_SPREAD: f32 = 0.4;
static SWIM_SOUND: LazyLock<u32> = LazyLock::new(|| {
    calcite_data::registry("minecraft:sound_event")
        .and_then(|events| events.id_of("minecraft:entity.player.swim"))
        .expect("vanilla has the player swim sound") as u32
});

pub enum Signal {
    BlockedMob(i32),
    Enchanted(&'static calcite_data::EntityEffect, i32, calcite_items::EquipmentSlot),
    Moved([f64; 3]),
    Pushed(i32, [f64; 3]),
    Stepped(Footstep),
    Bounced(Footstep),
    ToTrackers(Vec<u8>),
    ToOthers(Vec<Vec<u8>>),
    Roommates(Vec<u8>),
    Transmitting(bool),
    Receiving(bool),
    Nearby {
        position: [f64; 3],
        range: f64,
        packet: Vec<u8>,
    },
    DropResources(Box<BlockDrop>),
    Beacon(BeaconEvent),
    Crafted(Crafted),
    Fall(Fall),
    Primed(Primed),
    Dispense(Box<DispenseRequest>),
    Explode(Box<Explosion>),
    Global { kind: i32, pos: Pos, data: i32 },
    Own(Vec<u8>),
    Experience(Experience),
    Drop(ItemDrop),
    WakeUp { forceful: bool, risen: bool },
    RidingJump(i32),
    OpenVehicleInventory,
    Announce(Broadcast),
    DeathMessage(crate::game::SystemChat, Hearers),
    Killed(Box<Kill>, tokio::sync::oneshot::Sender<Vec<Vec<u8>>>),
    Spawned(Box<Entity>, bool),
    Launched(Box<Entity>, bool, Box<calcite_items::ItemStack>),
    Respawned(Box<super::shoulders::ShoulderRespawn>),
    DeathHooks(Box<crate::game::entities::Dying>),
    Infested(Vec<crate::game::entities::mob::Launch>),
    Hatched(Box<crate::game::spawn_eggs::Hatching>),
    UsedAfterSpawn(u32),
    DeathOrbs(Box<super::death_loot::DeathOrbs>),
    Thrown(Drop),
    Particles {
        position: [f64; 3],
        packet: Vec<u8>,
    },
    Removed,
    LeftVehicle(i32),
    GameEvent(calcite_data::GameEvent, [f64; 3], crate::world::game_events::Context),
    SpinAttack(super::item_use::SpinStrike),
    HurtByPlayer(u128, Box<super::advancements::Hurt>),
    Struck(Box<super::advancements::Hurt>, Option<i32>),
    ShieldSound(super::blocking::ShieldSound),
    Stab,
    Shriek(Pos, u128),
    Respond(Pos, calcite_data::BlockState, i32),
    AvoidVibration(u128),
    Posted(crate::world::game_events::Posted),
    DropLeashes,
    CatalystKill(crate::world::game_events::CatalystKill),
    Trample(crate::game::fall_blocks::Trampled),
    CrackEgg(Pos, Option<calcite_data::BlockState>),
    MeltBrokenIce(Pos, calcite_data::BlockState),
    Geyser(crate::world::potent_sulfur::Geyser),
    Bell(crate::world::bell::BellCall),
    PushUp(Box<calcite_physics::VoxelShape>),
    Template(Box<crate::world::templates::TemplateEffect>),
    Infest(Pos),
    BlockExperience(Pos, i32),
    Hatch(Box<crate::world::hatching::Hatchling>),
    PortalSpawn(crate::world::blocks::Pos),
    Golem(Box<crate::world::golem_building::BuiltGolem>),
    ReleaseGolem(Box<crate::world::golem_building::ReleasedGolem>),
    WitherRose([f64; 3]),
    ReleaseHive(Box<crate::world::block_entities::HiveRelease>),
    AngerBees(Pos),
    AngerPiglins(bool),
    Protector(crate::world::creaking_heart::ProtectorRemoval),
    NestDestroyed(Box<(calcite_data::BlockState, calcite_items::ItemStack, i32, bool)>),
    PufferTouch(i32, [f64; 3]),
    CubeTouch(i32, [f64; 3]),
    SulfurPush(i32, [f64; 3]),
    ForgiveDead([i32; 3]),
    ThrownPickup(Box<(calcite_items::ItemStack, u128)>),
    RaidOmen { origin: [i32; 3], amplifier: i32, packets: tokio::sync::oneshot::Sender<Vec<Vec<u8>>> },
}

pub enum Hearers {
    All,
    Team(String),
    OutsideTeam(String),
}

pub struct Sight {
    signals: Vec<Signal>,
    defers_own: bool,
    first_tick: bool,
}

impl Default for Sight {
    fn default() -> Sight {
        Sight {
            signals: Vec::new(),
            defers_own: false,
            first_tick: true,
        }
    }
}

pub struct Live {
    pub id: i32,
    pub uuid: u128,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub head: f32,
    pub delta: [f64; 3],
    pub on_ground: bool,
    pub needs_sync: bool,
    pub fall_flying: bool,
    pub spectator: bool,
    pub spectating: bool,
    pub power: Option<f64>,
}

pub struct Watcher {
    pub position: [f64; 3],
    pub spectator: bool,
    pub view_distance: i32,
    pub removed: bool,
}

#[derive(Clone)]
pub struct WaypointSource {
    pub uuid: u128,
    pub position: [f64; 3],
    pub transmit_range: f64,
    pub spectator: bool,
    pub first_tick: bool,
    pub carried: Vec<u128>,
}

#[derive(Clone, Copy)]
pub struct WaypointReceiver {
    pub uuid: u128,
    pub position: [f64; 3],
    pub receive_range: f64,
    pub spectator: bool,
    pub view: Option<View>,
}

#[derive(Clone)]
pub struct Emblem {
    pub team_color: Option<usize>,
    pub icon: LocatorIcon,
}

pub struct Leaver {
    pub source: WaypointSource,
    pub receiver: Option<WaypointReceiver>,
    pub emblem: Emblem,
}

pub struct DirtyData {
    pub packet: Vec<u8>,
    pub pairing: Option<Vec<u8>>,
}

impl Subject for PlayListener {
    fn position(&self) -> [f64; 3] {
        self.movement.body.position
    }

    fn live(&self) -> Live {
        PlayListener::live(self)
    }

    fn update_data_before_sync(&mut self) {
        if self.entity_data.effects_dirty() {
            let look = crate::game::effect_rules::effect_look(&self.effects);
            self.entity_data
                .update_dirty_effects(self.game_mode == SPECTATOR, self.effects.is_empty(), look);
        }
    }

    fn data_dirty(&self) -> bool {
        self.entity_data.is_dirty()
    }

    fn take_dirty_data(&mut self) -> Option<DirtyData> {
        let values = self.entity_data.pack_dirty();
        if values.is_empty() {
            return None;
        }
        Some(DirtyData {
            packet: play::set_entity_data(self.entity_id, &values),
            pairing: self.tracked_data(),
        })
    }

    fn take_dirty_attributes(&mut self) -> Option<Vec<u8>> {
        self.attributes.take_dirty(self.entity_id)
    }

    fn clear_needs_sync(&mut self) {
        self.movement.body.needs_sync = false;
    }

    fn take_sync_position(&mut self) -> bool {
        std::mem::take(&mut self.movement.body.sync_position)
    }

    fn take_sync_velocity(&mut self) -> bool {
        std::mem::take(&mut self.combat.sync_velocity)
    }

    fn pairing_extras(&self) -> Vec<Vec<u8>> {
        let attributes = self.attributes.syncable(self.entity_id);
        attributes.into_iter().chain(pairing_packet(self.entity_id, &self.inventory)).collect()
    }

    fn collisions(&self) -> Option<[bool; 2]> {
        None
    }
}

impl PlayListener {
    pub fn live(&self) -> Live {
        let body = &self.movement.body;
        Live {
            id: self.entity_id,
            uuid: self.profile.id,
            position: body.position,
            rotation: body.rotation,
            head: body.head,
            delta: body.delta,
            on_ground: body.on_ground,
            needs_sync: body.needs_sync,
            fall_flying: self.entity_data.fall_flying(),
            spectator: self.game_mode == SPECTATOR,
            spectating: self.camera.is_some(),
            power: None,
        }
    }

    pub fn placement(&self) -> ([f64; 3], bool) {
        (self.movement.body.position, self.movement.body.needs_sync)
    }

    pub fn watcher(&self, server_view_distance: i32) -> Watcher {
        Watcher {
            position: self.movement.body.position,
            spectator: self.game_mode == SPECTATOR,
            view_distance: view_distance(self.information.view_distance, server_view_distance),
            removed: self.combat.removed,
        }
    }

    pub fn time_since_rest(&self) -> i32 {
        self.stats.custom(super::stats::Custom::TimeSinceRest)
    }

    pub fn is_spectator(&self) -> bool {
        self.game_mode == SPECTATOR
    }

    pub fn is_creative(&self) -> bool {
        self.game_mode == CREATIVE
    }

    pub fn is_adventure(&self) -> bool {
        self.game_mode == super::ADVENTURE
    }

    pub fn invulnerable_to_enemies(&self) -> bool {
        self.abilities.invulnerable() || self.carried.invulnerable()
    }

    pub fn tracks_chunk(&self, chunk: (i32, i32)) -> bool {
        self.chunks.tracks(chunk)
    }

    pub fn transmit_range(&self) -> f64 {
        self.attributes.value(WAYPOINT_TRANSMIT_RANGE)
    }

    pub fn receive_range(&self) -> f64 {
        self.attributes.value(WAYPOINT_RECEIVE_RANGE)
    }

    pub fn waypoint_source(&self) -> WaypointSource {
        WaypointSource {
            uuid: self.profile.id,
            position: self.movement.body.position,
            transmit_range: self.transmit_range(),
            spectator: self.game_mode == SPECTATOR,
            first_tick: self.sight.first_tick,
            carried: Vec::new(),
        }
    }

    pub fn waypoint_receiver(&self) -> WaypointReceiver {
        WaypointReceiver {
            uuid: self.profile.id,
            position: self.movement.body.position,
            receive_range: self.receive_range(),
            spectator: self.game_mode == SPECTATOR,
            view: self.chunks.view(),
        }
    }

    pub fn emblem(&self, board: &Scoreboard, default_style: &str) -> Emblem {
        Emblem {
            team_color: board.team_of(&self.profile.name).and_then(|team| team.color),
            icon: self.locator_icon(default_style),
        }
    }

    pub fn leaver(&self, board: &Scoreboard, default_style: &str) -> Leaver {
        Leaver {
            source: self.waypoint_source(),
            receiver: Some(self.waypoint_receiver()),
            emblem: self.emblem(board, default_style),
        }
    }

    pub fn tracked_data(&self) -> Option<Vec<u8>> {
        let values = self.entity_data.non_default();
        (!values.is_empty()).then(|| play::set_entity_data(self.entity_id, &values))
    }

    pub fn settle_if_quiet(&mut self) -> bool {
        if self.movement.body.has_motions() || !self.sight.signals.is_empty() || self.advancements.has_reward_work() {
            return false;
        }
        self.sight.defers_own = false;
        true
    }

    pub fn take_signals(&mut self) -> Vec<Signal> {
        self.collect_moves();
        self.sight.defers_own = false;
        mem::take(&mut self.sight.signals)
    }

    pub(super) fn send_in_order(&mut self, commands: &Outbox, packet: Vec<u8>) {
        if self.sight.defers_own {
            self.signal(Signal::Own(packet));
        } else {
            send(commands, packet);
        }
    }

    pub(in crate::game) fn defer_own_packets(&mut self) {
        self.sight.defers_own = true;
    }

    pub fn defers_own_packets(&self) -> bool {
        self.sight.defers_own
    }

    pub fn awaits_enchanted(&self) -> bool {
        self.sight.signals.iter().any(|signal| matches!(signal, Signal::Enchanted(..)))
    }

    pub(super) fn signal(&mut self, signal: Signal) {
        self.collect_moves();
        self.sight.signals.push(signal);
    }

    pub(super) fn signal_between_moves(&mut self, signal: Signal) {
        self.sight.signals.push(signal);
    }

    pub(super) fn in_first_tick(&self) -> bool {
        self.sight.first_tick
    }

    pub(super) fn restart_first_tick(&mut self) {
        self.sight.first_tick = true;
    }

    pub(super) fn end_first_tick(&mut self) {
        self.collect_moves();
        self.sight.first_tick = false;
    }

    fn collect_moves(&mut self) {
        if !self.movement.body.has_motions() {
            return;
        }
        let first_tick = self.sight.first_tick;
        let source = self.vibration_source();
        let signals = &mut self.sight.signals;
        let motions: Vec<Motion> = self.movement.body.take_motions().collect();
        for motion in motions {
            match motion {
                Motion::Moved(position) if !first_tick => signals.push(Signal::Moved(position)),
                Motion::Moved(_) => {}
                Motion::Stepped(step) => signals.push(Signal::Stepped(step)),
                Motion::SteppedOn { .. } => {}
                Motion::Bounced(pos) => signals.push(Signal::Bounced(bounce_sound(pos))),
                Motion::Swam { volume, position } => {
                    let pitch = 1.0 + (self.random.next_float() - self.random.next_float()) * SWIM_PITCH_SPREAD;
                    signals.push(Signal::Stepped(Footstep { sound: (*SWIM_SOUND).into(), volume, pitch, position }));
                }
                Motion::Chimed(position) => {
                    let chime = self.movement.body.chime(self.timers.age as i32, position, || self.random.next_float());
                    signals.extend(chime.map(Signal::Stepped));
                }
                Motion::Vibrated { event, position, affected } => {
                    signals.push(Signal::GameEvent(event, position, Context::of(Some(source), affected)));
                }
            }
        }
    }

    pub(super) fn refresh_dirty_attributes(&mut self) {
        for attribute in self.attributes.take_updated() {
            let value = self.attributes.value(attribute);
            match attribute {
                WAYPOINT_RECEIVE_RANGE => self.signal(Signal::Receiving(value > 0.0)),
                WAYPOINT_TRANSMIT_RANGE => self.signal(Signal::Transmitting(value > 0.0)),
                SCALE => self.refresh_dimensions(),
                MAX_HEALTH if self.entity_data.health() > value as f32 => {
                    self.entity_data.set_health(value as f32);
                }
                MAX_ABSORPTION if self.entity_data.absorption() > value as f32 => {
                    self.entity_data.set_absorption(value as f32);
                }
                _ => {}
            }
        }
    }
}
