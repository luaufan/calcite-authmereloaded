use calcite_items::MerchantOffer;
use calcite_loot::EntityParams;
use calcite_random::LegacyRandom;

use super::super::Level;
use crate::game::Effects;
use crate::physics::Aabb;

pub struct TraderVoice {
    pub silent: bool,
    pub baby: bool,
    pub volume: f32,
    pub source: i32,
    pub yes: u32,
    pub no: u32,
    pub ambient_interval: i32,
}

pub struct Trader {
    pub offers: Vec<MerchantOffer>,
    pub xp: i32,
    pub level: i32,
    pub profession: i32,
    pub levels_up: bool,
    pub bounds: Aabb,
    pub position: [f64; 3],
    pub alive: bool,
    pub trading: Option<i32>,
    pub ambient_sound_time: i32,
    pub random: LegacyRandom,
    pub voice: TraderVoice,
    pub facts: EntityParams,
    pub effects: Effects,
    pub regenerates: bool,
    pub reputation: i32,
    pub hero: f64,
    pub done: TradesDone,
}

#[derive(Default)]
pub struct TradesDone {
    pub orbs: Vec<i32>,
    pub levels_gained: i32,
    pub last_traded: bool,
}

impl Level {
    pub fn lend_trader(&mut self, id: i32, trader: Trader) {
        self.containers.traders.insert(id, trader);
    }

    pub fn trader(&self, id: i32) -> Option<&Trader> {
        self.containers.traders.get(&id)
    }

    pub fn trader_mut(&mut self, id: i32) -> Option<&mut Trader> {
        self.containers.traders.get_mut(&id)
    }

    pub fn take_trader(&mut self, id: i32) -> Option<Trader> {
        self.containers.traders.remove(&id)
    }
}
