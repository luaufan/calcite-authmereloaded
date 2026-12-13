use std::sync::Arc;

use calcite_data::{CookingKind, recipes};
use calcite_items::ItemStack;

use super::Level;
use super::block_entities::{Campfire, Data};
use super::blocks::Pos;
use super::game_events::{BLOCK_CHANGE, Context, Source};
use super::cooking::{find_recipe, result_of};
use super::interaction::is_true;

const LIT: &str = "lit";
const COOLDOWN: i32 = 2;

fn cook(campfire: &mut Campfire, hint: &mut Option<Arc<str>>) -> (bool, Vec<ItemStack>) {
    let mut changed = false;
    let mut cooked = Vec::new();
    for slot in 0..campfire.food.items.len() {
        let Some(stack) = campfire.food.items[slot].clone().filter(|stack| !stack.is_empty()) else {
            continue;
        };
        changed = true;
        campfire.progress[slot] += 1;
        if campfire.progress[slot] >= campfire.total[slot] {
            let data = recipes();
            let found = find_recipe(&data, CookingKind::Campfire, stack.item, hint.as_deref());
            if let Some(recipe) = found {
                *hint = Some(data.recipe(recipe.recipe).name.clone());
            }
            let result = found.map_or(stack, result_of);
            cooked.push(result);
            campfire.food.items[slot] = None;
        }
    }
    (changed, cooked)
}

fn cool(campfire: &mut Campfire) -> bool {
    let mut changed = false;
    for (progress, total) in campfire.progress.iter_mut().zip(campfire.total) {
        if *progress > 0 {
            changed = true;
            *progress = (*progress - COOLDOWN).clamp(0, total.max(0));
        }
    }
    changed
}

impl Level {
    pub(in crate::world) fn tick_campfire(&mut self, pos: Pos, ticker: u64) {
        let state = self.block(pos);
        let lit = is_true(state, LIT);
        let mut hint = self.tickers.cooking_hint(ticker);
        let Some(Data::Campfire(campfire)) = self.block_entity_mut(pos).map(|entity| &mut entity.data) else {
            return;
        };
        let (changed, cooked) = if lit { cook(campfire, &mut hint) } else { (cool(campfire), Vec::new()) };
        self.tickers.set_cooking_hint(ticker, hint);
        for result in cooked {
            self.spill(pos, result);
            self.send_block_updated(pos);
            self.block_game_event(BLOCK_CHANGE, pos, Context::of(None, Some(state)));
        }
        if changed {
            self.block_entity_changed(pos);
        }
    }

    pub(in crate::world) fn place_food(&mut self, pos: Pos, food: &ItemStack, source: Option<Source>) -> bool {
        let Some(Data::Campfire(campfire)) = self.block_entity_mut(pos).map(|entity| &mut entity.data) else {
            return false;
        };
        let Some(slot) = campfire.food.items.iter().position(|item| item.as_ref().is_none_or(ItemStack::is_empty)) else {
            return false;
        };
        let Some(time) = find_recipe(&recipes(), CookingKind::Campfire, food.item, None).map(|recipe| recipe.time) else {
            return false;
        };
        campfire.total[slot] = time;
        campfire.progress[slot] = 0;
        campfire.food.items[slot] = Some(food.copy_with_count(1));
        let state = self.block(pos);
        self.block_game_event(BLOCK_CHANGE, pos, Context::of(source, Some(state)));
        self.block_entity_changed(pos);
        self.send_block_updated(pos);
        true
    }
}
