use crate::outbox::Outbox;
use calcite_data::entity_types;
use calcite_java::uuid::uuid_to_string;
use calcite_loot::EntityFacts;
use tokio::sync::oneshot;

use super::play::{Arena, Culprit, Custom, Hearers, Kill, PlayListener, PlayerAdvancements, Scores, Victim, localized_death_message, team_color};
use super::entities::DeathNotice;
use calcite_nbt::Tag;
use calcite_protocol::plain_text;
use crate::log;
use super::entities::{mob, mob::MobKill};
use super::scoreboard::{CriteriaChange, Holder};
use super::entities::Dying;
use super::{Game, Listener, Peer, SystemChat, send};
use crate::messages::{Command, ConnectionId};
use crate::world::chunk_map::PlayerId;

impl Game {
    pub(in crate::game) fn announce_mob_death(&mut self, level: usize, id: i32, notice: DeathNotice) {
        let Some(message) = self.mob_death_message(level, id, &notice) else {
            return;
        };
        match notice {
            DeathNotice::Named(described) => log::info(&format!("Named entity {described} died: {}", plain_text(&message))),
            DeathNotice::Villager(described, _) => log::info(&format!("Villager {described} died, message: '{}'", plain_text(&message))),
            DeathNotice::Pet(owner) => self.tell_owner(owner, &message),
        }
    }

    fn mob_death_message(&mut self, level: usize, id: i32, notice: &DeathNotice) -> Option<Tag> {
        let attackers = mob::state(self.entities[level].get(id)?)?.combat.tracker.attacker_uuids();
        let found: Vec<Culprit> = attackers.into_iter().filter_map(|uuid| self.found_attacker(uuid)).map(|(culprit, _)| culprit).collect();
        mob::state_mut(self.entities[level].get_mut(id)?)?.combat.tracker.refresh_attackers(&found);
        let entity = self.entities[level].get(id)?;
        let mob = mob::state(entity)?;
        let name = entity.display_name(self.entity_team(entity));
        let victim = Victim {
            name: &name,
            alive: mob::health(&entity.data) > 0.0,
            age: entity.tick_count as u32,
            kill_credit: mob.combat.kill_credit(),
        };
        Some(match notice {
            DeathNotice::Villager(_, source) => localized_death_message(source, &victim),
            DeathNotice::Named(_) | DeathNotice::Pet(_) => mob.combat.tracker.death_message(&victim),
        })
    }

    pub(super) fn send_death_message(&self, origin: ConnectionId, chat: &SystemChat, hearers: &Hearers) {
        let team_of = |player: &PlayListener| {
            self.scoreboard
                .team_of(&player.profile.name)
                .map(|team| team.name.as_str())
        };
        for (id, player) in self.in_game() {
            if id == origin || !player.accepts_system_chat() {
                continue;
            }
            let hears = match hearers {
                Hearers::All => true,
                Hearers::Team(team) => team_of(player) == Some(team.as_str()),
                Hearers::OutsideTeam(team) => team_of(player) != Some(team.as_str()),
            };
            if hears {
                let _ = self.peers[&id].commands.send(chat.command(true));
            }
        }
    }

    pub(super) fn credit_kill(&mut self, origin: ConnectionId, kill: &Kill, packets: oneshot::Sender<Vec<Vec<u8>>>) {
        let Some(killer) = self.player_by_profile(kill.killer) else {
            self.credit_mob_killer(origin, kill, packets);
            return;
        };
        if killer == origin {
            return;
        }
        let (Some(killer_facts), Some(victim_facts)) = (self.kill_facts_of(killer), self.kill_facts_of(origin)) else {
            return;
        };
        let blow = self.full_blow(&kill.blow);
        let mut reserved = Vec::new();
        self.react_into(origin, &mut reserved, |player, arena| player.trigger_kill(PlayerAdvancements::killed_by_entity, (killer_facts, &blow), arena));
        let victim_color = team_color(&self.scoreboard, &kill.victim);
        let killer_name = self.player(killer).map(|player| player.profile.name.clone()).unwrap_or_default();
        let killer_color = team_color(&self.scoreboard, &killer_name);
        let mut others = Vec::new();
        let killed_by = self.with_arena(killer, &mut others, |player, arena| {
            player.award_kill_score(kill, victim_color.as_deref(), killer_color.as_deref(), arena)
        });
        self.tell_of_killer(killer, &others, (origin, &mut reserved));
        if let Some(Some((_, criteria))) = killed_by {
            self.react_into(origin, &mut reserved, |player, arena| player.add_killed_by_team(&criteria, arena));
        }
        let mut others = Vec::new();
        self.with_arena(killer, &mut others, |player, arena| player.trigger_kill(PlayerAdvancements::killed_entity, (victim_facts, &blow), arena));
        self.tell_of_killer(killer, &others, (origin, &mut reserved));
        let _ = packets.send(reserved);
        self.flush_signals(killer);
    }

