use calcite_data::game_rule_ids::MOB_DROPS;
use calcite_data::{Checks, draw_from};
use calcite_loot::EntityFacts;
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::hurt::Place;
use super::wearing::drop_custom_death_loot;
use super::{MobKind, MobState, mob_mut};
use calcite_items::EquipmentSlot;
use crate::game::entities::entity::Entity;
use crate::game::entities::loot_facts::{custom_data_component, entity_state, plain_facts};
use crate::game::play::WORN_SLOTS;
use crate::game::entities::tick::{DeathNotice, Effect};
use crate::game::entities::{ENTITY_DIE, vibration_source};
use crate::world::Level;
use crate::world::game_events::{Context, Dying};
use calcite_data::GameEvent;
use crate::world::block_entities::name_value;
use crate::game::play::{KillingBlow, DamageSource, catalyst_blow, catalyst_killer, living_killer};
use crate::game::enchanted::{MOB_EXPERIENCE, mob_experience};
use crate::game::enchanted_conditions::entity_holds;

const DEATH_EVENT: u8 = 3;
const REMOVE_EVENT: u8 = 60;
const DEATH_TICKS: i32 = 20;
const LOOT_TABLE: &str = "DeathLootTable";
const LOOT_TABLE_SEED: &str = "DeathLootTableSeed";
const CHARGED_CREEPER_TABLE: &str = "minecraft:charged_creeper/root";
const ANIMAL_EXPERIENCE_SPREAD: i32 = 3;
const EQUIPMENT_EXPERIENCE_SPREAD: i32 = 3;

pub struct DeathLoot {
    pub table: String,
    pub seed: i64,
    pub position: [f64; 3],
    pub this: EntityFacts,
    pub attacker: Option<u128>,
    pub direct_attacker: Option<u128>,
    pub attacking_player: Option<u128>,
    pub damage_type: usize,
}

pub struct MobKill {
    pub credited: Option<u128>,
    pub facts: EntityFacts,
    pub blow: KillingBlow,
    pub killed_by: Option<u128>,
    pub victim: u128,
    pub kind: usize,
}

pub fn death_table(entity: &Entity) -> Option<String> {
    let kept = super::state(entity).and_then(|mob| mob.living.kept.string(LOOT_TABLE));
    kept.or(entity.definition().loot_table).map(str::to_owned)
}

pub fn loot_facts(entity: &Entity, level: &Level) -> EntityFacts {
    let mob = super::state(entity).expect("only mobs have mob loot facts");
    let stack = |slot: EquipmentSlot| mob.equipment.get(slot).cloned().unwrap_or_else(|| calcite_items::ItemStack::new(0, 0, calcite_items::Patch::default()));
    let worn = |slot: EquipmentSlot| Some(stack(slot));
    let reads = calcite_loot::loot_reads();
    let components = match reads.components {
        true => {
            let mut components = super::implicit_components::implicit_components(entity, mob);
            components.push(custom_data_component(entity.custom_compound()));
            components
        }
        false => Vec::new(),
    };
    let sheared = matches!(mob.kind, MobKind::Sheep(_)).then(|| super::sheep::sheared(&entity.data));
    let raider = super::raider::raider(mob).map(|raider| (super::raider::has_raid(raider, entity.body.block_position(), level), super::raider::is_captain(raider, mob)));
    let mut facts = EntityFacts {
        dimension: Some(level.name.clone()),
        baby: mob.baby(),
        mainhand: worn(EquipmentSlot::MainHand),
        head: worn(EquipmentSlot::Head),
        worn: Some(Box::new(WORN_SLOTS.map(stack))),
        components,
        sheared,
        raider,
        custom_name: entity.custom_name.as_ref().map(name_value),
        saved: reads.entity_data.then(|| entity.save_fields(false)).flatten(),
        living: true,
        state: entity_state(entity, true),
        effects: mob.living.effects.loot_facts(),
        cube_size: super::hostile::cube_size(mob),
        ..plain_facts(entity)
    };
    if let Some(parts) = &entity.own_parts {
        parts.complete(&mut facts);
    }
    facts
}

