use calcite_java::{grown_capacity, new_set_capacity, string_hash};
use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::Reader;

const MAX_STRING: usize = 32767;
const MESSAGE_SIGNATURE: usize = 256;

pub struct Chunk {
    pub heightmaps: String,
    pub sections: String,
    pub block_entities: String,
    pub light: String,
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

const BRAND_CHANNEL: &str = "minecraft:brand";

pub fn brand_unnamed(packet: &[u8]) -> String {
    let mut reader = Reader::new(packet);
    let brand = reader.varint().ok() == Some(calcite_data::packets::configuration::clientbound::CUSTOM_PAYLOAD)
        && reader.utf(MAX_STRING).ok().as_deref() == Some(BRAND_CHANNEL);
    if brand { format!("custom_payload {BRAND_CHANNEL}") } else { hex(packet) }
}

const LEADER_BONUS: &str = "minecraft:leader_zombie_bonus";

pub fn sorted_attributes(reader: Reader) -> String {
    let (entity, attributes) = attribute_entries(reader);
    format!("update_attributes {entity} {}", attributes.join(" "))
}

pub fn follower_attributes(reader: Reader) -> Option<String> {
    let (entity, mut attributes) = attribute_entries(reader);
    attributes.retain(|attribute| !attribute.contains(LEADER_BONUS));
    (!attributes.is_empty()).then(|| format!("update_attributes {entity} {}", attributes.join(" ")))
}

fn attribute_entries(mut reader: Reader) -> (i32, Vec<String>) {
    let entity = reader.varint().expect("entity id");
    let mut attributes: Vec<String> = (0..reader.varint().expect("attribute count"))
        .map(|_| {
            let attribute = reader.varint().expect("attribute");
            let base = reader.f64().expect("base");
            let mut modifiers: Vec<String> = (0..reader.varint().expect("modifier count"))
                .map(|_| {
                    let id = reader.utf(MAX_STRING).expect("modifier id");
                    let amount = reader.f64().expect("amount");
                    let operation = reader.varint().expect("operation");
                    format!("{id}={:x}/{operation}", amount.to_bits())
                })
                .collect();
            modifiers.sort();
            format!("{attribute}={:x}[{}]", base.to_bits(), modifiers.join(","))
        })
        .collect();
    reader
        .finish()
        .expect("attribute packet has no extra bytes");
    attributes.sort();
    (entity, attributes)
}

pub fn sorted_recipes(mut reader: Reader) -> String {
    let mut sets: Vec<String> = (0..reader.varint().expect("property set count"))
        .map(|_| {
            let key = reader.utf(MAX_STRING).expect("property set key");
            let mut items: Vec<i32> = (0..reader.varint().expect("item count"))
                .map(|_| reader.varint().expect("item id"))
                .collect();
            items.sort_unstable();
            format!("{key}={items:?}")
        })
        .collect();
    sets.sort();
    format!(
        "update_recipes {} stonecutter {}",
        sets.join(" "),
        hex(reader.rest())
    )
}

pub fn sorted_recipe_book(packet: &[u8], mut reader: Reader) -> String {
    let count = reader.varint().expect("entry count");
    let mut rest = reader.rest();
    let mut entries = Vec::new();
    for _ in 0..count {
        let Some((id, entry, after)) = super::recipe_entries::recipe_book_entry(rest) else {
            return hex(packet);
        };
        entries.push((id, entry));
        rest = after;
    }
    if rest != [1] {
        return hex(packet);
    }
    entries.sort_unstable_by_key(|(id, _)| *id);
    let shown: Vec<String> = entries.iter().map(|(_, entry)| hex(entry)).collect();
    format!("recipe_book_add replace {count} {}", shown.join(" "))
}

pub fn vanilla_recipes() -> std::sync::Arc<calcite_data::RecipeData> {
    static LOADED: std::sync::Once = std::sync::Once::new();
    LOADED.call_once(|| {
        calcite_parity::install_reference();
        calcite_recipes::load_vanilla();
    });
    calcite_data::recipes()
}


pub fn masked_advancements(mut packet: Reader) -> String {
    let reset = packet.bool().expect("reset");
    let rest = packet.rest();
    let mut reader = Reader::new(rest);
    let added = added_and_removed(rest, &mut reader);
    let mut progress = Vec::new();
    for _ in 0..reader.varint().expect("progress count") {
        let id = reader.utf(MAX_STRING).expect("advancement id");
        let criteria: Vec<String> = (0..reader.varint().expect("criterion count"))
            .map(|_| {
                let name = reader.utf(MAX_STRING).expect("criterion");
                let done = reader.bool().expect("done");
                if done {
                    reader.i64().expect("obtained time");
                }
                format!("{name}={done}")
            })
            .collect();
        let shown = format!("{id}[{}]", criteria.join(","));
        progress.push((id, shown));
    }
    let progress = identity_ordered(&progress);
    let show = reader.bool().expect("show advancements");
    reader
        .finish()
        .expect("advancement packet has no extra bytes");
    format!(
        "update_advancements reset={reset} {added} progress {} show={show}",
        progress.join(" ")
    )
}

fn added_and_removed(packet: &[u8], reader: &mut Reader) -> String {
    let mut entries = Vec::new();
    for _ in 0..reader.varint().expect("added count") {
        let start = packet.len() - reader.remaining();
        let id = reader.utf(MAX_STRING).expect("id");
        if reader.bool().expect("has parent") {
            reader.utf(MAX_STRING).expect("parent");
        }
        let displayed = reader.bool().expect("has display");
        if displayed {
            skip_nbt(reader);
            skip_nbt(reader);
            skip_item_stack(reader);
            reader.varint().expect("frame");
            if reader.i32().expect("flags") & 1 != 0 {
                reader.utf(MAX_STRING).expect("background");
            }
        }
        for _ in 0..reader.varint().expect("requirement groups") {
            for _ in 0..reader.varint().expect("group size") {
                reader.utf(MAX_STRING).expect("criterion");
            }
        }
        reader.bool().expect("telemetry");
        let bytes = &packet[start..packet.len() - reader.remaining()];
        let position = reader.bytes(8).expect("x and y");
        let position = if displayed {
            "xy".to_owned()
        } else {
            hex(position)
        };
        entries.push((id, format!("{}:{position}", hex(bytes))));
    }
    let shown = identity_ordered(&entries);
    let removed: Vec<(String, String)> = (0..reader.varint().expect("removed count"))
        .map(|_| {
            let id = reader.utf(MAX_STRING).expect("removed id");
            (id.clone(), format!("{id:?}"))
        })
        .collect();
    format!(
        "added [{}] removed [{}]",
        shown.join(" "),
        identity_ordered(&removed).join(", ")
    )
}

fn identity_ordered(entries: &[(String, String)]) -> Vec<&str> {
    let capacity = grown_capacity(new_set_capacity(), entries.len());
    let bucket = |id: &str| {
        let (namespace, path) = id.split_once(':').expect("ids have a namespace");
        let hash = string_hash(namespace)
            .wrapping_mul(31)
            .wrapping_add(string_hash(path)) as u32;
        (hash ^ (hash >> 16)) as usize & (capacity - 1)
    };
    let mut shown = Vec::new();
    for run in entries.chunk_by(|left, right| bucket(&left.0) == bucket(&right.0)) {
        let mut run: Vec<&str> = run.iter().map(|(_, entry)| entry.as_str()).collect();
        run.sort_unstable();
        shown.extend(run);
    }
    shown
}

fn skip_item_stack(reader: &mut Reader) {
    reader.varint().expect("item");
    reader.varint().expect("count");
    let added = reader.varint().expect("added components");
    let removed = reader.varint().expect("removed components");
    let types = calcite_data::registry("minecraft:data_component_type").expect("component types exist");
    for _ in 0..added {
        let kind = reader.varint().expect("component type");
        let name = types.name_of(kind as usize).expect("known component type");
        skip_component(reader, name);
    }
    for _ in 0..removed {
        reader.varint().expect("removed component type");
    }
}

fn skip_component(reader: &mut Reader, name: &str) {
    match name {
        "minecraft:pot_decorations" => {
            for _ in 0..4 {
                if reader.bool().expect("has side") {
                    skip_item_stack(reader);
                }
            }
        }
        "minecraft:banner_patterns" => {
            for _ in 0..reader.varint().expect("layer count") {
                assert_ne!(reader.varint().expect("pattern"), 0, "inline banner patterns are not parsed yet");
                reader.varint().expect("dye color");
            }
        }
        "minecraft:item_name" => skip_nbt(reader),
        "minecraft:rarity" => drop(reader.varint().expect("rarity")),
        "minecraft:tooltip_display" => {
            reader.bool().expect("split lines");
            reader.bool().expect("hide tooltip");
            for _ in 0..reader.varint().expect("hidden count") {
                reader.varint().expect("hidden component");
            }
        }
        other => panic!("advancement icon component {other} is not parsed yet"),
    }
}

fn skip_nbt(reader: &mut Reader) {
    let kind = reader.u8().expect("tag type");
    if kind != 0 {
        skip_payload(reader, kind);
    }
}

fn skip_payload(reader: &mut Reader, kind: u8) {
    let length = |reader: &mut Reader| usize::try_from(reader.i32().expect("length")).expect("length");
    match kind {
        1 => drop(reader.bytes(1).expect("byte")),
        2 => drop(reader.bytes(2).expect("short")),
        3 | 5 => drop(reader.bytes(4).expect("int")),
        4 | 6 => drop(reader.bytes(8).expect("long")),
        7 => {
            let count = length(reader);
            reader.bytes(count).expect("byte array");
        }
        8 => {
            let count = usize::from(reader.u16().expect("string length"));
            reader.bytes(count).expect("string");
        }
        9 => {
            let element = reader.u8().expect("list type");
            for _ in 0..length(reader) {
                skip_payload(reader, element);
            }
        }
        10 => loop {
            let field = reader.u8().expect("field type");
            if field == 0 {
                break;
            }
            let name = usize::from(reader.u16().expect("name length"));
            reader.bytes(name).expect("name");
            skip_payload(reader, field);
        },
        11 => {
            let count = length(reader) * 4;
            reader.bytes(count).expect("int array");
        }
        12 => {
            let count = length(reader) * 8;
            reader.bytes(count).expect("long array");
        }
        other => panic!("unknown tag type {other}"),
    }
}

pub fn read_varlong(reader: &mut Reader) {
    while reader.u8().expect("varlong byte") & 0x80 != 0 {}
}

pub type MessageSignature = [u8; MESSAGE_SIGNATURE];

pub fn masked_chat(mut reader: Reader) -> (String, Option<MessageSignature>) {
    let global_index = reader.varint().expect("global index");
    let sender = reader.uuid().expect("sender");
    let index = reader.varint().expect("index");
    let signature = reader
        .bool()
        .expect("signature present")
        .then(|| read_signature(&mut reader));
    let content = reader.utf(MAX_STRING).expect("content");
    reader.i64().expect("time stamp");
    let salt = reader.i64().expect("salt");
    let last_seen: Vec<String> = (0..reader.varint().expect("last seen count"))
        .map(|_| match reader.varint().expect("packed id") {
            0 => {
                read_signature(&mut reader);
                "full".to_owned()
            }
            id => format!("cached{}", id - 1),
        })
        .collect();
    let shown = format!(
        "player_chat {global_index} {sender:032x} {index} {} {content:?} {salt} {last_seen:?} {}",
        signature.is_some(),
        hex(reader.rest())
    );
    (shown, signature)
}

fn read_signature(reader: &mut Reader) -> MessageSignature {
    reader
        .bytes(MESSAGE_SIGNATURE)
        .expect("signature")
        .try_into()
        .expect("bytes returns the requested length")
}

pub fn masked_login(packet: &[u8], mut reader: Reader) -> String {
    reader.i32().expect("entity id");
    let hardcore = reader.bool().expect("hardcore");
    let count = reader.varint().expect("level count");
    let mut levels: Vec<String> = (0..count)
        .map(|_| reader.utf(MAX_STRING).expect("level"))
        .collect();
    levels.sort();
    let rest = hex(reader.rest());
    format!(
        "login {:02x} hardcore={hardcore} levels={levels:?} {rest}",
        packet[0]
    )
}

pub fn spawn_dimension(id: i32, mut reader: Reader) -> String {
    reader.varint().expect("packet id");
    if id == play_out::LOGIN {
        reader.i32().expect("entity id");
        reader.bool().expect("hardcore");
        for _ in 0..reader.varint().expect("level count") {
            reader.utf(MAX_STRING).expect("level");
        }
        for field in ["max players", "chunk radius", "simulation distance"] {
            reader.varint().expect(field);
        }
        for field in ["reduced debug info", "show death screen", "limited crafting"] {
            reader.bool().expect(field);
        }
    }
    reader.varint().expect("dimension type");
    reader.utf(MAX_STRING).expect("dimension")
}

pub fn chunk(mut reader: Reader) -> ((i32, i32), Chunk) {
    let x = reader.i32().expect("chunk x");
    let z = reader.i32().expect("chunk z");
    let mut heightmaps: Vec<String> = (0..reader.varint().expect("heightmap count"))
        .map(|_| {
            let kind = reader.varint().expect("heightmap type");
            let length = reader.varint().expect("heightmap length");
            let bytes = reader
                .bytes(usize::try_from(length).expect("length") * 8)
                .expect("heightmap longs");
            format!("{kind}:{}", hex(bytes))
        })
        .collect();
    heightmaps.sort();
    let size = reader.varint().expect("section bytes");
    let sections = hex(reader
        .bytes(usize::try_from(size).expect("size"))
        .expect("sections"));
    let entity_count = reader.varint().expect("block entity count");
    let block_entities: Vec<String> = (0..entity_count)
        .map(|_| {
            let packed_xz = reader.u8().expect("block entity column");
            let y = i16::from_be_bytes(reader.bytes(2).expect("block entity height").try_into().expect("two bytes"));
            let kind = reader.varint().expect("block entity type");
            let rest = reader.rest();
            let tag = calcite_nbt::read_any(rest, &mut calcite_nbt::Accounter::unlimited()).expect("block entity data");
            let mut written = Vec::new();
            calcite_nbt::write_any(tag.as_ref(), &mut written);
            let (data, after) = rest.split_at(written.len());
            reader = Reader::new(after);
            format!("{packed_xz} {y} {kind} {}", hex(data))
        })
        .collect();
    let block_entities = block_entities.join(", ");
    let masks: Vec<Vec<u8>> = (0..4)
        .map(|_| {
            let length = reader.varint().expect("mask length");
            reader
                .bytes(usize::try_from(length).expect("length"))
                .expect("mask")
                .to_vec()
        })
        .collect();
    let mut light = String::new();
    for (mask, empty) in [(&masks[0], &masks[2]), (&masks[1], &masks[3])] {
        let count = reader.varint().expect("array count");
        let arrays: Vec<&[u8]> = (0..count)
            .map(|_| {
                let length = reader.varint().expect("array length");
                reader
                    .bytes(usize::try_from(length).expect("length"))
                    .expect("array")
            })
            .collect();
        let mut next = arrays.into_iter();
        for bit in 0..64 {
            let set = |bytes: &[u8]| {
                bytes
                    .get(bit / 8)
                    .is_some_and(|byte| byte >> (bit % 8) & 1 == 1)
            };
            if set(mask) {
                let array = next.next().expect("one array per set bit");
                if array.iter().all(|&byte| byte == 0) {
                    light.push_str(&format!("{bit}:zero "));
                } else {
                    light.push_str(&format!("{bit}:{} ", hex(array)));
                }
            } else if set(empty) {
                light.push_str(&format!("{bit}:zero "));
            }
        }
        light.push('|');
    }
    reader.finish().expect("chunk packet has no extra bytes");
    (
        (x, z),
        Chunk {
            heightmaps: heightmaps.join(","),
            sections,
            block_entities,
            light,
        },
    )
}
