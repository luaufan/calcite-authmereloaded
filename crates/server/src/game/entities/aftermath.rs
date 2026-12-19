use calcite_data::game_rule_ids::MOB_DROPS;
use calcite_loot::{LootTable, loot_table};
use calcite_protocol::play::{self, SimpleParticles};
use calcite_items::ItemStack;
use calcite_loot::{EntityFacts, EntityParams, Escaped, LootParams, roll};
use calcite_random::{LegacyRandom, RandomSource};

use super::mob::{self, DeathLoot};
use super::Behavior;
use super::entity::Entity;
use super::members::Member;
use crate::game::explosion::Source;
use crate::game::fall_rules::{EGG_CHANCE, tramples};
use crate::game::play::{Culprit, DamageSource, Tamer};
use super::tick::Effect;
use crate::game::Game;
use crate::game::mounting::Mount;
use crate::log;
use crate::world::World;
use crate::world::explorer_maps::Exploring;

const THROW_PITCH: f32 = 0.4;
const THROW_PITCH_SPREAD: f32 = 0.4;
const THROW_PITCH_BASE: f32 = 0.8;

impl Game {
    pub(in crate::game) fn apply_entity_effects(&mut self, level: usize, id: i32, position: [f64; 3], effects: Vec<Effect>) -> bool {
        let mut discarded = false;
        for effect in effects {
            match effect {
                Effect::ToTrackers(packet) => self.send_to_entity_trackers(level, id, &packet),
                Effect::DestroyBlock(block) => self.destroy_block_by_mob(level, id, block),
                Effect::Wield(slot, stack) => self.wield(level, id, slot, stack),
                Effect::SetBlock(block, state, flags) => {
                    self.shared.world.levels[level].set_block(block, state, flags);
                    self.send_level_events(level);
                }
                Effect::CompostAtJobSite => self.compost_at_job_site(level, id),
                Effect::EnsureOffers => {
                    self.ensure_villager_offers(level, id);
                    self.think_now(level, id, |ctx| ctx.resume_behaviors());
                }
                Effect::Reprice(reprice) => self.reprice_for_trader(level, id, *reprice),
                Effect::Witnessed(witnessed) => self.tell_witnesses(level, &witnessed),
                Effect::CatchUpDemand(missed) => {
                    if let Some(villager) = self.entities[level].unmoved_mut(id).and_then(mob::villager_of_mut) {
                        villager.catch_up_demand(missed);
                    }
                }
                Effect::VillagerFood(villager, food) => {
                    if let Some(other) = self.entities[level].unmoved_mut(villager).and_then(mob::villager_of_mut) {
                        other.food_level = food as i8;
                    }
                }
                Effect::VillagerItemsEaten(villager, slot, count) => {
                    if let Some(other) = self.entities[level].unmoved_mut(villager).and_then(mob::villager_of_mut) {
                        other.inventory.remove(slot, count);
                    }
                }
                Effect::Gossip(other, time, learned) => self.villager_gossip(level, id, other, time, learned),
                Effect::VillagerBirth(birth) => self.villager_birth(level, id, &birth),
                Effect::DropChance(slot, chance) => {
                    if let Some(Behavior::Mob(held)) = self.entities[level].unmoved_mut(id).map(|entity| &mut entity.behavior) {
                        held.equipment.set_drop_chance(slot, chance);
                    }
                }
                Effect::ThrowGift(table, target) => self.throw_gift(level, id, &table, target),
                Effect::Barter(target) => self.barter(level, id, target),
                Effect::RingBell(bell) => {
                    let source = self.entities[level].get(id).map(super::vibration_source);
                    self.shared.world.levels[level].ring_bell(bell, None, source);
                    self.send_level_events(level);
                }
                Effect::StartSleeping(bed) => self.mob_start_sleeping(level, id, bed),
                Effect::LeaveBed(bed, destroyed) => self.mob_leave_bed(level, bed, destroyed),
                Effect::DoorOpen(door, open) => {
                    let source = self.entities[level].get(id).map(super::vibration_source);
                    self.shared.world.levels[level].set_door_open_by(door, open, source);
                    self.send_level_events(level);
                }
                Effect::EventOf(other, event) => self.send_to_entity_trackers(level, other, &calcite_protocol::play::entity_event(other, event)),
                Effect::Drop(stack) => self.spawn_at_location(level, stack, position),
                Effect::DropAt(stack, at) => self.spawn_at_location(level, stack, at),
                Effect::StruckDrop(stack, at) => self.spawn_struck_drop(level, stack, at),
                Effect::Loose(stack, at) => self.spawn_loose(level, stack, at),
                Effect::DropLasting(stack) => self.spawn_lasting_at_location(level, stack, position),
                Effect::BossRenamed => self.refresh_boss_name(level, id),
                Effect::WitherBlast(center) => self.wither_blast(level, id, center),
                Effect::GlobalLevelEvent(event, block, data) => self.global_level_event(level, event, block, data),
                Effect::WitherSkull(shot) => self.shoot_wither_skull(level, id, &shot),
                Effect::WitherBreak(area) => self.wither_break_blocks(level, id, &area),
                Effect::WitherRose(at) => self.create_wither_rose(level, at),
                Effect::SkullBite(bite) => self.wither_skull_bite(level, id, &bite),
                Effect::Pop(pos, stack) => {
                    self.shared.world.levels[level].pop_resource(pos, stack);
                    self.spawn_block_drops(level);
                }
                Effect::PickedUp(item, count) => self.take_picked_up(level, item, id, count),
                Effect::ThrownPickup(item) => self.trigger_thrown_pickup(level, item, id),
                Effect::Sound(sound, source) => self.play_footstep(level, &sound, source, None),
                Effect::HeldSound(step, source) => self.play_held(level, &step.sound, source, step.position, (step.volume, step.pitch), None),
                Effect::Explode(explosion) => self.explode(level, *explosion),
                Effect::Discard => {
                    discarded = true;
                    self.discard_entity(level, id);
                }
                Effect::Die => {
                    discarded = true;
                    self.remove_killed(level, id);
                }
                Effect::CubeStrike(cube) => self.cube_strike(level, cube, Member::Entity(id)),
                Effect::SulfurContact(target, hits) => self.sulfur_contact_member(level, id, target, hits),
                Effect::Eject => self.eject_passengers(level, id),
                Effect::Loot(mut loot) => {
                    self.complete_own_facts(level, id, &mut loot.this);
                    match self.drop_death_loot(level, &loot) {
                        Ok(_) => {}
                        Err(escaped) if self.loot_trap.armed => {
                            self.loot_trap.thrown = Some(escaped);
                            break;
                        }
                        Err(escaped) => crate::uncaught::uncaught(Err(escaped)),
                    }
                }
                Effect::Dying => {
                    if let Some(entity) = self.entities[level].unmoved_mut(id) {
                        entity.data.set_dying();
                    }
                }
                Effect::KilledBy(killer, mut loot) => {
                    self.complete_own_facts(level, id, &mut loot.this);
                    self.killed_entity(level, killer, &loot);
                }
                Effect::Cloud(cloud) => self.spawn_effect_cloud(level, &cloud),
                Effect::Experience(at, amount) => self.award_experience(level, at, amount),
                Effect::TeleportOwner(to) => self.teleport_pearl_owner(level, id, to),
                Effect::Splash(splash, struck) => self.splash_potion(level, id, &splash, struck),
                Effect::Linger(radius) => self.linger(level, id, radius),
                Effect::Breath(breath) => self.spawn_breath(level, &breath),
                Effect::Kill(mut kill) => {
                    self.complete_own_facts(level, id, &mut kill.facts);
                    self.credit_mob_kill(&kill);
                }
                Effect::Log(line) => log::info(&line),
                Effect::Bred(breeding) => self.breed(level, id, &breeding),
                Effect::Offspring(offspring) => self.hatch_offspring(level, id, &offspring),
                Effect::Particle(particle, at) => self.send_particle(level, particle, at),
                Effect::ParticleAbove(particle, rise) => {
                    if let Some([x, y, z]) = self.entities[level].get(id).map(|entity| entity.body.position) {
                        self.send_particle(level, particle, [x, y + rise, z]);
                    }
                }
                Effect::Particles(particles) => self.send_nearby_particles(level, particles.position, &particles),
                Effect::Heard(heard) => self.play_heard(level, id, &heard),
                Effect::DeflectedBy(deflector) => self.play_deflect(level, deflector),
                Effect::Convert(conversion) => {
                    discarded = true;
                    self.convert_mob(level, id, position, *conversion);
                }
                Effect::Shear(shearing) => self.shear(level, id, &shearing),
                Effect::Brushed(tool, brusher) => self.brush_off(level, id, &tool, brusher),
                Effect::Graze(block, grazed) => self.graze(level, id, block, grazed),
                Effect::Lay => self.lay(level, id),
                Effect::Raid(block, age) => self.raid(level, id, block, age),
                Effect::ToPlayerPassengers(packet) => self.send_to_player_passengers(level, id, &packet),
                Effect::ToPlayer(connection, packet) => {
                    if let Some(peer) = self.peers.get(&connection) {
                        crate::game::send(&peer.commands, packet);
                    }
                }
                Effect::CartCommand(command) => self.run_cart_command(level, id, *command),
                Effect::Scatter(scatter) => self.teleport_mob_randomly(level, id, &scatter),
                Effect::Fuel(from) => {
                    if let Some(entity) = self.entities[level].get_mut(id) {
                        super::minecart::add_fuel(entity, from);
                    }
                }
                Effect::Tamed(owner) => self.trigger_tame_animal(level, id, owner),
                Effect::ShearedEquipment(player, stack) => self.trigger_sheared_equipment(level, id, player, &stack),
                Effect::PlayerAttack(player, amount) => {
                    self.hurt_by_player_attack(level, id, player, amount);
                }
                Effect::Perch(owner, body) => {
                    discarded |= self.perch_on_shoulder(level, id, owner, *body);
                }
                Effect::SpringTrap(spring) => self.spring_trap(level, id, &spring),
                Effect::AllayDropped(player, pos, stack) => self.allay_dropped_item(player, pos, &stack),
                Effect::Duplicate(at) => self.duplicate_allay(level, at),
                Effect::Spit(spit) => self.llama_spit(level, id, &spit),
                Effect::CaravanTail(head, tail) => self.set_caravan_tail(level, head, tail),
                Effect::Reinforce(target) => self.call_reinforcements(level, id, target),
                Effect::SummonVexes(summons) => self.summon_vexes(level, id, &summons),
                Effect::LaunchFirework(stack, position) => self.launch_celebration_firework(level, id, &stack, position),
                Effect::RaidEvent(event) => self.apply_raid_event(level, id, event),
                Effect::PickUpBanner(item) => self.pick_up_raid_banner(level, id, item),
                Effect::Fangs(volley) => self.spawn_fangs(level, id, *volley),
                Effect::Wololo(sheep) => self.wololo(level, sheep),
                Effect::Hiss(cat) => self.cat_hisses(level, cat),
                Effect::Roar => self.ravager_roar(level, id),
                Effect::FangBite(bite) => self.fang_bite(level, id, &bite),
                Effect::SpawnOminousItem => self.spawn_ominous_item(level, id),
                Effect::OpenMount(opener) => {
                    if let Some(connection) = self.player_by_profile(opener) {
                        self.open_mount_inventory(level, id, connection);
                    }
                }
                Effect::Ride(rider) => {
                    if let Some(connection) = self.player_by_profile(rider).filter(|_| !self.trader_holds_llama(level, id)) {
                        self.face_horse(level, id, connection);
                        self.start_player_riding(connection, id, Mount::Use);
                        if let Some(entity) = self.entities[level].get_mut(id) {
                            mob::nautilus::ride_tried(entity);
                        }
                    }
                }
                Effect::BlockedRavager(ravager) => self.ravager_blocked(level, ravager, id),
                Effect::BrainHurtBy(hurt, attacker) => self.think_now(level, hurt, |ctx| mob::brain_hurt_by(ctx, attacker)),
                Effect::PiglinLeftover(left) => self.think_now(level, id, |ctx| mob::nether::piglin_throw_leftover(ctx, left.map(|left| *left))),
                Effect::AngerPiglins(player) => {
                    if let Some(connection) = self.player_by_profile(player) {
                        self.anger_nearby_piglins(connection, true);
                    }
                }
                Effect::Board(vehicle) => self.start_riding_entity(level, id, vehicle),
                Effect::Carried(rider, at) => self.started_riding(level, rider, id, at),
                Effect::Outgrew => self.outgrow_boat(level, id),
                Effect::Alight => {
                    if let Some(vehicle) = self.entities[level].get(id).and_then(|entity| entity.vehicle) {
                        self.dismount_entity(level, id, vehicle);
                    }
                }
                Effect::Dealt(player, stat, amount) => self.award_dealt(player, stat, amount),
                Effect::OpenChest(opener) => {
                    if let Some(connection) = self.player_by_profile(opener) {
                        self.open_chest_vehicle(level, id, connection);
                    }
                }
                Effect::Inside(outcome) => self.apply_inside_outcome(level, Some(id), outcome),
                Effect::Strike(strike) => self.strike(level, id, &strike),
                Effect::Redirect(target, owner) => self.redirect_projectile(level, target, owner),
                Effect::StrikeBlock(impact) => self.projectile_struck_block(level, &impact),
                Effect::ArrowStrike(strike) => self.strike_with_arrow(level, id, *strike),
                Effect::Hatch(hatch) => self.hatch(level, &hatch),
                Effect::Attack(attack) => self.mob_attack(level, id, &attack),
                Effect::Alert(alert) => self.alert(level, &alert),
                Effect::RefreshAnger(area) => self.refresh_anger_of_kin(level, id, &area),
                Effect::Afflict(target, instance) => self.afflict(level, id, target, *instance),
                Effect::Breathe(rider, refresh) => self.breathe_nautilus(level, rider, refresh),
                Effect::Support(player) => self.support_player(level, id, player),
                Effect::Bucketed(player, main_hand, bucket) => self.bucketed_mob(player, main_hand, *bucket),
                Effect::WearHeld(player, slot) => self.wear_held_by(level, player, slot),
                Effect::Overlay(player, key) => self.overlay_to(player, key),
                Effect::Throw(thrown) => self.throw_item(level, *thrown),
                Effect::Lob(lob) => self.mob_lob(level, id, &lob),
                Effect::Fireball(fireball) => self.mob_fireball(level, id, &fireball),
                Effect::WitchThrow(target) => self.witch_throw(level, id, target),
                Effect::ThrowTrident(target, from) => self.mob_throw_trident(level, id, target, from),
                Effect::ThrowIceBall(target, from) => self.mob_throw_ice_ball(level, id, target, from),
                Effect::Cure => discarded |= self.cure_zombie_villager(level, id, position),
                Effect::Zombify(killer, source) => discarded |= self.zombify_villager(level, id, position, killer, &source),
                Effect::Rally(alert) => self.rally(level, &alert),
                Effect::ChargeCrossbow(slot, percent, position) => self.mob_charge_crossbow(level, id, slot, (percent, position)),
                Effect::ShootCrossbow => self.mob_shoot_crossbow(level, id),
                Effect::PatrolTarget(companion, target) => {
                    if let Some(entity) = self.entities[level].unmoved_mut(companion) {
                        mob::set_patrol_target(entity, target);
                    }
                }
                Effect::PlaceBlock(block, state) => self.place_block_by_mob(level, id, block, state),
                Effect::TakeCarried(block, state) => self.take_carried_block(level, id, block, state),
                Effect::LeaveCarried(block) => self.leave_carried_block(level, id, block),
                Effect::DropCarried(state) => self.drop_carried_block(level, id, state),
                Effect::Shulker(act) => self.shulker_act(level, id, *act),
                Effect::Copper(act) => self.copper_act(level, id, *act),
                Effect::GiveFlower(target) => {
                    self.affect_mob(level, target, |entity, _, effects| mob::receive_flower(entity, effects));
                }
                Effect::Warden(act) => self.warden_act(level, id, act),
                Effect::Creaking(act) => self.creaking_act(level, id, act),
                Effect::Dragon(act) => self.dragon_act(level, id, act),
                Effect::BulletStrike(strike) => self.bullet_strike(level, id, &strike),
                Effect::MomentumDeflect(target, owner, direction) => self.momentum_deflect(level, target, owner, direction),
                Effect::SpawnGolem(needed) => self.spawn_golem_if_needed(level, id, needed),
                Effect::LayEgg(laid) => self.lay_turtle_egg(level, id, &laid),
                Effect::LaySpawn(block) => self.lay_frogspawn(level, id, block),
                Effect::Devour(attack) => self.devour(level, id, &attack),
                Effect::Gift(table) => self.drop_gift(level, id, table),
                Effect::Jump(jumpers) => self.jump_mobs(level, &jumpers),
                Effect::MorningGift(at) => self.drop_morning_gift(level, id, at),
                Effect::EnterHive(entering) => {
                    discarded |= self.enter_hive(level, id, *entering);
                }
                Effect::BeeGrow(block, state, flags) => self.bee_grow(level, block, state, flags),
                Effect::PufferSting(target) => self.puffer_sting(level, id, target),
                Effect::Thorns(attacker) => self.guardian_thorns(level, id, attacker),
                Effect::ElderCurse(position, silent) => self.elder_curse(level, id, position, silent),
                Effect::School(schooling) => {
                    for fish in mob::schooled(&schooling, id) {
                        if let Some(entity) = self.entities[level].get_mut(fish) {
                            mob::school(entity, fish, &schooling);
                        }
                    }
                }
                Effect::DeathNotice(notice) => self.announce_mob_death(level, id, notice),
                Effect::RemoveBlock(block, poofs, silent) => self.remove_block_by_mob(level, block, &poofs, silent),
                Effect::WakeInfested(block, griefing) => self.wake_infested(level, id, block, griefing),
                Effect::Infested(center, motion) => self.spawn_infested_silverfish(level, center, motion),
                Effect::MergeIntoStone(block) => self.merge_into_stone(level, block),
                Effect::Shoot(shot) => self.mob_shoot(level, id, &shot),
                Effect::VehicleLookAt(vehicle, target) => self.vehicle_look_at(level, vehicle, &target),
                Effect::BlockProgress(packet, block) => self.send_block_progress(level, block, &packet),
                Effect::BreakDoor(door, silent) => self.break_door(level, door, silent),
                Effect::Nearby(packet, at) => {
                    self.send_nearby_packet(level, at, packet);
                }
                Effect::ReloadedVibration(packet, at) => {
                    if !self.send_nearby_packet(level, at, packet)
                        && let Some(entity) = self.entities[level].get_mut(id)
                    {
                        mob::keep_reloading_vibration(entity);
                    }
                }
                Effect::RiderFall(fall) => self.rider_falls(level, &fall),
                Effect::Remember(remembered) => self.remember_for(level, &remembered),
                Effect::Ram(ram) => self.ram(level, id, &ram),
                Effect::TeleportRiders => self.teleport_riders(level, id),
                Effect::Toss(stack, at, delta) => self.toss(level, stack, at, delta),
                Effect::PickBerries(block) => self.fox_picks_berries(level, id, block),
                Effect::CalmFox(partner) => self.calm_fox(level, partner),
                Effect::SpitOut(stack, at) => self.spit_out(level, id, *stack, at),
                Effect::Mouthed(item) => self.mouth_item_entity(level, id, item),
                Effect::LevelPitched(mut heard, pitch) => {
                    heard.sound.pitch = pitch.draw(&mut *self.shared.world.levels[level].random);
                    self.play_heard(level, id, &heard);
                }
                Effect::ThrowPitched(mut heard) => {
                    heard.sound.pitch = THROW_PITCH / (self.shared.world.levels[level].random.next_float() * THROW_PITCH_SPREAD + THROW_PITCH_BASE);
                    self.play_heard(level, id, &heard);
                }
                Effect::LevelRoll => {
                    self.shared.world.levels[level].random.next_float();
                }
                Effect::Unleashed(unleashed) => self.unleashed(level, id, unleashed),
                Effect::NotifyLeashHolder(holder) => {
                    if let Some(holder) = self.entities[level].unmoved_mut(holder) {
                        mob::happy_ghast_notify_leash_holder(holder);
                    }
                }
                Effect::ThunderHit(hit) => self.thunder_hit(level, id, &hit),
                Effect::LightningSeen => self.lightning_seen(level, id),
                Effect::RocketBlast(blast) => self.rocket_blast(level, id, &blast),
                Effect::Boost(connection, delta) => self.boost_glider(connection, delta),
                Effect::HitBlock(strike) => self.hit_block_effects(level, id, &strike),
                Effect::FlushLevelEvents => self.send_level_events(level),
                Effect::Ignite(block) => self.ignite_under_crystal(level, block),
                Effect::Trample(trampled, distance) => {
                    if tramples(self.shared.world.levels[level].random.next_float(), distance) {
                        self.trample_farmland(level, trampled);
                    }
                }
                Effect::FallingHurt(hurt) => self.falling_hurt(level, id, &hurt),
                Effect::CrackEgg(pos) => {
                    if self.shared.world.levels[level].random.next_int_bounded(EGG_CHANCE) == 0 {
                        let state = self.shared.world.levels[level].block(pos);
                        self.crack_turtle_egg(level, pos, state);
                    }
                }
                Effect::GatewayCooldown(gateway, cursor) => self.shared.world.levels[level].trigger_gateway_cooldown(gateway, cursor),
                Effect::Portaled(portaled) => discarded |= self.finish_portal_use(level, id, *portaled),
                Effect::GameEvent(event, at, context) => {
                    let context = self.with_online_player(context);
                    self.shared.world.levels[level].game_event(event, at, context);
                    self.deliver_posted(level);
                    if context.dying.is_some() {
                        self.send_level_events(level);
                    }
                }
                Effect::OwnerGameEvent(event, at, owner) => {
                    let source = owner.and_then(|owner| self.source_of(level, owner));
                    let context = self.with_online_player(crate::world::game_events::Context::of(source, None));
                    self.shared.world.levels[level].game_event(event, at, context);
                    self.deliver_posted(level);
                }
                Effect::FrameChanged(pos) => self.frame_changed(level, id, pos),
                Effect::Pushed(target, impulse) => self.push_member(level, target, impulse),
                Effect::Pull(target, delta) => self.pull_member(level, target, delta),
                Effect::HurtByPlayer(player, hurt) => self.hurt_by_player(player, &hurt, crate::game::commands::Target::Entity(level, id)),
                Effect::Disk(placement) => self.place_disk(level, Member::Entity(id), &placement),
                Effect::Enchanted(effect, enchantment_level, slot) => self.run_located_effect(level, Member::Entity(id), (effect, enchantment_level), slot),
                Effect::ChangedBlock => self.mob_changed_block(level, id),
                Effect::CrackIce(pos) => {
                    self.shared.world.levels[level].step_on_brittle_ice(pos);
                    self.send_level_events(level);
                }
                Effect::SulfurBodyChanged(previous) => self.sulfur_body_changed(level, id, &previous),
                Effect::RemovedFromFrame(map, pos) => self.removed_from_frame(map, pos, id),
                Effect::LevelEvent(event, block, data) => {
                    self.shared.world.levels[level].level_event(event, block, data);
                    self.send_level_events(level);
                }
            }
            if self.shared.world.levels[level].has_reshaped() {
                self.recompute_reshaped_paths(level);
            }
        }
        discarded
    }

