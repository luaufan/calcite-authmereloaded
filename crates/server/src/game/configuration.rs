use crate::outbox::Outbox;
use std::collections::VecDeque;
use crate::clock::Moment;

use calcite_protocol::Component;
use calcite_java::uuid::uuid_to_string;
use calcite_protocol::configuration::{self, ClientInformation, ResourcePackPush, Serverbound};


use super::client_debug::ClientDebugInfo;
use super::keep_alive::KeepAlive;
use super::play::packet_report::suppress_error;
use super::prepare_spawn::{PrepareSpawn, Spawn};
use super::{Shared, send, translatable};
use crate::code_of_conduct;
use crate::log;
use crate::messages::{Profile, internal_exception, packet_error};

const DECLINED: i32 = 1;
const ACCEPTED: i32 = 3;
const PACK_ACTIONS: [&str; 8] = [
    "SUCCESSFULLY_LOADED",
    "DECLINED",
    "FAILED_DOWNLOAD",
    "ACCEPTED",
    "DOWNLOADED",
    "INVALID_URL",
    "FAILED_RELOAD",
    "DISCARDED",
];
const CODE_OF_CONDUCT_PACKET: &str = "ServerboundAcceptCodeOfConductPacket[]";
const FINISH_PACKET: &str = "net.minecraft.network.protocol.configuration.ServerboundFinishConfigurationPacket@0";
const DOWNLOADED: i32 = 4;

