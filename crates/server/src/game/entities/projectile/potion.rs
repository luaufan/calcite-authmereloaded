use calcite_data::{Direction, mob_effects, potion_effects};
use calcite_items::{ItemStack, PotionContents, Value, registry_tag};
use calcite_physics::{Aabb, HitResult};

use super::flight::{Hit, margin};
use super::{Impact, state_of};
use crate::game::entities::Entity;
use crate::game::entities::data::SILENT;
use crate::game::play::{EffectInstance, INFINITE};

const POTIONS: &str = "minecraft:potion";
const CUSTOM_EFFECTS_FIELD: usize = 2;
const DOUSES_FIRE: &str = "minecraft:douses_fire";
const HURTS_WATER_SENSITIVE: &str = "minecraft:hurts_water_sensitive_entities";
const EXTINGUISHES: &str = "minecraft:extinguishes_entities";
const REHYDRATES: &str = "minecraft:rehydrates_axolotls";
pub const DEFAULT_COLOR: i32 = -13083194;
const OPAQUE: i32 = 0xFF << 24;
const SPLASH_RANGE: f64 = 4.0;
const SPLASH_RANGE_SQUARED: f64 = 16.0;
const SHORT_EFFECT: i32 = 20;
const ROUNDING: f64 = 0.5;
const SPLASH_EVENT: i32 = 2002;
const INSTANT_SPLASH_EVENT: i32 = 2007;
const BREAK_EVENT: i32 = 1053;
const INSTANT_BREAK_EVENT: i32 = 1054;

pub struct Brew {
    pub effects: Vec<EffectInstance>,
    pub color: i32,
    pub instant: bool,
    pub douses_fire: bool,
    pub hurts_water_sensitive: bool,
    pub extinguishes: bool,
    pub rehydrates: bool,
}

fn tagged(potion: Option<u32>, tag: &str) -> bool {
    potion.is_some_and(|potion| registry_tag(POTIONS, tag).is_some_and(|members| members.contains(&potion)))
}

fn mixed_color(effects: &[EffectInstance]) -> Option<i32> {
    let mut sums = [0; 3];
    let mut weight = 0;
    for effect in effects.iter().filter(|effect| effect.visible) {
        let color = mob_effects()[effect.effect].plain_color;
        let amplifier = effect.amplifier + 1;
        for (channel, sum) in sums.iter_mut().enumerate() {
            *sum += amplifier * (color >> (16 - 8 * channel) & 0xFF);
        }
        weight += amplifier;
    }
    (weight != 0).then(|| OPAQUE | ((sums[0] / weight) << 16) | ((sums[1] / weight) << 8) | (sums[2] / weight))
}

pub fn with_effect_added(contents: Option<Value>, effect: &EffectInstance) -> Value {
    let mut contents = contents.unwrap_or_else(|| Value::Record(vec![Value::Absent, Value::Absent, Value::List(Vec::new()), Value::Absent]));
    if let Value::Record(fields) = &mut contents
        && let Some(Value::List(effects)) = fields.get_mut(CUSTOM_EFFECTS_FIELD)
    {
        effects.push(effect.to_value());
    }
    contents
}

pub fn brew(contents: Option<PotionContents>) -> Brew {
    let Some(contents) = contents else {
        return Brew { effects: Vec::new(), color: DEFAULT_COLOR, instant: false, douses_fire: false, hurts_water_sensitive: false, extinguishes: false, rehydrates: false };
    };
    let base = contents.potion.map_or(&[][..], potion_effects);
    let effects: Vec<EffectInstance> =
        base.iter().map(EffectInstance::from_potion).chain(contents.custom_effects.iter().map(EffectInstance::from_value)).collect();
    let color = contents.custom_color.or_else(|| mixed_color(&effects)).unwrap_or(DEFAULT_COLOR);
    let plain = contents.potion.filter(|_| contents.custom_effects.is_empty());
    Brew {
        color,
        instant: base.iter().any(|effect| mob_effects()[effect.effect].instantaneous),
        douses_fire: tagged(plain, DOUSES_FIRE),
        hurts_water_sensitive: tagged(plain, HURTS_WATER_SENSITIVE),
        extinguishes: tagged(plain, EXTINGUISHES),
        rehydrates: tagged(plain, REHYDRATES),
        effects,
    }
}

pub fn splash_area(area: &Aabb) -> Aabb {
    area.inflate([SPLASH_RANGE, SPLASH_RANGE / 2.0, SPLASH_RANGE])
}

pub fn within_splash(distance_squared: f64) -> bool {
    distance_squared < SPLASH_RANGE_SQUARED
}

pub fn box_distance_squared(from: &Aabb, to: &Aabb) -> f64 {
    (0..3)
        .map(|axis| {
            let gap = (to.min[axis] - from.max[axis]).max(from.min[axis] - to.max[axis]).max(0.0);
            gap * gap
        })
        .sum()
}

pub fn splash_scale(distance_squared: f64) -> f64 {
    1.0 - distance_squared.sqrt() / SPLASH_RANGE
}

pub fn splashed(effect: &EffectInstance, scale: f64, duration_scale: f32) -> Option<EffectInstance> {
    let duration = if effect.duration == INFINITE || effect.duration == 0 {
        effect.duration
    } else {
        (scale * f64::from(effect.duration) * f64::from(duration_scale) + ROUNDING) as i32
    };
    let splashed = EffectInstance::new(effect.effect, duration, effect.amplifier, effect.ambient, effect.visible);
    (splashed.is_infinite() || splashed.duration > SHORT_EFFECT).then_some(splashed)
}

pub struct Splash {
    pub brew: Brew,
    pub item: ItemStack,
    pub lingering: bool,
    pub area: Aabb,
    pub center: [f64; 3],
    pub margin: f32,
    pub duration_scale: f32,
    pub douse: Option<([i32; 3], Direction)>,
}

pub(super) fn shatter_potion<T: Copy>(entity: &Entity, hit: &Hit<T>, lingering: bool, out: &mut Vec<Impact<T>>) {
    let Some(item) = &state_of(entity).item else {
        unreachable!("potions carry their item");
    };
    let brew = brew(item.potion_contents());
    let pos = entity.body.block_position();
    let (event, sound) = if brew.instant { (INSTANT_SPLASH_EVENT, INSTANT_BREAK_EVENT) } else { (SPLASH_EVENT, BREAK_EVENT) };
    let color = brew.color;
    let douse = match hit {
        HitResult::Block(block) => Some((block.pos, block.direction)),
        _ => None,
    };
    let struck = match hit {
        HitResult::Entity(hit) => Some(hit.entity.target),
        _ => None,
    };
    out.push(Impact::Splash(Box::new(Splash {
        brew,
        item: item.clone(),
        lingering,
        area: entity.bounding_box(),
        center: entity.body.position,
        margin: margin(entity.tick_count),
        duration_scale: item.potion_duration_scale(),
        douse,
    }), struck));
    out.push(Impact::LevelEvent { event, pos, data: color });
    if !entity.data.boolean(SILENT) {
        out.push(Impact::LevelEvent { event: sound, pos, data: 0 });
    }
}
