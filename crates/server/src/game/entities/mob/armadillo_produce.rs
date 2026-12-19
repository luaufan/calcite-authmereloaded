use calcite_items::ItemStack;
use calcite_loot::{EntityParams, loot_table};
use calcite_random::{LegacyRandom, RandomSource};

use super::armadillo::{SHED_TABLE, pick_next_scute_drop_time};
use super::armadillo_view::shell_mut;
use super::interact::{Held, Interacted, Interactor, Swing, held_is};
use super::voice::sound_id;
use super::MobKind;
use crate::game::entities::aftermath::roll_entity_loot;
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::game_event;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::NEUTRAL;
use crate::world::World;

pub const BRUSH_TABLE: &str = "minecraft:brush/armadillo";
const BRUSH: &str = "minecraft:brush";
const BRUSH_SOUND: &str = "minecraft:entity.armadillo.brush";
const BRUSH_WEAR: i32 = 16;
const ENTITY_INTERACT: &str = "minecraft:entity_interact";
const ENTITY_PLACE: &str = "minecraft:entity_place";
const SCUTE_DROP: &str = "minecraft:entity.armadillo.scute_drop";
const VOLUME: f32 = 1.0;
const PITCH: f32 = 1.0;
const PITCH_SPREAD: f32 = 0.2;

fn shed_drops(entity: &Entity, (world, level): (&World, usize), level_random: &mut LegacyRandom) -> Vec<ItemStack> {
    let Some(table) = loot_table(SHED_TABLE) else {
        return Vec::new();
    };
    let params = EntityParams { this: super::loot_facts(entity, &world.levels[level]), texts: entity.loot_texts.clone(), ..EntityParams::default() };
    crate::uncaught::uncaught(roll_entity_loot(world, level, &table, (entity.body.position, None, &params), level_random))
}

pub fn sheds_soon(entity: &Entity) -> bool {
    match &entity.behavior {
        Behavior::Mob(mob) => matches!(&mob.kind, MobKind::Armadillo(armadillo) if armadillo.shell.scute_time <= 1),
        _ => false,
    }
}

pub fn shed_if_due(entity: &mut Entity, place: (&World, usize), level_random: &mut LegacyRandom, effects: &mut Vec<Effect>) {
    if !shell_mut(entity).is_some_and(|shell| std::mem::take(&mut shell.shed_due)) {
        return;
    }
    let drops = shed_drops(entity, place, level_random);
    if !drops.is_empty() {
        let origin = entity.body.position;
        effects.extend(drops.into_iter().map(|stack| Effect::DropAt(stack, origin)));
        let pitch = (entity.random.next_float() - entity.random.next_float()) * PITCH_SPREAD + PITCH;
        if !entity.data.boolean(SILENT) {
            let step = Footstep { sound: sound_id(SCUTE_DROP).into(), volume: VOLUME, pitch, position: origin };
            effects.push(Effect::Sound(step, NEUTRAL));
        }
        effects.push(game_event(entity, ENTITY_PLACE));
    }
    let Entity { random, behavior, .. } = entity;
    if let Behavior::Mob(mob) = behavior
        && let MobKind::Armadillo(armadillo) = &mut mob.kind
    {
        armadillo.shell.scute_time = pick_next_scute_drop_time(random);
    }
}

pub fn interact(entity: &Entity, player: &Interactor) -> Option<Interacted> {
    let mob = super::state(entity)?;
    let MobKind::Armadillo(armadillo) = &mob.kind else {
        return None;
    };
    if held_is(player.held, BRUSH) && !mob.baby() {
        return Some(brush_off_scute(entity, player.held, Some(player.uuid)));
    }
    armadillo.shell.scared().then(Interacted::pass)
}

pub fn brush_by_dispenser(entity: &Entity, tool: &ItemStack, effects: &mut Vec<Effect>) -> bool {
    let Some(mob) = super::state(entity) else {
        return false;
    };
    if !matches!(mob.kind, MobKind::Armadillo(_)) || mob.baby() || entity.removed || super::hurt::dead_or_dying(entity) {
        return false;
    }
    effects.extend(brush_off_scute(entity, tool, None).effects);
    true
}

fn brush_off_scute(entity: &Entity, tool: &ItemStack, brusher: Option<u128>) -> Interacted {
    let mut effects = vec![Effect::Brushed(Box::new(tool.clone()), brusher)];
    if !entity.data.boolean(SILENT) {
        let brushed = Footstep { sound: sound_id(BRUSH_SOUND).into(), volume: VOLUME, pitch: PITCH, position: entity.body.position };
        effects.push(Effect::Sound(brushed, NEUTRAL));
    }
    effects.push(game_event(entity, ENTITY_INTERACT));
    Interacted { swing: Some(Swing::Predicted), held: Held::WornBy(BRUSH_WEAR), effects }
}
