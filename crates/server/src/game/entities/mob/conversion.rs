use calcite_data::entity_data_ids::LIVING_ENTITY_SLEEPING_POS_ID;
use calcite_items::{EquipmentSlot, ItemStack};

use super::living::{left_handed, no_ai, set_left_handed, set_no_ai};
use super::{MobKind, state};
use crate::game::entities::data::{CUSTOM_NAME, CUSTOM_NAME_VISIBLE, NO_GRAVITY, ON_FIRE_FLAG, SILENT};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::mob_sleep::sleeping_value;
use crate::game::entities::tick::Effect;
use crate::physics::Dimensions;

const BABY_AGE: i32 = -24000;

pub struct Conversion {
    pub kind: &'static str,
    pub keep: bool,
    pub after: Vec<Effect>,
    pub grown_from: Option<Dimensions>,
    pub finalized: bool,
}

pub struct Shearing {
    pub table: &'static str,
    pub tool: ItemStack,
    pub shorn: Shorn,
}

pub enum Shorn {
    Atop(f64),
    Dropped(f64),
    Lifted,
}

pub fn convert(from: &mut Entity, to: &mut Entity, keep: bool) -> Vec<Effect> {
    to.body.position = from.body.position;
    to.body.rotation = from.body.rotation;
    to.body.delta = from.body.delta;
    to.body.fall_distance = from.body.fall_distance;
    to.body.on_ground = from.body.on_ground;
    super::gliding::set_gliding(&mut to.data, super::gliding::fall_flying(from));
    if keep {
        keep_equipment(from, to);
    }
    if let Some(bed) = super::villager::sleeping_pos_of(&from.data) {
        to.data.set(LIVING_ENTITY_SLEEPING_POS_ID, sleeping_value(Some(bed)));
    }
    if let (Some(old), Behavior::Mob(new)) = (state(from), &mut to.behavior) {
        new.living.old_position = from.body.position;
        new.living.hurt_time = old.living.hurt_time;
        new.combat.player_memory = old.combat.player_memory;
        new.living.y_body_rot = old.living.y_body_rot;
        if keep {
            new.can_pick_up_loot = old.can_pick_up_loot;
        }
    }
    convert_common(from, to)
}

fn ageable_mob(kind: &MobKind) -> Option<&super::ageable::Ageable> {
    match kind {
        MobKind::Hostile(hostile) => hostile.ageable(),
        kind => kind.animal().map(|animal| &animal.ageable),
    }
}

fn ageable_mob_mut(kind: &mut MobKind) -> Option<&mut super::ageable::Ageable> {
    match kind {
        MobKind::Hostile(hostile) => hostile.ageable_mut(),
        kind => kind.animal_mut().map(|animal| &mut animal.ageable),
    }
}

pub fn convert_common(from: &Entity, to: &mut Entity) -> Vec<Effect> {
    let (Some(old), Behavior::Mob(new)) = (state(from), &mut to.behavior) else {
        return Vec::new();
    };
    new.living.absorption = old.living.absorption;
    if let (Some(was), Some(ageable)) = (ageable_mob(&old.kind), ageable_mob_mut(&mut new.kind)) {
        if was.age < 0 {
            ageable.set_age(&mut to.data, BABY_AGE);
        }
        ageable.set_age(&mut to.data, was.age);
        ageable.forced_age = was.forced_age;
        ageable.forced_age_timer = was.forced_age_timer;
    }
    if old.baby() {
        match &mut new.kind {
            MobKind::Zombie(zombie) => zombie.set_baby(&mut to.data, &mut new.living, true),
            MobKind::Villager(villager) => {
                villager.ageable.set_age(&mut to.data, BABY_AGE);
                super::villager::age_boundary_reached(new, &to.data, &mut to.random);
            }
            _ => {}
        }
    }
    set_left_handed(&mut to.data, left_handed(&from.data));
    set_no_ai(&mut to.data, no_ai(&from.data));
    if old.persistence_required {
        new.persistence_required = true;
    }
    for slot in [CUSTOM_NAME_VISIBLE, SILENT, NO_GRAVITY, CUSTOM_NAME] {
        to.data.set(slot, from.data.get(slot).clone());
    }
    to.data.set_flag(ON_FIRE_FLAG, from.on_fire());
    to.invulnerable = from.invulnerable;
    to.invulnerable_time = from.invulnerable_time;
    to.portal_cooldown = from.portal_cooldown;
    to.tags = crate::game::entities::tag_set::TagSet::copied(&from.tags);
    crate::game::entities::tag_index::note_tags(to.id, to.tags.iter().map(String::as_str));
    to.custom_name = from.custom_name.clone();
    to.name_settled = false;
    to.custom_data = from.custom_data.clone();
    super::aquatic::copy_from_bucket(from, to);
    if let Behavior::Mob(new) = &mut to.behavior {
        super::hostile::reassess_weapon_goal(new);
    }
    let instances: Vec<_> = state(from).map(|old| old.living.effects.iter().cloned().collect()).unwrap_or_default();
    let mut effects = Vec::new();
    for instance in instances {
        super::add_effect(to, instance, &mut effects);
    }
    super::nether::converted(from, to, &mut effects);
    effects
}

fn keep_equipment(from: &mut Entity, to: &mut Entity) {
    let (Behavior::Mob(old), Behavior::Mob(new)) = (&mut from.behavior, &mut to.behavior) else {
        return;
    };
    for slot in EquipmentSlot::VALUES {
        if let Some(stack) = old.equipment.set(slot, None) {
            new.equipment.set(slot, Some(stack));
            new.equipment.set_drop_chance(slot, old.equipment.drop_chance(slot));
        }
    }
}
