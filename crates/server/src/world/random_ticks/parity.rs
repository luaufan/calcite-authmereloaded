use std::mem;
use std::sync::Arc;

use calcite_data::Direction;
use calcite_nbt::Tag;
use calcite_parity::{compare_lines, run_java};
use calcite_random::{LegacyRandom, RandomSource};
use calcite_items::{ItemStack, Patch};
use calcite_world::{GameRules, NeighborTick, UpgradeData};

use super::super::Slot;
use super::super::block_entities::{Data, type_name};
use super::super::blocks::{Pos, UPDATE_ALL};
use super::super::scheduled::TickKind;
use super::super::interaction::Effect;
use super::super::shell::{RADIUS, Shell, state};
use super::ChunkTickRules;
use super::attribute_parity::{attributes, set_clocks};

const MANIFEST_DIR: &str = env!("CARGO_MANIFEST_DIR");
const SCRIPT: &str = include_str!("../../../tests/random_ticks.txt");
const TICKING: i32 = 1;
const CHESTS: [&str; 2] = ["minecraft:chest", "minecraft:trapped_chest"];

fn sound_name(event: calcite_data::SoundEvent) -> &'static str {
    match event {
        calcite_data::SoundEvent::Registered(id) => {
            calcite_data::registry("minecraft:sound_event").and_then(|events| events.name_of(id as usize)).expect("sounds are registered")
        }
        calcite_data::SoundEvent::Direct(name, _) => name,
    }
}

fn item_name(item: u32) -> &'static str {
    calcite_data::registry("minecraft:item").and_then(|items| items.name_of(item as usize)).expect("drops hold registered items")
}

struct Scenario {
    name: String,
    shell: Shell,
    rules: ChunkTickRules,
    out: Vec<String>,
    sounds: bool,
}

impl Scenario {
    fn new(name: &str, dimension: &str, biome: &str, sea_level: i32) -> Scenario {
        let defaults = GameRules::load(None).value;
        Scenario {
            name: name.to_owned(),
            shell: Shell::with(dimension, biome, sea_level),
            rules: ChunkTickRules::read(&defaults),
            out: Vec::new(),
            sounds: false,
        }
    }

    fn flush(&mut self, label: &str) {
        for ([x, y, z], state) in mem::take(&mut self.shell.level.blocks.log) {
            self.out.push(format!("{label} change {x},{y},{z}={}", state.id()));
        }
        let mut drops = Vec::new();
        let mut primings = Vec::new();
        for effect in self.shell.level.release() {
            match effect {
                Effect::Event { kind, pos: [x, y, z], data, .. } => self.out.push(format!("{label} event {kind} {x},{y},{z}={data}")),
                Effect::Drop(drop) => {
                    let [x, y, z] = drop.position.map(|axis| axis.to_bits() as i64);
                    drops.push(format!("{label} drop {x},{y},{z}={}x{}", item_name(drop.stack.item), drop.stack.count));
                }
                Effect::Hatch(hatchling) => {
                    let [x, y, z] = hatchling.position.map(|axis| axis.to_bits() as i64);
                    let y_rot = hatchling.y_rot.to_bits() as i32;
                    drops.push(format!("{label} hatch {} {x},{y},{z} y_rot={y_rot} baby={} persistent={}", hatchling.kind, hatchling.baby, hatchling.persistent));
                }
                Effect::Primed(primed) => primings.push(primed),
                Effect::Sound { event, position, volume, pitch, .. } if self.sounds => {
                    let [x, y, z] = position.map(|axis| axis.to_bits() as i64);
                    let (volume, pitch) = (volume.to_bits() as i32, pitch.to_bits() as i32);
                    self.out.push(format!("{label} sound {} {x},{y},{z} {volume},{pitch}", sound_name(event)));
                }
                _ => {}
            }
        }
        self.out.extend(drops);
        for primed in primings {
            let [x, y, z] = primed.position.map(|axis| axis.to_bits() as i64);
            let [dx, dy, dz] = primed.delta.map(|axis| axis.to_bits() as i64);
            self.out.push(format!("{label} primed {x},{y},{z} {dx},{dy},{dz} fuse={}", primed.fuse));
        }
    }