    pub(in crate::game) fn hurt_member(&mut self, level: usize, member: Member, damage: &DamageSource, amount: f32) -> bool {
        match member {
            Member::Player(connection) => self.player_suffers(connection, |player, arena| player.hurt(damage, amount, arena)).unwrap_or(false),
            Member::Entity(id) => {
                if let Some(hurt) = self.hurt_ported(level, id, damage, amount) {
                    return hurt;
                }
                let Some(entity) = self.entities[level].get_mut(id) else {
                    return false;
                };
                let hurt = entity.hurt_object(damage, amount);
                let blast = if hurt { super::crystal::blast(entity, damage) } else { None };
                if entity.removed {
                    self.discard_hurt(level, id, blast, damage);
                }
                hurt
            }
        }
    }

    pub(in crate::game) fn hurt_ported(&mut self, level: usize, id: i32, damage: &DamageSource, amount: f32) -> Option<bool> {
        self.hurt_dragon_part(level, id, damage, amount)
            .or_else(|| self.hurt_mob(level, id, damage, amount))
            .or_else(|| self.hurt_frame(level, id, damage))
            .or_else(|| self.hurt_knot(level, id, damage))
            .or_else(|| self.hurt_vehicle(level, id, damage, amount))
            .or_else(|| self.hurt_bullet(level, id))
            .or_else(|| self.entities[level].get(id).filter(|entity| matches!(entity.behavior, Behavior::Marker)).map(|_| false))
            .or_else(|| self.hurt_loose(level, id, damage, amount))
    }

