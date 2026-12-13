use std::sync::LazyLock;

use calcite_data::damage_type_ids::{CACTUS, CAMPFIRE, HOT_FLOOR, SWEET_BERRY_BUSH, WITHER};
use calcite_data::effect_ids::WITHER as WITHER_EFFECT;
use calcite_data::{Block, BlockState, InsideRule, StepRule, entity_type_id};
use calcite_physics::{CollisionContext, FluidState, collision_shape};

use super::collector::{Collector, Deferred, InsideEffect};
use super::{Insider, Outcome, Surroundings};
use crate::game::entities::mob::attracts_bees;
use crate::game::entities::mob::in_entity_tag;
use crate::game::play::{DamageSource, EffectInstance};
use crate::game::play::body::Body;
use crate::physics::Intersection;
use crate::world::interaction::{is_true, value};

const LIT: &str = "lit";
const DOES_NOT_BREAK_BRITTLE_ICE: &str = "minecraft:does_not_break_brittle_ice";
const AGE: &str = "age";
const DRAG: &str = "drag";
const WEB_SLOWDOWN: [f64; 3] = [0.25, 0.05f32 as f64, 0.25];
const WOVEN_WEB_SLOWDOWN: [f64; 3] = [0.5, 0.25, 0.5];
const BUSH_SLOWDOWN: [f64; 3] = [0.8f32 as f64, 0.75, 0.8f32 as f64];
const SNOW_SLOWDOWN: [f64; 3] = [0.9f32 as f64, 1.5, 0.9f32 as f64];
const BUSH_MOVEMENT: f32 = 0.003;
const PLANT_DAMAGE: f32 = 1.0;
const HOT_FLOOR_DAMAGE: f32 = 1.0;
const WITHER_TICKS: i32 = 40;
const SLIME_STILL: f64 = 0.1;
const SLIME_BASE: f64 = 0.4;
const SLIME_SCALE: f64 = 0.2;
const HONEY_AWARD_INTERVAL: i64 = 20;
const HONEY_TOP: f64 = 0.9375;
const HONEY_MARGIN: f64 = 1.0e-7;
const HONEY_OVERLAP: f64 = 0.4375;
const HONEY_GRAVITY: f64 = 0.08;
const HONEY_DRAG: f32 = 0.98;
const HONEY_SLIDE: f64 = -0.05;
const HONEY_FAST: f64 = -0.13;
const DRAG_DOWN_ABOVE: f64 = -0.9;
const DRAG_DOWN_INSIDE: f64 = -0.3;
const DRAG_STEP: f64 = 0.03;
const PUSH_UP_ABOVE: f64 = 1.8;
const PUSH_UP_ABOVE_STEP: f64 = 0.1;
const PUSH_UP_INSIDE: f64 = 0.7;
const PUSH_UP_INSIDE_STEP: f64 = 0.06;
const DRIPLEAF_TILT_HEIGHT: f32 = 0.6875;

struct Known {
    powder_snow: Option<Block>,
    fox: Option<usize>,
    bee: Option<usize>,
    falling_block: Option<usize>,
    turtle: Option<usize>,
    bat: Option<usize>,
    warden: Option<usize>,
    ravager: Option<usize>,
}

static KNOWN: LazyLock<Known> = LazyLock::new(|| Known {
    powder_snow: Block::from_name("minecraft:powder_snow"),
    fox: entity_type_id("minecraft:fox"),
    bee: entity_type_id("minecraft:bee"),
    falling_block: entity_type_id("minecraft:falling_block"),
    turtle: entity_type_id("minecraft:turtle"),
    bat: entity_type_id("minecraft:bat"),
    warden: entity_type_id("minecraft:warden"),
    ravager: entity_type_id("minecraft:ravager"),
});

fn stamps_eggs(insider: &impl Insider, around: &Surroundings, pos: [i32; 3]) -> bool {
    let kind = Some(insider.kind());
    if kind == KNOWN.turtle || kind == KNOWN.bat {
        return false;
    }
    if insider.player() {
        return !insider.spawn_protected(pos);
    }
    insider.living() && around.mob_griefing
}

fn cracks_brittle_ice(insider: &impl Insider, around: &Surroundings, pos: [i32; 3]) -> bool {
    insider.living() && living_cracks_brittle_ice(insider.kind(), insider.player().then(|| insider.spawn_protected(pos)), around.mob_griefing)
}

pub fn living_cracks_brittle_ice(kind: usize, player_spawn_protected: Option<bool>, mob_griefing: bool) -> bool {
    if in_entity_tag(kind, DOES_NOT_BREAK_BRITTLE_ICE) {
        return false;
    }
    match player_spawn_protected {
        Some(protected) => !protected,
        None => mob_griefing,
    }
}

