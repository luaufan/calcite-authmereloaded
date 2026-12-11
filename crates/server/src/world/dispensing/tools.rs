use crate::world::block_entities::ReleaseStatus;
use std::sync::LazyLock;

use super::super::game_events::Context;
use calcite_items::ItemStack;

use super::super::Level;
use super::super::blocks::{named, sound_event};
use super::super::interaction::{MAX_ANCHOR_CHARGES, anchor_charges};
use super::fluids::full_hive;
use super::{Outcome, Source};

const HARVEST: &str = "minecraft:harvest/beehive";
const GROWTH_EVENT: i32 = 1505;
const GROWTH_PARTICLES: i32 = 15;

const SHEAR: &str = "minecraft:shear";
static RESPAWN_ANCHOR: LazyLock<calcite_data::Block> = LazyLock::new(|| named("minecraft:respawn_anchor"));
static SHEAR_SOUND: LazyLock<u32> = LazyLock::new(|| sound_event("minecraft:block.beehive.shear"));

impl Level {
    pub fn charge_anchor_from_dispenser(&mut self, source: Source, stack: &mut ItemStack) -> Outcome {
        let target = source.target();
        let state = self.block(target);
        if state.block() != *RESPAWN_ANCHOR {
            return Outcome::Failure;
        }
        if anchor_charges(state) == MAX_ANCHOR_CHARGES {
            return Outcome::Stopped;
        }
        self.charge_anchor(state, target, None);
        stack.count -= 1;
        Outcome::Success
    }

    pub fn shear_hive(&mut self, source: Source, tool: &ItemStack) -> bool {
        let target = source.target();
        let state = self.block(target);
        if !full_hive(state) {
            return false;
        }
        self.play_sound(*SHEAR_SOUND, target, 1.0, 1.0);
        for drop in self.interact_loot(HARVEST, state, target, tool) {
            self.pop_resource(target, drop);
        }
        self.reset_honey(state, target);
        self.release_hive(target, state, ReleaseStatus::Released, None);
        self.block_game_event(SHEAR, target, Context::default());
        true
    }

    pub fn grow_plant(&mut self, source: Source, stack: &mut ItemStack) -> Outcome {
        let target = source.target();
        let grown = match self.grow_crop(target) {
            Ok(grown) => grown,
            Err(_) => return Outcome::Failure,
        };
        if !grown && !self.grow_water_plant(target, None) {
            return Outcome::Failure;
        }
        stack.count -= 1;
        self.level_event(GROWTH_EVENT, target, GROWTH_PARTICLES);
        Outcome::Success
    }
}