    fn tick_catalyst(&mut self, pos: Pos, count: i32) {
        let label = format!("{} catalyst", self.name);
        for _ in 0..count {
            self.shell.level.tick_catalyst(pos);
            self.shell.level.update_light();
            self.flush(&label);
            let Some(Data::SculkCatalyst(catalyst)) = self.shell.level.block_entity(pos).map(|entity| &entity.data) else {
                panic!("{pos:?} holds a sculk catalyst");
            };
            for cursor in &catalyst.spreader.cursors {
                let [x, y, z] = cursor.position;
                let faces = cursor.facings.map_or("none".to_owned(), |faces| faces.to_string());
                self.out.push(format!(
                    "{label} cursor {x},{y},{z} charge={} decay={} delay={} faces={faces}",
                    cursor.charge, cursor.decay_delay, cursor.update_delay
                ));
            }
        }
    }

    fn chests(&self) -> Vec<(Pos, Vec<String>)> {
        let mut chests: Vec<(Pos, Vec<String>)> = self
            .shell
            .level
            .chunks
            .values()
            .flat_map(|slot| slot.entities.iter())
            .filter(|entity| CHESTS.contains(&type_name(entity.kind)))
            .filter_map(|entity| {
                let items: Vec<String> = entity
                    .container()?
                    .items
                    .iter()
                    .enumerate()
                    .filter_map(|(slot, stack)| stack.as_ref().map(|stack| format!("{slot}:{}*{}", item_name(stack.item), stack.count)))
                    .collect();
                (!items.is_empty()).then_some((entity.pos, items))
            })
            .collect();
        chests.sort_by_key(|&([x, y, z], _)| (y, z, x));
        chests
    }

    fn upgrade(&mut self, words: &[&str]) {
        let chunk = (number(words, 1), number(words, 2));
        let mut data = UpgradeData { indices: vec![None; self.shell.level.dimension_type.section_count()], sides: number(words, 3) as u8, ..UpgradeData::default() };
        for word in &words[4..] {
            if let Some((kind, tick)) = word.split_once('=') {
                let (name, values) = tick.split_once('@').expect("a tick is name@x,y,z,t,p");
                let values: Vec<i32> = values.split(',').map(|value| value.parse().expect("tick numbers")).collect();
                let tick = NeighborTick { kind: name.to_owned(), pos: [values[0], values[1], values[2]], delay: values[3], priority: values[4] };
                if kind == "block" { data.block_ticks.push(tick) } else { data.fluid_ticks.push(tick) }
            } else {
                let (index, coordinates) = word.split_once(':').expect("an index is section:coordinates");
                let index: usize = index.parse().expect("a section index");
                data.indices[index] = Some(coordinates.split(',').map(|value| value.parse().expect("a coordinate")).collect());
            }
        }
        if let Some(Slot { chunk: loaded, .. }) = self.shell.level.chunks.get_mut(&chunk) {
            Arc::make_mut(loaded).kept.upgrade_data = Some(data);
        }
        self.shell.level.upgrade_chunk(chunk);
        self.shell.level.update_light();
        let label = format!("{} upgrade", self.name);
        self.flush(&label);
    }

    fn put_item(&mut self, pos: Pos, slot: usize, name: &str, count: i32) {
        let item = calcite_data::registry("minecraft:item").and_then(|items| items.id_of(name)).expect("a registered item") as u32;
        let container = self.shell.level.block_entity_mut(pos).and_then(|entity| entity.container_mut()).expect("a chest is there");
        container.items[slot] = Some(ItemStack::new(item, count, Patch::default()));
    }

    fn charge(&mut self, pos: Pos, start: Pos, charge: i32) {
        let Some(Data::SculkCatalyst(catalyst)) = self.shell.level.block_entity_mut(pos).map(|entity| &mut entity.data) else {
            panic!("{pos:?} holds a sculk catalyst");
        };
        catalyst.spreader.add_cursors(start, charge);
    }

