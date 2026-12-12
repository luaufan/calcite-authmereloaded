use std::net::SocketAddr;
use std::time::Duration;

use super::interaction::{Sequence, select};
use super::party::{Party, compare_parties};
use super::placing::ground;

pub const GROUP: &str = "late-digs";
pub const MINER: &str = "Miner";
pub const ONLOOKER: &str = "Onlooker";
pub const SETUP: &[&str] = &["gamerule random_tick_speed 0", "gamerule block_drops false", "setworldspawn 0 -60 60"];
const SETTLE: Duration = Duration::from_millis(1500);
const STOPPED_STONE: [i32; 3] = [2, -60, 2];
const OVERDUG_STONE: [i32; 3] = [2, -60, -2];
const SLOW_PICKAXE: i16 = 1;
const STONE: i16 = 2;

fn dig(party: &mut Party<'_>) {
    let miner = Sequence::default();
    let onlooker = Sequence::default();
    party.join(MINER);
    party.join(ONLOOKER);
    party.step(ONLOOKER, "takes stone", &[select(STONE)]);
    party.step(ONLOOKER, "places two stones", &[onlooker.place_on_top(ground(2, 2)), onlooker.place_on_top(ground(2, -2))]);
    party.step(MINER, "takes the slower pickaxe", &[select(SLOW_PICKAXE)]);
    party.step_for(MINER, "stops digging stone before it breaks", &[miner.start(STOPPED_STONE), miner.stop(STOPPED_STONE)], SETTLE);
    party.leave(ONLOOKER);
    party.step_for(MINER, "keeps digging stone past its break", &[miner.start(OVERDUG_STONE)], SETTLE);
    party.step(MINER, "gives up on the overdug stone", &[miner.abort(OVERDUG_STONE)]);
    party.leave(MINER);
}

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_parties((vanilla, None), (ours, None), GROUP, dig)
}