pub(super) fn step_on(insider: &mut impl Insider, around: &Surroundings, pos: [i32; 3], state: BlockState) {
    match state.block().step_rule() {
        StepRule::RedstoneOre if !insider.stepping_carefully() => insider.outcome(Outcome::LightOre(pos)),
        StepRule::TurtleEgg if !insider.stepping_carefully() && stamps_eggs(insider, around, pos) => insider.outcome(Outcome::StampEgg(pos)),
        StepRule::SculkSensor if Some(insider.kind()) != KNOWN.warden => {
            let source = insider.vibration_source();
            insider.outcome(Outcome::SensorStep(pos, insider.body().position, source));
        }
        StepRule::Shrieker => {
            let source = insider.vibration_source();
            insider.outcome(Outcome::Shriek(pos, source));
        }
        StepRule::BrittleIce if cracks_brittle_ice(insider, around, pos) => insider.outcome(Outcome::CrackIce(pos)),
        StepRule::Magma if !insider.stepping_carefully() && insider.living() => {
            insider.hurt(&DamageSource::of(HOT_FLOOR.get()), HOT_FLOOR_DAMAGE);
        }
        StepRule::Slime => {
            let delta = insider.body().delta;
            let still = delta[1].abs();
            if still < SLIME_STILL && !insider.stepping_carefully() {
                let scale = SLIME_BASE + still * SLIME_SCALE;
                let body = insider.body_mut();
                body.delta = [delta[0] * scale, delta[1] * 1.0, delta[2] * scale];
            }
        }
        _ => {}
    }
}

pub(super) fn entity_inside(insider: &mut impl Insider, around: &Surroundings, at: &Intersection, collector: &mut Collector) {
    let block = at.state.block();
    match block.inside_rule() {
        InsideRule::Fire => {
            collector.apply(InsideEffect::ClearFreeze);
            collector.apply(InsideEffect::FireIgnite);
            collector.run_after(InsideEffect::FireIgnite, Deferred::FireHurt(block.fire_damage()));
        }
        InsideRule::Web if insider.held_by_webs() => {
            let slowdown = if insider.weaving() { WOVEN_WEB_SLOWDOWN } else { WEB_SLOWDOWN };
            insider.make_stuck(slowdown);
        }
        InsideRule::SweetBerryBush => sweet_berry_bush(insider, at.state),
        InsideRule::PowderSnow => powder_snow(insider, around, at, collector),
        InsideRule::Honey => honey(insider, around, at),
        InsideRule::BubbleColumn if at.precise => bubble_column(insider, around, at),
        InsideRule::Cactus => {
            insider.hurt(&DamageSource::of(CACTUS.get()), PLANT_DAMAGE);
        }
        InsideRule::Campfire if is_true(at.state, LIT) && insider.living() => {
            insider.hurt(&DamageSource::of(CAMPFIRE.get()), block.fire_damage());
        }
        InsideRule::WitherRose if !around.peaceful && insider.living() && !insider.invulnerable_to(&DamageSource::of(WITHER.get())) => {
            insider.add_effect(EffectInstance::new(WITHER_EFFECT, WITHER_TICKS, 0, false, true));
        }
        InsideRule::Crop if Some(insider.kind()) == KNOWN.ravager && around.mob_griefing => insider.outcome(Outcome::TrampleCrop(at.pos)),
        InsideRule::Eyeblossom if !around.peaceful && Some(insider.kind()) == KNOWN.bee && attracts_bees(at.state) => insider.poison_bee(),
        InsideRule::LavaCauldron => {
            collector.apply(InsideEffect::ClearFreeze);
            collector.apply(InsideEffect::LavaIgnite);
            collector.run_after(InsideEffect::LavaIgnite, Deferred::LavaHurt);
        }
        InsideRule::LayeredCauldron => {
            collector.run_before(InsideEffect::Extinguish, Deferred::DrainCauldron(at.pos, at.state));
            collector.apply(InsideEffect::Extinguish);
        }
        InsideRule::Hopper if insider.loose_item() => insider.outcome(Outcome::Hopper(at.pos)),
        InsideRule::BigDripleaf if tilts(insider.body(), at.pos) => insider.outcome(Outcome::TiltDripleaf(at.pos, at.state)),
        InsideRule::LilyPad if insider.boat() => insider.outcome(Outcome::BreakBlock(at.pos)),
        InsideRule::Frogspawn if Some(insider.kind()) == KNOWN.falling_block => insider.outcome(Outcome::DestroyBlock(at.pos)),
        InsideRule::Tripwire if insider.ignores_block_triggers() => {}
        InsideRule::PressurePlate | InsideRule::Tripwire | InsideRule::DetectorRail | InsideRule::Button => {
            let source = insider.vibration_source();
            insider.outcome(Outcome::Pressed(at.pos, at.state, source));
        }
        InsideRule::EndPortal | InsideRule::NetherPortal | InsideRule::EndGateway => insider.outcome(Outcome::Portal(at.pos, at.state, at.cursor)),
        _ => {}
    }
}

fn tilts(body: &Body, pos: [i32; 3]) -> bool {
    body.on_ground && body.position[1] > f64::from(pos[1] as f32 + DRIPLEAF_TILT_HEIGHT)
}

