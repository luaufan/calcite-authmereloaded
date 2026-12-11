use calcite_data::entity_types;
use calcite_items::EquipmentSlot;
use calcite_data::game_rule_ids::{FORGIVE_DEAD_PLAYERS, SHOW_DEATH_MESSAGES};
use calcite_loot::EntityFacts;
use calcite_protocol::{play, plain_text};
use tokio::sync::oneshot;

use super::advancements::{KillingBlow, Killing, PlayerAdvancements, Rewards};
use super::combat::{Arena, DamageSource, DeathPlace};
use super::combat_tracker::Victim;
use super::sight::{Hearers, Signal};
use super::stats::Custom;
use super::{PlayListener, SPECTATOR};
use crate::game::Shared;
use crate::game::entities::{DeathHooks, Dying, Entities};
use crate::game::explosion::Source;
use crate::game::scoreboard::{CriteriaChange, Scoreboard, Visibility};
use crate::game::send;
use crate::game::text::Text;
use crate::game::undelivered::{self, SystemChat};
use crate::log;
use crate::messages::Command;
const ARMOR_SLOTS: [EquipmentSlot; 4] = [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head];
const DEATH_EVENT: u8 = 3;
const REMOVE_EVENT: u8 = 60;
const DEATH_TICKS: i32 = 20;
const DEATH_COUNT: &str = "deathCount";
const KILLED_BY: &str = "minecraft:killed_by";
const KILLED: &str = "minecraft:killed";

pub type KillTrigger = fn(&mut PlayerAdvancements, &Killing, &mut Rewards);

pub struct Kill {
    pub killer: u128,
    pub victim: String,
    pub victim_is_player: bool,
    pub blow: KillingBlow,
}

impl PlayListener {
    pub(super) fn die(&mut self, source: &DamageSource, arena: &mut Arena) {
        let consumed = self.signal_death(source, arena);
        let name = self.display_name(arena.scores.board);
        if arena.shared.world.rules.boolean(SHOW_DEATH_MESSAGES) {
            let credit = self.combat.kill_credit().cloned();
            let victim = Victim {
                name: &name,
                alive: self.alive(),
                age: self.timers.age,
                kill_credit: credit.as_ref(),
            };
            let message = self.combat.tracker.death_message(&victim);
            let _ = arena.commands.send(undelivered::combat_kill(self.entity_id, &message, name));
            self.broadcast_death_message(&message, arena);
        } else {
            let _ = arena.commands.send(undelivered::combat_kill(self.entity_id, &Text::empty().into_tag(), name));
        }
        self.remove_entities_on_shoulder(arena.shared);
        if arena.shared.world.rules.boolean(FORGIVE_DEAD_PLAYERS) {
            let block = self.movement.body.position.map(|axis| axis.floor() as i32);
            self.signal(Signal::ForgiveDead(block));
        }
        if self.game_mode != SPECTATOR {
            self.drop_all_death_loot(consumed, source, arena);
        }
        let queued = arena.scores.to_others.len();
        self.update_criteria(DEATH_COUNT, CriteriaChange::Add(1), arena.commands, arena.scores);
        self.signal_scores(queued, arena.scores);
        let mut rose = false;
        if let Some((killer, kind)) = self.combat.kill_credit().map(|credit| (credit.uuid, credit.kind)) {
            let queued = arena.scores.to_others.len();
            self.award_named_stat(KILLED_BY, entity_types()[kind].name, 1, arena.commands, arena.scores);
            self.signal_scores(queued, arena.scores);
            let (packets, reserved) = oneshot::channel();
            let _ = arena.commands.send(Command::Reserved(reserved));
            let kill = Kill {
                killer,
                victim: self.profile.name.clone(),
                victim_is_player: true,
                blow: source.blow(),
            };
            self.signal(Signal::Killed(Box::new(kill), packets));
            if crate::game::entities::mob::killed_by_wither(kind) {
                self.signal(Signal::WitherRose(self.position()));
                rose = true;
            }
        }
        let event = play::entity_event(self.entity_id, DEATH_EVENT);
        if rose {
            self.signal(Signal::Own(event.clone()));
        } else {
            send(arena.commands, event.clone());
        }
        self.signal(Signal::ToTrackers(event));
        let queued = arena.scores.to_others.len();
        self.award_stat(Custom::Deaths, 1, arena.commands, arena.scores);
        self.reset_stat(Custom::TimeSinceDeath, arena.commands, arena.scores);
        self.reset_stat(Custom::TimeSinceRest, arena.commands, arena.scores);
        self.signal_scores(queued, arena.scores);
        self.timers.fire = self.timers.fire.min(0);
        self.entity_data.set_ticks_frozen(0);
        self.entity_data.set_on_fire(false);
        self.recheck_combat(arena);
        let position = self.movement.body.position.map(|axis| axis.floor() as i32);
        self.combat.last_death = Some(DeathPlace {
            dimension: arena.shared.world.levels[self.level].name.clone(),
            position,
        });
        self.movement.mark_unloaded_after_death();
    }

