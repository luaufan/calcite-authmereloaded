use std::thread;

use calcite_parity::scratch_dir;

use super::{BASE_PROPERTIES, Slot, launch, startup};

const PROPERTIES: &str = "level-seed=1\nlevel-type=minecraft\\:flat\n";
const SCENE: &str = r#"forceload add -16 -16 31 31
place feature {type:"minecraft:simple_block",to_place:{type:"minecraft:randomized_int",source:{type:"minecraft:simple",state:"minecraft:snow"},property:"layers",values:{type:"minecraft:uniform",min_inclusive:0,max_inclusive:9}}} 0 -60 0
place feature {type:"minecraft:simple_block",to_place:{type:"minecraft:randomized_int",source:{type:"minecraft:simple",state:"minecraft:snow"},property:"layers",values:{type:"minecraft:clamped_normal",mean:4.5f,deviation:2.0f,min_inclusive:1,max_inclusive:9}}} 2 -60 0
place feature {type:"minecraft:simple_block",to_place:{type:"minecraft:randomized_int",source:{type:"minecraft:simple",state:"minecraft:snow"},property:"layers",values:{type:"minecraft:trapezoid",min:1,max:9,plateau:2}}} 4 -60 0
place feature {type:"minecraft:simple_block",to_place:{type:"minecraft:randomized_int",source:{type:"minecraft:simple",state:"minecraft:snow"},property:"layers",values:12}} 6 -60 0
place feature {type:"minecraft:simple_block",to_place:{type:"minecraft:randomized_int",source:{type:"minecraft:simple",state:"minecraft:snow"},property:"layers",values:{type:"minecraft:biased_to_bottom",min_inclusive:0,max_inclusive:3}}} 8 -60 0
place feature {type:"minecraft:simple_block",to_place:{type:"minecraft:randomized_int",source:{type:"minecraft:simple",state:"minecraft:snow"},property:"layers",values:{type:"minecraft:very_biased_to_bottom",min_inclusive:7,max_inclusive:10}}} 10 -60 0
place feature {type:"minecraft:simple_block",to_place:{type:"minecraft:randomized_int",source:{type:"minecraft:simple",state:"minecraft:snow"},property:"layers",values:{type:"minecraft:uniform",min_inclusive:1,max_inclusive:8}}} 12 -60 0
place feature {type:"minecraft:simple_block",to_place:{type:"minecraft:randomized_int",source:{type:"minecraft:simple",state:"minecraft:snow"},property:"age",values:{type:"minecraft:uniform",min_inclusive:0,max_inclusive:9}}} 14 -60 0
place feature {type:"minecraft:simple_block",to_place:{type:"minecraft:randomized_int",source:{type:"minecraft:simple",state:"minecraft:oak_sign"},property:"waterlogged",values:{type:"minecraft:uniform",min_inclusive:0,max_inclusive:1}}} 0 -60 2
stop
"#;
const THREADS: [&[&str]; 1] = [&["[Server thread/"]];

#[test]
fn randomized_int_reports_unsupported_ranges() {
    let _slot = Slot::take();
    let dirs = [scratch_dir("creation-state-providers-vanilla"), scratch_dir("creation-state-providers-ours")];
    for dir in &dirs {
        launch::prepare(dir, &format!("{BASE_PROPERTIES}{PROPERTIES}"));
    }
    thread::scope(|scope| {
        scope.spawn(|| launch::start_and_type(launch::vanilla(&dirs[0], &["nogui"]), &dirs[0], "vanilla", true, SCENE));
        scope.spawn(|| launch::start_and_type(launch::ours(&dirs[1], &["nogui"]), &dirs[1], "our server", true, SCENE));
    });
    let failures = startup::compare_after_ready(&dirs[0], &dirs[1], &THREADS);
    assert!(failures.is_empty(), "randomized int providers: {} differences\n{}", failures.len(), failures.join("\n"));
}
