use calcite_data::{Block, BlockState, Direction};
use calcite_loot::loot_table;
use calcite_items::ItemStack;
use calcite_loot::{EntityParams, LootParams, roll};
use calcite_random::{LegacyRandom, RandomSource};

use super::Level;
use super::block_entities::{Brushable, Data, LootTable};
use super::blocks::{Pos, UPDATE_ALL};
use super::drops::{center, item_size};
use super::explorer_maps::Exploring;
use super::falling::is_free;

const DUSTED: &str = "dusted";
const TICK_DELAY: i32 = 2;
const COOLDOWN_TICKS: i64 = 10;
const RESET_TICKS: i64 = 40;
const RETRACT_TICKS: i64 = 4;
const RETRACT_STEP: i32 = 2;
const BRUSHES_TO_COMPLETE: i32 = 10;
const COMPLETED_EVENT: i32 = 3008;
const DROP_SPLIT: i32 = 21;
const DROP_MIN: i32 = 10;
const HALF: f64 = 0.5;

pub struct Brushing<'a> {
    pub user: &'a EntityParams,
    pub brush: &'a ItemStack,
}

impl Level {
    fn brushable_mut(&mut self, pos: Pos) -> Option<&mut Brushable> {
        match &mut self.block_entity_mut(pos)?.data {
            Data::Brushable(brushable) => Some(brushable),
            _ => None,
        }
    }

    pub fn start_brush_stroke(&mut self, pos: Pos, direction: Direction) -> Option<Option<LootTable>> {
        let game_time = self.game_time();
        let brushable = self.brushable_mut(pos)?;
        brushable.hit_direction.get_or_insert(direction);
        brushable.resets_at = game_time + RESET_TICKS;
        if game_time < brushable.cooldown_ends_at {
            return None;
        }
        brushable.cooldown_ends_at = game_time + COOLDOWN_TICKS;
        Some(brushable.loot.clone())
    }

    pub fn unpack_brushable(&mut self, pos: Pos, loot: &LootTable, brushing: &Brushing) {
        let Some(table) = loot_table(&loot.table) else {
            return self.set_brushed_item(pos, None);
        };
        let mut random = self.random.clone();
        let sequences = self.sequences.clone();
        let world_seed = self.world_seed;
        let rolled = {
            let exploring = Exploring::new(self);
            let params = LootParams {
                state: None,
                origin: center(pos),
                tool: Some(brushing.brush),
                breaker: false,
                block_entity: None,
                explosion_radius: None,
                entity: Some(brushing.user),
                level: &exploring,
                dynamic: &[],
                container: None,
                additional_cost: false,
                enchantment: None,
            };
            if loot.seed != 0 {
                crate::uncaught::uncaught(roll(&table, &params, &mut LegacyRandom::new(loot.seed)))
            } else if let Some(sequence) = &table.random_sequence {
                crate::uncaught::uncaught(roll(&table, &params, &mut sequences.lock().get(sequence, world_seed)))
            } else {
                crate::uncaught::uncaught(roll(&table, &params, &mut random))
            }
        };
        self.random = random;
        self.set_brushed_item(pos, rolled.into_iter().next());
    }

    fn set_brushed_item(&mut self, pos: Pos, item: Option<ItemStack>) {
        if let Some(brushable) = self.brushable_mut(pos) {
            brushable.item = item.filter(|item| !item.is_empty());
            brushable.loot = None;
        }
        self.block_entity_changed(pos);
    }

    pub fn count_brush_stroke(&mut self, pos: Pos) -> bool {
        let Some(brushable) = self.brushable_mut(pos) else {
            return false;
        };
        let before = brushable.completion_state();
        brushable.brush_count += 1;
        if brushable.brush_count >= BRUSHES_TO_COMPLETE {
            self.complete_brushing(pos);
            return true;
        }
        let after = brushable.completion_state();
        let block = self.block(pos).block();
        self.schedule_tick(pos, block, TICK_DELAY);
        if before != after {
            self.set_dusted(pos, after);
        }
        false
    }

    fn set_dusted(&mut self, pos: Pos, completion: i32) {
        if let Some(state) = self.block(pos).with_named(DUSTED, &completion.to_string()) {
            self.set_block(pos, state, UPDATE_ALL);
        }
    }

    fn complete_brushing(&mut self, pos: Pos) {
        self.drop_brushed_content(pos);
        let state = self.block(pos);
        self.level_event(COMPLETED_EVENT, pos, i32::from(state.id()));
        let turns_into = state.block().turns_into().map_or(BlockState::AIR, Block::default_state);
        self.set_block(pos, turns_into, UPDATE_ALL);
    }

    fn drop_brushed_content(&mut self, pos: Pos) {
        let Some(brushable) = self.brushable_mut(pos) else {
            return;
        };
        let direction = brushable.hit_direction.unwrap_or(Direction::Up);
        let Some(mut item) = brushable.item.take() else {
            return;
        };
        let (width, height) = item_size();
        let range = 1.0 - width;
        let [x, y, z] = direction.relative(pos).map(f64::from);
        let position = [x + HALF * range + width / 2.0, y + HALF + f64::from(height as f32 / 2.0), z + HALF * range + width / 2.0];
        let count = self.random.next_int_bounded(DROP_SPLIT) + DROP_MIN;
        self.throw_item(position, [0.0; 3], item.split(count));
    }

    pub(in crate::world) fn brushable_tick(&mut self, state: BlockState, pos: Pos) {
        self.check_brush_reset(pos);
        if is_free(self.block(Direction::Down.relative(pos))) && pos[1] >= self.min_y() {
            self.fall(state, pos, None, false);
        }
    }

    fn check_brush_reset(&mut self, pos: Pos) {
        let game_time = self.game_time();
        let Some(brushable) = self.brushable_mut(pos) else {
            return;
        };
        let mut dusted = None;
        if brushable.brush_count != 0 && game_time >= brushable.resets_at {
            let before = brushable.completion_state();
            brushable.brush_count = (brushable.brush_count - RETRACT_STEP).max(0);
            let after = brushable.completion_state();
            if before != after {
                dusted = Some(after);
            }
            brushable.resets_at = game_time + RETRACT_TICKS;
        }
        let counting = brushable.brush_count != 0;
        if !counting {
            brushable.hit_direction = None;
            brushable.resets_at = 0;
            brushable.cooldown_ends_at = 0;
        }
        if let Some(after) = dusted {
            self.set_dusted(pos, after);
        }
        if counting {
            let block = self.block(pos).block();
            self.schedule_tick(pos, block, TICK_DELAY);
        }
    }
}
