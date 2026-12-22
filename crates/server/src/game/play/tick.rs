use calcite_math::JavaFloat;
use crate::outbox::Outbox;
use crate::clock::Moment;

use calcite_loot::EntityParams;
use calcite_data::game_rule_ids::{NATURAL_HEALTH_REGENERATION, SHOW_ADVANCEMENT_MESSAGES};
use calcite_protocol::Component;
use calcite_protocol::play;


use super::pickup::Toucher;
use crate::game::sleepers::Dormitory;
use crate::game::entities::{Hearing, Reach};

use super::advancements::{Announcer, Broadcast, PlayerAdvancements, Rewards};
use super::chatting::Followup;
use super::combat::Arena;
use super::enchanted_location::Grounds;
use super::food::Regeneration;
use super::item_use::UseContext;
use super::sight::Signal;
use super::pose::{Pose, Stance, Surroundings, player_pose};
use super::scores::Scores;
use super::stats::Custom;
use super::{CREATIVE, MILLIS_PER_MINUTE, PlayListener, SPECTATOR, accepts_system_chat};
use crate::game::scoreboard::Scoreboard;
use crate::game::{Shared, send, translatable};

const PEACEFUL: u8 = 0;
const LOCATION_INTERVAL: u32 = 20;
const COMBAT_RECHECK_INTERVAL: u32 = 20;
const MAX_POSITION_OFFSET: f64 = 2.999_999_9e7;

pub struct Used {
    old_position: [f64; 3],
    regeneration: Regeneration,
}

pub enum Stage {
    Start,
    Ticked(Used),
    Placed(Used),
    Used(Used),
    Equipped(Used),
    Rechecked(Used),
    Paused(Halfway),
    Inside(Halfway),
}

pub struct Halfway {
    regeneration: Regeneration,
    before_travel: crate::physics::Aabb,
    ai: bool,
    paused: bool,
}

impl PlayListener {
    pub fn tick_client_load_timeout(&mut self) {
        self.movement.tick_load_timeout();
    }

    pub fn begin_entity_tick(
        &mut self,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        announcements: &mut Vec<Broadcast>,
        followups: &mut Vec<Followup>,
    ) {
        self.timers.tick_common();
        self.timers.tick_warden_tracker();
        self.tick_damage_cooldown();
        if let Err(thrown) = self.broadcast_inventory_or_throw(commands, shared, scores.board, announcements) {
            crate::crash_report::crash(crate::crash_report::TICKING_ENTITY, thrown);
        }
        self.close_invalid_menu(commands, shared, scores, followups);
    }

    pub fn tick_entity(
        &mut self,
        commands: &Outbox,
        shared: &mut Shared,
        scores: &mut Scores,
        announcements: &mut Vec<Broadcast>,
        vehicle_in_lava: bool,
    ) {
        let board = &*scores.board;
        let levitated = self.levitation_start.map(|(start, since)| (start, self.timers.age as i32 - since));
        let position = self.movement.body.position;
        let fell = self.take_fall();
        let blasted = self.track_start_falling();
        let ridden = self.falls.ride(position, vehicle_in_lava);
        if fell.is_some() || levitated.is_some() || blasted.is_some() || ridden.is_some() || self.advancements.awaits_tick() {
            let (advancements, mut rewards) = self.rewards(commands, shared, board, announcements);
            if let Some(start) = fell {
                advancements.fall_from_height(start, position, &mut rewards);
            }
            advancements.tick(&mut rewards);
            if let Some((start, duration)) = levitated {
                advancements.levitation(start, position, duration, &mut rewards);
            }
            if let Some((impact, cause)) = &blasted {
                advancements.fall_after_explosion((*impact, position), cause.as_deref(), &mut rewards);
            }
            if let Some(start) = ridden {
                advancements.ride_entity_in_lava(start, position, &mut rewards);
            }
        }
        let play = &shared.settings.play;
        self.attributes
            .update_interaction_ranges(self.game_mode == CREATIVE, play);
        self.attributes.update_waypoint_range(
            self.entity_data.pose() == Pose::Crouching,
            play.waypoint_crouch_bonus,
        );
        if self.advancements.has_pending_rewards() {
            self.advancements.defer_flush();
        } else if let Some(packet) = self.advancements.flush(true) {
            send(commands, packet);
        }
        if let Some(packet) = self.carried.dirty_post_effects_packet() {
            send(commands, packet);
        }
    }

    pub fn begin_tick(&mut self, commands: &Outbox, shared: &mut Shared, dormitory: Option<&mut Dormitory>) {
        self.send_block_ack(commands);
        self.movement.begin_tick();
        if self.spectating_unloaded(shared, commands) {
            return;
        }
        self.timers.tick_sleep(self.is_sleeping());
        self.tick_bed(dormitory, commands, shared);
        self.swinging.tick();
    }

