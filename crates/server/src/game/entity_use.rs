use calcite_data::GameEvent;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::InteractRequest;

use super::commands::Target;
use super::enchanted_effects::Wielded;
use super::entities::{Behavior, Effect, Member, boat, cushion, interaction, minecart, vehicle};
use super::entities::hanging::frame;
use super::entities::mob::{self, Held, Interacted, Interactor, Swing, held_is};
use super::leash_use::Leasher;
use super::mounting::Mount;
use super::play::{Arena, MobUse, Scores};
use super::{Game, Listener};
use crate::messages::ConnectionId;
use crate::world::interaction::within_border;

const INTERACT_BUFFER: f64 = 3.0;
const ENTITY_INTERACT: &str = "minecraft:entity_interact";
const SHEARS: &str = "minecraft:shears";

impl Game {
    pub(super) fn interact_with_entity(&mut self, origin: ConnectionId, request: &InteractRequest) {
        let Some(player) = self.player(origin) else {
            return;
        };
        let level = player.level_index();
        let target_player = self.in_game().find(|(_, other)| other.level_index() == level && other.entity_id() == request.entity).map(|(id, _)| id);
        if let Some(target) = target_player {
            self.interact_with_player(origin, target, request);
            return;
        }
        let eye = player.eye_position(&self.shared, true);
        let Some(entity) = self.entities[level].visible(request.entity) else {
            return;
        };
        if !within_border(&self.shared.world.levels[level].border, entity.body.block_position()) || !player.within_interaction_range(&entity.bounding_box(), eye, INTERACT_BUFFER) {
            return;
        }
        if player.is_spectator() {
            if vehicle::cargo(entity).is_some() {
                self.open_chest_vehicle(level, request.entity, origin);
            }
            return;
        }
        if player.is_item_on_cooldown(&player.held_in(request.hand)) {
            return;
        }
        if !matches!(entity.behavior, Behavior::Mob(_) | Behavior::Knot(_) | Behavior::Frame(_) | Behavior::Boat(_) | Behavior::Minecart(_) | Behavior::Cushion(_) | Behavior::Interaction(_))
        {
            return;
        }
        let knot = matches!(entity.behavior, Behavior::Knot(_));
        let vehicle = matches!(entity.behavior, Behavior::Boat(_));
        let cart = matches!(entity.behavior, Behavior::Minecart(_));
        let cushioned = matches!(entity.behavior, Behavior::Cushion(_));
        let clicked = matches!(entity.behavior, Behavior::Interaction(_));
        let game_master = player.can_use_game_master_blocks(&self.shared);
        let aboard = player.vehicle() == Some(request.entity);
        let held = player.held_in(request.hand);
        let other_held = player.held_in(1 - request.hand);
        let targeting = mob::checked_target(entity, (&self.entities[level], &self.player_glimpses(level)), self.shared.world.difficulty).is_some();
        let leasher = Leasher { id: player.entity_id(), held: &held, secondary: player.shift_key_down(), infinite: player.has_infinite_materials() };
        let interactor = Interactor {
            uuid: player.profile.id,
            position: player.position(),
            held: &held,
            other_held: &other_held,
            secondary: player.shift_key_down(),
            main_hand: request.hand == crate::game::play::MAIN_HAND,
            infinite: player.has_infinite_materials(),
            creative: player.is_creative(),
            location: request.location,
            game_time: self.shared.world.levels[level].game_time(),
            thundering: self.shared.world.levels[level].is_thundering(),
            tnt_explodes: self.shared.world.rules.boolean(calcite_data::game_rule_ids::TNT_EXPLODES),
            targeting,
        };
        let framed = matches!(entity.behavior, Behavior::Frame(_));
        let empty_frame = framed && frame::is_empty(entity);
        let over_limit = empty_frame && self.map_over_tracking_limit(&held);
        let interacted = if over_limit {
            Interacted::pass()
        } else if framed {
            let Some(entity) = self.entities[level].get_mut(request.entity) else {
                return;
            };
            frame::interact(entity, Some(&held), interactor.uuid)
        } else if cart {
            let Some(entity) = self.entities[level].get(request.entity) else {
                return;
            };
            minecart::interact(entity, &interactor, game_master)
        } else if vehicle {
            let Some(interacted) = self.interact_with_boat(level, request.entity, &interactor, (&leasher, aboard)) else {
                return;
            };
            interacted
        } else if cushioned {
            self.sit_on_cushion(origin, level, request.entity, interactor.secondary)
        } else if clicked {
            let Some(entity) = self.entities[level].get_mut(request.entity) else {
                return;
            };
            interaction::used(entity, interactor.uuid, interactor.game_time);
            Interacted { swing: Some(Swing::Silent), held: Held::Kept, effects: Vec::new() }
        } else if knot {
            let Some(used) = self.knot_interact(level, request.entity, &leasher) else {
                return;
            };
            Interacted { swing: Some(used.swing), held: used.held, effects: Vec::new() }
        } else {
            let Some(interacted) = self.interact_with_mob(level, request.entity, &interactor, (&leasher, origin)) else {
                return;
            };
            interacted
        };
        let position = self.entities[level].get(request.entity).map_or([0.0; 3], |entity| entity.body.position);
        let target = super::commands::Target::Entity(level, request.entity);
        let before = interacted.swing.and_then(|_| self.loot_facts(target));
        self.apply_entity_effects(level, request.entity, position, interacted.effects);
        let Some(swing) = interacted.swing else {
            return;
        };
        let target_facts = self.loot_facts(target).or(before);
        let item_interaction = !knot && !matches!(interacted.held, Held::Free);
        let used_item = if item_interaction { held.clone() } else { ItemStack::empty() };
        let mut others = Vec::new();
        let mut followups = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            let mut using = MobUse { shared: &mut self.shared, commands: &peer.commands, followups: &mut followups, scores: &mut scores };
            player.apply_mob_use(request.hand, interacted.held, &mut using);
            if let Some(entity) = target_facts {
                let mut arena = Arena { commands: &peer.commands, shared: &self.shared, scores: &mut scores };
                player.trigger_interacted_with_entity(&used_item, entity, &mut arena);
            }
            if swing != Swing::Silent {
                player.swing_after_use(&peer.commands, request.hand, &held, swing == Swing::Server);
            }
        }
        self.flush_signals(origin);
        self.broadcast_from(origin, &others);
        for followup in followups {
            self.follow_up(origin, followup);
        }
    }

    fn interact_with_boat(&mut self, level: usize, id: i32, interactor: &Interactor, (leasher, aboard): (&Leasher, bool)) -> Option<Interacted> {
        if let Some(used) = self.leash_interact(level, id, leasher) {
            return Some(Interacted { swing: Some(used.swing), held: used.held, effects: Vec::new() });
        }
        Some(boat::interact(self.entities[level].get(id)?, interactor, aboard))
    }

    fn interact_with_mob(&mut self, level: usize, id: i32, interactor: &Interactor, (leasher, origin): (&Leasher, ConnectionId)) -> Option<Interacted> {
        let mut entity = self.entities[level].take(id)?;
        mob::equine::touched(&mut entity);
        mob::nautilus::touched(&mut entity);
        let named = mob::name_tag(&mut entity, interactor);
        let interactive = mob::interactive(&entity);
        let position = entity.body.position;
        self.entities[level].restore(entity);
        if named.is_some() || !interactive {
            return named.map(|named| interacted_with(named, position, interactor));
        }
        let egg = crate::game::spawn_eggs::egg_type(interactor.held).filter(|_| calcite_data::item_interaction(interactor.held.item).spawn_egg);
        if let Some(hatched) = self.affect_mob(level, id, |entity, _, _| mob::egg_offspring(entity, interactor, egg)).flatten() {
            return Some(interacted_with(hatched, position, interactor));
        }
        if self.entities[level].get(id).is_some_and(|entity| mob::egg_wasted(entity, egg, &mut self.shared.world.levels[level].random)) {
            self.shared.next_entity_id();
        }
        if let Some(swapped) = self.affect_mob(level, id, |entity, _, _| mob::swap_on_stand(entity, interactor)).flatten() {
            return Some(swapped);
        }
        if let Some(used) = self.leash_cut(level, id, leasher) {
            return Some(Interacted { swing: Some(used.swing), held: used.held, effects: Vec::new() });
        }
        if let Some(shorn) = self.affect_mob(level, id, |entity, _, _| mob::shear_equipment(entity, interactor)).flatten() {
            return Some(shorn);
        }
        if let Some(used) = self.leash_tie(level, id, leasher) {
            return Some(Interacted { swing: Some(used.swing), held: used.held, effects: Vec::new() });
        }
        if let Some(traded) = self.villager_interact(level, id, interactor, origin) {
            return Some(interacted_with(traded, position, interactor));
        }
        let mut entity = self.entities[level].take(id)?;
        let old = entity.size();
        let interacted = mob::interact(&mut entity, interactor);
        super::entities::resize::refit(&mut entity, &self.shared.world.levels[level], old);
        let position = entity.body.position;
        self.entities[level].restore(entity);
        Some(interacted_with(interacted, position, interactor))
    }
}

