use calcite_codec::json::{self, Members};
use calcite_codec::{DataResult, Fields};
use calcite_data::{DoubleBounds, IntBounds};
use calcite_items::{Stored, Value, decode_component};
use crate::{EffectTest, EntityFlags, EntityPart, EntityPredicate, MovementTest, TagTest, WornSlot};
use calcite_java::json::JsonElement;

use super::function_kinds::custom_data;
use super::holders::{by_name, element, holder_set, owned_slice, owned, owned_str, unported};
use super::locations::location;
use super::predicates::{distance, double_bounds, entity_predicate_with, int_bounds, item_sub_predicates, normalized, positive_int, tool_test};
use super::references::References;

const MOB_EFFECTS: &str = "minecraft:mob_effect";
const WORN: [(&str, WornSlot); 6] = [
    ("chest", WornSlot::Chest),
    ("legs", WornSlot::Legs),
    ("feet", WornSlot::Feet),
    ("body", WornSlot::Body),
    ("saddle", WornSlot::Saddle),
    ("offhand", WornSlot::Offhand),
];

fn add(predicate: &mut EntityPredicate, parts: impl IntoIterator<Item = EntityPart>) {
    let mut all = std::mem::take(&mut predicate.parts).into_vec();
    all.extend(parts);
    predicate.parts = owned_slice(all);
}

pub fn part<'a>(kind: &str, value: &'a JsonElement, predicate: &mut EntityPredicate, references: &References) -> DataResult<'a, ()> {
    match kind {
        "minecraft:entity_type" => holder_set("minecraft:entity_type", value, |entry| element("minecraft:entity_type", entry))
            .map(|types| predicate.types = Some(owned_slice(types))),
        "minecraft:distance" => distance(value).map(|test| predicate.distance = Some(test)),
        "minecraft:location" => location(value).map(|test| add(predicate, [EntityPart::Location(owned(test))])),
        "minecraft:stepping_on" => location(value).map(|test| add(predicate, [EntityPart::SteppingOn(owned(test))])),
        "minecraft:movement_affected_by" => location(value).map(|test| add(predicate, [EntityPart::MovementAffectedBy(owned(test))])),
        "minecraft:movement" => movement(value).map(|test| add(predicate, [EntityPart::Movement(owned(test))])),
        "minecraft:effects" => effects(value).map(|tests| add(predicate, [EntityPart::Effects(owned_slice(tests))])),
        "minecraft:nbt" => custom_data(value).map(|tag| {
            references.reads_entity_data();
            add(predicate, [EntityPart::Nbt(owned(tag))]);
        }),
        "minecraft:flags" => flags(value).map(|flags| add(predicate, [EntityPart::Flags(flags)])),
        "minecraft:equipment" => equipment(value, predicate),
        "minecraft:periodic_tick" => positive_int(value).map(|period| add(predicate, [EntityPart::PeriodicTick(period)])),
        "minecraft:vehicle" => references.related(|| entity_predicate_with(value, references)).map(|vehicle| {
            references.reads_vehicle();
            predicate.vehicle = Some(owned(vehicle));
        }),
        "minecraft:passenger" => references.related(|| entity_predicate_with(value, references)).map(|passenger| {
            references.reads_passengers();
            add(predicate, [EntityPart::Passenger(owned(passenger))]);
        }),
        "minecraft:targeted_entity" => references.related(|| entity_predicate_with(value, references)).map(|target| {
            references.reads_targets();
            add(predicate, [EntityPart::Targeted(owned(target))]);
        }),
        "minecraft:team" => json::string(value).map(|team| {
            references.reads_score_name();
            add(predicate, [EntityPart::Team(owned_str(team))]);
        }),
        "minecraft:entity_tags" => tags(value).map(|test| {
            references.reads_tags();
            add(predicate, [EntityPart::Tags(test)]);
        }),
        "minecraft:type_specific/sheep" => record(value, |members| {
            json::optional_field(members, "sheared", json::boolean).map(|sheared| predicate.sheep_sheared = Some(sheared))
        }),
        "minecraft:type_specific/cube_mob" => record(value, |members| {
            json::optional_field(members, "size", int_bounds).map(|size| predicate.cube_size = Some(size.unwrap_or((None, None))))
        }),
        "minecraft:type_specific/raider" => record(value, |members| raider(members, predicate)),
        "minecraft:type_specific/fishing_hook" => record(value, |members| {
            json::optional_field(members, "in_open_water", json::boolean).map(|open| predicate.fishing_hook = Some(open))
        }),
        "minecraft:slots" => slots(value).map(|tests| {
            references.reads_slots();
            add(predicate, [EntityPart::Slots(owned_slice(tests))]);
        }),
        "minecraft:type_specific/player" => super::players::player(value, references).map(|test| add(predicate, [EntityPart::Player(owned(test))])),
        "minecraft:type_specific/lightning" => super::players::lightning(value, references).map(|test| add(predicate, [EntityPart::Lightning(owned(test))])),
        "minecraft:components" => exact_components(value).map(|found| {
            references.reads_components();
            predicate.components = owned_slice(found);
        }),
        "minecraft:predicates" => item_sub_predicates(value).map(|tests| {
            references.reads_components();
            add(predicate, [EntityPart::Predicates(owned_slice(tests))]);
        }),
        other => unported("entity sub-predicate", other),
    }
}

