use std::net::SocketAddr;
use std::time::Duration;

use calcite_protocol::play;

use super::commands::{check_granted, run};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GROUP: &str = "item-pickups";
const NAMESPACE: &str = "pickups";
const ADVANCEMENTS: &[&str] = &["by_player", "by_player_ten", "by_player_six", "by_thrower", "by_zombie", "zombie_sword"];
const SETTLE: Duration = Duration::from_millis(1500);
const INVENTORY_SLOTS: usize = 36;
const SETUP: &[&str] = &["tp @s 0.5 -60 0.5 0 0", "clear", "gamemode survival", "time set 18000", "gamerule advance_time false"];
const DIRT: &str = r#"summon item 0.5 -60 1.5 {PickupDelay:20s,Item:{id:"minecraft:dirt",count:10}}"#;
const OWNED: &str = "execute as @e[type=item] run data modify entity @s Thrower set from entity @p UUID";
const LOOKS: &[&str] = &["data get entity @e[type=item,limit=1] Item", "data get entity @s Inventory[{Slot:35b}]"];
const ZOMBIE: &str = "summon zombie 6.5 -60 0.5 {NoAI:1b,Silent:1b,CanPickUpLoot:1b,PersistenceRequired:1b}";
const SWORD: &str = r#"summon item 6.5 -60 0.5 {PickupDelay:20s,Item:{id:"minecraft:iron_sword",count:1}}"#;
const CLEARED: &[&str] = &["clear", "gamemode creative", "kill @e[type=!player]"];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, pick_up)])
}

fn pick_up(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    drop_owned(session, "picks up a whole stack", DIRT);
    check_granted(session, NAMESPACE, ADVANCEMENTS);
    let filled = fill_inventory();
    let filled: Vec<&str> = filled.iter().map(String::as_str).collect();
    run(session, &filled);
    drop_owned(session, "picks up part of a stack", DIRT);
    run(session, LOOKS);
    check_granted(session, NAMESPACE, ADVANCEMENTS);
    run(session, &["kill @e[type=item]", "gamemode creative"]);
    drop_owned(session, "picks up part of a stack in creative", DIRT);
    run(session, LOOKS);
    check_granted(session, NAMESPACE, ADVANCEMENTS);
    run(session, &["gamemode survival", ZOMBIE]);
    drop_owned(session, "lets a zombie pick up a sword", SWORD);
    run(session, &["data get entity @e[type=zombie,limit=1] equipment"]);
    check_granted(session, NAMESPACE, ADVANCEMENTS);
    run(session, CLEARED);
    session.step("lets the zombie's body vanish", &[play::client_tick_end()], SETTLE);
}

fn drop_owned(session: &mut Session, label: &str, summon: &str) {
    run(session, &[summon, OWNED]);
    session.step(label, &[play::client_tick_end()], SETTLE);
}

fn fill_inventory() -> Vec<String> {
    (0..INVENTORY_SLOTS)
        .map(|slot| match slot {
            35 => format!("item replace entity @s container.{slot} with dirt 60"),
            _ => format!("item replace entity @s container.{slot} with stone 64"),
        })
        .collect()
}
