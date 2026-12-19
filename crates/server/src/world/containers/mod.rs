mod command_place;
mod entity_chests;
mod openers;
mod shulker;
mod traders;

use std::collections::HashMap;

use calcite_items::ItemStack;
use calcite_random::RandomSource;

use super::Level;
use super::block_entities::{BlockEntity, Data, type_name};
use super::block_events::BlockEvent;
use super::blocks::Pos;
use crate::physics::Aabb;

impl BlockEntity {
    pub fn items(&self) -> Option<&[Option<ItemStack>]> {
        match &self.data {
            Data::Furnace(furnace) => Some(&furnace.items),
            Data::Brewing(stand) => Some(&stand.items),
            Data::Lectern(lectern) => Some(std::slice::from_ref(&lectern.book)),
            _ => self.container().map(|container| container.items.as_slice()),
        }
    }

    pub fn command_items(&self) -> Option<&[Option<ItemStack>]> {
        match &self.data {
            Data::Campfire(_) | Data::Lectern(_) => None,
            Data::Jukebox(jukebox) => Some(std::slice::from_ref(&jukebox.item)),
            _ => self.items(),
        }
    }

    pub fn slot_items(&self) -> calcite_loot::SlotItems {
        let slots = self.command_items().map_or_else(calcite_loot::SlotItems::default, calcite_loot::SlotItems::of_container);
        slots.packed_with(self.container().and_then(|container| container.loot.as_ref()).map(|loot| calcite_loot::PackedLoot {
            holder: calcite_loot::PackedHolder::Block(self.pos),
            table: loot.table.as_str().into(),
            seed: loot.seed,
            origin: super::drops::center(self.pos),
        }))
    }
}

pub use command_place::PastEnd;
pub use entity_chests::{EntityChest, MountFacts, SearchRank};
pub use shulker::ShulkerPush;
pub use traders::{TradesDone, Trader, TraderVoice};
use openers::Openers;
pub(in crate::world) use openers::TRAPPED_CHEST;
use shulker::ShulkerLid;

const SOUND_VOLUME: f32 = 0.5;
const PITCH_SPREAD: f32 = 0.1;
const PITCH_BASE: f32 = 0.9;
const SPILL_MEMORY: i64 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Opening {
    Chest,
    Barrel,
    EnderChest,
    ShulkerBox,
    Plain,
}

pub struct ContainerSound {
    pub event: u32,
    pub position: [f64; 3],
    pub volume: f32,
    pub pitch: f32,
    pub seed: i64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UserKind {
    Player,
    Mob,
}

pub struct ContainerUser {
    pub kind: UserKind,
    pub bounds: Aabb,
    pub range: f64,
    pub opened: Vec<Pos>,
}

#[derive(Default)]
pub struct Containers {
    openers: HashMap<Pos, Openers>,
    shulkers: HashMap<Pos, ShulkerLid>,
    sounds: Vec<ContainerSound>,
    users: Vec<ContainerUser>,
    entity_chests: HashMap<i32, EntityChest>,
    traders: HashMap<i32, Trader>,
    spilled: Vec<(Pos, u64, i64)>,
    pub(in crate::world) loose_items: crate::world::hoppers::LooseItems,
}

impl Containers {
    pub(in crate::world) fn forget_block(&mut self, pos: Pos) {
        self.openers.remove(&pos);
        self.shulkers.remove(&pos);
    }
}

impl Level {
    pub fn container_items(&self, pos: Pos) -> Option<&[Option<ItemStack>]> {
        self.block_entity(pos)?.items()
    }

    pub(in crate::world) fn note_spilled(&mut self, pos: Pos, serial: u64) {
        let now = self.game_time();
        self.containers.spilled.retain(|&(_, _, at)| now - at < SPILL_MEMORY);
        self.containers.spilled.push((pos, serial, now));
    }

    pub fn was_spilled(&self, pos: Pos, serial: u64) -> bool {
        self.containers.spilled.iter().any(|&(at, spilled, _)| at == pos && spilled == serial)
    }

    pub fn container_items_mut(&mut self, pos: Pos) -> Option<&mut [Option<ItemStack>]> {
        let entity = self.block_entity_mut(pos)?;
        if !matches!(entity.data, Data::Furnace(_) | Data::Brewing(_) | Data::Lectern(_)) {
            return entity.container_mut().map(|container| container.items.as_mut_slice());
        }
        match &mut entity.data {
            Data::Furnace(furnace) => Some(&mut furnace.items),
            Data::Brewing(stand) => Some(&mut stand.items),
            Data::Lectern(lectern) => Some(std::slice::from_mut(&mut lectern.book)),
            _ => None,
        }
    }

    pub fn command_container_items(&self, pos: Pos) -> Option<&[Option<ItemStack>]> {
        self.block_entity(pos)?.command_items()
    }

    pub fn set_container_item(&mut self, pos: Pos, slot: usize, stack: Option<ItemStack>) {
        if matches!(self.block_entity(pos).map(|entity| &entity.data), Some(Data::Furnace(_))) {
            let _ = self.set_furnace_item(pos, slot, stack);
        } else if let Some(target) = self.container_items_mut(pos).and_then(|items| items.get_mut(slot)) {
            *target = stack;
        }
        self.block_entity_changed(pos);
    }

    pub fn opening(&self, pos: Pos) -> Option<Opening> {
        let entity = self.block_entity(pos)?;
        Some(match type_name(entity.kind) {
            "minecraft:chest" | "minecraft:trapped_chest" => Opening::Chest,
            "minecraft:barrel" => Opening::Barrel,
            "minecraft:ender_chest" => Opening::EnderChest,
            "minecraft:shulker_box" => Opening::ShulkerBox,
            _ => Opening::Plain,
        })
    }

    pub(in crate::world) fn trigger_event(&mut self, event: &BlockEvent) -> bool {
        if self.block(event.pos).block() != event.block {
            return false;
        }
        match self.opening(event.pos) {
            Some(Opening::ShulkerBox) => self.shulker_event(event.pos, i32::from(event.b0), i32::from(event.b1)),
            Some(Opening::Chest | Opening::EnderChest) => event.b0 == 1,
            _ => false,
        }
    }

    pub fn set_container_users(&mut self, users: Vec<ContainerUser>) {
        self.containers.users = users;
    }

    pub fn player_container_users(&self) -> impl Iterator<Item = &ContainerUser> {
        self.containers.users.iter().filter(|user| user.kind == UserKind::Player)
    }

    pub fn take_container_sounds(&mut self) -> Vec<ContainerSound> {
        std::mem::take(&mut self.containers.sounds)
    }

    fn container_sound(&mut self, pos: Pos, position: [f64; 3], opened: bool) {
        let Some(sounds) = self.block(pos).block().open_sounds() else {
            return;
        };
        let pitch = self.random.next_float() * PITCH_SPREAD + PITCH_BASE;
        let seed = self.sound_seeds.borrow_mut().next_long();
        self.containers.sounds.push(ContainerSound {
            event: if opened { sounds.open } else { sounds.close },
            position,
            volume: SOUND_VOLUME,
            pitch,
            seed,
        });
    }
}

fn center(pos: Pos) -> [f64; 3] {
    pos.map(|axis| f64::from(axis) + 0.5)
}
