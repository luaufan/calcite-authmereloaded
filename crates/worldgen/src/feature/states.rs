use calcite_math::JavaFloat;
use calcite_data::{BlockState, Direction};

use calcite_random::RandomSource;

use crate::feature::blocks::{axis_name, with};
use crate::feature::defs::{IntDef, ProviderDef, ProviderNoise, StateId};
use crate::feature::level::LevelReader;

impl ProviderDef {
    pub fn state<L: LevelReader + ?Sized>(&self, region: &mut L, random: &mut impl RandomSource, position: [i32; 3]) -> BlockState {
        match self {
            ProviderDef::RuleBased { .. } => {
                self.optional_state(region, random, position).unwrap_or_else(|| region.block(position))
            }
            _ => self
                .optional_state(region, random, position)
                .expect("only rule based providers can come up empty"),
        }
    }

    pub fn optional_state<L: LevelReader + ?Sized>(
        &self,
        region: &mut L,
        random: &mut impl RandomSource,
        position: [i32; 3],
    ) -> Option<BlockState> {
        match self {
            ProviderDef::Simple(state) => Some(state.get()),
            ProviderDef::CopyProperties(source) => Some(source.state(region, random, position).with_properties_of(region.block(position))),
            ProviderDef::RuleBased { fallback, rules } => {
                for (test, then) in rules.iter() {
                    if test.test(&*region, position)
                        && let Some(state) = then.optional_state(region, random, position)
                    {
                        return Some(state);
                    }
                }
                fallback.and_then(|fallback| fallback.optional_state(region, random, position))
            }
            ProviderDef::Weighted(list) => Some(list.pick(random).get()),
            ProviderDef::Rotated { state, direction } => {
                let direction = direction.unwrap_or_else(|| Direction::ALL[random.next_int_bounded(6) as usize]);
                Some(rotated(state.state(region, random, position), direction))
            }
            ProviderDef::RandomBlock(blocks) => {
                let blocks = blocks.members();
                if blocks.is_empty() {
                    return None;
                }
                Some(blocks[random.next_int_bounded(blocks.len() as i32) as usize].get().default_state())
            }
            ProviderDef::Noise { noise, scale, states } => Some(by_noise(states, noise_at(noise, position, f64::from(*scale)))),
            ProviderDef::DualNoise { noise, scale, states, variety, slow_noise, slow_scale } => {
                let slow = |at: [i32; 3]| {
                    let [x, y, z] = at.map(|value| f64::from(value as f32 * slow_scale));
                    slow_noise.stack().get(x, y, z)
                };
                let factor = (f64::from(slow(position)) + 1.0) / 2.0;
                let (min, max) = (f64::from(variety[0]), f64::from(variety[1] + 1));
                let count = if factor < 0.0 {
                    min
                } else if factor > 1.0 {
                    max
                } else {
                    min + factor * (max - min)
                } as i32;
                let possible: Vec<StateId> = (0..count)
                    .map(|index| {
                        let [x, y, z] = position;
                        let value = slow([x + index * 54545, y, z + index * 34234]);
                        states[state_index(states.len(), value)]
                    })
                    .collect();
                Some(by_noise(&possible, noise_at(noise, position, f64::from(*scale))))
            }
            ProviderDef::NoiseThreshold { noise, scale, threshold, high_chance, default, low, high } => {
                let value = noise_at(noise, position, f64::from(*scale));
                Some(if f64::from(value) < f64::from(*threshold) {
                    low[random.next_int_bounded(low.len() as i32) as usize].get()
                } else if random.next_float() < *high_chance {
                    high[random.next_int_bounded(high.len() as i32) as usize].get()
                } else {
                    default.get()
                })
            }
            ProviderDef::RandomizedInt { source, property, values } => {
                let state = source.state(region, random, position);
                Some(randomized(region, state, (property, values), random))
            }
        }
    }
}

fn randomized<L: LevelReader + ?Sized>(region: &mut L, state: BlockState, (name, values): (&str, &IntDef), random: &mut impl RandomSource) -> BlockState {
    let Some(property) = state.block().property(name) else {
        return state;
    };
    if !property.values().iter().all(|value| value.parse::<i32>().is_ok()) {
        return state;
    }
    let supported = |value: i32| property.values().iter().any(|known| *known == value.to_string());
    if let Some(unsupported) = (values.min_inclusive()..=values.max_inclusive()).find(|&value| !supported(value)) {
        let range = values.java_text();
        region.log_error(format!("Tried to randomize int for property {name} that does not support value {unsupported} in randomized range {range}"));
        return state;
    }
    let value = values.sample(random).to_string();
    let index = property
        .values()
        .iter()
        .position(|known| *known == value)
        .unwrap_or_else(|| panic!("{} can't set {name} to {value}", state.block().name()));
    state.with(property, index).expect("the block has the property")
}

fn rotated(state: BlockState, direction: Direction) -> BlockState {
    let values = |name: &str| state.block().property(name).map_or(0, |property| property.values().len());
    let mut state = state;
    if values("axis") == 3 {
        state = with(state, "axis", axis_name(direction));
    }
    if values("facing") == 6 || values("facing") == 4 && direction.is_horizontal() {
        state = with(state, "facing", direction.name());
    }
    state
}

fn noise_at(noise: &'static ProviderNoise, [x, y, z]: [i32; 3], scale: f64) -> f32 {
    noise.stack().get(f64::from(x) * scale, f64::from(y) * scale, f64::from(z) * scale)
}

fn state_index(count: usize, value: f32) -> usize {
    let placement = ((1.0 + value) / 2.0).java_clamp(0.0, 0.9999);
    (placement * count as f32) as usize
}

fn by_noise(states: &[StateId], value: f32) -> BlockState {
    states[state_index(states.len(), value)].get()
}