    fn broadcast_death_message(&mut self, message: &calcite_nbt::Tag, arena: &Arena) {
        let chat = SystemChat::new(message, false);
        let team = arena.scores.board.team_of(&self.profile.name);
        let visibility = team.map_or(Visibility::Always, |team| team.death_message_visibility);
        let team_name = team.map(|team| team.name.clone());
        let hearers = match (visibility, team_name) {
            (Visibility::Never, _) => return,
            (Visibility::HideForOtherTeams, Some(team)) => Hearers::Team(team),
            (Visibility::HideForOwnTeam, Some(team)) => Hearers::OutsideTeam(team),
            _ => {
                log::info(&format!("System chat: {}", plain_text(message)));
                if self.accepts_system_chat() {
                    let _ = arena.commands.send(chat.command(true));
                }
                Hearers::All
            }
        };
        self.signal(Signal::DeathMessage(chat, hearers));
    }

    pub(super) fn tick_death(&mut self, arena: &Arena, entities: &mut Entities) {
        if !self.dead_or_dying() {
            return;
        }
        self.combat.death_time += 1;
        if self.combat.death_time >= DEATH_TICKS && !self.combat.removed {
            let event = play::entity_event(self.entity_id, REMOVE_EVENT);
            send(arena.commands, event.clone());
            self.signal(Signal::ToTrackers(event));
            if let Some(dying) = self.dying(arena.scores.board, arena.shared) {
                self.signal(Signal::DeathHooks(Box::new(dying)));
            }
            self.remove_body();
            self.stop_riding_removed(entities, arena.shared, arena.commands);
            self.signal(Signal::Removed);
        }
    }

    pub fn remove_body(&mut self) -> bool {
        if self.combat.removed {
            return false;
        }
        self.combat.removed = true;
        self.effects.take_all();
        self.levitation_start = None;
        self.falls.forget_body();
        self.chunks.forget_all();
        true
    }

    pub fn dying(&mut self, board: &Scoreboard, shared: &Shared) -> Option<Dying> {
        if self.combat.removed {
            return None;
        }
        let hooks = DeathHooks::of(|effect| self.effects.has(effect))?;
        let source = Source {
            id: self.entity_id,
            kind: *super::inside::PLAYER,
            uuid: self.uuid(),
            name: self.display_name(board),
            position: self.position(),
            in_water: self.in_water(),
            projectile_fire: None,
        };
        let random = std::mem::replace(&mut self.random, calcite_random::LegacyRandom::new(0));
        Some(Dying { hooks, source, area: self.bounding_box(shared), height: self.dimensions(shared).height, silent: self.entity_data.silent(), player: true, random })
    }

    pub fn restore_random(&mut self, random: calcite_random::LegacyRandom) {
        self.random = random;
    }

    pub fn is_removed(&self) -> bool {
        self.combat.removed
    }

