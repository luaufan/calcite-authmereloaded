use std::net::SocketAddr;

use calcite_data::Direction;

use super::commands::run;
use super::interaction::{MAIN_HAND, Sequence};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const GROUP: &str = "sapling-growth";
const PULSES: usize = 12;
const DISPENSE_DELAY: &str = "tick step 6";
const SETUP: &[&str] = &["gamerule random_tick_speed 0", "tp @s 0.5 -60 0.5 0 0", "tick freeze"];
const GROUND: i32 = -61;
const MEGAS: [(i32, i32, &str); 2] = [(-6, 26, "spruce_sapling"), (6, 26, "jungle_sapling")];
const MEGA_CLICKS: usize = 8;
const TOP: [f32; 3] = [0.5, 1.0, 0.5];
const PLANT: i32 = -60;

enum Target {
    Single(&'static str),
    Square(&'static str),
    Rooted(&'static str, &'static str),
    Ground(&'static str),
}

const TARGETS: [(i32, i32, Target); 17] = [
    (-30, 10, Target::Single("oak_sapling")),
    (-18, 10, Target::Single("birch_sapling")),
    (-6, 10, Target::Single("spruce_sapling")),
    (6, 10, Target::Single("jungle_sapling")),
    (18, 10, Target::Single("acacia_sapling")),
    (30, 10, Target::Single("cherry_sapling")),
    (-30, 26, Target::Square("dark_oak_sapling")),
    (-18, 26, Target::Square("pale_oak_sapling")),
    (18, 26, Target::Single("mangrove_propagule")),
    (30, 26, Target::Single("azalea")),
    (-30, 42, Target::Single("flowering_azalea")),
    (-18, 42, Target::Rooted("brown_mushroom", "mycelium")),
    (-6, 42, Target::Rooted("red_mushroom", "podzol")),
    (6, 42, Target::Rooted("crimson_fungus", "crimson_nylium")),
    (18, 42, Target::Rooted("warped_fungus", "warped_nylium")),
    (30, 42, Target::Ground("grass_block")),
    (42, 42, Target::Ground("moss_block")),
];

pub fn compare(vanilla: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((vanilla, None), (ours, None), GROUP, &[(OPERATOR, grow)])
}

fn target_y(target: &Target) -> i32 {
    match target {
        Target::Ground(_) => GROUND,
        _ => PLANT,
    }
}

fn planted((x, z, target): &(i32, i32, Target)) -> Vec<String> {
    let y = target_y(target);
    let mut commands = match target {
        Target::Single(block) => vec![format!("setblock {x} {y} {z} {block}")],
        Target::Square(block) => vec![format!("fill {x} {y} {z} {} {y} {} {block}", x + 1, z + 1)],
        Target::Rooted(block, soil) => vec![format!("setblock {x} {GROUND} {z} {soil}"), format!("setblock {x} {y} {z} {block}")],
        Target::Ground(block) => vec![format!("setblock {x} {y} {z} {block}")],
    };
    commands.push(format!(r#"setblock {} {y} {z} dispenser[facing=east]{{Items:[{{Slot:0b,id:"minecraft:bone_meal",count:64}}]}}"#, x - 1));
    commands
}

fn powered(on: bool) -> Vec<String> {
    let block = if on { "redstone_block" } else { "air" };
    TARGETS.iter().map(|(x, z, target)| format!("setblock {} {} {z} {block}", x - 2, target_y(target))).collect()
}

fn grow(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    run(session, SETUP);
    let planting: Vec<String> = TARGETS.iter().flat_map(planted).collect();
    run(session, &planting.iter().map(String::as_str).collect::<Vec<_>>());
    let on = powered(true);
    let off = powered(false);
    for _ in 0..PULSES {
        run(session, &on.iter().map(String::as_str).collect::<Vec<_>>());
        run(session, &[DISPENSE_DELAY]);
        run(session, &off.iter().map(String::as_str).collect::<Vec<_>>());
        run(session, &["tick step 1"]);
    }
    let hand = Sequence::default();
    for (x, z, sapling) in MEGAS {
        run(session, &[format!("fill {x} {PLANT} {z} {} {PLANT} {} {sapling}", x + 1, z + 1).as_str(), format!("tp @s {}.5 {PLANT} {}.5 0 0", x, z - 3).as_str(), "item replace entity @s weapon.mainhand with bone_meal 64"]);
        for _ in 0..MEGA_CLICKS {
            session.step("bone meals the square of saplings", &[hand.click(MAIN_HAND, [x, PLANT, z], Direction::Up, TOP)], STEP);
        }
    }
    let looks: Vec<String> = TARGETS.iter().map(|(x, z, target)| format!("data get block {} {} {z} Items", x - 1, target_y(target))).collect();
    run(session, &looks.iter().map(String::as_str).collect::<Vec<_>>());
}