pub(super) fn rejected_pack(name: &str, id: u128, action: i32, shared: &Shared) -> Option<Component> {
    if action != DECLINED || !shared.properties.server_pack.as_ref().is_some_and(|pack| pack.required) {
        return None;
    }
    log::info(&format!("Disconnecting {name} due to resource pack {} rejection", uuid_to_string(id)));
    Some(translatable("multiplayer.requiredTexturePrompt.disconnect"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Task {
    SynchronizeRegistries,
    PrepareSpawn,
    JoinWorld,
    CodeOfConduct,
    ResourcePack,
}

impl Task {
    fn id(self) -> &'static str {
        match self {
            Task::SynchronizeRegistries => "synchronize_registries",
            Task::PrepareSpawn => "prepare_spawn",
            Task::JoinWorld => "join_world",
            Task::CodeOfConduct => "server_code_of_conduct",
            Task::ResourcePack => "server_resource_pack",
        }
    }
}

pub struct Joining {
    pub profile: Profile,
    pub spawn: Spawn,
    pub information: ClientInformation,
    pub latency: i32,
    pub debug: ClientDebugInfo,
}

pub enum Reply {
    Nothing,
    Disconnect(Component),
    Join(Box<Joining>),
}

pub struct ConfigurationListener {
    profile: Profile,
    keep_alive: KeepAlive,
    information: ClientInformation,
    current: Option<Task>,
    queue: VecDeque<Task>,
    prepare: Option<PrepareSpawn>,
    debug: ClientDebugInfo,
}

impl ConfigurationListener {
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn new(profile: Profile, started: u64, (code_of_conduct, resource_pack): (bool, bool)) -> ConfigurationListener {
        let mut queue = VecDeque::new();
        if code_of_conduct {
            queue.push_back(Task::CodeOfConduct);
        }
        if resource_pack {
            queue.push_back(Task::ResourcePack);
        }
        queue.extend([Task::PrepareSpawn, Task::JoinWorld]);
        ConfigurationListener {
            profile,
            keep_alive: KeepAlive::new(started, 0),
            information: default_information(),
            current: Some(Task::SynchronizeRegistries),
            queue,
            prepare: None,
            debug: ClientDebugInfo::default(),
        }
    }

    pub fn tick(
        &mut self,
        now: u64,
        commands: &Outbox,
        shared: &mut Shared,
    ) -> Option<Component> {
        let interval = shared.settings.keep_alive_millis;
        let owner = shared.players.is_owner(self.profile.id);
        let timeout = self.keep_alive.tick(shared.millis(Moment::now()), interval, owner, |challenge| {
            send(commands, configuration::keep_alive(challenge));
        });
        if timeout.is_some() {
            return timeout;
        }
        if self.current == Some(Task::PrepareSpawn)
            && let Some(prepare) = &mut self.prepare
            && prepare.tick(&mut shared.world, &shared.settings.spawn())
        {
            self.finish_task(Task::PrepareSpawn)
                .expect("the current task is prepare_spawn");
            self.start_current(now, commands, shared);
        }
        if let Some(prepare) = &self.prepare {
            prepare.keep_alive(&mut shared.world, &shared.settings.spawn());
        }
        None
    }

    pub fn handle(
        &mut self,
        packet: Serverbound,
        now: u64,
        commands: &Outbox,
        shared: &mut Shared,
    ) -> Reply {
        match packet {
            Serverbound::KeepAlive(id) => {
                if let Some(reason) = self.keep_alive.answered(id, now, shared.players.is_owner(self.profile.id)) {
                    return Reply::Disconnect(reason);
                }
            }
            Serverbound::ClientInformation(information) => self.information = information,
            Serverbound::CustomPayload(payload) => {
                if let Err(failure) = self.debug.receive(&payload) {
                    suppress_error(&failure.packet, &failure.exception);
                    return Reply::Disconnect(packet_error());
                }
            }
            Serverbound::AcceptCodeOfConduct => {
                if !self.finish_on_main_thread(Task::CodeOfConduct, CODE_OF_CONDUCT_PACKET) {
                    return Reply::Disconnect(packet_error());
                }
                self.start_current(now, commands, shared);
            }
            Serverbound::SelectKnownPacks(packs) => {
                let registries = if packs == shared.sync.known_packs { &shared.sync.registries } else { &shared.sync.unknown_client };
                for packet in registries {
                    send(commands, packet.clone());
                }
                match configuration::update_tags(&calcite_data::tags()) {
                    Ok(packet) => send(commands, packet),
                    Err(error) => return Reply::Disconnect(internal_exception(&format!("{error:?}"))),
                }
                if !self.finish_on_main_thread(Task::SynchronizeRegistries, &known_packs_packet(&packs)) {
                    return Reply::Disconnect(packet_error());
                }
                self.start_current(now, commands, shared);
            }
            Serverbound::FinishConfiguration => {
                if !self.finish_on_main_thread(Task::JoinWorld, FINISH_PACKET) {
                    return Reply::Disconnect(packet_error());
                }
                return self.join();
            }
            Serverbound::ResourcePack { id, action } => {
                let rejected = rejected_pack(&self.profile.name, id, action, shared);
                let failed = action != ACCEPTED && action != DOWNLOADED && !self.finish_resource_pack(&resource_pack_packet(id, action), now, commands, shared);
                if let Some(reason) = rejected {
                    return Reply::Disconnect(reason);
                }
                if failed {
                    return Reply::Disconnect(packet_error());
                }
            }
            _ => {}
        }
        Reply::Nothing
    }

    fn join(&mut self) -> Reply {
        let Some(prepare) = self.prepare.take() else {
            log::error(
                "Couldn't place player in world\njava.lang.IllegalStateException: Player spawn was not ready",
            );
            return Reply::Disconnect(translatable("multiplayer.disconnect.invalid_player_data"));
        };
        Reply::Join(Box::new(Joining {
            profile: self.profile.clone(),
            spawn: prepare.into_spawn(),
            information: self.information.clone(),
            latency: self.keep_alive.latency,
            debug: std::mem::take(&mut self.debug),
        }))
    }

    fn start_current(
        &mut self,
        now: u64,
        commands: &Outbox,
        shared: &mut Shared,
    ) {
        match self.current {
            Some(Task::PrepareSpawn) => {
                self.prepare = Some(PrepareSpawn::start(
                    &self.profile,
                    shared.players.is_owner(self.profile.id),
                    &shared.world,
                    &shared.settings.spawn(),
                ));
            }
            Some(Task::JoinWorld) => {
                send(commands, configuration::finish_configuration());
                self.keep_alive.close(now);
            }
            Some(Task::CodeOfConduct) => {
                let text = code_of_conduct::for_language(&shared.code_of_conduct, &self.information.language).unwrap_or_default();
                if let Ok(packet) = configuration::code_of_conduct(text) {
                    send(commands, packet);
                }
            }
            Some(Task::ResourcePack) => {
                if let Some(pack) = &shared.properties.server_pack {
                    let push = ResourcePackPush { id: pack.id, url: &pack.url, hash: &pack.hash, required: pack.required, prompt: pack.prompt.as_ref() };
                    if let Ok(packet) = configuration::resource_pack_push(&push) {
                        send(commands, packet);
                    }
                }
            }
            _ => {}
        }
    }

    fn finish_resource_pack(&mut self, packet: &str, now: u64, commands: &Outbox, shared: &mut Shared) -> bool {
        let finished = self.finish_on_main_thread(Task::ResourcePack, packet);
        if finished {
            self.start_current(now, commands, shared);
        }
        finished
    }

    fn finish_on_main_thread(&mut self, task: Task, packet: &str) -> bool {
        match self.finish_task(task) {
            Ok(()) => true,
            Err(message) => {
                suppress_error(packet, &message);
                false
            }
        }
    }

    fn finish_task(&mut self, requested: Task) -> Result<(), String> {
        if self.current != Some(requested) {
            let current = self.current.map_or("null", Task::id);
            return Err(format!(
                "java.lang.IllegalStateException: Unexpected request for task finish, current task: {current}, requested: {}",
                requested.id()
            ));
        }
        self.current = self.queue.pop_front();
        Ok(())
    }
}

fn default_information() -> ClientInformation {
    ClientInformation {
        language: "en_us".to_owned(),
        view_distance: 2,
        chat_visibility: 0,
        chat_colors: true,
        model_customisation: 0,
        main_hand: 1,
        text_filtering: false,
        allows_listing: false,
        particle_status: 0,
    }
}

fn known_packs_packet(packs: &[configuration::KnownPack]) -> String {
    let packs: Vec<String> =
        packs.iter().map(|pack| format!("KnownPack[namespace={}, id={}, version={}]", pack.namespace, pack.id, pack.version)).collect();
    format!("ServerboundSelectKnownPacks[knownPacks=[{}]]", packs.join(", "))
}

fn resource_pack_packet(id: u128, action: i32) -> String {
    let action = usize::try_from(action).ok().and_then(|action| PACK_ACTIONS.get(action)).copied().unwrap_or_default();
    format!("ServerboundResourcePackPacket[id={}, action={action}]", uuid_to_string(id))
}