fn class_name(kind: &MobKind) -> &'static str {
    match kind {
        MobKind::Pig(_) => "Pig",
        MobKind::Cow(_) => "Cow",
        MobKind::Mooshroom(_) => "MushroomCow",
        MobKind::Sheep(_) => "Sheep",
        MobKind::Chicken(_) => "Chicken",
        MobKind::Rabbit(_) => "Rabbit",
        MobKind::Armadillo(_) => "Armadillo",
        MobKind::Goat(_) => "Goat",
        MobKind::Frog(_) => "Frog",
        MobKind::Axolotl(_) => "Axolotl",
        MobKind::Nautilus(nautilus) => nautilus.class_name(),
        MobKind::Sniffer(_) => "Sniffer",
        MobKind::HappyGhast(_) => "HappyGhast",
        MobKind::Allay(_) => "Allay",
        MobKind::Aquatic(aquatic) => aquatic.class_name(),
        MobKind::Villager(_) => "Villager",
        MobKind::Trader(_) => "WanderingTrader",
        MobKind::Zombie(zombie) => zombie.class_name(),
        MobKind::Hostile(hostile) => hostile.class_name(),
        MobKind::Guardian(guardian) => guardian.class_name(),
        MobKind::Bat(_) => "Bat",
        MobKind::Golem(golem) => golem.class_name(),
        MobKind::Raider(raider) => raider.class_name(),
        MobKind::Fauna(fauna) => fauna.class_name(),
        MobKind::Equine(equine) => equine.breed.class_name(),
        MobKind::ArmorStand(_) => "ArmorStand",
        MobKind::Mannequin(_) => "Mannequin",
        MobKind::Nether(nether) => nether.class_name(),
    }
}

fn base_experience(mob: &MobState, random: &mut impl RandomSource) -> i32 {
    match &mob.kind {
        MobKind::Chicken(chicken) if chicken.jockey => super::chicken::JOCKEY_EXPERIENCE,
        MobKind::Pig(_)
        | MobKind::Cow(_)
        | MobKind::Mooshroom(_)
        | MobKind::Sheep(_)
        | MobKind::Chicken(_)
        | MobKind::Rabbit(_)
        | MobKind::Armadillo(_)
        | MobKind::Goat(_) | MobKind::Sniffer(_)
        | MobKind::Frog(_)
        | MobKind::Axolotl(_) | MobKind::Nautilus(_)
        | MobKind::Fauna(_)
        | MobKind::Equine(_)
        | MobKind::HappyGhast(_)
        | MobKind::Aquatic(_) => {
            1 + random.next_int_bounded(ANIMAL_EXPERIENCE_SPREAD)
        }
        MobKind::Golem(golem) if golem.experience() > 0 => equipment_experience(mob, golem.experience(), random),
        MobKind::Villager(_) | MobKind::Trader(_) | MobKind::Bat(_) | MobKind::Golem(_) | MobKind::Allay(_) | MobKind::ArmorStand(_) | MobKind::Mannequin(_) => 0,
        MobKind::Zombie(zombie) => equipment_experience(mob, zombie.experience(super::monster::EXPERIENCE), random),
        MobKind::Hostile(hostile) => match hostile.experience_roll(mob.baby(), random) {
            Some(reward) => reward,
            None => equipment_experience(mob, hostile.experience(), random),
        },
        MobKind::Guardian(_) => equipment_experience(mob, super::guardian::EXPERIENCE, random),
        MobKind::Raider(raider) => equipment_experience(mob, raider.experience(), random),
        MobKind::Nether(nether) => match (nether.fixed_experience(), nether.experience()) {
            (Some(fixed), _) => fixed,
            (None, Some(base)) => equipment_experience(mob, base, random),
            (None, None) => 1 + random.next_int_bounded(ANIMAL_EXPERIENCE_SPREAD),
        },
    }
}

fn equipment_experience(mob: &MobState, base: i32, random: &mut impl RandomSource) -> i32 {
    if base <= 0 {
        return base;
    }
    let mut reward = base;
    for slot in EquipmentSlot::VALUES {
        if slot != EquipmentSlot::Saddle && mob.equipment.get(slot).is_some() && mob.equipment.drop_chance(slot) <= 1.0 {
            reward += 1 + random.next_int_bounded(EQUIPMENT_EXPERIENCE_SPREAD);
        }
    }
    reward
}

pub fn describe(entity: &Entity, place: &Place) -> String {
    let mob = super::state(entity).expect("only mobs die as mobs");
    entity.described_as(class_name(&mob.kind), &place.world.data.level_name)
}

