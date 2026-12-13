use calcite_math::JavaFloat;
use calcite_java::float_to_string;
use crate::RandomSource;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IntProvider {
    Constant(i32),
    Uniform { min: i32, max: i32 },
    BiasedToBottom { min: i32, max: i32 },
    VeryBiasedToBottom { min: i32, max: i32 },
    Clamped { source: &'static IntProvider, min: i32, max: i32 },
    ClampedNormal { mean: f32, deviation: f32, min: i32, max: i32 },
    Trapezoid { min: i32, max: i32, plateau: i32 },
    WeightedList { entries: &'static [(IntProvider, i32)], total: i32 },
}

const CLAMPED_CLASS: &str = "net.minecraft.util.valueproviders.ClampedInt";
const WEIGHTED_LIST_CLASS: &str = "net.minecraft.util.valueproviders.WeightedListInt";
const IDENTITY_SPREAD: u32 = 0x9E37_79B1;

pub fn pick_weighted<'a, T>(entries: &'a [(T, i32)], total: i32, random: &mut impl RandomSource) -> &'a T {
    let mut selection = random.next_int_bounded(total);
    for (value, weight) in entries {
        selection -= weight;
        if selection < 0 {
            return value;
        }
    }
    unreachable!("a selection below the total weight finds an entry")
}

impl IntProvider {
    pub fn java_text(&self) -> String {
        match *self {
            IntProvider::Constant(value) => value.to_string(),
            IntProvider::Uniform { min, max } | IntProvider::BiasedToBottom { min, max } | IntProvider::VeryBiasedToBottom { min, max } => format!("[{min}-{max}]"),
            IntProvider::ClampedNormal { mean, deviation, min, max } => {
                format!("normal({}, {}) in [{min}-{max}]", float_to_string(mean), float_to_string(deviation))
            }
            IntProvider::Trapezoid { min, max, plateau } => format!("trapezoid({plateau}) in [{min}-{max}]"),
            IntProvider::Clamped { .. } => self.object_text(CLAMPED_CLASS),
            IntProvider::WeightedList { .. } => self.object_text(WEIGHTED_LIST_CLASS),
        }
    }

    fn object_text(&self, class: &str) -> String {
        let identity = (std::ptr::from_ref(self) as usize as u32).wrapping_mul(IDENTITY_SPREAD) >> 1;
        format!("{class}@{identity:x}")
    }

    pub fn max_inclusive(&self) -> i32 {
        match *self {
            IntProvider::Constant(value) => value,
            IntProvider::Uniform { max, .. }
            | IntProvider::BiasedToBottom { max, .. }
            | IntProvider::VeryBiasedToBottom { max, .. }
            | IntProvider::ClampedNormal { max, .. }
            | IntProvider::Trapezoid { max, .. } => max,
            IntProvider::Clamped { source, max, .. } => max.min(source.max_inclusive()),
            IntProvider::WeightedList { entries, .. } => {
                entries.iter().map(|(value, _)| value.max_inclusive()).max().expect("a weighted list has entries")
            }
        }
    }

    pub fn min_inclusive(&self) -> i32 {
        match *self {
            IntProvider::Constant(value) => value,
            IntProvider::Uniform { min, .. }
            | IntProvider::BiasedToBottom { min, .. }
            | IntProvider::VeryBiasedToBottom { min, .. }
            | IntProvider::ClampedNormal { min, .. }
            | IntProvider::Trapezoid { min, .. } => min,
            IntProvider::Clamped { source, min, .. } => min.max(source.min_inclusive()),
            IntProvider::WeightedList { entries, .. } => {
                entries.iter().map(|(value, _)| value.min_inclusive()).min().expect("a weighted list has entries")
            }
        }
    }

    pub fn sample(&self, random: &mut impl RandomSource) -> i32 {
        match *self {
            IntProvider::Constant(value) => value,
            IntProvider::Uniform { min, max } => random.next_int_between_inclusive(min, max),
            IntProvider::BiasedToBottom { min, max } => {
                let bound = random.next_int_bounded(max - min + 1) + 1;
                min + random.next_int_bounded(bound)
            }
            IntProvider::VeryBiasedToBottom { min, max } => {
                let inner = random.next_int_bounded(max - min + 1) + 1;
                let bound = random.next_int_bounded(inner) + 1;
                min + random.next_int_bounded(bound)
            }
            IntProvider::Clamped { source, min, max } => source.sample(random).clamp(min, max),
            IntProvider::ClampedNormal { mean, deviation, min, max } => {
                (mean + random.next_gaussian() as f32 * deviation).java_clamp(min as f32, max as f32) as i32
            }
            IntProvider::Trapezoid { min, max, plateau } => {
                if plateau == 0 && max == -min {
                    return random.next_int_bounded(max + 1) - random.next_int_bounded(max + 1);
                }
                let range = max - min;
                if plateau == range {
                    return random.next_int_between_inclusive(min, max);
                }
                let plateau_start = (range - plateau) / 2;
                let plateau_end = range - plateau_start;
                min + random.next_int_between_inclusive(0, plateau_end) + random.next_int_between_inclusive(0, plateau_start)
            }
            IntProvider::WeightedList { entries, total } => pick_weighted(entries, total, random).sample(random),
        }
    }
}
