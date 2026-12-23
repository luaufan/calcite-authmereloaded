use calcite_data::effect_ids::{DOLPHINS_GRACE, JUMP_BOOST, LEVITATION, SLOW_FALLING};

use super::collider::Collider;
use super::steps::Emission;
pub use super::steps::StepSound;
use crate::game::play::attributes::Attributes;
use crate::game::play::effects::Effects;
use crate::game::play::entity_data::EntityData;
use crate::game::play::pose::Pose;

const MOVEMENT_OFFSET: f32 = 0.500_001;
const WATER_SLOW_DOWN: f32 = 0.8;
const JUMP_BOOST_PER_LEVEL: f32 = 0.1;
const AIR_DRAG: f32 = 0.98;
const OMNIDIRECTIONAL_AIR_DRAG: f32 = 0.91;

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Immersion {
    pub in_water: bool,
    pub in_lava: bool,
    pub shallow_lava: bool,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Afflicted {
    pub levitation: Option<i32>,
    pub slow_falling: bool,
    pub dolphins_grace: bool,
    pub jump_boost: f32,
}

impl Afflicted {
    pub fn of(effects: &Effects) -> Afflicted {
        Afflicted {
            levitation: effects.amplifier(LEVITATION),
            slow_falling: effects.has(SLOW_FALLING),
            dolphins_grace: effects.has(DOLPHINS_GRACE),
            jump_boost: effects.amplifier(JUMP_BOOST).map_or(0.0, |amplifier| JUMP_BOOST_PER_LEVEL * (amplifier as f32 + 1.0)),
        }
    }
}

pub struct Bearing {
    pub flying: bool,
    pub spectator: bool,
    pub swimming: bool,
    pub fall_flying: bool,
}

impl Bearing {
    pub fn grip(&self) -> Grip {
        Grip { climbing: None, flying: self.flying, spectator: self.spectator, fall_flying: self.fall_flying }
    }
}

#[derive(Clone, Copy)]
pub struct Grip {
    pub(super) climbing: Option<bool>,
    pub(super) flying: bool,
    pub(super) spectator: bool,
    pub(super) fall_flying: bool,
}

impl Grip {
    pub fn living(climbing: Option<bool>) -> Grip {
        Grip { climbing, flying: false, spectator: false, fall_flying: false }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum EmissionRule {
    Fixed(Emission),
    Player,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FallRule {
    Landing,
    Ignored,
    Reset,
    Boat { passenger: bool },
}

#[derive(Clone, Copy, PartialEq)]
pub struct Physique {
    pub(super) fall: FallRule,
    pub(super) max_up_step: f32,
    pub(super) gravity: f64,
    pub(super) friction_modifier: f32,
    pub(super) air_drag_modifier: f32,
    pub(super) air_drag: f32,
    pub(super) bounciness: f64,
    pub(super) living: bool,
    pub(super) simulates: bool,
    pub(super) movement_efficiency: f32,
    pub(super) jump_strength: f32,
    pub(super) speed: f32,
    pub(super) water_efficiency: f32,
    pub(super) water_slow_down: f32,
    pub(super) flying: bool,
    pub(super) spectator: bool,
    pub(super) swimming: bool,
    pub(super) on_rails: bool,
    pub(super) fall_flying: bool,
    pub(super) jumping: bool,
    pub(super) controlled: bool,
    pub(super) ladder_grip: bool,
    pub(super) climbing: Option<bool>,
    pub(super) immersion: Immersion,
    pub(super) afflicted: Afflicted,
    pub(super) no_physics: bool,
    pub(super) shift_key_down: bool,
    pub(super) crouching: bool,
    pub(super) sprinting: bool,
    pub(super) authoritative: bool,
    pub(super) movement_offset: f32,
    pub(super) step_sound: StepSound,
    pub(super) collider: Option<Collider>,
    pub(super) was_in_powder_snow: bool,
    pub(super) flapping: bool,
    pub(super) wing_beat: Option<super::steps::WingBeat>,
    pub(super) discard_friction: bool,
    pub(super) stride: Option<f32>,
    pub(super) stands_on_lava: bool,
    pub(super) rail_bound: bool,
    emission: EmissionRule,
}

impl Physique {
    pub fn of(attributes: &Attributes, data: &EntityData, bearing: &Bearing, immersion: Immersion, afflicted: Afflicted) -> Physique {
        let gait = attributes.gait();
        Physique {
            fall: FallRule::Landing,
            max_up_step: gait.step_height,
            gravity: gait.gravity,
            friction_modifier: gait.friction_modifier,
            air_drag_modifier: gait.air_drag_modifier,
            air_drag: AIR_DRAG,
            bounciness: gait.bounciness,
            living: true,
            simulates: true,
            movement_efficiency: gait.movement_efficiency,
            jump_strength: gait.jump_strength,
            speed: gait.speed,
            water_efficiency: gait.water_efficiency,
            water_slow_down: WATER_SLOW_DOWN,
            flying: bearing.flying,
            spectator: bearing.spectator,
            swimming: bearing.swimming,
            on_rails: false,
            fall_flying: bearing.fall_flying,
            jumping: false,
            controlled: false,
            ladder_grip: data.shift_key_down(),
            climbing: None,
            immersion,
            afflicted,
            no_physics: bearing.spectator,
            shift_key_down: data.shift_key_down(),
            crouching: data.pose() == Pose::Crouching,
            sprinting: data.sprinting(),
            authoritative: false,
            movement_offset: MOVEMENT_OFFSET,
            step_sound: StepSound::Player,
            collider: None,
            was_in_powder_snow: false,
            flapping: false,
            wing_beat: None,
            discard_friction: false,
            stride: None,
            stands_on_lava: false,
            rail_bound: false,
            emission: EmissionRule::Player,
        }
    }

    pub fn living(attributes: &Attributes, gravity: f64, step_sound: StepSound) -> Physique {
        let gait = attributes.gait();
        Physique {
            fall: FallRule::Landing,
            max_up_step: gait.step_height,
            gravity,
            friction_modifier: gait.friction_modifier,
            air_drag_modifier: gait.air_drag_modifier,
            air_drag: AIR_DRAG,
            bounciness: gait.bounciness,
            living: true,
            simulates: true,
            movement_efficiency: gait.movement_efficiency,
            jump_strength: gait.jump_strength,
            speed: gait.speed,
            water_efficiency: gait.water_efficiency,
            water_slow_down: WATER_SLOW_DOWN,
            flying: false,
            spectator: false,
            swimming: false,
            on_rails: false,
            fall_flying: false,
            jumping: false,
            controlled: false,
            ladder_grip: false,
            climbing: None,
            immersion: Immersion::default(),
            afflicted: Afflicted::default(),
            no_physics: false,
            shift_key_down: false,
            crouching: false,
            sprinting: false,
            authoritative: true,
            movement_offset: MOVEMENT_OFFSET,
            step_sound,
            collider: None,
            was_in_powder_snow: false,
            flapping: false,
            wing_beat: None,
            discard_friction: false,
            stride: None,
            stands_on_lava: false,
            rail_bound: false,
            emission: EmissionRule::Fixed(Emission::All),
        }
    }

    pub fn immersed(self, immersion: Immersion, afflicted: Afflicted) -> Physique {
        Physique { immersion, afflicted, ..self }
    }

    pub fn remote(self) -> Physique {
        Physique { authoritative: false, simulates: false, ..self }
    }

    pub fn inert(gravity: f64, no_physics: bool, movement_offset: f32) -> Physique {
        Physique {
            fall: FallRule::Landing,
            max_up_step: 0.0,
            gravity,
            friction_modifier: 1.0,
            air_drag_modifier: 1.0,
            air_drag: AIR_DRAG,
            bounciness: 0.0,
            living: false,
            simulates: true,
            movement_efficiency: 0.0,
            jump_strength: 0.0,
            speed: 0.0,
            water_efficiency: 0.0,
            water_slow_down: WATER_SLOW_DOWN,
            flying: false,
            spectator: false,
            swimming: false,
            on_rails: false,
            fall_flying: false,
            jumping: false,
            controlled: false,
            ladder_grip: false,
            climbing: None,
            immersion: Immersion::default(),
            afflicted: Afflicted::default(),
            no_physics,
            shift_key_down: false,
            crouching: false,
            sprinting: false,
            authoritative: true,
            movement_offset,
            step_sound: StepSound::Block,
            collider: None,
            was_in_powder_snow: false,
            flapping: false,
            wing_beat: None,
            discard_friction: false,
            stride: None,
            stands_on_lava: false,
            rail_bound: false,
            emission: EmissionRule::Fixed(Emission::None),
        }
    }

    pub fn flying(&self) -> bool {
        self.flying
    }

    pub fn fall_flying(&self) -> bool {
        self.fall_flying
    }

    pub fn levitating(&self) -> bool {
        self.afflicted.levitation.is_some()
    }

    pub fn stepless(self) -> Physique {
        Physique { max_up_step: 0.0, ..self }
    }

    pub fn dragged(self, air_drag: f32) -> Physique {
        Physique { air_drag, ..self }
    }

    pub fn omnidirectional(self) -> Physique {
        self.dragged(OMNIDIRECTIONAL_AIR_DRAG)
    }

    pub fn ignoring_falls(self) -> Physique {
        Physique { fall: FallRule::Ignored, ..self }
    }

    pub fn resetting_falls(self) -> Physique {
        Physique { fall: FallRule::Reset, ..self }
    }

    pub fn discarding_friction(self, discard_friction: bool) -> Physique {
        Physique { discard_friction, ..self }
    }

    pub fn standing_on_lava(self) -> Physique {
        Physique { stands_on_lava: true, ..self }
    }

    pub fn rail_bound(self) -> Physique {
        Physique { rail_bound: true, ..self }
    }

    pub fn slowed_in_water(self, water_slow_down: f32) -> Physique {
        Physique { water_slow_down, ..self }
    }

    pub fn passing_through(self, no_physics: bool) -> Physique {
        Physique { no_physics, ..self }
    }

    pub fn flapping(self, flapping: bool) -> Physique {
        Physique { flapping, ..self }
    }

    pub fn beating(self, wing_beat: super::steps::WingBeat) -> Physique {
        Physique { wing_beat: Some(wing_beat), ..self }
    }

    pub fn crouched(self, crouching: bool) -> Physique {
        Physique { crouching, ..self }
    }

    pub fn sprinting_by_flag(self, sprinting: bool) -> Physique {
        Physique { sprinting, ..self }
    }

    pub fn striding(self, stride: Option<f32>) -> Physique {
        Physique { stride, ..self }
    }

    pub(super) fn next_step(&self, move_dist: f32) -> f32 {
        match self.stride {
            Some(stride) => move_dist + stride,
            None => (move_dist as i32 + 1) as f32,
        }
    }

    pub fn falling_like_boat(self, passenger: bool) -> Physique {
        Physique { fall: FallRule::Boat { passenger }, ..self }
    }

    pub fn grip(&self) -> Grip {
        Grip { climbing: self.climbing, flying: self.flying, spectator: self.spectator, fall_flying: self.fall_flying }
    }

    pub fn colliding(self, collider: Collider) -> Physique {
        Physique { collider: Some(collider), ..self }
    }

    pub fn gliding_by_flag(self, fall_flying: bool) -> Physique {
        Physique { fall_flying, ..self }
    }

    pub fn jumping_by_flag(self, jumping: bool) -> Physique {
        Physique { jumping, ..self }
    }

    pub fn after_powder_snow(self, was_in_powder_snow: bool) -> Physique {
        Physique { was_in_powder_snow, ..self }
    }

    pub fn climbing_by_rule(self, climbing: Option<bool>) -> Physique {
        Physique { climbing, ..self }
    }

    pub fn swimming_by_flag(self, swimming: bool) -> Physique {
        Physique { swimming, ..self }
    }

    pub fn controlled_by_passenger(self, controlled: bool) -> Physique {
        Physique { controlled, ..self }
    }

    pub fn railed(self, on_rails: bool) -> Physique {
        Physique { on_rails, ..self }
    }

    pub fn emitting_nothing(self) -> Physique {
        Physique {
            emission: EmissionRule::Fixed(Emission::None),
            ..self
        }
    }

    pub fn emitting_all(self) -> Physique {
        Physique {
            emission: EmissionRule::Fixed(Emission::All),
            ..self
        }
    }

    pub fn emitting_events(self) -> Physique {
        Physique {
            emission: EmissionRule::Fixed(Emission::Events),
            ..self
        }
    }

    pub(super) fn emission(&self, on_ground: bool) -> Emission {
        match self.emission {
            EmissionRule::Fixed(emission) => emission,
            EmissionRule::Player if self.flying || on_ground && self.shift_key_down => {
                Emission::None
            }
            EmissionRule::Player => Emission::All,
        }
    }
}
