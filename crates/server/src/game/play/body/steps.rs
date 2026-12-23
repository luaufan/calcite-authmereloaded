use std::sync::LazyLock;

use calcite_data::{BlockState, GameEvent};

use super::physique::Physique;
use super::{Body, Motion, Place, Y};

const MOVE_DIST_SCALE: f32 = 0.6;
const STEP_VOLUME: f32 = 0.15;
const MUFFLED_VOLUME: f32 = 0.05;
const MUFFLED_PITCH: f32 = 0.8;
const FIRST_STEP: f32 = 1.0;
const FIRST_FLAP: f32 = 1.0;
const SWIM_HORIZONTAL: f64 = 0.2_f32 as f64;
const SWIM_VOLUME: f32 = 0.35;
const STEP: &str = "minecraft:step";
const SWIM: &str = "minecraft:swim";
const FLAP: &str = "minecraft:flap";
const CHIME_DECAY: f64 = 0.997;
const CHIME_GAIN: f32 = 0.07;
const CHIME_REST: i32 = 20;
const CHIME_PITCH: f32 = 0.5;
const CHIME_VOLUME: f32 = 0.1;
const CHIME_SPREAD: f32 = 1.2;
static CHIME: LazyLock<u32> = LazyLock::new(|| {
    calcite_data::registry("minecraft:sound_event")
        .and_then(|events| events.id_of("minecraft:block.amethyst_block.chime"))
        .expect("vanilla has the amethyst chime") as u32
});

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Emission {
    None,
    Events,
    All,
}

impl Emission {
    fn anything(self) -> bool {
        self != Emission::None
    }

