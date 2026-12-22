use std::collections::HashMap;

use calcite_data::BlockState;
use calcite_pathfinding::{BlockPathTypes, Path, PathType, PathfinderMob, SearchLimits};

use super::level::{Level, Region, parse_state};
use super::mob::{Profile, profile};
use super::nav_script::{NavState, run_nav_command};

pub const REGION_OFFSET: i32 = 8;
const TYPES_RADIUS: i32 = 40;
const STATES_PER_LINE: usize = 64;

pub fn number<T: std::str::FromStr>(word: &str) -> T {
    word.parse().unwrap_or_else(|_| panic!("{word} is not a number"))
}

pub fn position(text: &str) -> [i32; 3] {
    let parts: Vec<i32> = text.split(',').map(number).collect();
    [parts[0], parts[1], parts[2]]
}

pub fn bits(value: f32) -> i32 {
    value.to_bits() as i32
}

fn find(level: &mut Level, profile: &mut Profile, words: &[&str]) -> Option<Path> {
    let range: f32 = number(words[0]);
    let limits = SearchLimits {
        max_path_length: range,
        reach_range: number(words[1]),
        max_visited_nodes_multiplier: number(words[3]),
    };
    profile.finder.set_max_visited_nodes(number(words[2]));
    let targets: Vec<[i32; 3]> = words[4..].iter().map(|word| position(word)).collect();
    let mut unique = Vec::with_capacity(targets.len());
    for target in targets {
        if !unique.contains(&target) {
            unique.push(target);
        }
    }
    let center = profile.mob.path_body().block_position();
    let region = Region::around(&level.layout, center, (range + REGION_OFFSET as f32) as i32);
    profile.finder.find_path(&region, Some(&mut level.cache), &mut profile.mob, &unique, &limits)
}

pub fn print(out: &mut Vec<String>, label: &str, path: Option<&Path>) {
    let Some(path) = path else {
        out.push(format!("{label} none"));
        return;
    };
    let [x, y, z] = path.target();
    out.push(format!(
        "{label} reached={} target={x},{y},{z} dist={} nodes={}",
        path.can_reach(),
        bits(path.dist_to_target()),
        path.node_count()
    ));
    for (index, node) in path.nodes().iter().enumerate() {
        out.push(format!(
            "{label} node {index}={},{},{},{},{},{},{},{},{},{}",
            node.x,
            node.y,
            node.z,
            node.path_type.id(),
            bits(node.g),
            bits(node.h),
            bits(node.f),
            bits(node.walked_distance),
            bits(node.cost_malus),
            node.closed
        ));
    }
}

fn types(out: &mut Vec<String>, level: &mut Level, profile: &mut Profile, words: &[&str]) {
    let [x0, y0, z0, x1, y1, z1] = [2, 3, 4, 5, 6, 7].map(|index| number::<i32>(words[index]));
    let center = profile.mob.path_body().block_position();
    let region = Region::around(&level.layout, center, TYPES_RADIUS);
    for y in y0..=y1 {
        for z in z0..=z1 {
            let line: Vec<String> = (x0..=x1)
                .map(|x| {
                    let evaluator = profile.finder.evaluator_mut();
                    evaluator.path_type_of_mob(&region, Some(&mut level.cache), &mut profile.mob, [x, y, z]).id().to_string()
                })
                .collect();
            out.push(format!("types {} {x0},{y},{z}={}", words[1], line.join(",")));
        }
    }
}

fn malus(out: &mut Vec<String>, profile: &Profile, name: &str) {
    let line: Vec<String> = PathType::ALL
        .iter()
        .map(|&path_type| bits(profile.mob.pathfinding_malus(path_type)).to_string())
        .collect();
    out.push(format!("malus {name}={}", line.join(",")));
}

fn states(out: &mut Vec<String>) {
    let types = BlockPathTypes::current();
    let ids: Vec<String> = (0..BlockState::count())
        .map(|id| types.path_type(BlockState::from_id(id as u16).expect("a state id")).id().to_string())
        .collect();
    for (index, line) in ids.chunks(STATES_PER_LINE).enumerate() {
        out.push(format!("states {}={}", index * STATES_PER_LINE, line.join(",")));
    }
}

pub fn run_script(script: &str, out: &mut Vec<String>) {
    let mut level = Level::new(-64, 384, 63);
    let mut profiles: HashMap<String, Profile> = HashMap::new();
    let mut paths = 0;
    let mut navigation = NavState::default();
    for line in script.lines() {
        let text = line.split('#').next().unwrap_or_default().trim();
        if text.is_empty() {
            continue;
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        match words[0] {
            "world" => {
                level = Level::new(number(words[1]), number(words[2]), number(words[3]));
                profiles.clear();
                navigation = NavState::default();
            }
            "fill" => {
                let state = parse_state(words[7]);
                let [x0, y0, z0, x1, y1, z1] = [1, 2, 3, 4, 5, 6].map(|index| number::<i32>(words[index]));
                for y in y0..=y1 {
                    for z in z0..=z1 {
                        for x in x0..=x1 {
                            level.layout.put(x, y, z, state);
                        }
                    }
                }
            }
            "set" | "update" => {
                let [x, y, z] = [1, 2, 3].map(|index| number::<i32>(words[index]));
                level.layout.put(x, y, z, parse_state(words[4]));
                if words[0] == "update" {
                    level.cache.invalidate(x, y, z);
                }
            }
            "mob" => {
                profiles.insert(words[1].to_owned(), profile(&words));
            }
            "at" if profiles.contains_key(words[1]) => {
                let profile = profiles.get_mut(words[1]).expect("a known mob");
                profile.mob.position = [2, 3, 4].map(|index| number::<f64>(words[index]));
            }
            "path" => {
                let profile = profiles.get_mut(words[1]).expect("a known mob");
                let path = find(&mut level, profile, &words[2..]);
                print(out, &format!("path {paths} {}", words[1]), path.as_ref());
                paths += 1;
            }
            "types" => types(out, &mut level, profiles.get_mut(words[1]).expect("a known mob"), &words),
            "neighbors" => {
                let profile = profiles.get_mut(words[1]).expect("a known mob");
                let center = profile.mob.path_body().block_position();
                let region = Region::around(&level.layout, center, TYPES_RADIUS);
                let pos = position(words[2]);
                for node in profile.finder.evaluator_mut().neighbors_of(&region, Some(&mut level.cache), &mut profile.mob, pos) {
                    out.push(format!("neighbor {} {}={},{},{},{},{}", words[1], words[2], node.x, node.y, node.z, node.path_type.id(), bits(node.cost_malus)));
                }
            }
            "malus" => malus(out, profiles.get(words[1]).expect("a known mob"), words[1]),
            "states" => states(out),
            command => {
                if !run_nav_command(&words, &mut level, &mut navigation, out) {
                    panic!("unknown path script command {command}");
                }
            }
        }
    }
}