fn record<'a>(value: &'a JsonElement, decode: impl FnOnce(&'a Members) -> DataResult<'a, ()>) -> DataResult<'a, ()> {
    json::map(value).flat_map(decode)
}

fn flags(value: &JsonElement) -> DataResult<'_, EntityFlags> {
    json::map(value).flat_map(|members| {
        let mut fields = Fields::new();
        let mut flag = |key: &'static str| fields.take(json::optional_field(members, key, json::boolean));
        let on_ground = flag("is_on_ground");
        let on_fire = flag("is_on_fire");
        let crouching = flag("is_sneaking");
        let sprinting = flag("is_sprinting");
        let swimming = flag("is_swimming");
        let flying = flag("is_flying");
        let baby = flag("is_baby");
        let in_water = flag("is_in_water");
        let fall_flying = flag("is_fall_flying");
        fields.finish(|| {
            Some(EntityFlags {
                on_ground: on_ground?,
                on_fire: on_fire?,
                crouching: crouching?,
                sprinting: sprinting?,
                swimming: swimming?,
                flying: flying?,
                baby: baby?,
                in_water: in_water?,
                fall_flying: fall_flying?,
            })
        })
    })
}

fn equipment<'a>(value: &'a JsonElement, predicate: &mut EntityPredicate) -> DataResult<'a, ()> {
    json::map(value).flat_map(|members| {
        let mut fields = Fields::new();
        let head = fields.take(json::optional_field(members, "head", tool_test));
        let worn: Vec<_> = WORN
            .iter()
            .map(|(key, slot)| fields.take(json::optional_field(members, key, tool_test)).map(|test| test.map(|test| EntityPart::Worn(*slot, test))))
            .collect();
        let mainhand = fields.take(json::optional_field(members, "mainhand", tool_test));
        fields.finish(|| {
            let worn: Option<Vec<Option<EntityPart>>> = worn.into_iter().collect();
            Some((head?, mainhand?, worn?))
        })
        .map(|(head, mainhand, worn)| {
            predicate.head = head;
            predicate.mainhand = mainhand;
            add(predicate, std::iter::once(EntityPart::Living).chain(worn.into_iter().flatten()));
        })
    })
}

