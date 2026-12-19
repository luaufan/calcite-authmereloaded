use calcite_data::game_rules;
use calcite_data::packets::play::clientbound;
use calcite_nbt::Tag;

use super::Serverbound;
use super::interaction::unpack_block_position;
use crate::reader::{DecodeError, MAX_STRING, Reader};
use crate::writer::PacketWriter;

const DIFFICULTIES: i32 = 4;
const RECIPE_BOOK_TYPES: i32 = 4;
const OPENED_TAB: i32 = 0;
const CLOSED_SCREEN: i32 = 1;
const NO_TAG: u8 = 0;
const GAME_RULE_ENTRIES: usize = 256;
const GAME_RULE_VALUE_CHARS: usize = 64;

pub(super) fn read_change_difficulty(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::ChangeDifficulty(reader.varint()?.rem_euclid(DIFFICULTIES) as u8))
}

pub(super) fn read_recipe_book_settings(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let book = reader.varint()?;
    if !(0..RECIPE_BOOK_TYPES).contains(&book) {
        return Err(DecodeError::BadEnum);
    }
    Ok(Serverbound::RecipeBookSettings { book: book as u8, open: reader.bool()?, filtering: reader.bool()? })
}

pub(super) fn read_seen_advancements(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    match reader.varint()? {
        OPENED_TAB => Ok(Serverbound::SeenAdvancements(Some(reader.identifier()?))),
        CLOSED_SCREEN => Ok(Serverbound::SeenAdvancements(None)),
        _ => Err(DecodeError::BadEnum),
    }
}

pub(super) fn read_block_entity_tag_query(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let transaction = reader.varint()?;
    Ok(Serverbound::BlockEntityTagQuery { transaction, pos: unpack_block_position(reader.i64()?) })
}

pub(super) fn read_entity_tag_query(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    Ok(Serverbound::EntityTagQuery { transaction: reader.varint()?, entity: reader.varint()? })
}

pub(super) fn read_set_game_rule(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let count = reader.length(GAME_RULE_ENTRIES)?;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let rule = usize::try_from(reader.varint()?)
            .ok()
            .filter(|&rule| rule < game_rules().len())
            .ok_or(DecodeError::BadEnum)?;
        entries.push((rule, reader.utf(GAME_RULE_VALUE_CHARS)?));
    }
    Ok(Serverbound::SetGameRule(entries))
}

const BOOK_PAGES: usize = 100;
const PAGE_CHARS: usize = 1024;
const TITLE_CHARS: usize = 32;

pub(super) fn read_edit_book(reader: &mut Reader) -> Result<Serverbound, DecodeError> {
    let slot = reader.varint()?;
    let count = reader.length(BOOK_PAGES)?;
    let mut pages = Vec::with_capacity(count);
    for _ in 0..count {
        pages.push(reader.utf(PAGE_CHARS)?);
    }
    let title = if reader.bool()? { Some(reader.utf(TITLE_CHARS)?) } else { None };
    Ok(Serverbound::EditBook { slot, pages, title })
}

pub fn tag_query(transaction: i32, tag: Option<&Tag>) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::TAG_QUERY);
    packet.varint(transaction);
    match tag {
        Some(tag) => packet.nbt(tag),
        None => packet.u8(NO_TAG),
    };
    packet.finish()
}

pub fn select_advancements_tab(tab: Option<&str>) -> Vec<u8> {
    let mut packet = PacketWriter::new(clientbound::SELECT_ADVANCEMENTS_TAB);
    packet.bool(tab.is_some());
    if let Some(tab) = tab {
        packet.utf(tab, MAX_STRING).expect("an advancement id fits a packet string");
    }
    packet.finish()
}