    fn tick(&mut self, count: i32, speed: i32) {
        self.rules.speed = speed;
        for _ in 0..count {
            let time = self.shell.level.game_time() + 1;
            let mut finished = self.shell.level.tick_scheduled(TickKind::Blocks, time, |_, _, _| true, |_, _| true);
            while !finished {
                finished = self.shell.level.drain_scheduled(TickKind::Blocks);
            }
            for x in -TICKING..=TICKING {
                for z in -TICKING..=TICKING {
                    self.shell.level.tick_chunk((x, z), &self.rules);
                }
            }
            self.shell.level.update_light();
            self.flush(&format!("{} t{time}", self.name));
        }
    }

    fn finish(&mut self) {
        let label = format!("{} end", self.name);
        let mut hash = 0i64;
        for x in -RADIUS * 16..(RADIUS + 1) * 16 {
            for z in -RADIUS * 16..(RADIUS + 1) * 16 {
                for y in self.shell.level.min_y()..=self.shell.level.max_y() {
                    hash = hash.wrapping_mul(31).wrapping_add(i64::from(self.shell.level.block([x, y, z]).id()));
                }
            }
        }
        self.out.push(format!("{label} blocks={hash}"));
        for x in -RADIUS..=RADIUS {
            for z in -RADIUS..=RADIUS {
                let (blocks, fluids) = self.shell.level.packed_ticks((x, z)).encoded();
                for tick in blocks.into_iter().chain(fluids) {
                    let int = |key: &str| tick.get(key).and_then(Tag::int_value).unwrap_or(0);
                    let name = tick.string("i").unwrap_or_default();
                    self.out.push(format!("{label} tick {name} {},{},{}={},{}", int("x"), int("y"), int("z"), int("t"), int("p")));
                }
            }
        }
        let mut hives = self.shell.level.beehives();
        hives.sort_by_key(|&([x, y, z], _)| (y, z, x));
        for ([x, y, z], bees) in hives {
            let bees: Vec<String> = bees.iter().map(|(ticks, min)| format!("{ticks}/{min}")).collect();
            self.out.push(format!("{label} bees {x},{y},{z}={}", bees.join(" ")));
        }
        for ([x, y, z], items) in self.chests() {
            self.out.push(format!("{label} chest {x},{y},{z}={}", items.join(" ")));
        }
        let next = self.shell.level.random.next_long();
        self.out.push(format!("{label} random={next},{}", self.shell.level.rand_value));
    }
}

fn sky(words: &[&str]) -> String {
    let mut scenario = Scenario::new("sky", words[1], "minecraft:plains", 0);
    let ticks: i64 = words[2].parse().expect("clock ticks are a long");
    let (rain, thunder): (f32, f32) = (words[3].parse().expect("a rain level"), words[4].parse().expect("a thunder level"));
    scenario.shell.level.weather.rain = rain;
    scenario.shell.level.weather.old_rain = rain;
    scenario.shell.level.weather.thunder = thunder;
    scenario.shell.level.weather.old_thunder = thunder;
    set_clocks(&mut scenario.shell, ticks);
    scenario.shell.level.update_sky_brightness();
    let level = &scenario.shell.level;
    let sun = level.dimension_attribute(calcite_data::env_ids::SUN_ANGLE).float();
    format!("sky {} {ticks} {rain:?} {thunder:?}={} sun={}", words[1], level.sky_darken, sun.to_bits() as i32)
}

fn number(words: &[&str], index: usize) -> i32 {
    words[index].parse().unwrap_or_else(|_| panic!("{} is a number", words[index]))
}