    fn hurt_loose(&mut self, level: usize, id: i32, source: &DamageSource, amount: f32) -> Option<bool> {
        let griefing = self.shared.world.rules.boolean(calcite_data::game_rule_ids::MOB_GRIEFING);
        let entity = self.entities[level].get_mut(id)?;
        let item = match entity.behavior {
            Behavior::Item(_) => true,
            Behavior::Orb(_) => false,
            _ => return None,
        };
        if item && !griefing && source.causing.as_ref().is_some_and(|culprit| culprit.mob) {
            return Some(false);
        }
        let mut effects = Vec::new();
        let hurt = entity.hurt_object_noting(source, amount, &mut effects);
        let (position, removed) = (entity.body.position, entity.removed);
        self.apply_entity_effects(level, id, position, effects);
        if removed {
            self.discard_entity(level, id);
        }
        Some(hurt)
    }

    pub(in crate::game) fn culprit_of(&self, level: usize, uuid: u128) -> Option<Culprit> {
        if let Some(player) = self.player_culprit(uuid, Some(level)) {
            return Some(player);
        }
        let entity = self.entities[level].get(self.entities[level].entity_with_uuid(uuid)?)?;
        Some(self.entity_culprit(entity))
    }

    pub(in crate::game) fn entity_culprit(&self, entity: &Entity) -> Culprit {
        Culprit {
            tamer: self.tamer_of(entity),
            mob: mob::is_mob(entity),
            living: mob::state(entity).is_some(),
            aim: Some(entity.aim()),
            worn_enchantments: mob::worn_value_enchantments(entity),
            loot_facts: None,
            throws: mob::throw_power(entity),
            held_name: Culprit::held_name(mob::main_hand(entity)),
            team: self.entity_team(entity).map(|team| team.name.clone()),
            ..self.source_culprit(&Source::of(entity))
        }
    }

