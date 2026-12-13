use std::env;
use std::fmt::Write;
use std::path::Path;

use serde_json::Value;

use crate::extractor::Extraction;
use crate::read_json;

pub const EXTRACTION: Extraction = Extraction { source: "build/FluidRules.java", outputs: &["fluid_rules.json"] };
const CONTAINERS: [(&str, &str, &str); 10] = [
    ("SimpleWaterloggedBlock", "SimpleWaterloggedBlock", "Waterlogged"),
    ("SimpleWaterloggedBlock", "BarrierBlock", "Barrier"),
    ("SlabBlock", "SlabBlock", "Slab"),
    ("CampfireBlock", "SimpleWaterloggedBlock", "Campfire"),
    ("CandleBlock", "SimpleWaterloggedBlock", "Candle"),
    ("DriedGhastBlock", "SimpleWaterloggedBlock", "DriedGhast"),
    ("KelpBlock", "KelpBlock", "Refuses"),
    ("KelpPlantBlock", "KelpPlantBlock", "Refuses"),
    ("SeagrassBlock", "SeagrassBlock", "Refuses"),
    ("TallSeagrassBlock", "TallSeagrassBlock", "Refuses"),
];
const PICKUPS: [(&str, &str); 5] = [
    ("LiquidBlock", "Liquid"),
    ("SimpleWaterloggedBlock", "Waterlogged"),
    ("BarrierBlock", "Barrier"),
    ("BubbleColumnBlock", "BubbleColumn"),
    ("PowderSnowBlock", "PowderSnow"),
];
const BUCKETS: [(&str, &str); 2] = [("BucketItem", "Plain"), ("MobBucketItem", "Mob")];

pub fn generate(
    state_count: usize,
    out: &mut String,
) {
    let out_dir = env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let extracted = Path::new(&out_dir).join(EXTRACTION.outputs[0]);
    let rules = read_json(&extracted);
    let fluids: Vec<String> = list(&rules["fluids"])
        .iter()
        .map(fluid_rules)
        .collect();
    writeln!(out, "pub static FLUID_RULES: [FluidRules; {}] = [{}];", fluids.len(), fluids.join(",")).unwrap();
    let mut legacy = vec![vec!["0".to_owned(); 18]; fluids.len()];
    for state in list(&rules["fluidStates"]) {
        let fields = list(state);
        let [fluid, amount, source, block] = [&fields[0], &fields[1], &fields[2], &fields[3]];
        let slot = number(amount) as usize * 2 + usize::from(flag(source));
        legacy[number(fluid) as usize][slot] = number(block).to_string();
    }
    let legacy: Vec<String> = legacy.iter().map(|row| format!("[{}]", row.join(","))).collect();
    writeln!(out, "pub static FLUID_LEGACY_BLOCKS: [[u16; 18]; {}] = [{}];", legacy.len(), legacy.join(",")).unwrap();
    let states = list(&rules["states"]);
    assert_eq!(states.len(), state_count, "the fluid extractor and blocks.json disagree on the state count");
    let states: Vec<String> = states
        .iter()
        .map(|state| {
            let fields = list(state);
            let (fluid, amount, source, flags) = (number(&fields[0]), number(&fields[1]), flag(&fields[2]), number(&fields[3]));
            assert!(fluid < 8 && amount < 16 && flags < 256, "a block state's fluid packs into 16 bits");
            (fluid | amount << 3 | i64::from(source) << 7 | flags << 8).to_string()
        })
        .collect();
    writeln!(out, "pub static STATE_FLUIDS: [u16; {}] = [{}];", states.len(), states.join(",")).unwrap();
    let blocks: Vec<String> = list(&rules["blocks"])
        .iter()
        .map(block_rules)
        .collect();
    writeln!(out, "pub static BLOCK_FLUID_RULES: [BlockFluidRules; {}] = [{}];", blocks.len(), blocks.join(",")).unwrap();
    let buckets: Vec<String> = list(&rules["buckets"]).iter().map(bucket).collect();
    writeln!(out, "pub static BUCKETS: [(u32, Bucket); {}] = [{}];", buckets.len(), buckets.join(",")).unwrap();
    let empty_bucket = rules["emptyBucket"].as_u64().expect("the empty bucket is an item id");
    writeln!(out, "pub const EMPTY_BUCKET: u32 = {empty_bucket};").unwrap();
}

fn fluid_rules(fluid: &Value) -> String {
    let fields = list(fluid);
    let flowing = flag(&fields[1]);
    let [delay, delay_fast, slope, slope_fast, drop_off, drop_off_fast, bucket, sound] =
        std::array::from_fn(|index| number(&fields[index + 2]));
    let resistance = number(&fields[10]) as u32;
    let drag = number(&fields[11]) as u32;
    let fall_multiplier = number(&fields[12]) as u32;
    let transfer = f64::from_bits(number(&fields[13]) as u64);
    let transfer = if transfer.is_nan() { "None".to_owned() } else { format!("Some(f64::from_bits({}))", transfer.to_bits()) };
    format!(
        "FluidRules {{ flowing: {flowing}, delay: [{delay}, {delay_fast}], slope: [{slope}, {slope_fast}], drop_off: [{drop_off}, {drop_off_fast}], bucket: {bucket}, pickup_sound: {sound}, explosion_resistance: f32::from_bits({resistance}), drag: f32::from_bits({drag}), fall_distance_multiplier: f32::from_bits({fall_multiplier}), dripstone_transfer: {transfer} }}"
    )
}

fn block_rules(block: &Value) -> String {
    let fields = list(block);
    let text = |index: usize| fields[index].as_str().expect("extracted fluid classes are names");
    let container = match (text(1), text(2)) {
        ("", "") => "None",
        (place, can_place) => CONTAINERS
            .iter()
            .find(|(known_place, known_can_place, _)| *known_place == place && *known_can_place == can_place)
            .map(|(_, _, rule)| *rule)
            .unwrap_or_else(|| panic!("{} holds liquids through {place} and {can_place}, which are not ported", text(0))),
    };
    let pickup = match text(3) {
        "" => "None",
        class => PICKUPS
            .iter()
            .find(|(known, _)| *known == class)
            .map(|(_, rule)| *rule)
            .unwrap_or_else(|| panic!("{} is picked up by {class}, which is not ported", text(0))),
    };
    format!(
        "BlockFluidRules {{ container: LiquidContainer::{container}, pickup: PickupRule::{pickup}, pickup_item: {}, pickup_sound: {}, ice: {} }}",
        number(&fields[4]),
        number(&fields[5]),
        flag(&fields[6])
    )
}

fn bucket(bucket: &Value) -> String {
    let fields = list(bucket);
    let class = fields[2].as_str().expect("a bucket class is a name");
    let kind = BUCKETS
        .iter()
        .find(|(known, _)| *known == class)
        .map(|(_, kind)| *kind)
        .unwrap_or_else(|| panic!("the bucket class {class} is not ported"));
    let kind = match kind {
        "Mob" => format!("Mob {{ entity: {}, empty_sound: {} }}", number(&fields[3]), number(&fields[4])),
        plain => plain.to_owned(),
    };
    format!(
        "({}, Bucket {{ fluid: FluidType({}), kind: BucketKind::{kind} }})",
        number(&fields[0]),
        number(&fields[1])
    )
}

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().expect("extracted fluid data are lists")
}

fn number(value: &Value) -> i64 {
    value.as_i64().expect("an extracted number")
}

fn flag(value: &Value) -> bool {
    value.as_bool().expect("an extracted flag")
}