fn interacted_with(mut interacted: Interacted, position: [f64; 3], interactor: &Interactor) -> Interacted {
    if interacted.swing.is_some() {
        interacted.effects.push(Effect::OwnerGameEvent(GameEvent::named(ENTITY_INTERACT), position, Some(interactor.uuid)));
    }
    interacted
}

impl Game {
    fn interact_with_player(&mut self, origin: ConnectionId, target: ConnectionId, request: &InteractRequest) {
        let (Some(player), Some(other)) = (self.player(origin), self.player(target)) else {
            return;
        };
        let level = player.level_index();
        let eye = player.eye_position(&self.shared, true);
        let block = other.position().map(|axis| axis.floor() as i32);
        if !within_border(&self.shared.world.levels[level].border, block)
            || !player.within_interaction_range(&other.bounding_box(&self.shared), eye, INTERACT_BUFFER)
            || player.is_spectator()
            || player.is_item_on_cooldown(&player.held_in(request.hand))
        {
            return;
        }
        let held = player.held_in(request.hand);
        let (shearer, holder) = (player.entity_id(), other.entity_id());
        let slot = if request.hand == crate::game::play::MAIN_HAND { EquipmentSlot::MainHand } else { EquipmentSlot::OffHand };
        if held_is(&held, SHEARS) && self.shear_off_leashes(level, holder, Some(shearer)) {
            self.wear_wielded(level, Wielded { owner: Member::Player(origin), slot }, 1);
        } else if !self.equip_on_player(origin, target, request.hand, &held) {
            return;
        }
        let target_facts = self.loot_facts(Target::Player(target));
        let mut others = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            if let Some(entity) = target_facts {
                let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
                let mut arena = Arena { commands: &peer.commands, shared: &self.shared, scores: &mut scores };
                player.trigger_interacted_with_entity(&held, entity, &mut arena);
            }
            player.swing_after_use(&peer.commands, request.hand, &held, false);
        }
        self.flush_signals(origin);
        self.broadcast_from(origin, &others);
    }

    fn equip_on_player(&mut self, origin: ConnectionId, target: ConnectionId, hand: i32, held: &ItemStack) -> bool {
        if held.is_empty() || !self.player(target).is_some_and(|other| other.can_equip_on_interact(held)) {
            return false;
        }
        let Some(other) = self.player_mut(target) else {
            return false;
        };
        let sound = other.equip_with_dispenser(held.copy_with_count(1));
        let position = other.position();
        if let Some(sound) = sound {
            self.send_sound(&sound, None);
        }
        self.flush_signals(target);
        let Some(player) = self.player_mut(origin) else {
            return true;
        };
        if !player.has_infinite_materials() {
            player.consume_held(hand);
        }
        player.vibrate_on(GameEvent::named(ENTITY_INTERACT), position, None);
        true
    }

    fn sit_on_cushion(&mut self, origin: ConnectionId, level: usize, id: i32, secondary: bool) -> Interacted {
        let occupied = self.entities[level].get(id).is_none_or(|entity| !entity.passengers.is_empty());
        if secondary || occupied {
            return Interacted::pass();
        }
        if !self.start_player_riding(origin, id, Mount::Use) {
            return Interacted { swing: Some(Swing::Silent), held: Held::Kept, effects: Vec::new() };
        }
        let effects = self.entities[level].get(id).and_then(|entity| cushion::sound(entity, cushion::SIT_SOUND)).into_iter().collect();
        Interacted { swing: Some(Swing::Server), held: Held::Kept, effects }
    }
}