    fn player_culprit(&self, uuid: u128, level: Option<usize>) -> Option<Culprit> {
        let (_, player) = self.in_game().find(|(_, player)| player.uuid() == uuid && level.is_none_or(|level| player.level_index() == level))?;
        Some(player.culprit(&self.scoreboard).aimed(player.aim(&self.shared)))
    }

    pub(in crate::game) fn tamer_of(&self, entity: &Entity) -> Option<Tamer> {
        mob::tame_wolf_owner(entity).map(|owner| match owner {
            Some(owner) => Tamer::Owner(owner, self.player_culprit(owner, None).map(Box::new)),
            None => Tamer::Unowned,
        })
    }

    pub(in crate::game) fn hurt_mob(&mut self, level: usize, id: i32, source: &DamageSource, amount: f32) -> Option<bool> {
        let Some(detailed) = self.with_drop_facts(source) else {
            return self.affect_mob(level, id, |entity, place, effects| mob::hurt(entity, source, amount, place, effects));
        };
        let mut entity = self.take_related(level, id)?;
        if !matches!(entity.behavior, Behavior::Mob(_)) {
            self.entities[level].restore(entity);
            return None;
        }
        let mut effects = Vec::new();
        let hurt = mob::hurt(&mut entity, &detailed, amount, &mob::Place { world: &self.shared.world, level, store: Some(&self.entities[level]) }, &mut effects);
        let position = entity.body.position;
        self.entities[level].restore(entity);
        self.return_drop_random(&detailed);
        self.apply_entity_effects(level, id, position, effects);
        Some(hurt)
    }