fn movement(value: &JsonElement) -> DataResult<'_, MovementTest> {
    json::map(value).flat_map(|members| {
        let mut fields = Fields::new();
        let mut bounds = |key: &'static str| fields.take(json::optional_field(members, key, double_bounds)).map(|found| found.unwrap_or(DoubleBounds::ANY));
        let (x, y, z) = (bounds("x"), bounds("y"), bounds("z"));
        let (speed, horizontal_speed) = (bounds("speed"), bounds("horizontal_speed"));
        let (vertical_speed, fall_distance) = (bounds("vertical_speed"), bounds("fall_distance"));
        fields.finish(|| {
            Some(MovementTest {
                x: x?,
                y: y?,
                z: z?,
                speed: speed?,
                horizontal_speed: horizontal_speed?,
                vertical_speed: vertical_speed?,
                fall_distance: fall_distance?,
            })
        })
    })
}

fn int_range<'a>(members: &'a Members, key: &'static str) -> DataResult<'a, IntBounds> {
    json::optional_field(members, key, int_bounds).map(|found| {
        let (min, max) = found.unwrap_or((None, None));
        IntBounds { min, max }
    })
}

fn effect_instance(instance: &JsonElement) -> DataResult<'_, (IntBounds, IntBounds, Option<bool>, Option<bool>)> {
    json::map(instance).flat_map(|instance| {
        let mut fields = Fields::new();
        let amplifier = fields.take(int_range(instance, "amplifier"));
        let duration = fields.take(int_range(instance, "duration"));
        let ambient = fields.take(json::optional_field(instance, "ambient", json::boolean));
        let visible = fields.take(json::optional_field(instance, "visible", json::boolean));
        fields.finish(|| Some((amplifier?, duration?, ambient?, visible?)))
    })
}

pub fn effects(value: &JsonElement) -> DataResult<'_, Vec<EffectTest>> {
    let effect = |name: &str| by_name(MOB_EFFECTS, &JsonElement::String(name.to_owned())).detach();
    json::keyed_map(value, effect, |_, instance| effect_instance(instance)).map(|found| {
        found
            .into_iter()
            .map(|(effect, (amplifier, duration, ambient, visible))| EffectTest { effect, amplifier, duration, ambient, visible })
            .collect()
    })
}

fn slots(value: &JsonElement) -> DataResult<'_, Vec<(&'static [i32], crate::ToolTest)>> {
    json::keyed_map(value, super::slots::named_range, |_, test| tool_test(test))
}

fn names(input: &JsonElement) -> DataResult<'_, Box<[Box<str>]>> {
    json::list(input, json::string).map(|names| owned_slice(names.into_iter().map(owned_str).collect()))
}

fn tags(value: &JsonElement) -> DataResult<'_, TagTest> {
    json::map(value).flat_map(|members| {
        let mut fields = Fields::new();
        let any_of = fields.take(json::optional_field(members, "any_of", names));
        let all_of = fields.take(json::optional_field(members, "all_of", names));
        let none_of = fields.take(json::optional_field(members, "none_of", names));
        fields.finish(|| Some(TagTest { any_of: any_of?, all_of: all_of?, none_of: none_of? }))
    })
}

fn raider<'a>(members: &'a Members, predicate: &mut EntityPredicate) -> DataResult<'a, ()> {
    let mut fields = Fields::new();
    let has_raid = fields.take(json::optional_field(members, "has_raid", json::boolean));
    let captain = fields.take(json::optional_field(members, "is_captain", json::boolean));
    fields.finish(|| Some((has_raid?.unwrap_or(false), captain?.unwrap_or(false)))).map(|raider| predicate.raider = Some(raider))
}

pub(super) fn exact_components(value: &JsonElement) -> DataResult<'_, Vec<(u16, Value)>> {
    json::map(value).flat_map(|members| {
        let mut found = Vec::new();
        for (name, value) in members {
            let component = normalized(name);
            let Some(id) = calcite_items::component_id(&component) else {
                return DataResult::error(move || format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:data_component_type]: {component}"));
            };
            match calcite_codec::json_nbt::decode_json(value, |tag| decode_component(&Stored, id, tag).into_result()) {
                Ok(decoded) => found.push((id, decoded)),
                Err(message) => return DataResult::error(move || message),
            }
        }
        DataResult::Success(found)
    })
}