    pub(in crate::game) fn react_into(&mut self, id: ConnectionId, reserved: &mut Vec<Vec<u8>>, act: impl FnOnce(&mut PlayListener, &mut Arena)) {
        let mut others = Vec::new();
        let own = Outbox::new();
        let colliders = self.teleport_facts(id);
        let Game { peers, scoreboard, shared, .. } = self;
        let Some(peer) = peers.get_mut(&id) else {
            return;
        };
        let Listener::Play(player) = &mut peer.listener else {
            return;
        };
        let mut scores = Scores { board: scoreboard, to_others: &mut others };
        let kept = player.set_teleport_facts(colliders);
        act(player, &mut Arena { commands: &own, shared, scores: &mut scores });
        player.set_teleport_facts(kept);
        for command in own.take() {
            match command {
                Command::Send(packet) => reserved.push(packet),
                other => {
                    let _ = peer.commands.send(other);
                }
            }
        }
        self.broadcast_from(id, &others);
    }

    fn tell_of_killer(&self, killer: ConnectionId, packets: &[Vec<u8>], (victim, reserved): (ConnectionId, &mut Vec<Vec<u8>>)) {
        for (id, _) in self.in_game() {
            if id == victim {
                reserved.extend(packets.iter().cloned());
            } else if id != killer {
                for packet in packets {
                    send(&self.peers[&id].commands, packet.clone());
                }
            }
        }
    }

    fn kill_facts_of(&self, id: ConnectionId) -> Option<EntityFacts> {
        self.loot_facts(crate::game::commands::Target::Player(id))
    }

    fn credit_mob_killer(&mut self, origin: ConnectionId, kill: &Kill, packets: oneshot::Sender<Vec<Vec<u8>>>) {
        let Some(level) = self.player(origin).map(PlayListener::level_index) else {
            return;
        };
        let others = (0..self.entities.len()).filter(|other| *other != level);
        let Some((found, facts)) = std::iter::once(level).chain(others).find_map(|other| {
            let store = &self.entities[other];
            store.entity_with_uuid(kill.killer).and_then(|id| store.get(id)).map(|entity| (other, entity))
        })
        .filter(|(_, entity)| mob::state(entity).is_some())
        .map(|(found, entity)| (found, mob::loot_facts(entity, &self.shared.world.levels[found])))
        else {
            return;
        };
        let facts = EntityFacts { dimension: Some(self.shared.world.levels[found].name.clone()), ..facts };
        let blow = self.full_blow(&kill.blow);
        let mut reserved = Vec::new();
        self.react_into(origin, &mut reserved, |player, arena| player.trigger_kill(PlayerAdvancements::killed_by_entity, (facts, &blow), arena));
        let _ = packets.send(reserved);
    }

    pub(in crate::game) fn player_by_profile(&self, uuid: u128) -> Option<ConnectionId> {
        self.in_game().find(|(_, player)| player.profile.id == uuid).map(|(id, _)| id)
    }

    pub(super) fn credit_mob_kill(&mut self, kill: &MobKill) {
        if let Some(credited) = kill.credited
            && let Some(killer) = self.player_by_profile(credited)
        {
            let victim = uuid_to_string(kill.victim);
            let victim_color = team_color(&self.scoreboard, &victim);
            let killer_name = self.player(killer).map(|player| player.profile.name.clone()).unwrap_or_default();
            let killer_color = team_color(&self.scoreboard, &killer_name);
            let credit = Kill {
                killer: credited,
                victim: victim.clone(),
                victim_is_player: false,
                blow: kill.blow.clone(),
            };
            let mut others = Vec::new();
            let killed_by = self.with_arena(killer, &mut others, |player, arena| {
                player.award_kill_score(&credit, victim_color.as_deref(), killer_color.as_deref(), arena)
            });
            self.broadcast_from(killer, &others);
            if let Some(Some((_, criteria))) = killed_by {
                let mut packets = Vec::new();
                let holder = Holder::named(&victim);
                self.scoreboard.for_all_objectives(&criteria, &holder, CriteriaChange::Add(1), &mut packets);
                for packet in &packets {
                    self.broadcast(packet);
                }
            }
            let blow = self.full_blow(&kill.blow);
            let mut others = Vec::new();
            self.with_arena(killer, &mut others, |player, arena| player.trigger_kill(PlayerAdvancements::killed_entity, (kill.facts.clone(), &blow), arena));
            self.broadcast_from(killer, &others);
            self.flush_signals(killer);
        }
        if let Some(source) = kill.killed_by.and_then(|uuid| self.player_by_profile(uuid)) {
            let kind = entity_types()[kill.kind].name;
            let mut others = Vec::new();
            self.with_arena(source, &mut others, |player, arena| player.award_entity_killed(kind, arena));
            self.broadcast_from(source, &others);
        }
    }

