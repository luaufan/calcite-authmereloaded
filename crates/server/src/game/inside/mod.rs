mod blocks;
mod census;
mod collector;
mod outcomes;

pub use blocks::living_cracks_brittle_ice;
use calcite_data::{BlockState, FluidType};
use calcite_data::damage_type_ids::{IN_FIRE, LAVA};
use calcite_data::game_rule_ids::PLAYERS_NETHER_PORTAL_DEFAULT_DELAY;
use calcite_physics::CollisionContext;

use self::collector::{Action, Collector, Deferred, InsideEffect};
use crate::game::freezing::frozen_for;
use crate::game::play::{DamageSource, EffectInstance};
use crate::game::play::body::{Body, Footstep, Place};
use crate::physics::{Intersection, Movement, Walker};
use crate::world::World;
use crate::world::portal_kind::resets_player_fall;
use crate::world::game_events::Source;

const LEGACY_OFFSET: f32 = 0.2;
const FIRE_IGNITE_TICKS: i32 = 160;
const LAVA_IGNITE_TICKS: i32 = 300;
const BLOCK_FREEZE_TICKS: i32 = 1;
const LAVA_DAMAGE: f32 = 4.0;
const BURN_VOLUME: f32 = 0.4;
const BURN_PITCH: f32 = 2.0;
const BURN_SPREAD: f32 = 0.4;
const EXTINGUISH_VOLUME: f32 = 0.7;
const EXTINGUISH_PITCH: f32 = 1.6;
const EXTINGUISH_SPREAD: f32 = 0.4;
const EXTINGUISH_COOLDOWN: i32 = 20;
const BURN_SOUND: &str = "minecraft:entity.generic.burn";
const EXTINGUISH_SOUND: &str = "minecraft:entity.generic.extinguish_fire";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Sound(Footstep, i32),
    DestroyBlock([i32; 3]),
    TrampleCrop([i32; 3]),
    BreakBlock([i32; 3]),
    TiltDripleaf([i32; 3], BlockState),
    DrainCauldron([i32; 3], BlockState),
    SnowParticle([f64; 3]),
    BubbleParticles([i32; 3]),
    HoneySlide([f64; 3], i32, bool),
    EnteredBlock(BlockState),
    SlidDown(BlockState),
    Portal([i32; 3], BlockState, [i32; 3]),
    Pressed([i32; 3], BlockState, Source),
    Shriek([i32; 3], Source),
    LightOre([i32; 3]),
    CrackIce([i32; 3]),
    StampEgg([i32; 3]),
    SensorStep([i32; 3], [f64; 3], Source),
    Splash([f64; 3]),
    Hopper([i32; 3]),
}

pub trait Insider {
    fn kind(&self) -> usize;
    fn living(&self) -> bool;
    fn player(&self) -> bool;
    fn reports_entered(&self, _state: calcite_data::BlockState) -> bool {
        self.player()
    }
    fn alive(&self) -> bool;
    fn body(&self) -> &Body;
    fn body_mut(&mut self) -> &mut Body;
    fn width(&self) -> f32;
    fn old_position(&self) -> [f64; 3];
    fn known_movement(&self) -> [f64; 3];
    fn fire_ticks(&self) -> i32;
    fn set_fire_ticks(&mut self, ticks: i32);
    fn burning_time(&self) -> f64 {
        1.0
    }
    fn fire_immune(&self) -> bool;
    fn on_fire(&self) -> bool;
    fn fire_immune_ticks(&self) -> i32;
    fn ticks_frozen(&self) -> i32;
    fn set_ticks_frozen(&mut self, ticks: i32);
    fn can_freeze(&self) -> bool;
    fn set_in_powder_snow(&mut self);
    fn hurt(&mut self, source: &DamageSource, amount: f32) -> bool;
    fn invulnerable_to(&self, source: &DamageSource) -> bool;
    fn add_effect(&mut self, effect: EffectInstance);
    fn silent(&self) -> bool;
    fn extinguish_cooldown(&self) -> i32;
    fn set_extinguish_cooldown(&mut self, ticks: i32);

    fn plays_sounds_silently(&self) -> bool {
        self.silent()
    }
    fn sound_source(&self) -> i32;
    fn next_float(&mut self) -> f32;
    fn stepping_carefully(&self) -> bool;
    fn lava_hurt_sound(&self) -> bool;
    fn outcome(&mut self, outcome: Outcome);
    fn vibration_source(&self) -> Source;

    fn spawn_protected(&self, _pos: [i32; 3]) -> bool {
        false
    }

    fn client_authoritative(&self) -> bool {
        false
    }

    fn weaving(&self) -> bool {
        false
    }

    fn loose_item(&self) -> bool {
        false
    }

    fn boat(&self) -> bool {
        false
    }