    fn sounds(self) -> bool {
        self == Emission::All
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum StepSound {
    Block,
    Player,
    Fixed { sound: calcite_data::SoundEvent, volume: f32, pitch: f32 },
    Deferred,
    Silent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footstep {
    pub sound: calcite_data::SoundEvent,
    pub volume: f32,
    pub pitch: f32,
    pub position: [f64; 3],
}

#[derive(Clone, Copy, PartialEq)]
pub struct WingBeat {
    pub speed: f32,
    pub sound: Option<(u32, f32)>,
}

#[derive(Clone, PartialEq)]
pub struct Stride {
    move_dist: f32,
    next_step: f32,
    fly_dist: f32,
    next_flap: f32,
    chime_intensity: f32,
    last_chime: i32,
}

impl Default for Stride {
    fn default() -> Stride {
        Stride {
            move_dist: 0.0,
            next_step: FIRST_STEP,
            fly_dist: 0.0,
            next_flap: FIRST_FLAP,
            chime_intensity: 0.0,
            last_chime: 0,
        }
    }
}

impl Body {
    pub(super) fn emit_steps(
        &mut self,
        place: &Place,
        physique: &Physique,
        movement: [f64; 3],
        effect: ([i32; 3], BlockState),
    ) {
        let emission = physique.emission(self.on_ground);
        if !emission.anything() {
            return;
        }
        let scale = f64::from(MOVE_DIST_SCALE);
        let [x, y, z] = movement;
        let moved = ((x * x + y * y + z * z).sqrt() * scale) as f32;
        let horizontal = ((x * x + z * z).sqrt() * scale) as f32;
        let supporting_pos = self.on_pos();
        let supporting = place.block(supporting_pos);
        self.stride.move_dist += if supporting.is_climbable() {
            moved
        } else {
            horizontal
        };
        self.stride.fly_dist += moved;
        if supporting.is_air() {
            let flaps = match physique.wing_beat {
                Some(beat) => self.beat_wings(beat),
                None => physique.flapping && !self.on_ground,
            };
            if flaps {
                self.vibrate(FLAP, None);
            }
            return;
        }
        if self.stride.move_dist <= self.stride.next_step {
            return;
        }
        let (effect_pos, effect_state) = effect;
        let only_effect = supporting_pos == effect_pos;
        let mut produced = self.step_effects(
            place,
            physique,
            (effect_pos, effect_state),
            (emission.sounds(), only_effect),
            movement,
        );
        if !only_effect {
            produced |= self.step_effects(
                place,
                physique,
                (supporting_pos, supporting),
                (false, emission.anything()),
                movement,
            );
        }
        if produced {
            self.stride.next_step = physique.next_step(self.stride.move_dist);
        } else if physique.immersion.in_water {
            self.stride.next_step = physique.next_step(self.stride.move_dist);
            if emission.sounds() {
                self.swim_sound();
            }
            self.vibrate(SWIM, None);
        }
    }

    fn step_effects(
        &mut self,
        place: &Place,
        physique: &Physique,
        (pos, state): ([i32; 3], BlockState),
        (sound, vibrate): (bool, bool),
        movement: [f64; 3],
    ) -> bool {
        if state.is_air() {
            return false;
        }
        let stepping = (self.on_ground
            || state.is_climbable()
            || physique.crouching && movement[Y] == 0.0
            || physique.on_rails)
            && !physique.swimming;
        if !stepping {
            return false;
        }
        if sound {
            match physique.step_sound {
                StepSound::Block => self.block_step_sound(state),
                StepSound::Player => self.player_step_sound(place, physique, pos, state),
                StepSound::Fixed { sound, volume, pitch } => self.play_step(sound, volume, pitch),
                StepSound::Deferred => {
                    let above = place.block([pos[0], pos[1] + 1, pos[2]]);
                    self.motions.push(Motion::SteppedOn { state, above, position: self.position });
                }
                StepSound::Silent => {}
            }
            if state.has_crystal_sound() {
                self.motions.push(Motion::Chimed(self.position));
            }
        }
        if vibrate {
            self.vibrate(STEP, Some(state));
        }
        true
    }

    fn player_step_sound(&mut self, place: &Place, physique: &Physique, pos: [i32; 3], state: BlockState) {
        if physique.immersion.in_water {
            self.swim_sound();
            self.muffled_step(state);
            return;
        }
        let above = [pos[0], pos[1] + 1, pos[2]];
        let above_state = place.block(above);
        if !above_state.has_inside_step_sound() && !above_state.has_combination_step_sound() {
            self.block_step_sound(state);
        } else if above_state.has_combination_step_sound() {
            self.block_step_sound(above_state);
            self.muffled_step(state);
        } else {
            self.block_step_sound(above_state);
        }
    }

    fn muffled_step(&mut self, state: BlockState) {
        let muffled = state.sounds();
        if let Some(sound) = muffled.step_sound {
            self.play_step(sound, muffled.volume * MUFFLED_VOLUME, muffled.pitch * MUFFLED_PITCH);
        }
    }

    fn swim_sound(&mut self) {
        let volume = self.swim_volume();
        self.motions.push(Motion::Swam { volume, position: self.position });
    }

    fn swim_volume(&self) -> f32 {
        let [dx, dy, dz] = self.delta;
        let speed = (dx * dx * SWIM_HORIZONTAL + dy * dy + dz * dz * SWIM_HORIZONTAL).sqrt() as f32;
        (speed * SWIM_VOLUME).min(1.0)
    }

    fn block_step_sound(&mut self, state: BlockState) {
        let sounds = state.sounds();
        if let Some(sound) = sounds.step_sound {
            self.play_step(sound, sounds.volume * STEP_VOLUME, sounds.pitch);
        }
    }

    pub fn chime(&mut self, tick_count: i32, position: [f64; 3], draw: impl FnOnce() -> f32) -> Option<Footstep> {
        let stride = &mut self.stride;
        if tick_count < stride.last_chime + CHIME_REST {
            return None;
        }
        stride.chime_intensity *= calcite_math::pow(CHIME_DECAY, f64::from(tick_count - stride.last_chime)) as f32;
        stride.chime_intensity = (stride.chime_intensity + CHIME_GAIN).min(1.0);
        let pitch = CHIME_PITCH + stride.chime_intensity * draw() * CHIME_SPREAD;
        let volume = CHIME_VOLUME + stride.chime_intensity * CHIME_SPREAD;
        stride.last_chime = tick_count;
        Some(Footstep { sound: (*CHIME).into(), volume, pitch, position })
    }

    fn beat_wings(&mut self, beat: WingBeat) -> bool {
        if self.stride.fly_dist <= self.stride.next_flap {
            return false;
        }
        if let Some((sound, volume)) = beat.sound {
            self.play_step(sound, volume, 1.0);
        }
        self.stride.next_flap = self.stride.fly_dist + beat.speed / 2.0;
        true
    }

    fn vibrate(&mut self, event: &str, affected: Option<BlockState>) {
        self.motions.push(Motion::Vibrated { event: GameEvent::named(event), position: self.position, affected });
    }

    fn play_step(&mut self, sound: impl Into<calcite_data::SoundEvent>, volume: f32, pitch: f32) {
        self.motions.push(Motion::Stepped(Footstep {
            sound: sound.into(),
            volume,
            pitch,
            position: self.position,
        }));
    }
}
