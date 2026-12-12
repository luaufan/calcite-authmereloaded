use calcite_ai::PlayerGlimpse;
use calcite_data::damage_type_ids::CRAMMING;

use super::hurt::{Place, hurt};
use crate::game::entities::entity::Entity;
use crate::game::entities::minecart;
use crate::game::entities::pushing::{Crowd, Shoves, crammed, shove, shoves};
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;

const CRAMMING_DAMAGE: f32 = 6.0;
const MINECART_REACH: f64 = 0.2;

pub fn push_entities(entity: &mut Entity, crowd: &Crowd, players: &[PlayerGlimpse], effects: &mut Vec<Effect>) {
    if super::armor_stand(entity).is_some() {
        push_minecarts(entity, crowd, effects);
        return;
    }
    if super::bat::is_bat(entity) {
        return;
    }
    let mut pushed = crowd.pushable_by(&crowd.pusher(entity), &entity.bounding_box());
    if pushed.is_empty() {
        return;
    }
    if crammed(&mut entity.random, &pushed, crowd.world) {
        hurt(entity, &DamageSource::of(CRAMMING.get()), CRAMMING_DAMAGE, &Place { world: crowd.world, level: crowd.level, store: Some(crowd.store) }, effects);
    }
    super::golem::target_pushed(entity, &pushed);
    if super::golem::holds_breath(entity) {
        let cubes = pushed.iter().filter(|other| crowd.store.get(other.id).is_some_and(super::hostile::is_cube));
        effects.extend(cubes.map(|other| Effect::CubeStrike(other.id)));
    }
    let around = super::hostile::WardenSurroundings { store: crowd.store, players, world: crowd.world, level: crowd.level, warden: entity.uuid };
    let touched: Vec<i32> = pushed.iter().map(|pushee| pushee.id).collect();
    super::hostile::warden_touched(entity, &around, &touched, effects);
    if super::fauna::is_parrot(entity) {
        pushed.retain(|other| !crowd.store.has_player(other.id));
    }
    let Shoves { on_targets, on_pusher: on_self } = shoves(&crowd.entity(entity), &pushed);
    effects.extend(on_targets.into_iter().map(|(target, impulse)| Effect::Pushed(target, impulse)));
    for other in &pushed {
        let hits = super::hostile::sulfur_contact_hits(entity);
        if !hits.is_empty() {
            effects.push(Effect::SulfurContact(other.id, hits));
        }
    }
    for impulse in on_self {
        entity.push(impulse);
    }
}

fn push_minecarts(entity: &mut Entity, crowd: &Crowd, effects: &mut Vec<Effect>) {
    let area = entity.bounding_box();
    let position = entity.body.position;
    let carts: Vec<i32> = crowd
        .store
        .search(&area)
        .into_iter()
        .filter(|id| *id != entity.id)
        .filter(|id| {
            crowd.store.get(*id).is_some_and(|cart| {
                let distance: f64 = (0..3).map(|axis| (cart.body.position[axis] - position[axis]).powi(2)).sum();
                minecart::state(cart).is_some_and(|state| state.rideable()) && cart.bounding_box().intersects(&area) && distance <= MINECART_REACH
            })
        })
        .collect();
    for id in carts {
        let Some(cart) = crowd.store.get(id) else {
            continue;
        };
        let [on_cart, on_stand] = shove(&crowd.entity(cart), &crowd.entity(entity));
        effects.extend(on_cart.map(|impulse| Effect::Pushed(id, impulse)));
        if let Some(impulse) = on_stand {
            entity.push(impulse);
        }
    }
}