    fn held_by_webs(&self) -> bool {
        true
    }

    fn held_by_powder_snow(&self) -> bool {
        true
    }

    fn ignores_block_triggers(&self) -> bool {
        false
    }

    fn simulates_movement(&self) -> bool {
        true
    }

    fn ignores_bubble_columns(&self) -> bool {
        false
    }

    fn pushes_projectile(&mut self, _above: bool, _drag_down: bool) -> bool {
        false
    }

    fn above_bubble_column(&mut self, _drag_down: bool) -> Option<bool> {
        None
    }

    fn held_by_blocks(&self) -> bool {
        true
    }

    fn make_stuck(&mut self, multiplier: [f64; 3]) {
        if !self.held_by_blocks() {
            return;
        }
        let body = self.body_mut();
        body.reset_fall();
        body.stuck = multiplier;
    }

    fn fire_ignite_bonus(&mut self) -> i32 {
        0
    }

    fn may_interact(&self, _pos: [i32; 3]) -> bool {
        true
    }

    fn poison_bee(&mut self) {}

    fn visited_fluid(&mut self, kind: FluidType);

    fn accumulate_fall(&mut self, _movement_y: f64, _pos: [i32; 3]) {}
}

pub struct Surroundings<'a> {
    pub world: &'a World,
    pub level: usize,
    pub place: Place<'a>,
    pub context: &'a CollisionContext,
    pub mob_griefing: bool,
    pub peaceful: bool,
}

pub struct Survey {
    effect_pos: [i32; 3],
    effect_state: BlockState,
    intersections: Vec<Intersection>,
    fall: Option<f64>,
}

pub fn survey(body: &Body, around: &Surroundings, movements: &[Movement], every_block: bool, accumulate: bool) -> Survey {
    let effect_pos = body.on_pos_below(&around.place, LEGACY_OFFSET);
    let effect_state = around.world.block_state(around.level, effect_pos);
    let fall = accumulate.then(|| movements.iter().fold(0.0, |y, movement| y + (movement.to[1] - movement.from[1])));
    let walker = Walker { world: around.world, level: around.level, size: around.place.size, context: around.context };
    let intersections = match walker.quiet_chunk(movements) {
        Some(chunk) if !every_block => {
            around.world.levels[around.level].touch_chunk(chunk);
            Vec::new()
        }
        _ => walker.intersections(movements),
    };
    Survey { effect_pos, effect_state, intersections, fall }
}

pub fn apply_block_effects(insider: &mut impl Insider, around: &Surroundings, survey: Survey) {
    if insider.body().on_ground {
        blocks::step_on(insider, around, survey.effect_pos, survey.effect_state);
    }
    let was_on_fire = insider.on_fire();
    let was_freezing = insider.ticks_frozen() > 0;
    let previous_fire = insider.fire_ticks();
    let mut collector = Collector::default();
    for intersection in survey.intersections {
        if !insider.alive() {
            break;
        }
        inside(insider, around, &intersection, &mut collector);
    }
    for action in collector.finish() {
        if !insider.alive() {
            break;
        }
        apply(insider, around, action);
    }
    if let Some(movement_y) = survey.fall {
        insider.accumulate_fall(movement_y, survey.effect_pos);
    }
    if in_rain(insider.body(), around) {
        clear_fire(insider);
    }
    if was_on_fire && !insider.on_fire() || was_freezing && insider.ticks_frozen() <= 0 {
        extinguish_sound(insider);
    }
    let ignited = insider.fire_ticks() > previous_fire;
    if !insider.on_fire() && !ignited {
        let ticks = -insider.fire_immune_ticks();
        insider.set_fire_ticks(ticks);
    }
}

pub fn inside_block(insider: &mut impl Insider, around: &Surroundings, at: &Intersection) {
    blocks::entity_inside(insider, around, at, &mut Collector::default());
}

fn inside(insider: &mut impl Insider, around: &Surroundings, at: &Intersection, collector: &mut Collector) {
    if at.block {
        collector.advance_step(at.step);
        blocks::entity_inside(insider, around, at, collector);
        if insider.reports_entered(at.state) {
            insider.outcome(Outcome::EnteredBlock(at.state));
        }
        if at.centered {
            insider.body_mut().reset_fall();
        }
        if insider.player() && resets_player_fall(at.state, around.world.rules.int(PLAYERS_NETHER_PORTAL_DEFAULT_DELAY) == 0) {
            insider.body_mut().reset_fall();
        }
    }
    if at.fluid {
        collector.advance_step(at.step);
        let fluid = calcite_physics::FluidState::of(at.state);
        insider.visited_fluid(at.state.fluid_state().kind());
        if fluid.is_lava() {
            collector.apply(InsideEffect::ClearFreeze);
            collector.apply(InsideEffect::LavaIgnite);
            collector.run_after(InsideEffect::LavaIgnite, Deferred::LavaHurt);
        } else if fluid.is_water() {
            collector.apply(InsideEffect::Extinguish);
        }
    }
}

