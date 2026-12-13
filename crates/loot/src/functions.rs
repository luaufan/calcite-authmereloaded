use calcite_math::JavaFloat;
use calcite_data::{Block, recipes, registry};
use crate::{BonusFormula, FunctionKind, LootFunction, item_modifier};
use calcite_items::enchanting::{EnchantRandom, select_enchantments};
use calcite_items::{ItemStack, Patch, Value};
use crate::random::LootRandom;

use crate::conditions::test;
use crate::chest_functions;
use crate::context_functions;
use crate::exploration;
use crate::item_edits;
use crate::texts;
use crate::context::{ExplorationRequest, LootContext};
use crate::numbers::{float, int};

pub(crate) const ADDITIONAL_TRADE_COST: &str = "minecraft:additional_trade_cost";

const BLOCK_STATE: &str = "minecraft:block_state";
const POTION_CONTENTS: &str = "minecraft:potion_contents";
const OMINOUS_BOTTLE_AMPLIFIER: &str = "minecraft:ominous_bottle_amplifier";
const MAX_OMINOUS_AMPLIFIER: i32 = 4;
const ENCHANTMENTS: &str = "minecraft:enchantment";
const ITEMS: &str = "minecraft:item";
const BOOK: &str = "minecraft:book";
const ENCHANTED_BOOK: &str = "minecraft:enchanted_book";

pub fn apply_all<R: LootRandom>(functions: &[LootFunction], mut stack: ItemStack, context: &mut LootContext<'_, R>) -> ItemStack {
    for function in functions {
        stack = apply(function, stack, context);
    }
    stack
}