pub fn die(entity: &mut Entity, source: &DamageSource, place: &Place, effects: &mut Vec<Effect>) {
    effects.extend(super::raider::raider_died(entity, source.player_cause()));
    super::villager_life::died(entity, source, place, effects);
    if super::wandering_trader::trader_of(entity).is_some() {
        super::stop_trading(entity);
    }
    super::sniffer::died(entity, &place.world.levels[place.level]);
    super::fauna::died(entity, place, effects);
    if entity.removed || mob_mut(&mut entity.behavior).combat.dead {
        return;
    }
    let credited = mob_mut(&mut entity.behavior).combat.kill_credit().map(|credit| credit.uuid);
    let mut flags = super::using::flags(&entity.data);
    let vibrates = super::using::stop_using(&mut mob_mut(&mut entity.behavior).living.using, &mut flags);
    super::using::set_flags(&mut entity.data, flags);
    super::consuming::finished_using(entity, vibrates, effects);
    let mut facts = loot_facts(entity, &place.world.levels[place.level]);
    facts.dimension = Some(place.world.levels[place.level].name.clone());
    effects.push(Effect::Kill(Box::new(MobKill {
        credited,
        facts,
        blow: source.blow(),
        killed_by: source.causing.as_ref().map(|causing| causing.uuid),
        victim: entity.uuid,
        kind: entity.kind,
    })));
    if entity.custom_name.is_some() {
        effects.push(Effect::DeathNotice(DeathNotice::Named(describe(entity, place))));
    }
    if !super::dragon::killing_blow(entity, effects) {
        mob_mut(&mut entity.behavior).combat.dead = true;
    }
    if let Some(killer) = source.causing.as_ref() {
        effects.push(Effect::KilledBy(killer.uuid, Box::new(charged_creeper_loot(entity, source, &place.world.levels[place.level]))));
    }
    match super::zombie_villager::zombifying_killer(entity, source, place) {
        Some(killer) => effects.push(Effect::Zombify(killer, Box::new(source.clone()))),
        None => perish(entity, source, place, effects),
    }
    effects.push(Effect::ToTrackers(play::entity_event(entity.id, DEATH_EVENT)));
    effects.push(Effect::Dying);
}

pub fn perish(entity: &mut Entity, source: &DamageSource, place: &Place, effects: &mut Vec<Effect>) {
    let (died, consumed) = death_event(entity, Some(source), place);
    effects.push(died);
    drop_all_death_loot(entity, source, place, consumed, effects);
    let credit = mob_mut(&mut entity.behavior).combat.kill_credit().map(|credit| credit.kind);
    if credit.is_some_and(super::hostile::killed_by_wither) {
        effects.push(Effect::WitherRose(entity.body.position));
    }
}

pub fn death_event(entity: &mut Entity, lethal: Option<&DamageSource>, place: &Place) -> (Effect, bool) {
    let (position, source) = (entity.body.position, vibration_source(entity));
    let died = GameEvent::named(ENTITY_DIE);
    if mob_mut(&mut entity.behavior).living.experience_consumed {
        return (Effect::GameEvent(died, position, Context::of(Some(source), None)), true);
    }
    let heard = place.world.levels[place.level].catalyst_hears_death(position);
    let dying = catalyst_dying(entity, lethal, place, heard);
    (Effect::GameEvent(died, position, Context::dying(source, dying)), heard)
}

fn catalyst_dying(entity: &mut Entity, lethal: Option<&DamageSource>, place: &Place, heard: bool) -> Dying {
    let game_time = place.world.levels[place.level].game_time();
    let combat = &mob_mut(&mut entity.behavior).combat;
    let killer = combat.hurt_by_mob.map(|hurt| hurt.uuid);
    let blow = catalyst_blow(combat.last_blow, game_time, killer);
    let worn = catalyst_killer((combat.last_blow, combat.last_blow_worn.as_deref()), game_time, lethal).map(<[_]>::to_vec);
    if !heard {
        return Dying { experience: 0, killer, blow };
    }
    mob_mut(&mut entity.behavior).living.experience_consumed = true;
    Dying { experience: catalyst_experience(entity, worn.as_deref(), place), killer, blow }
}

fn charged_creeper_loot(entity: &Entity, source: &DamageSource, level: &Level) -> DeathLoot {
    let mob = super::state(entity).expect("only mobs die as mobs");
    DeathLoot {
        table: CHARGED_CREEPER_TABLE.to_owned(),
        seed: mob.living.kept.long(LOOT_TABLE_SEED).unwrap_or(0),
        position: entity.body.position,
        this: loot_facts(entity, level),
        attacker: source.causing.as_ref().map(|causing| causing.uuid),
        direct_attacker: source.direct.as_ref().map(|direct| direct.uuid),
        attacking_player: None,
        damage_type: source.kind,
    }
}