fn sweet_berry_bush(insider: &mut impl Insider, state: BlockState) {
    let kind = Some(insider.kind());
    if !insider.living() || kind == KNOWN.fox || kind == KNOWN.bee {
        return;
    }
    insider.make_stuck(BUSH_SLOWDOWN);
    if value(state, AGE) == Some("0") {
        return;
    }
    let movement = if insider.client_authoritative() {
        insider.known_movement()
    } else {
        let (old, position) = (insider.old_position(), insider.body().position);
        [0, 1, 2].map(|axis| old[axis] - position[axis])
    };
    if movement[0] * movement[0] + movement[2] * movement[2] > 0.0
        && (movement[0].abs() >= f64::from(BUSH_MOVEMENT) || movement[2].abs() >= f64::from(BUSH_MOVEMENT))
    {
        insider.hurt(&DamageSource::of(SWEET_BERRY_BUSH.get()), PLANT_DAMAGE);
    }
}

fn powder_snow(insider: &mut impl Insider, around: &Surroundings, at: &Intersection, collector: &mut Collector) {
    let in_snow = around.world.block_state(around.level, insider.body().block_position()).block();
    if !insider.living() || Some(in_snow) == KNOWN.powder_snow {
        if insider.held_by_powder_snow() {
            insider.make_stuck(SNOW_SLOWDOWN);
        }
        let known = insider.known_movement();
        if known[0] != 0.0 || known[2] != 0.0 {
            let position = insider.body().position;
            insider.outcome(Outcome::SnowParticle([position[0], f64::from(at.pos[1] + 1), position[2]]));
        }
    }
    collector.run_before(InsideEffect::Extinguish, Deferred::DestroyPowderSnow(at.pos));
    collector.apply(InsideEffect::Freeze);
    collector.apply(InsideEffect::Extinguish);
}

fn honey(insider: &mut impl Insider, around: &Surroundings, at: &Intersection) {
    let pos = at.pos;
    let body = insider.body();
    if body.on_ground || body.position[1] > f64::from(pos[1]) + HONEY_TOP - HONEY_MARGIN || old_delta_y(body.delta[1]) >= -HONEY_GRAVITY {
        return;
    }
    let dx = (f64::from(pos[0]) + 0.5 - body.position[0]).abs();
    let dz = (f64::from(pos[2]) + 0.5 - body.position[2]).abs();
    let overlap = HONEY_OVERLAP + f64::from(insider.width() / 2.0);
    if dx + HONEY_MARGIN <= overlap && dz + HONEY_MARGIN <= overlap {
        return;
    }
    if around.world.levels[around.level].game_time() % HONEY_AWARD_INTERVAL == 0 {
        insider.outcome(Outcome::SlidDown(at.state));
    }
    let body = insider.body_mut();
    let delta = body.delta;
    let old = old_delta_y(delta[1]);
    body.delta = if old < HONEY_FAST {
        let reduction = HONEY_SLIDE / old;
        [delta[0] * reduction, new_delta_y(HONEY_SLIDE), delta[2] * reduction]
    } else {
        [delta[0], new_delta_y(HONEY_SLIDE), delta[2]]
    };
    body.reset_fall();
    let at = insider.body().position;
    let slide = Outcome::HoneySlide(at, insider.sound_source(), insider.plays_sounds_silently());
    insider.outcome(slide);
}

fn old_delta_y(delta: f64) -> f64 {
    delta / f64::from(HONEY_DRAG) + HONEY_GRAVITY
}

fn new_delta_y(delta: f64) -> f64 {
    (delta - HONEY_GRAVITY) * f64::from(HONEY_DRAG)
}

fn bubble_column(insider: &mut impl Insider, around: &Surroundings, at: &Intersection) {
    if insider.ignores_bubble_columns() {
        return;
    }
    let above = [at.pos[0], at.pos[1] + 1, at.pos[2]];
    let view = crate::physics::LevelView { world: around.world, level: around.level };
    let above_state = around.world.block_state(around.level, above);
    let nothing_above =
        collision_shape(above_state, &view, at.pos, &CollisionContext::empty()).is_empty() && FluidState::of(above_state).is_empty();
    let drag_down = is_true(at.state, DRAG);
    if insider.pushes_projectile(nothing_above, drag_down) {
        if nothing_above {
            insider.outcome(Outcome::BubbleParticles(at.pos));
        } else {
            insider.body_mut().reset_fall();
        }
        return;
    }
    let simulates = insider.simulates_movement();
    if nothing_above {
        if let Some(splashes) = insider.above_bubble_column(drag_down) {
            if splashes {
                let position = insider.body().position;
                insider.outcome(Outcome::Splash(position));
            }
            return;
        }
        let body = insider.body_mut();
        let y = body.delta[1];
        if simulates {
            body.delta[1] = if drag_down { DRAG_DOWN_ABOVE.max(y - DRAG_STEP) } else { PUSH_UP_ABOVE.min(y + PUSH_UP_ABOVE_STEP) };
        }
        insider.outcome(Outcome::BubbleParticles(at.pos));
    } else {
        let body = insider.body_mut();
        let y = body.delta[1];
        if simulates {
            body.delta[1] = if drag_down { DRAG_DOWN_INSIDE.max(y - DRAG_STEP) } else { PUSH_UP_INSIDE.min(y + PUSH_UP_INSIDE_STEP) };
        }
        body.reset_fall();
    }
}