    pub fn tick_connection(
        &mut self,
        (now, halfway): (u64, Halfway),
        commands: &Outbox,
        shared: &mut Shared,
        (announcements, followups): (&mut Vec<Broadcast>, &mut Vec<Followup>),
        scores: &mut Scores,
        reach: &mut Reach,
    ) -> Option<Component> {
        if let Some(reason) = self.finish_tick_player(halfway, commands, shared, (announcements, followups), scores, reach) {
            return Some(reason);
        }
        self.tick_throttles(now, commands, shared)
    }

    pub fn award_paused_tick(&mut self, commands: &Outbox, scores: &mut Scores) {
        self.award_stat(Custom::TotalWorldTime, 1, commands, scores);
    }

    pub fn tick_paused(&mut self, now: u64, commands: &Outbox, shared: &mut Shared) -> Option<Component> {
        self.send_block_ack(commands);
        self.tick_throttles(now, commands, shared)
    }

    fn tick_throttles(&mut self, now: u64, commands: &Outbox, shared: &mut Shared) -> Option<Component> {
        let interval = shared.settings.keep_alive_millis;
        let owner = shared.players.is_owner(self.profile.id);
        let timeout = self.keep_alive.tick(shared.millis(Moment::now()), interval, owner, |challenge| {
            send(commands, play::keep_alive(challenge));
        });
        if timeout.is_some() {
            return timeout;
        }
        self.chatting.tick();
        self.menus.tick();
        self.suggestions.tick();
        let idle_minutes = shared.properties.player_idle_timeout;
        if idle_minutes > 0
            && now.saturating_sub(self.last_action) > idle_minutes as u64 * MILLIS_PER_MINUTE
            && !self.has_won_game()
        {
            return Some(translatable("multiplayer.disconnect.idling"));
        }
        None
    }

    pub fn tick_stage(
        &mut self,
        stage: Stage,
        commands: &Outbox,
        shared: &mut Shared,
        announcements: &mut Vec<Broadcast>,
        scores: &mut Scores,
        reach: &mut Reach,
    ) -> Stage {
        match stage {
            Stage::Start => self.tick_enchanted(commands, shared, scores, reach),
            Stage::Ticked(used) => {
                self.tick_until_placed(commands, shared, scores, reach);
                Stage::Placed(used)
            }
            Stage::Placed(used) => {
                self.tick_until_used(commands, shared, announcements, scores, reach);
                Stage::Used(used)
            }
            Stage::Used(used) => {
                self.tick_equipment(commands, shared, scores, reach);
                Stage::Equipped(used)
            }
            Stage::Equipped(used) => {
                if self.timers.age.is_multiple_of(COMBAT_RECHECK_INTERVAL) {
                    self.recheck_combat(&Arena { commands, shared, scores });
                }
                Stage::Rechecked(used)
            }
            Stage::Rechecked(used) => Stage::Inside(self.tick_until_inside(used, commands, shared, announcements, scores, reach)),
            Stage::Paused(halfway) | Stage::Inside(halfway) => Stage::Inside(halfway),
        }
    }

    fn tick_enchanted(&mut self, commands: &Outbox, shared: &mut Shared, scores: &mut Scores, reach: &mut Reach) -> Stage {
        let old_position = self.movement.body.position;
        let regeneration = Regeneration {
            peaceful: shared.difficulty() == PEACEFUL,
            difficulty: shared.difficulty(),
            natural: shared.world.rules.boolean(NATURAL_HEALTH_REGENERATION),
        };
        if self.spectating_unloaded(shared, commands) {
            let before_travel = self.bounding_box(shared);
            return Stage::Paused(Halfway { regeneration, before_travel, ai: false, paused: true });
        }
        self.tick_enchantments(&mut Grounds { commands, shared, scores, obstacles: reach.obstacles });
        Stage::Ticked(Used { old_position, regeneration })
    }

    fn tick_until_placed(&mut self, commands: &Outbox, shared: &mut Shared, scores: &mut Scores, reach: &mut Reach) {
        self.tick_fluids(shared, commands);
        self.burn(&mut Arena { commands, shared, scores });
        self.timers.tick_base(&mut self.entity_data);
        self.check_below_world(&mut Arena { commands, shared, scores });
        self.tick_placed(&mut Grounds { commands, shared, scores, obstacles: reach.obstacles }, reach.entities);
    }