fn experience_reward(entity: &mut Entity, killer: Option<&[(u32, i32)]>, place: &Place) -> i32 {
    let base = {
        let Entity { random, behavior, .. } = &mut *entity;
        base_experience(mob_mut(behavior), random)
    };
    let Some(killer) = killer else {
        return base;
    };
    let level = &place.world.levels[place.level];
    let facts = calcite_data::reads_loot(killer, MOB_EXPERIENCE).then(|| loot_facts(entity, level));
    let (kind, position) = (entity.kind, entity.body.position);
    let random = &mut entity.random;
    let mut filter = Checks {
        loot: |json: &'static str, enchantment_level: i32| facts.as_ref().is_some_and(|facts| entity_holds(level, json, (facts, position), enchantment_level)),
        draw: |draw| draw_from(random, draw),
    };
    mob_experience(killer, kind, &mut filter, base)
}

fn catalyst_experience(entity: &mut Entity, killer: Option<&[(u32, i32)]>, place: &Place) -> i32 {
    let experience = experience_reward(entity, killer, place);
    if mob_mut(&mut entity.behavior).baby() { 0 } else { experience }
}

fn drop_all_death_loot(entity: &mut Entity, source: &DamageSource, place: &Place, consumed: bool, effects: &mut Vec<Effect>) {
    super::fauna::drop_mouth_item(entity, effects);
    let mob_drops = place.world.rules.boolean(MOB_DROPS);
    let mob = super::state(entity).expect("only mobs die as mobs");
    let killed_by_player = mob.combat.killed_by_player();
    let drops_experience = !matches!(&mob.kind, MobKind::Aquatic(aquatic) if !aquatic.drops_experience());
    let drops = mob_drops && (mob.kind.monster() || !mob.baby());
    let always_experience = matches!(&mob.kind, MobKind::Nether(nether) if nether.always_drops_experience());
    let experience_drops = mob_drops && (mob.kind.monster() || always_experience || !mob.baby());
    if drops && let Some(table) = death_table(entity) {
        let attacking_player = mob.combat.hurt_by_player.filter(|_| killed_by_player).map(|player| player.uuid);
        effects.push(Effect::Loot(Box::new(DeathLoot {
            table,
            seed: mob.living.kept.long(LOOT_TABLE_SEED).unwrap_or(0),
            position: entity.body.position,
            this: loot_facts(entity, &place.world.levels[place.level]),
            attacker: source.causing.as_ref().map(|causing| causing.uuid),
            direct_attacker: source.direct.as_ref().map(|direct| direct.uuid),
            attacking_player,
            damage_type: source.kind,
        })));
        mob_mut(&mut entity.behavior).living.kept.remove(LOOT_TABLE);
    }
    if drops {
        drop_custom_death_loot(entity, source, place, killed_by_player, effects);
        super::hostile::drop_nether_star(entity, effects);
        super::hostile::drop_carried(entity, effects);
        super::nether::drop_piglin_inventory(entity, effects);
    }
    super::equine::drop_inventory(entity, effects);
    super::allay::drop_equipment(entity, effects);
    super::golem::copper_drop_equipment(entity, effects);
    if killed_by_player && experience_drops && drops_experience && !consumed {
        let position = entity.body.position;
        let amount = experience_reward(entity, living_killer(source), place);
        effects.push(Effect::Experience((position, [0.0; 3]), amount));
    }
}

pub fn tick_death(entity: &mut Entity, place: &Place, effects: &mut Vec<Effect>) {
    if super::hostile::creaking_tick_death(entity, effects) {
        return;
    }
    if super::dragon::is_dragon(entity) {
        let ending = super::dragon::Ending::of(place, entity);
        if super::dragon::tick_death(entity, &ending, effects) && entity.removed {
            effects.push(death_event(entity, None, place).0);
        }
        return;
    }
    let mob = mob_mut(&mut entity.behavior);
    mob.living.death_time += 1;
    if mob.living.death_time >= DEATH_TICKS && !entity.removed {
        effects.push(Effect::ToTrackers(play::entity_event(entity.id, REMOVE_EVENT)));
        effects.push(Effect::Die);
        entity.removed = true;
    }
}
