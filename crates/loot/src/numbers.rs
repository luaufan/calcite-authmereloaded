use crate::{FloatExpr, IntExpr, IntProvider, LootCondition, LootFloat, context_float_provider, context_int_provider};

use crate::conditions::test;
use crate::context::LootContext;
use crate::random::LootRandom;
use crate::readers;
use calcite_math::{java_max, java_min};
use calcite_registries::codecs::level_values::calculate;

pub struct Arithmetic(pub String);

const OVERFLOW: &str = "integer overflow";
const BY_ZERO: &str = "/ by zero";

fn thrown<T>(message: &str) -> Checked<T> {
    Err(Arithmetic(message.to_owned()))
}

type Checked<T> = Result<T, Arithmetic>;

pub fn next_int_between(random: &mut impl LootRandom, min: i32, max: i32) -> i32 {
    if min >= max {
        min
    } else {
        random.next_int_bounded(max.wrapping_sub(min).wrapping_add(1)).wrapping_add(min)
    }
}

pub fn int<R: LootRandom>(provider: &IntProvider, context: &mut LootContext<'_, R>) -> i32 {
    int_unsafe(provider, context).unwrap_or(0)
}

pub fn float<R: LootRandom>(provider: &LootFloat, context: &mut LootContext<'_, R>) -> f32 {
    match float_unsafe(provider, context) {
        Ok(value) if value.is_finite() => value,
        _ => 0.0,
    }
}

fn float_or_throw<R: LootRandom>(provider: &LootFloat, context: &mut LootContext<'_, R>) -> Checked<f32> {
    let value = float_unsafe(provider, context)?;
    if value.is_finite() { Ok(value) } else { Err(Arithmetic(format!("Invalid value: {}", calcite_java::float_to_string(value)))) }
}

fn long_to_int(value: i64) -> Checked<i32> {
    i32::try_from(value).map_err(|_| Arithmetic(format!("Value {value} can't be safely converted to int")))
}

fn float_to_int(value: f32) -> Checked<i32> {
    if !value.is_finite() {
        return Err(Arithmetic(format!("Value {} can't be safely converted to int", calcite_java::float_to_string(value))));
    }
    long_to_int(value as i64)
}

pub fn int_unsafe<R: LootRandom>(provider: &IntProvider, context: &mut LootContext<'_, R>) -> Checked<i32> {
    match provider {
        IntProvider::Constant(value) => Ok(*value),
        IntProvider::Uniform(min, max) => Ok(next_int_between(context.random, *min, *max)),
        IntProvider::Binomial(trials, chance) => Ok(binomial(*trials, *chance, context)),
        IntProvider::Expr(expr) => int_expr(expr, context),
    }
}

fn binomial<R: LootRandom>(trials: i32, chance: f32, context: &mut LootContext<'_, R>) -> i32 {
    (0..trials).filter(|_| context.random.next_float() < chance).count() as i32
}

fn ints<R: LootRandom>(inputs: &[IntProvider], context: &mut LootContext<'_, R>) -> Checked<Vec<i32>> {
    inputs.iter().map(|input| int_unsafe(input, context)).collect()
}

fn checked<R: LootRandom>(
    left: &IntProvider,
    right: &IntProvider,
    context: &mut LootContext<'_, R>,
    operation: fn(i32, i32) -> Checked<i32>,
) -> Checked<i32> {
    let (left, right) = (int_unsafe(left, context)?, int_unsafe(right, context)?);
    operation(left, right)
}

fn subtract(left: i32, right: i32) -> Checked<i32> {
    left.checked_sub(right).map_or_else(|| thrown(OVERFLOW), Ok)
}

fn floor_div(left: i32, right: i32) -> Checked<i32> {
    if right == 0 {
        return thrown(BY_ZERO);
    }
    let Some(quotient) = left.checked_div(right) else {
        return thrown(OVERFLOW);
    };
    Ok(if left % right != 0 && ((left < 0) != (right < 0)) { quotient - 1 } else { quotient })
}

fn floor_mod(left: i32, right: i32) -> Checked<i32> {
    if right == 0 {
        return thrown(BY_ZERO);
    }
    Ok(left.wrapping_rem(right).wrapping_add(right).wrapping_rem(right))
}

fn remainder(left: i32, right: i32) -> Checked<i32> {
    if right == 0 { thrown(BY_ZERO) } else { Ok(left.wrapping_rem(right)) }
}

fn quotient(left: i32, right: i32) -> Checked<i32> {
    if right == 0 { thrown(BY_ZERO) } else { left.checked_div(right).map_or_else(|| thrown(OVERFLOW), Ok) }
}

fn power(base: i32, exponent: i32) -> Checked<i32> {
    if base == 0 && exponent == 0 {
        return thrown("Result of 0 to the power of 0 is undefined");
    }
    let Ok(exponent) = u32::try_from(exponent) else {
        return thrown("negative exponent");
    };
    base.checked_pow(exponent).map_or_else(|| thrown(OVERFLOW), Ok)
}