    fn tick_until_used(
        &mut self,
        commands: &Outbox,
        shared: &mut Shared,
        announcements: &mut Vec<Broadcast>,
        scores: &mut Scores,
        reach: &mut Reach,
    ) {
        self.tick_living(&mut Arena { commands, shared, scores }, reach.entities);
        self.end_first_tick();
        let hearing = Some(Hearing { hearers: reach.hearers, outlets: reach.outlets });
        let entities = Some(&mut *reach.entities);
        self.tick_using_item(&mut UseContext { commands, shared, scores, announcements, hearing, entities });
    }

    fn tick_equipment(&mut self, commands: &Outbox, shared: &mut Shared, scores: &mut Scores, reach: &mut Reach) {
        self.timers.decay_arrows(&mut self.entity_data);
        self.timers.decay_stingers(&mut self.entity_data);
        let detected = self.equipment.detect_changes(self.entity_id, &self.inventory, &mut self.attributes);
        for packet in &detected.packets {
            reach.send_to_trackers(self.entity_id, packet);
        }
        self.relocate_equipment(&detected.changed, &mut Grounds { commands, shared, scores, obstacles: reach.obstacles });
    }

    fn tick_until_inside(
        &mut self,
        Used { old_position, regeneration }: Used,
        commands: &Outbox,
        shared: &mut Shared,
        announcements: &mut Vec<Broadcast>,
        scores: &mut Scores,
        reach: &mut Reach,
    ) -> Halfway {
        let ai = !self.is_removed();
        let before_travel = self.bounding_box(shared);
        if !ai {
            return Halfway { regeneration, before_travel, ai, paused: false };
        }
        self.food
            .regenerate_peacefully(self.timers.age, &regeneration, self.max_health(), &mut self.entity_data);
        self.tick_inventory(&mut shared.world, reach.carriers);
        self.update_fall_flying(commands, shared, scores);
        let airborne = self.game_mode == SPECTATOR || self.vehicle.is_some();
        let before_travel = self.bounding_box(shared);
        let climbed_off = self.situated_loading(shared, commands, |movement, situation| {
            if airborne {
                let context = movement.body.collision_context(&situation.physique);
                movement.body.set_on_ground(&situation.place, &context, false);
            }
            let (place, physique) = (&situation.place, &situation.physique);
            let climbed_off = movement.body.glide_ends_climbing(place, physique);
            movement.body.travel(place, physique);
            climbed_off
        });
        if climbed_off {
            self.entity_data.stop_fall_flying();
        }
        self.hit_wall(&mut Arena { commands, shared, scores });
        self.count_fall_flying();
        self.apply_block_effects((commands, shared, scores), announcements, old_position);
        Halfway { regeneration, before_travel, ai, paused: false }
    }

    fn finish_tick_player(
        &mut self,
        Halfway { regeneration, before_travel, ai, paused }: Halfway,
        commands: &Outbox,
        shared: &mut Shared,
        (announcements, followups): (&mut Vec<Broadcast>, &mut Vec<Followup>),
        scores: &mut Scores,
        reach: &mut Reach,
    ) -> Option<Component> {
        if !paused {
            self.finish_player_tick(&before_travel, ai, &regeneration, (commands, &mut *shared, &mut *scores, &mut *announcements, followups), reach);
        }
        self.send_map_updates(commands, &mut shared.world.maps.lock());
        self.vitals
            .send_health(commands, &self.entity_data, &self.food);
        self.record_vitals(commands, scores);
        self.vitals.send_experience(commands);
        if self.timers.age.is_multiple_of(LOCATION_INTERVAL) {
            self.trigger_location(commands, shared, scores.board, announcements);
        }
        let kicked = self.situated(shared, commands, |movement, situation| {
            movement.end_tick(situation)
        });
        kicked.or_else(|| self.watch_vehicle(reach.entities))
    }

    fn spectating_unloaded(&mut self, shared: &Shared, commands: &Outbox) -> bool {
        self.game_mode == SPECTATOR && self.situated(shared, commands, |movement, situation| movement.body.touching_unloaded_chunk(&situation.place))
    }

    fn finish_player_tick(
        &mut self,
        before_travel: &crate::physics::Aabb,
        ai: bool,
        regeneration: &Regeneration,
        (commands, shared, scores, announcements, followups): (&Outbox, &mut Shared, &mut Scores, &mut Vec<Broadcast>, &mut Vec<Followup>),
        reach: &mut Reach,
    ) {
        if ai {
            self.finish_ai_step(before_travel, (commands, &mut *shared, &mut *scores, &mut *announcements), reach);
        }
        self.refresh_dirty_attributes();
        self.timers.tick_impulse_grace();
        self.clamp_to_world_edge();
        self.tick_attacking();
        self.tick_turtle_helmet(&mut Arena { commands, shared, scores });
        for packet in self.item_use.tick_cooldowns() {
            send(commands, packet);
        }
        self.update_pose(shared);
        self.close_invalid_menu(commands, shared, scores, followups);
        if self.food.tick(regeneration, self.max_health(), &mut self.entity_data) {
            self.starve(&mut Arena { commands, shared, scores });
        }
        self.award_tick_stats(commands, scores);
    }

