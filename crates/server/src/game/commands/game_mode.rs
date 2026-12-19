use calcite_data::game_rule_ids::SEND_COMMAND_FEEDBACK;
use calcite_nbt::Tag;
use calcite_protocol::play;

use super::super::play::{Grounds, SPECTATOR, Scores};
use super::super::text::Text;
use super::super::{Game, Listener, send};
use super::arguments::{GAME_MODES, entity, game_mode};
use super::message::CommandError;
use super::source::{CommandSource, Origin};
use super::{Ctx, Executor, Target};
use crate::log;
use crate::messages::ConnectionId;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("gamemode gamemode", set_own),
    ("gamemode gamemode target", set_targets),
    ("defaultgamemode gamemode", set_default),
];

fn mode_name(mode: u8) -> Tag {
    Text::translatable(&format!("gameMode.{}", GAME_MODES[usize::from(mode)]), Vec::new()).into_tag()
}

fn set_own(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let target = game.player_or_error(&context.source)?;
    Ok(game.set_modes(&context.source, &[target], game_mode(context, "gamemode")))
}

fn set_targets(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.get_players(entity(context, "target"), &context.source)?;
    Ok(game.set_modes(&context.source, &targets, game_mode(context, "gamemode")))
}

fn set_default(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let mode = game_mode(context, "gamemode");
    game.shared.settings.default_game_mode = mode;
    let count = game.enforce_game_type();
    game.send_success(
        &context.source,
        || Text::translatable("commands.defaultgamemode.success", vec![mode_name(mode)]).into_tag(),
        true,
    );
    Ok(count)
}

impl Game {
    pub(crate) fn enforce_game_type(&mut self) -> i32 {
        let Some(mode) = self.shared.forced_game_type() else {
            return 0;
        };
        if self.shared.host.is_some() {
            return self.update_game_mode_based_on_permission();
        }
        let players: Vec<ConnectionId> = self.in_game().map(|(id, _)| id).collect();
        let mut count = 0;
        for id in players {
            if self.set_game_mode(id, mode) {
                count += 1;
            }
        }
        count
    }

    pub(in crate::game) fn request_game_mode(&mut self, id: ConnectionId, mode: u8) {
        let Some(source) = self.player_source(id) else {
            return;
        };
        if !self.is_game_master(id) {
            let name = self.player(id).map(|player| player.profile.name.clone()).unwrap_or_default();
            let mode_key = format!("selectWorld.gameMode.{}", GAME_MODES[usize::from(mode)]);
            let mode_name = calcite_data::translation(&mode_key).unwrap_or(&mode_key);
            log::warn(&format!("Player {name} tried to change game mode to {mode_name} without required permissions"));
            return;
        }
        self.set_modes(&source, &[id], mode);
    }

    fn set_modes(&mut self, source: &CommandSource, targets: &[ConnectionId], mode: u8) -> i32 {
        let mut count = 0;
        for &target in targets {
            if self.set_game_mode(target, mode) {
                self.log_game_mode_change(source, target, mode);
                count += 1;
            }
        }
        count
    }

    fn log_game_mode_change(&self, source: &CommandSource, target: ConnectionId, mode: u8) {
        if source.entity == Some(Target::Player(target)) {
            self.send_success(
                source,
                || Text::translatable("commands.gamemode.success.self", vec![mode_name(mode)]).into_tag(),
                true,
            );
            return;
        }
        if self.shared.world.rules.boolean(SEND_COMMAND_FEEDBACK) {
            self.tell(Origin::Player(target), &Text::translatable("gameMode.changed", vec![mode_name(mode)]).into_tag());
        }
        let name = self.player(target).map(|player| player.display_name(&self.scoreboard)).unwrap_or(Tag::String(String::new()));
        self.send_success(
            source,
            || Text::translatable("commands.gamemode.success.other", vec![name, mode_name(mode)]).into_tag(),
            true,
        );
    }

    pub(in crate::game) fn set_game_mode(&mut self, id: ConnectionId, mode: u8) -> bool {
        let Some(peer) = self.peers.get_mut(&id) else {
            return false;
        };
        let Listener::Play(player) = &mut peer.listener else {
            return false;
        };
        let was_spectator = player.game_mode == SPECTATOR;
        if !player.change_game_mode(mode, &peer.commands, &self.shared) {
            return false;
        }
        let packet = play::player_info_game_mode(player.profile.id, i32::from(mode));
        for (other, _) in self.in_game() {
            send(&self.peers[&other].commands, packet.clone());
        }
        if let Some(level) = self.player(id).map(|player| player.level_index()) {
            self.update_sleepers(level);
        }
        if let Some(peer) = self.peers.get(&id)
            && let Listener::Play(player) = &peer.listener
        {
            player.announce_game_mode(&peer.commands);
        }
        if mode == SPECTATOR {
            self.stop_player_riding(id);
        } else {
            self.set_camera(id, None);
        }
        let mut others = Vec::new();
        let obstacles = self.disk_obstacles(id);
        if let Some(peer) = self.peers.get_mut(&id)
            && let Listener::Play(player) = &mut peer.listener
        {
            if mode == SPECTATOR {
                player.remove_entities_on_shoulder(&self.shared);
                player.stop_location_effects();
            } else if was_spectator {
                let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
                player.run_location_changed(&mut Grounds { commands: &peer.commands, shared: &mut self.shared, scores: &mut scores, obstacles: &obstacles });
            }
            player.finish_game_mode_change(&peer.commands);
        }
        self.broadcast_from(id, &others);
        true
    }
}