pub(crate) fn apply<R: LootRandom>(function: &LootFunction, mut stack: ItemStack, context: &mut LootContext<'_, R>) -> ItemStack {
    if function.condition.as_ref().is_some_and(|condition| !test(condition, context)) {
        return stack;
    }
    match &function.kind {
        FunctionKind::SetCount { count, add } => {
            let base = if *add { stack.count } else { 0 };
            stack.count = base.wrapping_add(int(count, context));
        }
        FunctionKind::ExplosionDecay => {
            if let Some(radius) = context.params.explosion_radius {
                let probability = 1.0 / radius;
                stack.count = (0..stack.count).filter(|_| context.random.next_float() <= probability).count() as i32;
            }
        }
        FunctionKind::LimitCount { min, max } => {
            let min = min.as_ref().map(|min| int(min, context));
            let max = max.as_ref().map(|max| int(max, context));
            stack.count = match (min, max) {
                (Some(min), Some(max)) => stack.count.clamp(min, max.max(min)),
                (Some(min), None) => stack.count.max(min),
                (None, Some(max)) => stack.count.min(max),
                (None, None) => stack.count,
            };
        }
        FunctionKind::ApplyBonus { enchantment, formula } => {
            if let Some(tool) = context.params.tool {
                let level = tool.enchantment_level(*enchantment);
                stack.count = bonus_count(formula, context.random, stack.count, level);
            }
        }
        FunctionKind::CopyState { block, properties } => {
            if let Some(state) = context.params.state {
                copy_state(&mut stack, *block, properties, state);
            }
        }
        FunctionKind::CopyComponents { source, include, exclude } => {
            stack = context_functions::copy_components(stack, *source, (include.as_deref(), exclude.as_deref()), context);
        }
        FunctionKind::CopyName(source) => stack = context_functions::copy_name(stack, *source, context),
        FunctionKind::CopyCustomData { source, operations } => stack = context_functions::copy_custom_data(stack, source, operations, context),
        FunctionKind::FillPlayerHead(target) => stack = context_functions::fill_player_head(stack, *target, context),
        FunctionKind::SetContents { kind, entries } => stack = context_functions::set_contents(stack, *kind, entries, context),
        FunctionKind::ModifyContents { kind, modifier } => stack = context_functions::modify_contents(stack, *kind, modifier, context),
        FunctionKind::EnchantedCountIncrease { enchantment, count, limit } => {
            if let Some(attacker) = context.params.entity.and_then(|entity| entity.attacker.as_ref()) {
                let level = attacker.enchantment_level(*enchantment);
                if level == 0 {
                    return stack;
                }
                let addition = level as f32 * float(count, context);
                stack.count = stack.count.wrapping_add(calcite_java::round_float(addition));
                if *limit > 0 {
                    stack.count = stack.count.min(*limit);
                }
            }
        }
        FunctionKind::FurnaceSmelt { use_input_count } => return smelt(stack, *use_input_count, context),
        FunctionKind::SetPotion(potion) => stack = with_potion(stack, *potion),
        FunctionKind::SetOminousBottleAmplifier(amplifier) => {
            let value = int(amplifier, context).clamp(0, MAX_OMINOUS_AMPLIFIER);
            stack.set_component(OMINOUS_BOTTLE_AMPLIFIER, Value::Int(value));
        }
        FunctionKind::SetDamage { damage, add } => {
            if stack.is_damageable() {
                let max = stack.max_damage();
                let base = if *add { 1.0 - stack.damage_value() as f32 / max as f32 } else { 0.0 };
                let kept = 1.0 - (float(damage, context) + base).java_clamp(0.0, 1.0);
                stack.set_damage_value((kept * max as f32).floor() as i32);
            } else {
                context.params.level.log_warn(&format!("Couldn't set damage of loot item {}", stack_text(&stack)));
            }
        }
        FunctionKind::EnchantWithLevels { levels, options, additional_cost } => {
            let cost = int(levels, context);
            stack = enchant_item(stack, cost, options.as_deref(), context.random);
            if *additional_cost && context.params.additional_cost && !stack.is_empty() && cost > 0 {
                stack.set_component(ADDITIONAL_TRADE_COST, Value::Int(cost));
            }
        }
        FunctionKind::EnchantRandomly { options, only_compatible, additional_cost } => {
            stack = chest_functions::enchant_randomly(stack, options.as_deref(), *only_compatible, *additional_cost, context);
        }
        FunctionKind::SetEnchantments { enchantments, add } => {
            stack = chest_functions::set_enchantments(stack, enchantments, *add, context);
        }
        FunctionKind::SetInstrument(options) => stack = chest_functions::set_instrument(stack, options, context),
        FunctionKind::SetName { name, target, text, .. } => {
            if let Some(name) = name {
                let resolved = texts::resolved(text.as_deref(), context);
                stack = chest_functions::set_name(stack, resolved.as_ref().map_or(name, |lines| &lines[0]), *target);
            }
        }
        FunctionKind::SetStewEffect(effects) => stack = chest_functions::set_stew_effect(stack, effects, context),
        FunctionKind::Filtered { filter, on_pass, on_fail } => stack = chest_functions::filtered(stack, filter, (on_pass.as_deref(), on_fail.as_deref()), context),
        FunctionKind::Discard => stack = chest_functions::discard(),
        FunctionKind::SetComponents(components) => stack = chest_functions::set_components(stack, components),
        FunctionKind::ExplorationMap { destination, decoration, zoom, search_radius, skip_existing_chunks } => {
            let request = ExplorationRequest {
                origin: context.params.origin,
                destination,
                decoration,
                zoom: *zoom,
                search_radius: *search_radius,
                skip_existing_chunks: *skip_existing_chunks,
            };
            stack = exploration::exploration_map(stack, request, context);
        }
        FunctionKind::Sequence(functions) => stack = apply_all(functions, stack, context),
        FunctionKind::SetItem(item) => stack = stack.transmute_copy(*item, stack.count),
        FunctionKind::SetCustomData(tag) => stack = chest_functions::set_custom_data(stack, tag),
        FunctionKind::Edit(edit) => stack = item_edits::apply_edit(edit, stack, context),
        FunctionKind::Reference(name) => {
            if let Some(referenced) = item_modifier(name) {
                stack = apply(&referenced, stack, context);
            }
        }
    }
    stack
}

pub fn with_potion(mut stack: ItemStack, potion: u32) -> ItemStack {
    let mut contents = match stack.component(POTION_CONTENTS) {
        Some(Value::Record(fields)) => fields.clone(),
        _ => vec![Value::Absent, Value::Absent, Value::List(Vec::new()), Value::Absent],
    };
    contents[0] = Value::Reference(potion);
    stack.set_component(POTION_CONTENTS, Value::Record(contents));
    stack
}

