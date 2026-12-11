use calcite_data::entity_data_ids::{ABSTRACT_VILLAGER_DATA_UNHAPPY_COUNTER, VILLAGER_DATA_VILLAGER_DATA};
use calcite_protocol::play::EntityValue;

use super::entities::mob::trading::{career_regeneration, hero_modifier, update_special_prices};
use super::entities::mob::wandering_trader::{trader_of, trader_of_mut};
use super::entities::mob::{self, Held, Interacted, Interactor, Swing, VillagerData};
use super::entities::{Effect, orb};
use super::play::Scores;
use super::{Game, Listener};
use crate::game::entities::SILENT;
use crate::messages::ConnectionId;
use crate::world::containers::{TradesDone, Trader, TraderVoice};

const UNHAPPY_TICKS: i32 = 40;
const YES: &str = "minecraft:entity.villager.yes";
const NO: &str = "minecraft:entity.villager.no";
const WANDERER_YES: &str = "minecraft:entity.wandering_trader.yes";
const WANDERER_NO: &str = "minecraft:entity.wandering_trader.no";
const WANDERER_LEVEL: i32 = 1;
const TALKED: &str = "minecraft:talked_to_villager";
const EXPERIENCE_ORB: &str = "minecraft:experience_orb";
const ORB_LIFT: f64 = 0.5;

struct Career {
    offers: Option<Vec<calcite_items::MerchantOffer>>,
    xp: i32,
    level: i32,
    profession: i32,
    trading: Option<i32>,
    reputation: i32,
    levels_up: bool,
}