fn int_expr<R: LootRandom>(expr: &IntExpr, context: &mut LootContext<'_, R>) -> Checked<i32> {
    match expr {
        IntExpr::Uniform(min, max) => {
            let (min, max) = (int_unsafe(min, context)?, int_unsafe(max, context)?);
            Ok(next_int_between(context.random, min, max))
        }
        IntExpr::Binomial(trials, chance) => {
            let trials = int_unsafe(trials, context)?;
            let chance = float_or_throw(chance, context)?;
            Ok(binomial(trials, chance, context))
        }
        IntExpr::Abs(input) => int_unsafe(input, context)?.checked_abs().map_or_else(|| thrown("Overflow to represent absolute value of Integer.MIN_VALUE"), Ok),
        IntExpr::Negate(input) => int_unsafe(input, context)?.checked_neg().map_or_else(|| thrown(OVERFLOW), Ok),
        IntExpr::FromFloat(input) => float_to_int(float_unsafe(input, context)?),
        IntExpr::Average(inputs) => {
            let values = ints(inputs, context)?;
            let sum = values.iter().fold(0i64, |sum, value| sum.wrapping_add(i64::from(*value)));
            match sum.checked_div(values.len() as i64) {
                Some(average) => long_to_int(average),
                None => thrown(BY_ZERO),
            }
        }
        IntExpr::Max(inputs) => Ok(ints(inputs, context)?.into_iter().fold(i32::MIN, i32::max)),
        IntExpr::Min(inputs) => Ok(ints(inputs, context)?.into_iter().fold(i32::MAX, i32::min)),
        IntExpr::Product(inputs) => long_to_int(ints(inputs, context)?.into_iter().fold(1i64, |product, value| product.wrapping_mul(i64::from(value)))),
        IntExpr::Sum(inputs) => long_to_int(ints(inputs, context)?.into_iter().fold(0i64, |sum, value| sum.wrapping_add(i64::from(value)))),
        IntExpr::Difference(left, right) => checked(left, right, context, subtract),
        IntExpr::FloorMod(left, right) => checked(left, right, context, floor_mod),
        IntExpr::FloorDiv(left, right) => checked(left, right, context, floor_div),
        IntExpr::Mod(left, right) => checked(left, right, context, remainder),
        IntExpr::Quotient(left, right) => checked(left, right, context, quotient),
        IntExpr::Power(base, exponent) => checked(base, exponent, context, power),
        IntExpr::Conditional { condition, on_true, on_false } => {
            let chosen = if test(condition, context) { on_true } else { on_false };
            int_unsafe(chosen, context)
        }
        IntExpr::Dispatch { cases, default } => {
            let chosen = dispatched(cases, default, context);
            int_unsafe(chosen, context)
        }
        IntExpr::Weighted(entries) => {
            let chosen = weighted(entries, context);
            int_unsafe(chosen, context)
        }
        IntExpr::Reference(name) => context_int_provider(name).map_or(Ok(0), |provider| int_unsafe(&provider, context)),
        IntExpr::Score { holder, objective, fallback } => match readers::score(holder, objective, context) {
            Some(value) => Ok(value),
            None => int_unsafe(fallback, context),
        },
        IntExpr::Storage { access, fallback } => match readers::stored_int(access, context) {
            Some(value) => Ok(value),
            None => int_unsafe(fallback, context),
        },
        IntExpr::EnvironmentAttribute(attribute) => match readers::environment_attribute(*attribute, context) {
            calcite_data::EnvValue::Int(value) => Ok(value),
            other => panic!("{other:?} can't be an integer"),
        },
    }
}

fn dispatched<'a, T, R: LootRandom>(cases: &'a [(LootCondition, T)], default: &'a T, context: &mut LootContext<'_, R>) -> &'a T {
    for (condition, value) in cases {
        if test(condition, context) {
            return value;
        }
    }
    default
}

fn weighted<'a, T, R: LootRandom>(entries: &'a [(T, i32)], context: &mut LootContext<'_, R>) -> &'a T {
    let total: i32 = entries.iter().map(|(_, weight)| *weight).sum();
    let mut selection = context.random.next_int_bounded(total);
    for (value, weight) in entries {
        selection -= weight;
        if selection < 0 {
            return value;
        }
    }
    &entries[entries.len() - 1].0
}

pub fn float_unsafe<R: LootRandom>(provider: &LootFloat, context: &mut LootContext<'_, R>) -> Checked<f32> {
    match provider {
        LootFloat::Constant(value) => Ok(*value),
        LootFloat::Uniform(min, max) => Ok(uniform_float(*min, *max, context)),
        LootFloat::Expr(expr) => float_expr(expr, context),
    }
}

fn uniform_float<R: LootRandom>(min: f32, max: f32, context: &mut LootContext<'_, R>) -> f32 {
    if min >= max { min } else { context.random.next_float() * (max - min) + min }
}