    pub(in crate::game) fn affect_mob<T>(
        &mut self,
        level: usize,
        id: i32,
        act: impl FnOnce(&mut Entity, &mob::Place, &mut Vec<Effect>) -> T,
    ) -> Option<T> {
        let mut entity = self.take_related(level, id)?;
        if !matches!(entity.behavior, Behavior::Mob(_)) {
            self.entities[level].restore(entity);
            return None;
        }
        let mut effects = Vec::new();
        let result = act(&mut entity, &mob::Place { world: &self.shared.world, level, store: Some(&self.entities[level]) }, &mut effects);
        let position = entity.body.position;
        self.entities[level].restore(entity);
        self.apply_entity_effects(level, id, position, effects);
        Some(result)
    }

    fn send_to_player_passengers(&self, level: usize, id: i32, packet: &[u8]) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        for passenger in &entity.passengers {
            if let Some(connection) = self.entities[level].player_connection(*passenger)
                && let Some(peer) = self.peers.get(&connection)
            {
                crate::game::send(&peer.commands, packet.to_vec());
            }
        }
    }

    fn take_picked_up(&mut self, level: usize, item: i32, collector: i32, count: i32) {
        self.send_to_entity_trackers(level, item, &play::take_item_entity(item, collector, count));
        let Some(entity) = self.entities[level].get_mut(item) else {
            return;
        };
        let Behavior::Item(state) = &mut entity.behavior else {
            return;
        };
        state.stack.count -= count;
        if state.stack.is_empty() {
            self.discard_entity(level, item);
        }
    }

    fn send_particle(&self, level: usize, particle: &str, position: [f64; 3]) {
        let particle = calcite_data::particle_id(particle);
        let particles = SimpleParticles {
            particle,
            position,
            spread: [0.0; 3],
            speed: [0.0; 3],
            count: 1,
        };
        self.send_nearby_particles(level, position, &particles);
    }

    fn uuid_facts(&self, level: usize, uuid: u128) -> Option<(EntityFacts, f32)> {
        if let Some((id, player)) = self.in_game().find(|(_, player)| player.profile.id == uuid) {
            return Some((self.loot_facts(crate::game::commands::Target::Player(id))?, player.luck()));
        }
        let id = self.entities[level].entity_with_uuid(uuid)?;
        Some((self.loot_facts(crate::game::commands::Target::Entity(level, id))?, 0.0))
    }

    fn killed_entity(&mut self, level: usize, killer: u128, loot: &DeathLoot) {
        let Some(killer) = self.entities[level].entity_with_uuid(killer) else {
            return;
        };
        let charged = self.entities[level].get(killer).is_some_and(mob::drops_skulls);
        if !charged || !self.shared.world.rules.boolean(MOB_DROPS) {
            return;
        }
        if crate::uncaught::uncaught(self.drop_death_loot(level, loot)) > 0
            && let Some(creeper) = self.entities[level].get_mut(killer)
        {
            mob::dropped_skulls(creeper);
        }
    }

    fn drop_death_loot(&mut self, level: usize, loot: &DeathLoot) -> Result<usize, Escaped> {
        let Some(table) = loot_table(&loot.table) else {
            return Ok(0);
        };
        let facts = |uuid: Option<u128>| uuid.and_then(|uuid| self.uuid_facts(level, uuid));
        let attacking_player = facts(loot.attacking_player);
        let params = EntityParams {
            this: loot.this.clone(),
            attacker: facts(loot.attacker).map(|(facts, _)| facts),
            direct_attacker: facts(loot.direct_attacker).map(|(facts, _)| facts),
            luck: attacking_player.as_ref().map_or(0.0, |(_, luck)| *luck),
            attacking_player: attacking_player.map(|(facts, _)| facts),
            damage_type: Some(loot.damage_type),
            ..EntityParams::default()
        };
        let drops = self.roll_entity_table(level, &table, loot.seed, loot.position, None, &params)?;
        let count = drops.len();
        for stack in drops {
            self.spawn_at_location(level, stack, loot.position);
        }
        Ok(count)
    }

    pub(in crate::game) fn roll_entity_table(
        &mut self,
        level: usize,
        table: &LootTable,
        seed: i64,
        origin: [f64; 3],
        tool: Option<&ItemStack>,
        params: &EntityParams,
    ) -> Result<Vec<ItemStack>, Escaped> {
        let resolved = self.texts_resolved(params);
        let params = &*resolved;
        let world = &mut self.shared.world;
        if seed != 0 {
            let drops = {
                let exploring = Exploring::new(&mut world.levels[level]);
                let loot_params = LootParams {
                    state: None,
                    origin,
                    tool,
                    breaker: false,
                    block_entity: None,
                    explosion_radius: None,
                    entity: Some(params),
                    level: &exploring,
                    dynamic: &[],
                    container: None,
                    additional_cost: false,
                    enchantment: None,
                };
                roll(table, &loot_params, &mut LegacyRandom::new(seed))
            };
            self.apply_cargo_unpacks(level);
            return drops;
        }
        let world_seed = world.seed;
        let sequences = world.random_sequences.clone();
        let mut random = world.levels[level].random.clone();
        let drops = {
            let exploring = Exploring::new(&mut world.levels[level]);
            let loot_params = LootParams {
                state: None,
                origin,
                tool,
                breaker: false,
                block_entity: None,
                explosion_radius: None,
                entity: Some(params),
                level: &exploring,
                dynamic: &[],
                container: None,
                additional_cost: false,
                enchantment: None,
            };
            match &table.random_sequence {
                Some(sequence) => roll(table, &loot_params, &mut sequences.lock().get(sequence, world_seed)),
                None => roll(table, &loot_params, &mut random),
            }
        };
        if table.random_sequence.is_none() {
            world.levels[level].random = random;
        }
        self.apply_cargo_unpacks(level);
        drops
    }
}

fn entity_loot_params<'a>(world: &'a World, level: usize, origin: [f64; 3], tool: Option<&'a ItemStack>, params: &'a EntityParams) -> LootParams<'a> {
    LootParams {
        state: None,
        origin,
        tool,
        breaker: false,
        block_entity: None,
        explosion_radius: None,
        entity: Some(params),
        level: &world.levels[level],
        dynamic: &[],
        container: None,
        additional_cost: false,
        enchantment: None,
    }
}

pub(in crate::game) fn roll_entity_loot(
    world: &World,
    level: usize,
    table: &LootTable,
    (origin, tool, params): ([f64; 3], Option<&ItemStack>, &EntityParams),
    level_random: &mut impl calcite_loot::LootRandom,
) -> Result<Vec<ItemStack>, Escaped> {
    let loot_params = entity_loot_params(world, level, origin, tool, params);
    match &table.random_sequence {
        Some(sequence) => roll(table, &loot_params, &mut world.random_sequences.lock().get(sequence, world.seed)),
        None => roll(table, &loot_params, level_random),
    }
}