    pub fn award_kill_score(&mut self, kill: &Kill, victim_team_color: Option<&str>, killer_team_color: Option<&str>, arena: &mut Arena) -> Option<(String, String)> {
        self.update_criteria("totalKillCount", CriteriaChange::Add(1), arena.commands, arena.scores);
        if kill.victim_is_player {
            self.award_stat(Custom::PlayerKills, 1, arena.commands, arena.scores);
            self.update_criteria("playerKillCount", CriteriaChange::Add(1), arena.commands, arena.scores);
        } else {
            self.award_stat(Custom::MobKills, 1, arena.commands, arena.scores);
        }
        if let Some(color) = victim_team_color {
            self.update_criteria(&format!("teamkill.{color}"), CriteriaChange::Add(1), arena.commands, arena.scores);
        }
        killer_team_color.map(|color| (kill.victim.clone(), format!("killedByTeam.{color}")))
    }

    pub fn trigger_kill(&mut self, fire: KillTrigger, (entity, blow): (EntityFacts, &KillingBlow), arena: &mut Arena) {
        let level = &arena.shared.world.levels[self.level];
        let killing = Killing { entity, blow, origin: self.movement.body.position, level };
        self.trigger(arena, |advancements, rewards| fire(advancements, &killing, rewards));
    }

    pub fn keeper(&self) -> crate::game::entities::mob::Keeper {
        let combat = &self.combat;
        crate::game::entities::mob::Keeper {
            id: self.entity_id(),
            uuid: self.uuid(),
            last_damage: combat.last_damage,
            hurt_by: combat.last_hurt_by_mob.map(|(uuid, _)| uuid),
            hurt_by_time: combat.last_hurt_by_mob.map_or(0, |(_, stamp)| stamp as i32),
            hurt: combat.last_hurt_mob.map(|(id, _)| id),
            hurt_time: combat.last_hurt_mob.map_or(0, |(_, stamp)| stamp as i32),
            sleeping: self.is_sleeping(),
            sleep_timer: self.timers.sleep_timer,
            perch: crate::game::entities::mob::Perch {
                flying: self.abilities.flying(),
                in_water: self.in_water(),
                in_powder_snow: self.timers.in_powder_snow,
                takes_rider: self.can_take_shoulder_entity() && self.has_free_shoulder(),
            },
            piglin_safe_armor: ARMOR_SLOTS.into_iter().any(|slot| self.inventory.item_by_slot(slot).is_some_and(crate::game::entities::mob::nether::piglin_safe_armor)),
        }
    }

    pub fn remember_hurt_mob(&mut self, target: Option<i32>) {
        self.stir();
        let age = self.timers.age;
        self.combat.last_hurt_mob = target.map(|id| (id, age));
    }

    pub fn award_animal_bred(&mut self, parents: Option<[&calcite_loot::EntityFacts; 2]>, child: Option<&calcite_loot::EntityFacts>, arena: &mut Arena) {
        self.award_stat(Custom::AnimalsBred, 1, arena.commands, arena.scores);
        let Some(parents) = parents else {
            return;
        };
        let level = &arena.shared.world.levels[self.level];
        let origin = self.movement.body.position;
        self.trigger(arena, |advancements, rewards| advancements.bred_animals(parents, child, (origin, level), rewards));
    }

    pub fn award_dealt(&mut self, stat: Custom, amount: i32, arena: &mut Arena) {
        self.award_stat(stat, amount, arena.commands, arena.scores);
    }

    pub fn award_entity_killed(&mut self, kind: &str, arena: &mut Arena) {
        self.award_named_stat(KILLED, kind, 1, arena.commands, arena.scores);
    }

    pub fn add_killed_by_team(&self, criteria: &str, arena: &mut Arena) {
        self.update_criteria(criteria, CriteriaChange::Add(1), arena.commands, arena.scores);
    }
}

pub fn team_color(board: &Scoreboard, name: &str) -> Option<String> {
    let index = board.team_of(name)?.color?;
    Some(crate::game::component::NAMED_COLORS[index].to_owned())
}
