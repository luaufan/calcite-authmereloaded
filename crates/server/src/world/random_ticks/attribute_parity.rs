use calcite_data::{BedTime, EnvValue, SpawnCount, SpawnSettings, TriState, entity_types, environment_attributes, mob_categories};
use calcite_nbt::{Compound, Tag};
use calcite_world::Clocks;

use super::super::registry_entries;
use super::super::shell::Shell;

const WORLD_CLOCKS: &str = "minecraft:world_clock";
const MOON_PHASES: [&str; 8] = ["full_moon", "waning_gibbous", "third_quarter", "waning_crescent", "new_moon", "waxing_crescent", "first_quarter", "waxing_gibbous"];

fn bits(values: &[f32]) -> String {
    values.iter().map(|value| (value.to_bits() as i32).to_string()).collect::<Vec<_>>().join(",")
}

fn compound(entries: Vec<(&str, Tag)>) -> Tag {
    let mut compound = Compound::new();
    for (key, value) in entries {
        compound.insert(key.to_owned(), value);
    }
    Tag::Compound(compound)
}

fn bed_time(time: BedTime) -> Tag {
    Tag::String(match time {
        BedTime::Always => "always",
        BedTime::WhenDark => "when_dark",
        BedTime::Never => "never",
    }
    .to_owned())
}

fn count(count: SpawnCount) -> Tag {
    let typed = |kind: &str, mut fields: Vec<(&str, Tag)>| {
        fields.insert(0, ("type", Tag::String(format!("minecraft:{kind}"))));
        compound(fields)
    };
    let range = |min: i32, max: i32| vec![("min_inclusive", Tag::Int(min)), ("max_inclusive", Tag::Int(max))];
    match count {
        SpawnCount::Constant(value) => Tag::Int(value),
        SpawnCount::Uniform { min, max } => typed("uniform", range(min, max)),
        SpawnCount::BiasedToBottom { min, max } => typed("biased_to_bottom", range(min, max)),
        SpawnCount::VeryBiasedToBottom { min, max } => typed("very_biased_to_bottom", range(min, max)),
        SpawnCount::Clamped { source, min, max } => typed("clamped", [vec![("source", self::count(*source))], range(min, max)].concat()),
        SpawnCount::ClampedNormal { mean, deviation, min, max } => {
            typed("clamped_normal", [vec![("mean", Tag::Float(mean)), ("deviation", Tag::Float(deviation))], range(min, max)].concat())
        }
        SpawnCount::Trapezoid { min, max, plateau } => typed("trapezoid", vec![("min", Tag::Int(min)), ("max", Tag::Int(max)), ("plateau", Tag::Int(plateau))]),
        SpawnCount::WeightedList { entries, .. } => {
            let distribution = entries.iter().map(|&(data, weight)| compound(vec![("data", self::count(data)), ("weight", Tag::Int(weight))])).collect();
            typed("weighted_list", vec![("distribution", Tag::List(distribution))])
        }
    }
}

fn entity_name(id: u16) -> Tag {
    Tag::String(entity_types()[usize::from(id)].name.to_owned())
}

fn spawns(settings: &SpawnSettings) -> Tag {
    let mut categories = Compound::new();
    for (category, spawners) in &settings.categories {
        let list = spawners
            .iter()
            .map(|spawner| compound(vec![("type", entity_name(spawner.entity_type)), ("count", count(spawner.count)), ("weight", Tag::Int(spawner.weight))]))
            .collect();
        categories.insert(mob_categories()[*category].name.to_owned(), Tag::List(list));
    }
    let mut costs = Compound::new();
    for cost in &settings.costs {
        let entry = compound(vec![("energy_budget", Tag::Double(cost.energy_budget)), ("charge", Tag::Double(cost.charge))]);
        costs.insert(entity_types()[usize::from(cost.entity_type)].name.to_owned(), entry);
    }
    compound(vec![("spawns_by_category", Tag::Compound(categories)), ("spawn_costs", Tag::Compound(costs))])
}

fn encoded(value: &EnvValue) -> Tag {
    match value {
        EnvValue::Bool(flag) => Tag::Byte(i8::from(*flag)),
        EnvValue::Int(number) => Tag::Int(*number),
        EnvValue::TriState(TriState::True) => Tag::Byte(1),
        EnvValue::TriState(TriState::False) => Tag::Byte(0),
        EnvValue::TriState(TriState::Default) => Tag::String("default".to_owned()),
        EnvValue::MoonPhase(phase) => Tag::String(MOON_PHASES[usize::from(*phase)].to_owned()),
        EnvValue::Activity(name) => Tag::String((*name).to_owned()),
        EnvValue::BedRule(rule) => {
            let mut entries = vec![("can_sleep", bed_time(rule.can_sleep)), ("can_set_spawn", bed_time(rule.can_set_spawn))];
            if rule.destroy_on_use {
                entries.push(("destroy_on_use", Tag::Byte(1)));
            }
            if rule.destroy_on_leave {
                entries.push(("destroy_on_leave", Tag::Byte(1)));
            }
            if let Some(message) = rule.error_message {
                entries.push(("error_message", message.clone()));
            }
            compound(entries)
        }
        EnvValue::Spawns(settings) => spawns(settings),
        EnvValue::Particles(list) => {
            Tag::List(list.iter().map(|(particle, probability)| compound(vec![("particle", particle.clone()), ("probability", Tag::Float(*probability))])).collect())
        }
        EnvValue::Opaque(tag) => (**tag).clone(),
        other => panic!("{other:?} is not an attribute value"),
    }
}

fn show(value: &EnvValue) -> String {
    match value {
        EnvValue::Float(number) => bits(&[*number]),
        EnvValue::Rgb(color) => bits(color),
        EnvValue::Argb(color) => bits(color),
        other => encoded(other).to_string(),
    }
}

pub fn attributes(shell: &mut Shell, label: &str, words: &[&str]) -> Vec<String> {
    let ticks: i64 = words[1].parse().expect("clock ticks are a long");
    let (rain, thunder): (f32, f32) = (words[2].parse().expect("a rain level"), words[3].parse().expect("a thunder level"));
    let pos: [i32; 3] = [4, 5, 6].map(|index| words[index].parse().expect("a block coordinate"));
    let weather = &mut shell.level.weather;
    (weather.rain, weather.old_rain, weather.thunder, weather.old_thunder) = (rain, rain, thunder, thunder);
    set_clocks(shell, ticks);
    let level = &shell.level;
    environment_attributes()
        .iter()
        .enumerate()
        .map(|(id, data)| {
            let value = if data.positional { level.block_attribute(id, pos) } else { level.dimension_attribute(id) };
            format!("{label} attribute {ticks} {rain:?} {thunder:?} {}={}", data.name, show(&value))
        })
        .collect()
}

pub fn set_clocks(shell: &mut Shell, ticks: i64) {
    let mut clocks = Clocks::load(None, registry_entries(WORLD_CLOCKS).expect("world clocks are synchronized")).value;
    for id in 0..clocks.states().len() {
        clocks.modify(id, |clock| clock.total_ticks = ticks);
    }
    shell.level.invalidate_attributes(&clocks);
}
