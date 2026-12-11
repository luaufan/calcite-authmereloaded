use calcite_protocol::Reader;

use crate::normalize::hex;

const COMPONENT_TYPES: &str = "minecraft:data_component_type";
const ENCHANTMENTS: &str = "minecraft:enchantments";
const MORE_SLOTS: u8 = 0x80;

pub fn sorted_equipment(packet: &[u8]) -> Option<String> {
    let types = calcite_data::registry(COMPONENT_TYPES)?;
    let mut sorted = packet.to_vec();
    let mut reader = Reader::new(packet);
    let at = |reader: &Reader| packet.len() - reader.remaining();
    reader.varint().ok()?;
    reader.varint().ok()?;
    loop {
        let slot = reader.u8().ok()?;
        if reader.varint().ok()? > 0 {
            reader.varint().ok()?;
            let added = reader.varint().ok()?;
            let removed = reader.varint().ok()?;
            for _ in 0..added {
                if types.name_of(usize::try_from(reader.varint().ok()?).ok()?)? != ENCHANTMENTS {
                    return None;
                }
                let count = reader.varint().ok()?;
                let start = at(&reader);
                let mut entries = Vec::new();
                for _ in 0..count {
                    let from = at(&reader);
                    reader.varint().ok()?;
                    reader.varint().ok()?;
                    entries.push(&packet[from..at(&reader)]);
                }
                entries.sort_unstable();
                sorted[start..at(&reader)].copy_from_slice(&entries.concat());
            }
            for _ in 0..removed {
                reader.varint().ok()?;
            }
        }
        if slot & MORE_SLOTS == 0 {
            break;
        }
    }
    reader.finish().ok()?;
    Some(hex(&sorted))
}