struct Rolls<'a, R: LootRandom>(&'a mut R);

impl<R: LootRandom> EnchantRandom for Rolls<'_, R> {
    fn roll(&mut self, bound: i32) -> i32 {
        self.0.next_int_bounded(bound)
    }

    fn roll_float(&mut self) -> f32 {
        self.0.next_float()
    }
}

fn enchant_item<R: LootRandom>(stack: ItemStack, cost: i32, options: Option<&[u32]>, random: &mut R) -> ItemStack {
    let every;
    let source = match options {
        Some(options) => options,
        None => {
            let count = calcite_data::synchronized_registries().iter().find(|synced| synced.name == ENCHANTMENTS).map_or(0, |synced| synced.entries.len());
            every = (0..count as u32).collect::<Vec<u32>>();
            &every[..]
        }
    };
    let chosen = select_enchantments(&mut Rolls(random), &stack, cost, source);
    let item = |name: &str| registry(ITEMS).and_then(|items| items.id_of(name)).map(|id| id as u32);
    let mut stack = if Some(stack.item) == item(BOOK) {
        ItemStack::new(item(ENCHANTED_BOOK).expect("vanilla has enchanted books"), 1, Patch::default())
    } else {
        stack
    };
    for (enchantment, level) in chosen {
        stack.enchant(enchantment, level);
    }
    stack
}

fn bonus_count(formula: &BonusFormula, random: &mut impl LootRandom, count: i32, level: i32) -> i32 {
    match formula {
        BonusFormula::OreDrops => {
            if level > 0 {
                let bonus = (random.next_int_bounded(level.wrapping_add(2)) - 1).max(0);
                count.wrapping_mul(bonus + 1)
            } else {
                count
            }
        }
        BonusFormula::UniformBonusCount(multiplier) => {
            count.wrapping_add(random.next_int_bounded(multiplier.wrapping_mul(level).wrapping_add(1)))
        }
        BonusFormula::BinomialWithBonusCount { extra, probability } => {
            let rounds = level.wrapping_add(*extra);
            count + (0..rounds).filter(|_| random.next_float() < *probability).count() as i32
        }
    }
}

fn copy_state(stack: &mut ItemStack, block: u16, properties: &[Box<str>], state: calcite_data::BlockState) {
    let Some(function_block) = Block::from_id(block) else {
        return;
    };
    let mut entries = match stack.component(BLOCK_STATE) {
        Some(Value::Map(entries)) => entries.clone(),
        _ => Vec::new(),
    };
    for name in properties {
        if function_block.property(name).is_none() {
            continue;
        }
        let Some(property) = state.block().property(name) else {
            continue;
        };
        let Some(value) = state.value(property) else {
            continue;
        };
        let value = Value::String(property.values()[value].to_owned());
        match entries.iter_mut().find(|(key, _)| matches!(key, Value::String(key) if **key == **name)) {
            Some((_, existing)) => *existing = value,
            None => entries.push((Value::String(name.to_string()), value)),
        }
    }
    stack.set_component(BLOCK_STATE, Value::Map(entries));
}

fn smelt<R: LootRandom>(stack: ItemStack, use_input_count: bool, context: &LootContext<'_, R>) -> ItemStack {
    if stack.is_empty() {
        return stack;
    }
    let recipes = recipes();
    let result = recipes.smelted(stack.item).and_then(|result| Some((ItemStack::from_wire_patch(result.item, 1, &result.patch).ok()?, result.count)));
    if let Some((mut result, count)) = result.filter(|(result, count)| !result.is_empty() && *count > 0) {
        let count = if use_input_count { stack.count } else { 1 }.wrapping_mul(count);
        result.count = count.min(result.max_stack_size());
        return result;
    }
    context.params.level.log_warn(&format!("Couldn't smelt {} because there is no smelting recipe", stack_text(&stack)));
    stack
}

pub(crate) fn stack_text(stack: &ItemStack) -> String {
    let name = registry(ITEMS).and_then(|items| items.name_of(stack.item as usize)).unwrap_or_default();
    format!("{} {name}", stack.count)
}