impl Game {
    pub(super) fn villager_interact(&mut self, level: usize, id: i32, interactor: &Interactor, origin: ConnectionId) -> Option<Interacted> {
        let entity = self.entities[level].get(id)?;
        if trader_of(entity).is_some() {
            return self.wanderer_interact(level, id, interactor, origin);
        }
        let villager = mob::villager_of(entity)?;
        let busy = villager.trading_player.is_some() || mob::sleeping_pos_of(&entity.data).is_some();
        if !mob::interactive(entity) || busy {
            return Some(Interacted::pass());
        }
        if mob::state(entity)?.baby() {
            self.set_unhappy(level, id);
            return Some(Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects: Vec::new() });
        }
        self.ensure_villager_offers(level, id);
        let no_offers = self.entities[level].get(id).and_then(mob::villager_of).is_none_or(|villager| villager.offers.as_ref().is_none_or(Vec::is_empty));
        if interactor.main_hand {
            if no_offers {
                self.set_unhappy(level, id);
            }
            self.award_player_stat(origin, TALKED);
        }
        if no_offers {
            return Some(Interacted { swing: Some(Swing::Silent), held: Held::Kept, effects: Vec::new() });
        }
        self.start_trading(level, id, origin);
        Some(Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects: Vec::new() })
    }

    fn wanderer_interact(&mut self, level: usize, id: i32, interactor: &Interactor, origin: ConnectionId) -> Option<Interacted> {
        let entity = self.entities[level].get(id)?;
        let trading = trader_of(entity)?.trading_player.is_some();
        if !mob::interactive(entity) || trading || mob::state(entity)?.baby() {
            return Some(Interacted::pass());
        }
        if interactor.main_hand {
            self.award_player_stat(origin, TALKED);
        }
        self.ensure_wanderer_offers(level, id);
        let no_offers = self.entities[level].get(id).and_then(trader_of).is_none_or(|trader| trader.offers.as_ref().is_none_or(Vec::is_empty));
        if no_offers {
            return Some(Interacted { swing: Some(Swing::Silent), held: Held::Kept, effects: Vec::new() });
        }
        self.start_trading(level, id, origin);
        Some(Interacted { swing: Some(Swing::Server), held: Held::Kept, effects: Vec::new() })
    }

    fn award_player_stat(&mut self, origin: ConnectionId, stat: &str) {
        let mut others = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            player.award_custom_stat(stat, &peer.commands, &mut scores);
        }
        self.broadcast_from(origin, &others);
    }

    fn set_unhappy(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        entity.data.set(ABSTRACT_VILLAGER_DATA_UNHAPPY_COUNTER, EntityValue::Int(UNHAPPY_TICKS));
        let position = entity.body.position;
        let sound = mob::sound_id(NO);
        let Some(mob) = mob::state(entity) else {
            return;
        };
        let voicing = mob.voicing();
        let crate::game::entities::Entity { data, random, .. } = entity;
        let effects: Vec<Effect> = mob::sound_effect(data, random, position, sound, &voicing).into_iter().collect();
        self.apply_entity_effects(level, id, position, effects);
    }

    fn start_trading(&mut self, level: usize, id: i32, origin: ConnectionId) {
        let Some(player) = self.player(origin) else {
            return;
        };
        let (player_id, uuid, hero) = (player.entity_id(), player.profile.id, hero_modifier(player.hero_amplifier()));
        let title = {
            let Some(entity) = self.entities[level].get(id) else {
                return;
            };
            entity.display_name(self.scoreboard.team_of(&calcite_java::uuid::uuid_to_string(entity.uuid)))
        };
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        if let Some(trader) = trader_of_mut(entity) {
            trader.trading_player = Some(player_id);
        }
        if let Some(villager) = mob::villager_of_mut(entity) {
            let reputation = villager.gossips.reputation(uuid, |_| true);
            if let Some(offers) = villager.offers.as_mut() {
                update_special_prices(offers, reputation, hero);
            }
            villager.trading_player = Some(player_id);
        }
        let Some(trader) = self.trader_for(level, id, origin) else {
            return;
        };
        self.shared.world.levels[level].lend_trader(id, trader);
        let mut others = Vec::new();
        let mut followups = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            player.open_merchant_menu(id, &title, &peer.commands, &mut self.shared, &mut scores, &mut followups);
        }
        self.broadcast_from(origin, &others);
        for followup in followups {
            self.follow_up(origin, followup);
        }
        self.sync_viewed_trader(origin, Some((level, id)));
    }

    fn trader_for(&self, level: usize, id: i32, origin: ConnectionId) -> Option<Trader> {
        let player = self.player(origin)?;
        let entity = self.entities[level].get(id)?;
        let mob = mob::state(entity)?;
        let career = match (mob::villager_of(entity), trader_of(entity)) {
            (Some(villager), _) => {
                let data = VillagerData::of(&entity.data, VILLAGER_DATA_VILLAGER_DATA);
                let reputation = villager.gossips.reputation(player.profile.id, |_| true);
                Career { offers: villager.offers.clone(), xp: villager.xp, level: data.level, profession: data.profession, trading: villager.trading_player, reputation, levels_up: true }
            }
            (None, Some(trader)) => Career { offers: trader.offers.clone(), xp: 0, level: WANDERER_LEVEL, profession: 0, trading: trader.trading_player, reputation: 0, levels_up: false },
            (None, None) => return None,
        };
        let (yes, no) = if career.levels_up { (YES, NO) } else { (WANDERER_YES, WANDERER_NO) };
        let voicing = mob.voicing();
        let voice = TraderVoice {
            silent: entity.data.boolean(SILENT),
            baby: voicing.baby,
            volume: voicing.volume,
            source: voicing.source,
            yes: mob::sound_id(yes),
            no: mob::sound_id(no),
            ambient_interval: mob.kind.ambient_interval(),
        };
        Some(Trader {
            offers: career.offers.unwrap_or_default(),
            xp: career.xp,
            level: career.level,
            profession: career.profession,
            levels_up: career.levels_up,
            bounds: entity.bounding_box(),
            position: entity.body.position,
            alive: mob::interactive(entity),
            trading: career.trading,
            ambient_sound_time: mob.ambient_sound_time,
            random: entity.random.clone(),
            voice,
            facts: self.villager_trade_facts(level, id)?,
            effects: mob.living.effects.clone(),
            regenerates: mob::can_be_affected(entity.kind, career_regeneration().effect),
            reputation: career.reputation,
            hero: hero_modifier(player.hero_amplifier()),
            done: TradesDone::default(),
        })
    }

    pub(super) fn refresh_viewed_trader(&mut self, origin: ConnectionId) -> Option<(usize, i32)> {
        let (level, id) = self.player(origin).and_then(|player| Some((player.level_index(), player.open_merchant_id()?)))?;
        let trader = self.trader_for(level, id, origin)?;
        self.shared.world.levels[level].lend_trader(id, trader);
        Some((level, id))
    }

    pub(super) fn sync_viewed_trader(&mut self, origin: ConnectionId, lent: Option<(usize, i32)>) {
        let Some((level, id)) = lent else {
            return;
        };
        let Some(trader) = self.shared.world.levels[level].take_trader(id) else {
            return;
        };
        let Some(player) = self.player(origin) else {
            return;
        };
        let still_open = player.level_index() == level && player.open_merchant_id() == Some(id);
        let uuid = player.profile.id;
        self.return_trader(level, id, trader, (uuid, still_open));
    }

    fn return_trader(&mut self, level: usize, id: i32, trader: Trader, (uuid, still_open): (u128, bool)) {
        let Trader { offers, xp, level: villager_level, ambient_sound_time, random, done, .. } = trader;
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        entity.random = random;
        if let Some(trader) = trader_of_mut(entity) {
            trader.offers = Some(offers.clone());
            if !still_open {
                trader.trading_player = None;
            }
        }
        if mob::villager_of(entity).is_some() {
            let mut data = VillagerData::of(&entity.data, VILLAGER_DATA_VILLAGER_DATA);
            if data.level != villager_level {
                data.level = villager_level;
                data.store(&mut entity.data, VILLAGER_DATA_VILLAGER_DATA);
            }
        }
        if let Some(villager) = mob::villager_of_mut(entity) {
            villager.offers = Some(offers);
            villager.xp = xp;
            if done.last_traded {
                villager.last_traded_player = Some(uuid);
            }
            if !still_open {
                villager.trading_player = None;
            }
        }
        if let Some(mob) = mob::state_mut(entity) {
            mob.ambient_sound_time = ambient_sound_time;
        }
        let position = entity.body.position;
        let mut effects = Vec::new();
        for _ in 0..done.levels_gained {
            mob::add_effect(entity, career_regeneration(), &mut effects);
        }
        self.apply_entity_effects(level, id, position, effects);
        let kind = calcite_data::entity_type_id(EXPERIENCE_ORB).expect("vanilla has experience orbs");
        for value in done.orbs {
            let [x, y, z] = position;
            let mut spawned = orb::awarded(self.shared.next_entity_id(), kind, [x, y + ORB_LIFT, z], [0.0; 3], value);
            orb::unstick_orb(&mut spawned, &self.shared.world.levels[level], &self.entities[level]);
            self.spawn_entity(level, spawned);
        }
    }

    pub(in crate::game) fn release_trading_player(&mut self, level: usize, id: i32) {
        if let Some(entity) = self.entities[level].get_mut(id) {
            mob::stop_trading(entity);
        }
    }

    pub(super) fn open_trader(&self, origin: ConnectionId) -> Option<(usize, i32)> {
        let player = self.player(origin)?;
        Some((player.level_index(), player.open_merchant_id()?))
    }

    pub(in crate::game) fn reprice_villager(&mut self, level: usize, id: i32, source: Option<u128>) {
        let reprice = self.entities[level].get(id).and_then(mob::villager_of).and_then(|villager| villager.repricing(source, false));
        if let Some(reprice) = reprice {
            self.reprice_for_trader(level, id, reprice);
        }
    }

    pub(in crate::game) fn reprice_for_trader(&mut self, level: usize, id: i32, reprice: mob::Reprice) {
        let mob::Reprice { trader, source, offers } = reprice;
        let Some(origin) = self.entities[level].player_connection(trader) else {
            return;
        };
        let Some((uuid, hero)) = self.player(origin).map(|player| (player.profile.id, hero_modifier(player.hero_amplifier()))) else {
            return;
        };
        if source.is_some_and(|source| source != uuid) {
            return;
        }
        let Some(villager) = self.entities[level].get_mut(id).and_then(mob::villager_of_mut) else {
            return;
        };
        let current = offers.map(|snapshot| villager.offers.replace(snapshot));
        self.send_special_prices(level, id, origin, uuid, hero);
        let Some(current) = current else {
            return;
        };
        let Some(villager) = self.entities[level].get_mut(id).and_then(mob::villager_of_mut) else {
            return;
        };
        villager.offers = current;
        let reputation = villager.gossips.reputation(uuid, |_| true);
        if let Some(offers) = villager.offers.as_mut() {
            update_special_prices(offers, reputation, hero);
        }
    }

    fn send_special_prices(&mut self, level: usize, id: i32, origin: ConnectionId, uuid: u128, hero: f64) {
        let generated = self.entities[level].get(id).and_then(mob::villager_of).is_some_and(|villager| villager.offers.is_none());
        if generated {
            self.ensure_villager_offers(level, id);
        }
        let passes = if generated { 2 } else { 1 };
        for _ in 0..passes {
            let Some(villager) = self.entities[level].get_mut(id).and_then(mob::villager_of_mut) else {
                return;
            };
            let reputation = villager.gossips.reputation(uuid, |_| true);
            let Some(offers) = villager.offers.as_mut() else {
                return;
            };
            update_special_prices(offers, reputation, hero);
            if offers.is_empty() {
                return;
            }
            self.send_repriced_offers(origin);
        }
    }

    fn send_repriced_offers(&mut self, origin: ConnectionId) {
        let lent = self.refresh_viewed_trader(origin);
        let mut others = Vec::new();
        let mut followups = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(listener) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            listener.merchant_repriced(&peer.commands, &mut self.shared, &mut scores, &mut followups);
        }
        self.broadcast_from(origin, &others);
        for followup in followups {
            self.follow_up(origin, followup);
        }
        self.sync_viewed_trader(origin, lent);
    }
}