    fn clamp_to_world_edge(&mut self) {
        let [x, y, z] = self.movement.body.position;
        let edge = |axis: f64| axis.java_clamp(-MAX_POSITION_OFFSET, MAX_POSITION_OFFSET);
        if edge(x) != x || edge(z) != z {
            self.movement.body.set_position([edge(x), y, edge(z)]);
        }
    }

    fn finish_ai_step(
        &mut self,
        before_travel: &crate::physics::Aabb,
        (commands, shared, scores, announcements): (&Outbox, &mut Shared, &mut Scores, &mut Vec<Broadcast>),
        reach: &mut Reach,
    ) {
        self.tick_freezing(&mut Arena { commands, shared, scores });
        let after_travel = self.bounding_box(shared);
        if let Some(strike) = self.tick_spin(before_travel, &after_travel, (reach.entities, reach.rivals)) {
            self.signal(Signal::SpinAttack(strike));
        }
        self.push_entities(&mut Arena { commands, shared, scores }, reach);
        self.movement.body.head = self.movement.body.rotation[0];
        self.attributes.read_movement_speed();
        let mut toucher = Toucher {
            commands,
            shared: &mut *shared,
            scores,
            announcements,
        };
        self.touch_nearby(reach, &mut toucher);
        self.handle_shoulder_entities(commands, shared, reach.entities);
    }

    pub(super) fn rewards<'a>(
        &'a mut self,
        commands: &'a Outbox,
        shared: &'a Shared,
        board: &'a Scoreboard,
        announcements: &'a mut Vec<Broadcast>,
    ) -> (&'a mut PlayerAdvancements, Rewards<'a>) {
        let player = self.advancements.has_player_conditions().then(|| EntityParams { this: self.loot_facts(shared), ..EntityParams::default() });
        let rewards = Rewards {
            recipe_book: &mut self.recipe_book,
            vitals: &mut self.vitals,
            entity_data: &mut self.entity_data,
            age: self.timers.age,
            level: self.level,
            position: self.movement.body.position,
            sound_seeds: &shared.world.levels[self.level].sound_seeds,
            commands,
            announcer: Announcer {
                player: &self.profile,
                team: board.team_of(&self.profile.name),
                enabled: shared.world.rules.boolean(SHOW_ADVANCEMENT_MESSAGES),
                to_self: accepts_system_chat(&self.information),
                to_others: announcements,
            },
            executing: shared.executing,
            player,
            here: &shared.world.levels[self.level],
        };
        (&mut self.advancements, rewards)
    }

    fn trigger_location(
        &mut self,
        commands: &Outbox,
        shared: &Shared,
        board: &Scoreboard,
        announcements: &mut Vec<Broadcast>,
    ) {
        if !self.advancements.listens_to_location() {
            return;
        }
        let player = EntityParams { this: self.loot_facts(shared), ..EntityParams::default() };
        let (advancements, mut rewards) = self.rewards(commands, shared, board, announcements);
        advancements.location(&player, &mut rewards);
    }

    fn award_tick_stats(&mut self, commands: &Outbox, scores: &mut Scores) {
        self.award_stat(Custom::PlayTime, 1, commands, scores);
        self.award_stat(Custom::TotalWorldTime, 1, commands, scores);
        if self.entity_data.health() > 0.0 {
            self.award_stat(Custom::TimeSinceDeath, 1, commands, scores);
        }
        if self.entity_data.shift_key_down() {
            self.award_stat(Custom::SneakTime, 1, commands, scores);
        }
        if !self.is_sleeping() {
            self.award_stat(Custom::TimeSinceRest, 1, commands, scores);
        }
    }

    fn update_pose(&mut self, shared: &Shared) {
        let context = self.collision_context();
        let surroundings = Surroundings {
            world: &shared.world,
            level: self.level,
            position: self.movement.body.position,
            poses: &shared.settings.play.poses,
            scale: self.attributes.scale(),
            context: &context,
            colliders: &self.movement.body.colliders,
        };
        let stance = Stance {
            sleeping: self.entity_data.sleeping_pos().is_some(),
            swimming: self.is_swimming(),
            fall_flying: self.entity_data.fall_flying(),
            spin_attack: self.entity_data.spin_attack(),
            shift_key_down: self.entity_data.shift_key_down(),
            flying: self.abilities.flying(),
            spectator: self.game_mode == SPECTATOR,
            passenger: self.vehicle.is_some(),
        };
        if let Some(pose) = player_pose(&surroundings, &stance) {
            self.set_pose(pose);
        }
    }
}
