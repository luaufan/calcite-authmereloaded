mod brewing;
mod crafting;
mod display;
mod finalize;
mod parts;
mod recipe;
mod special;
mod stations;

use std::cell::RefCell;

use calcite_codec::DataResult;
use calcite_codec::json::Members;
use calcite_data::{install_recipes, vanilla_pack_files};
use calcite_java::json::{JsonElement, parse_strict};
use calcite_loot::decode::holders::dispatch;

pub use display::stack as write_stack;
pub use finalize::{Finalized, finalize};
pub use parts::{enumerated, stack as item_template};
pub use recipe::Decoded;

pub const RECIPES: &str = "minecraft:recipe";
const SERIALIZERS: &str = "minecraft:recipe_serializer";
const STATE_EXCEPTION: &str = "java.lang.IllegalStateException";

thread_local! {
    static THROWN: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn throw<'a, T>(exception: String) -> DataResult<'a, T> {
    THROWN.with_borrow_mut(|thrown| {
        thrown.get_or_insert(exception);
    });
    DataResult::fixed("thrown")
}

fn typed<'a>(kind: &str, members: &'a Members) -> DataResult<'a, Decoded> {
    match kind {
        "minecraft:crafting_shaped" => crafting::shaped(members),
        "minecraft:crafting_shapeless" => crafting::shapeless(members),
        "minecraft:crafting_transmute" => crafting::transmute(members),
        "minecraft:crafting_dye" => crafting::dye(members),
        "minecraft:crafting_imbue" => crafting::imbue(members),
        "minecraft:smelting" | "minecraft:blasting" | "minecraft:smoking" | "minecraft:campfire_cooking" => stations::cooking(kind, members),
        "minecraft:stonecutting" => stations::stonecutting(members),
        "minecraft:smithing_transform" | "minecraft:smithing_trim" => stations::smithing(kind, members),
        "minecraft:brewing" => brewing::brewing(members),
        special => special::decode(special, members),
    }
}

pub fn decode(input: &JsonElement) -> Result<Decoded, Vec<String>> {
    THROWN.set(None);
    let decoded = dispatch(SERIALIZERS, input, typed).into_result();
    match THROWN.take() {
        Some(exception) => Err(vec![exception]),
        None => decoded.map_err(|message| vec![format!("{STATE_EXCEPTION}: {message}")]),
    }
}

pub fn load_vanilla() {
    let prefix = "recipe/";
    let mut files: Vec<_> = vanilla_pack_files().iter().filter(|file| file.path.starts_with(prefix)).collect();
    files.sort_by_key(|file| file.path);
    let mut recipes = Vec::new();
    for file in files {
        let path = file.path.trim_start_matches(prefix).trim_end_matches(".json");
        let id = format!("minecraft:{path}");
        let text = file.text().unwrap_or_else(|error| panic!("cannot read vanilla's {id}: {error}"));
        let json = parse_strict(&text).unwrap_or_else(|error| panic!("vanilla's {id} is not JSON: {}", error.cause()));
        let recipe = decode(&json).unwrap_or_else(|exception| panic!("vanilla's recipe {id} does not decode: {}", exception.join("; ")));
        recipes.push((id, recipe));
    }
    install_recipes(finalize(recipes).data);
}
