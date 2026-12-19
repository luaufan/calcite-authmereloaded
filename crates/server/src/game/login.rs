use crate::outbox::Outbox;
use std::mem;
use std::net::SocketAddr;

use calcite_protocol::Component;
use calcite_protocol::login::{COMPRESSION, login_finished, setup_compression};


use super::{Shared, translatable};
use crate::messages::{Command, Profile, requested_compression};

#[derive(Default)]
enum Stage {
    #[default]
    Hello,
    Verifying(Profile),
    WaitingForDuplicates(Profile),
    Switching(Profile),
}

pub enum Verification {
    Unchanged,
    Refused(Component),
    Failed(&'static str),
    Accepted(u128),
}

#[derive(Default)]
pub struct LoginListener {
    ticks: u32,
    stage: Stage,
    requested_name: Option<String>,
}

impl LoginListener {
    pub fn request(&mut self, name: String) {
        self.requested_name = Some(name);
    }

    pub fn requested_name(&self) -> Option<&str> {
        self.requested_name.as_deref()
    }

    pub fn verify(&mut self, profile: Profile) {
        self.stage = Stage::Verifying(profile);
    }

    pub fn profile(&self) -> Option<&Profile> {
        match &self.stage {
            Stage::Hello => None,
            Stage::Verifying(profile)
            | Stage::WaitingForDuplicates(profile)
            | Stage::Switching(profile) => Some(profile),
        }
    }

    pub fn check(
        &self,
        address: SocketAddr,
        in_game: &[u128],
        commands: &Outbox,
        shared: &mut Shared,
    ) -> Verification {
        let Stage::Verifying(profile) = &self.stage else {
            return Verification::Unchanged;
        };
        match shared.players.can_login(address, profile, in_game, shared.properties.white_list) {
            Ok(Some(reason)) => return Verification::Refused(reason),
            Ok(None) => {}
            Err(exception) => return Verification::Failed(exception),
        }
        let threshold = shared.settings.compression_threshold;
        if requested_compression(threshold).is_some() {
            let _ = commands.send(Command::Send(setup_compression(threshold)));
        }
        Verification::Accepted(profile.id)
    }

    pub fn wait_for_duplicates(&mut self) {
        self.stage = match mem::take(&mut self.stage) {
            Stage::Verifying(profile) => Stage::WaitingForDuplicates(profile),
            stage => stage,
        };
    }

    pub fn waiting_for(&self) -> Option<u128> {
        match &self.stage {
            Stage::WaitingForDuplicates(profile) => Some(profile.id),
            _ => None,
        }
    }

    pub fn finish(&mut self, commands: &Outbox, shared: &mut Shared) {
        let profile = match mem::take(&mut self.stage) {
            Stage::Verifying(profile) | Stage::WaitingForDuplicates(profile) => profile,
            stage => {
                self.stage = stage;
                return;
            }
        };
        let finished = login_finished(
            profile.id,
            &profile.name,
            &profile.properties,
            shared.session_id(),
            if requested_compression(shared.settings.compression_threshold).is_some() { COMPRESSION } else { 0 },
        )
        .expect("player names are at most 16 characters");
        let _ = commands.send(Command::FinishLogin(finished));
        self.stage = Stage::Switching(profile);
    }

    pub fn count_tick(&mut self, shared: &Shared) -> Option<Component> {
        let ticks = self.ticks;
        self.ticks += 1;
        (ticks == shared.settings.max_login_ticks)
            .then(|| translatable("multiplayer.disconnect.slow_login"))
    }
}