fn floats<R: LootRandom>(inputs: &[LootFloat], context: &mut LootContext<'_, R>) -> Checked<Vec<f32>> {
    inputs.iter().map(|input| float_unsafe(input, context)).collect()
}

fn unary<R: LootRandom>(input: &LootFloat, context: &mut LootContext<'_, R>, operation: fn(f32) -> f32) -> Checked<f32> {
    float_unsafe(input, context).map(operation)
}

fn truncate(value: f32) -> f32 {
    let value = f64::from(value);
    (if value > 0.0 { value.floor() } else { value.ceil() }) as f32
}

fn float_power(base: f32, exponent: f32) -> f32 {
    if base == 0.0 && exponent == 0.0 { f32::NAN } else { calcite_math::pow(f64::from(base), f64::from(exponent)) as f32 }
}

fn float_expr<R: LootRandom>(expr: &FloatExpr, context: &mut LootContext<'_, R>) -> Checked<f32> {
    match expr {
        FloatExpr::Uniform(min, max) => {
            let (min, max) = (float_unsafe(min, context)?, float_unsafe(max, context)?);
            Ok(uniform_float(min, max, context))
        }
        FloatExpr::Abs(input) => unary(input, context, f32::abs),
        FloatExpr::Ceil(input) => unary(input, context, |value| f64::from(value).ceil() as i32 as f32),
        FloatExpr::Cos(input) => unary(input, context, |value| calcite_java::mth::cos(f64::from(value))),
        FloatExpr::Floor(input) => unary(input, context, |value| f64::from(value).floor() as f32),
        FloatExpr::FromInt(input) => int_unsafe(input, context).map(|value| value as f32),
        FloatExpr::Negate(input) => unary(input, context, |value| -value),
        FloatExpr::Round(input) => unary(input, context, |value| calcite_java::round_float(value) as f32),
        FloatExpr::Sin(input) => unary(input, context, |value| calcite_java::mth::sin(f64::from(value))),
        FloatExpr::Sqrt(input) => unary(input, context, |value| f64::from(value).sqrt() as f32),
        FloatExpr::Truncate(input) => unary(input, context, truncate),
        FloatExpr::Average(inputs) => {
            let values = floats(inputs, context)?;
            Ok(values.iter().fold(0.0f32, |sum, value| sum + value) / values.len() as f32)
        }
        FloatExpr::Length(inputs) => {
            let squares = floats(inputs, context)?.into_iter().fold(0.0f32, |sum, value| sum + value * value);
            Ok(f64::from(squares).sqrt() as f32)
        }
        FloatExpr::Max(inputs) => Ok(floats(inputs, context)?.into_iter().fold(-f32::MAX, java_max)),
        FloatExpr::Min(inputs) => Ok(floats(inputs, context)?.into_iter().fold(f32::MAX, java_min)),
        FloatExpr::Product(inputs) => Ok(floats(inputs, context)?.into_iter().fold(1.0f32, |product, value| product * value)),
        FloatExpr::Sum(inputs) => Ok(floats(inputs, context)?.into_iter().fold(0.0f32, |sum, value| sum + value)),
        FloatExpr::Difference(left, right) => Ok(float_unsafe(left, context)? - float_unsafe(right, context)?),
        FloatExpr::Mod(left, right) => {
            let right = float_unsafe(right, context)?;
            if right == 0.0 { Ok(f32::NAN) } else { Ok(float_unsafe(left, context)? % right) }
        }
        FloatExpr::Quotient(left, right) => Ok(float_unsafe(left, context)? / float_unsafe(right, context)?),
        FloatExpr::Power(base, exponent) => Ok(float_power(float_unsafe(base, context)?, float_unsafe(exponent, context)?)),
        FloatExpr::Conditional { condition, on_true, on_false } => {
            let chosen = if test(condition, context) { on_true } else { on_false };
            float_unsafe(chosen, context)
        }
        FloatExpr::Dispatch { cases, default } => {
            let chosen = dispatched(cases, default, context);
            float_unsafe(chosen, context)
        }
        FloatExpr::Weighted(entries) => {
            let chosen = weighted(entries, context);
            float_unsafe(chosen, context)
        }
        FloatExpr::Reference(name) => context_float_provider(name).map_or(Ok(0.0), |provider| float_unsafe(&provider, context)),
        FloatExpr::Storage { access, fallback } => match readers::stored_float(access, context) {
            Some(value) => Ok(value),
            None => float_unsafe(fallback, context),
        },
        FloatExpr::EnchantmentLevel(amount) => {
            let level = context.params.enchantment.map_or(0, |enchantment| enchantment.level);
            calculate(amount, level).map_err(|exception| {
                context.thrown.get_or_insert_with(|| exception.clone());
                Arithmetic(exception)
            })
        }
        FloatExpr::EnvironmentAttribute(attribute) => match readers::environment_attribute(*attribute, context) {
            calcite_data::EnvValue::Float(value) => Ok(value),
            calcite_data::EnvValue::Int(value) => Ok(value as f32),
            other => panic!("{other:?} can't be a float"),
        },
    }
}