    pub(super) fn award_animal_bred(&mut self, cause: u128, (level, parents): (usize, [i32; 2]), child: Option<&calcite_loot::EntityFacts>) {
        let Some(player) = self.player_by_profile(cause) else {
            return;
        };
        let [parent, partner] = parents.map(|id| self.loot_facts(crate::game::commands::Target::Entity(level, id)));
        let parents = parent.as_ref().zip(partner.as_ref()).map(|(parent, partner)| [parent, partner]);
        self.player_suffers(player, |player, arena| player.award_animal_bred(parents, child, arena));
    }

    pub(super) fn award_dealt(&mut self, cause: u128, stat: Custom, amount: i32) {
        let Some(player) = self.player_by_profile(cause) else {
            return;
        };
        let mut others = Vec::new();
        self.with_arena(player, &mut others, |player, arena| player.award_dealt(stat, amount, arena));
        self.broadcast_from(player, &others);
    }

    pub(super) fn remove_body(&mut self, id: ConnectionId, killed: bool) {
        if killed {
            let Game { peers, scoreboard, shared, .. } = self;
            let dying = match peers.get_mut(&id) {
                Some(Peer { listener: Listener::Play(player), .. }) => player.dying(scoreboard, shared).map(|dying| (player.level_index(), dying)),
                _ => None,
            };
            if let Some((level, dying)) = dying {
                self.delisted = Some(id);
                self.run_player_death_hooks(id, level, dying);
                self.delisted = None;
            }
        }
        if self.player_mut(id).is_some_and(PlayListener::remove_body) {
            self.stop_removed_player_riding(id);
            self.remove_dead(id);
        }
    }

    pub(super) fn run_player_death_hooks(&mut self, id: ConnectionId, level: usize, mut dying: Dying) {
        self.run_death_hooks(level, &mut dying);
        if let Some(player) = self.player_mut(id) {
            player.restore_random(dying.random);
        }
    }

    pub(super) fn remove_dead(&mut self, origin: ConnectionId) {
        let Some(player) = self.player(origin) else {
            return;
        };
        let (level, entity, leaver) = (player.level_index(), player.entity_id(), player.leaver(&self.scoreboard, &self.shared.settings.tracking.waypoint_style));
        self.shared.world.levels[level].chunk_map.remove_player(entity as PlayerId);
        self.forget_seen(origin, level);
        self.untrack_entity(origin, level, entity);
        self.leave_waypoints(origin, level, leaver);
        self.remove_menus(origin, true);
        if let Some(uuid) = self.player(origin).map(PlayListener::uuid) {
            self.rebind_kill_credits(uuid);
        }
    }

    pub(super) fn with_arena<T>(
        &mut self,
        id: ConnectionId,
        others: &mut Vec<Vec<u8>>,
        act: impl FnOnce(&mut PlayListener, &mut Arena) -> T,
    ) -> Option<T> {
        let colliders = self.teleport_facts(id);
        let Game {
            peers,
            scoreboard,
            shared,
            ..
        } = self;
        let peer = peers.get_mut(&id)?;
        let Listener::Play(player) = &mut peer.listener else {
            return None;
        };
        let mut scores = Scores {
            board: scoreboard,
            to_others: others,
        };
        let mut arena = Arena {
            commands: &peer.commands,
            shared,
            scores: &mut scores,
        };
        let kept = player.set_teleport_facts(colliders);
        let result = act(player, &mut arena);
        player.set_teleport_facts(kept);
        Some(result)
    }
}