fn run_script(script: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Option<Scenario> = None;
    for line in script.lines() {
        let text = line.split('#').next().unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        if words[0] == "sky" {
            if let Some(done) = current.take() {
                out.extend(done.out);
            }
            out.push(sky(&words));
            continue;
        }
        if words[0] == "scenario" {
            if let Some(done) = current.take() {
                out.extend(done.out);
            }
            current = Some(Scenario::new(words[1], words[2], words[3], number(&words, 4)));
            continue;
        }
        let scenario = current.as_mut().expect("commands follow a scenario");
        let pos = |first: usize| [number(&words, first), number(&words, first + 1), number(&words, first + 2)];
        match words[0] {
            "fill" => {
                let (from, to, filler) = (pos(1), pos(4), state(words[7]));
                for y in from[1]..=to[1] {
                    for z in from[2]..=to[2] {
                        for x in from[0]..=to[0] {
                            scenario.shell.raw_set([x, y, z], filler);
                        }
                    }
                }
            }
            "set" => scenario.shell.raw_set(pos(1), state(words[4])),
            "start" => scenario.shell.start(),
            "seed" => {
                *scenario.shell.level.random = LegacyRandom::new(words[1].parse().expect("a seed is a long"));
                scenario.shell.level.rand_value = number(&words, 2);
            }
            "rain" => {
                let rain: f32 = words[1].parse().expect("a rain level is a float");
                scenario.shell.level.weather.rain = rain;
                scenario.shell.level.weather.old_rain = rain;
            }
            "rule" if words[1] == "max_snow_accumulation_height" => scenario.rules.max_snow_height = number(&words, 2),
            "tick" => scenario.tick(number(&words, 1), number(&words, 2)),
            "random" => {
                let at = pos(1);
                let count = if words.len() > 4 { number(&words, 4) } else { 1 };
                let label = format!("{} random", scenario.name);
                for _ in 0..count {
                    let state = scenario.shell.level.block(at);
                    scenario.shell.level.random_tick(state, at, &scenario.rules);
                    scenario.shell.level.update_light();
                    scenario.flush(&label);
                }
            }
            "upgrade" => scenario.upgrade(&words),
            "item" => scenario.put_item(pos(1), number(&words, 4) as usize, words[5], number(&words, 6)),
            "place" => {
                scenario.shell.level.set_block(pos(1), state(words[4]), UPDATE_ALL);
                scenario.shell.level.update_light();
                let label = format!("{} place", scenario.name);
                scenario.flush(&label);
            }
            "bonemeal" => {
                let label = format!("{} bonemeal", scenario.name);
                let at = pos(1);
                let grew = scenario.shell.level.grow_crop(at).unwrap_or_else(|_| panic!("{at:?} isn't bonemealable here yet"));
                scenario.shell.level.update_light();
                scenario.flush(&label);
                scenario.out.push(format!("{label} grew {grew}"));
            }
            "water" => {
                let label = format!("{} water", scenario.name);
                let face = words.get(4).map(|name| Direction::from_name(name).expect("a clicked face is a direction"));
                let grew = scenario.shell.level.grow_water_plant(pos(1), face);
                scenario.shell.level.update_light();
                scenario.flush(&label);
                scenario.out.push(format!("{label} grew {grew}"));
            }
            "precipitation" => {
                scenario.shell.level.tick_precipitation([number(&words, 1), 0, number(&words, 2)], &scenario.rules);
                scenario.shell.level.update_light();
                let label = format!("{} precipitation", scenario.name);
                scenario.flush(&label);
            }
            "sounds" => scenario.sounds = true,
            "charge" => scenario.charge(pos(1), pos(4), number(&words, 7)),
            "catalyst" => scenario.tick_catalyst(pos(1), number(&words, 4)),
            "darken" => scenario.shell.level.sky_darken = number(&words, 1),
            "difficulty" => scenario.shell.level.fire.difficulty = number(&words, 1),
            "biome_attributes" => {}
            "attributes" => {
                let label = format!("{} attributes", scenario.name);
                let lines = attributes(&mut scenario.shell, &label, &words);
                scenario.out.extend(lines);
            }
            "timeline_attributes" => set_clocks(&mut scenario.shell, words[1].parse().expect("clock ticks are a long")),
            "end" => scenario.finish(),
            other => panic!("unknown random tick script command {other}"),
        }
    }
    if let Some(done) = current {
        out.extend(done.out);
    }
    out
}

#[test]
fn random_ticks_match_vanilla() {
    calcite_parity::install_reference();
    calcite_registries::install_vanilla();
    let vanilla = run_java(MANIFEST_DIR, "tests/RandomTickParity.java", &[], SCRIPT.as_bytes());
    let ours = run_script(SCRIPT);
    compare_lines(&vanilla, &ours);
}