fn apply(insider: &mut impl Insider, around: &Surroundings, action: Action) {
    match action {
        Action::Effect(InsideEffect::Freeze) => {
            insider.set_in_powder_snow();
            if insider.can_freeze() {
                insider.set_ticks_frozen(frozen_for(insider.ticks_frozen(), BLOCK_FREEZE_TICKS));
            }
        }
        Action::Effect(InsideEffect::ClearFreeze) => insider.set_ticks_frozen(0),
        Action::Effect(InsideEffect::FireIgnite) => fire_ignite(insider),
        Action::Effect(InsideEffect::LavaIgnite) => {
            if !insider.fire_immune() {
                ignite_for_ticks(insider, LAVA_IGNITE_TICKS);
            }
        }
        Action::Effect(InsideEffect::Extinguish) => clear_fire(insider),
        Action::Deferred(Deferred::FireHurt(damage)) => {
            insider.hurt(&DamageSource::of(IN_FIRE.get()), damage);
        }
        Action::Deferred(Deferred::LavaHurt) => lava_hurt(insider),
        Action::Deferred(Deferred::DestroyPowderSnow(pos)) => {
            if insider.on_fire() && (around.mob_griefing || insider.player()) && insider.may_interact(pos) {
                insider.outcome(Outcome::DestroyBlock(pos));
            }
        }
        Action::Deferred(Deferred::DrainCauldron(pos, state)) => {
            if insider.on_fire() && insider.may_interact(pos) {
                insider.outcome(Outcome::DrainCauldron(pos, state));
            }
        }
    }
}

fn fire_ignite(insider: &mut impl Insider) {
    if insider.fire_immune() {
        return;
    }
    let ticks = insider.fire_ticks();
    if ticks < 0 {
        insider.set_fire_ticks(ticks + 1);
    } else if insider.player() {
        let bonus = insider.fire_ignite_bonus();
        insider.set_fire_ticks(ticks + bonus);
    }
    if insider.fire_ticks() >= 0 {
        ignite_for_ticks(insider, FIRE_IGNITE_TICKS);
    }
}

fn ignite_for_ticks(insider: &mut impl Insider, ticks: i32) {
    let ticks = if insider.living() {
        calcite_java::mth::ceil_double(f64::from(ticks) * insider.burning_time())
    } else {
        ticks
    };
    if insider.fire_ticks() < ticks {
        insider.set_fire_ticks(ticks);
    }
    insider.set_ticks_frozen(0);
}

pub fn extinguish_fire(insider: &mut impl Insider) {
    if insider.on_fire() {
        extinguish_sound(insider);
    }
    clear_fire(insider);
}

fn clear_fire(insider: &mut impl Insider) {
    let ticks = insider.fire_ticks().min(0);
    insider.set_fire_ticks(ticks);
}

fn lava_hurt(insider: &mut impl Insider) {
    if insider.fire_immune() {
        return;
    }
    if insider.hurt(&DamageSource::of(LAVA.get()), LAVA_DAMAGE) && insider.lava_hurt_sound() && !insider.silent() {
        let pitch = BURN_PITCH + insider.next_float() * BURN_SPREAD;
        let sound = Footstep {
            sound: crate::game::sounds::sound_id(BURN_SOUND).into(),
            volume: BURN_VOLUME,
            pitch,
            position: insider.body().position,
        };
        let source = insider.sound_source();
        insider.outcome(Outcome::Sound(sound, source));
    }
}

fn extinguish_sound(insider: &mut impl Insider) {
    if insider.extinguish_cooldown() > 0 {
        return;
    }
    insider.set_extinguish_cooldown(EXTINGUISH_COOLDOWN);
    if insider.silent() {
        return;
    }
    let pitch = EXTINGUISH_PITCH + (insider.next_float() - insider.next_float()) * EXTINGUISH_SPREAD;
    let sound = Footstep {
        sound: crate::game::sounds::sound_id(EXTINGUISH_SOUND).into(),
        volume: EXTINGUISH_VOLUME,
        pitch,
        position: insider.body().position,
    };
    let source = insider.sound_source();
    insider.outcome(Outcome::Sound(sound, source));
}

pub fn in_rain(body: &Body, around: &Surroundings) -> bool {
    let pos = body.block_position();
    let level = &around.world.levels[around.level];
    let top = (body.position[1] + f64::from(around.place.size.height)).floor() as i32;
    level.is_raining_at(pos) || level.is_raining_at([pos[0], top, pos[2]])
}
