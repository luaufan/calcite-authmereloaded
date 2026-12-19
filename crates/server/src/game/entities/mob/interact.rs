use calcite_data::GameEvent;
use calcite_items::{EquipmentSlot, ItemStack, Patch};
use calcite_protocol::play;
use calcite_random::RandomSource;

use super::ageable::{Ageable, Animal, feeding_seconds};
use super::voice::Voice;
use super::wearing::{equippable_in_slot, is_saddled, set_item_slot};
use super::{MobKind, cow, mob_mut};
use crate::game::entities::entity::Entity;
use crate::game::entities::effect::{Heard, LevelPitch};
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::{NEUTRAL, PLAYERS, sound_id};
use crate::world::interaction::SOUND_SOURCE_BLOCKS;

const SHEAR: &str = "minecraft:shear";
const DYE_USE: &str = "minecraft:item.dye.use";
const DYE_USE_VOLUME: f32 = 1.0;
const DYE_USE_PITCH: f32 = 1.0;
const LOVE_TICKS: i32 = 600;
const LOVE_EVENT: u8 = 18;
const NAME_TAG: &str = "minecraft:name_tag";
const ITEM_REGISTRY: &str = "minecraft:item";
const EAT_VOLUME: f32 = 1.0;
const EAT_PITCH: (f32, f32) = (0.8, 1.2);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Swing {
    Predicted,
    Server,
    Silent,
}

pub enum Held {
    Kept,
    Free,
    Consumed,
    Used,
    Filled { result: ItemStack, limit_creative: bool },
    Worn,
    WornBy(i32),
    SpentThenUsed { worn: bool },
    Swapped(Option<ItemStack>),
    Given(ItemStack),
}

pub struct Interacted {
    pub swing: Option<Swing>,
    pub held: Held,
    pub effects: Vec<Effect>,
}

impl Interacted {
    pub fn pass() -> Interacted {
        Interacted { swing: None, held: Held::Kept, effects: Vec::new() }
    }
}

pub struct Interactor<'a> {
    pub uuid: u128,
    pub position: [f64; 3],
    pub held: &'a ItemStack,
    pub other_held: &'a ItemStack,
    pub secondary: bool,
    pub main_hand: bool,
    pub infinite: bool,
    pub creative: bool,
    pub location: [f64; 3],
    pub game_time: i64,
    pub thundering: bool,
    pub tnt_explodes: bool,
    pub targeting: bool,
}

impl Interactor<'_> {
    pub fn is_holding(&self, item: &str) -> bool {
        held_is(self.held, item) || held_is(self.other_held, item)
    }
}

pub fn wear_held(player: &Interactor) -> Effect {
    Effect::WearHeld(player.uuid, if player.main_hand { EquipmentSlot::MainHand } else { EquipmentSlot::OffHand })
}

pub fn sheared_by(entity: &Entity, player: &Interactor) -> Effect {
    Effect::OwnerGameEvent(GameEvent::named(SHEAR), entity.body.position, Some(player.uuid))
}

#[test]
fn dispenser_tools_skip_dying_mobs() {
    let dying = |name| {
        let mut entity = super::create_mob(calcite_data::entity_type_id(name).unwrap(), 1).unwrap();
        let living = &super::mob_mut(&mut entity.behavior).living;
        super::living::set_health(&mut entity.data, living, 0.0);
        entity
    };
    let shears = stack_of("minecraft:shears");
    for name in ["minecraft:bogged", "minecraft:snow_golem", "minecraft:copper_golem"] {
        assert!(sheared_by_dispenser(&mut dying(name), &shears).is_none());
    }
    let mut effects = Vec::new();
    assert!(!super::brush_by_dispenser(&dying("minecraft:armadillo"), &stack_of("minecraft:brush"), &mut effects));
    assert!(effects.is_empty());
}

pub fn sheared_by_dispenser(entity: &mut Entity, tool: &ItemStack) -> Option<Vec<Effect>> {
    let mob = super::state(entity)?;
    if entity.removed || super::hurt::dead_or_dying(entity) {
        return None;
    }
    if let MobKind::Hostile(_) = &mob.kind {
        return super::hostile::sheared_by_dispenser(entity, tool);
    }
    if let MobKind::Golem(super::golem::Golem::Copper(_)) = &mob.kind {
        return super::golem::copper_sheared_by_dispenser(entity);
    }
    if let MobKind::Golem(_) = &mob.kind {
        return super::golem::ready_for_shearing(entity).then(|| super::golem::shear_effects(entity, SOUND_SOURCE_BLOCKS, tool));
    }
    if mob.baby() {
        return None;
    }
    match &mob.kind {
        MobKind::Sheep(_) if !super::sheep::sheared(&entity.data) => Some(super::sheep::shear_effects(entity, SOUND_SOURCE_BLOCKS, tool)),
        MobKind::Mooshroom(_) => Some(super::mooshroom::shear_effects(entity, SOUND_SOURCE_BLOCKS, tool)),
        _ => None,
    }
}

pub fn held_is(stack: &ItemStack, item: &str) -> bool {
    !stack.is_empty() && calcite_data::registry(ITEM_REGISTRY).and_then(|items| items.name_of(stack.item as usize)) == Some(item)
}

pub fn stack_of(item: &str) -> ItemStack {
    let id = calcite_data::registry(ITEM_REGISTRY)
        .and_then(|items| items.id_of(item))
        .unwrap_or_else(|| panic!("{item} is a vanilla item"));
    ItemStack::new(id as u32, 1, Patch::default())
}

pub fn interactive(entity: &Entity) -> bool {
    !entity.removed && !super::hurt::dead_or_dying(entity)
}

pub fn name_tag(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if !interactive(entity) || !held_is(player.held, NAME_TAG) {
        return None;
    }
    let named = name_with(entity, player.held);
    named.swing.is_some().then_some(named)
}

pub fn interact(entity: &mut Entity, player: &Interactor) -> Interacted {
    if !interactive(entity) {
        return Interacted::pass();
    }
    if let Some(done) = family_interact(entity, player) {
        return done;
    }
    let ate = super::state(entity).is_some_and(|mob| is_food(&mob.kind, &entity.data, player.held));
    let mut fed = animal_interact(entity, player);
    if fed.swing.is_some() {
        if super::nether::is_hoglin(entity) {
            mob_mut(&mut entity.behavior).persistence_required = true;
        }
        if ate && super::nether::is_strider(entity) {
            fed.effects.extend(super::nether::eat_sound(entity));
        }
        match super::state(entity).map(|mob| &mob.kind).filter(|_| ate) {
            Some(MobKind::Goat(_)) => fed.effects.extend(super::goat::eating_sounds(entity)),
            Some(MobKind::Frog(_)) => fed.effects.push(super::frog::eating_sound(entity)),
            Some(MobKind::Sniffer(_)) => fed.effects.extend(level_pitched_eating(entity, super::sniffer::eat_sound())),
            Some(MobKind::Fauna(_)) => fed.effects.extend(super::fauna::fox_eating_sound(entity)),
            _ => {}
        }
        return fed;
    }
    let equipped = equip_on_target(entity, player.held);
    if equipped.swing.is_some() { equipped } else { fed }
}

pub fn dye_use(entity: &Entity, except: Option<u128>) -> Effect {
    let sound = Footstep { sound: sound_id(DYE_USE).into(), volume: DYE_USE_VOLUME, pitch: DYE_USE_PITCH, position: entity.body.position };
    Effect::Heard(Heard { sound, source: PLAYERS, entity: true, except })
}

pub fn level_pitched_eating(entity: &Entity, sound: u32) -> [Effect; 2] {
    let step = Footstep { sound: sound.into(), volume: EAT_VOLUME, pitch: EAT_PITCH.0, position: entity.body.position };
    let heard = || Heard { sound: step, source: NEUTRAL, entity: true, except: None };
    let pitch = LevelPitch::Uniform(EAT_PITCH.0, EAT_PITCH.1);
    [Effect::LevelPitched(heard(), pitch), Effect::LevelPitched(heard(), pitch)]
}

fn family_interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    let mob = super::state(entity).expect("only mobs interact as mobs");
    match &mob.kind {
        MobKind::Pig(_) => ride(entity, player),
        MobKind::Nether(nether) if nether.saddles() => ride(entity, player),
        MobKind::Nether(_) => super::nether::piglin_interact(entity, player),
        MobKind::Hostile(_) => super::hostile::interact(entity, player),
        MobKind::Raider(_) => None,
        MobKind::Golem(_) => super::golem::repair_with(entity, player)
            .or_else(|| super::golem::shear_with(entity, player))
            .or_else(|| super::golem::copper_interact(entity, player)),
        MobKind::Armadillo(_) => super::armadillo_produce::interact(entity, player),
        MobKind::Goat(_) => cow::milk_with(mob.baby(), player, super::goat::milk_sound(&entity.data)),
        MobKind::Fauna(_) => super::fauna::interact(entity, player),
        MobKind::Axolotl(_) => super::aquatic::bucket_pickup(entity, player),
        MobKind::Nautilus(_) => super::nautilus::interact(entity, player),
        MobKind::Allay(_) => super::allay_interact::interact(entity, player),
        MobKind::Equine(_) => super::equine::interact(entity, player),
        MobKind::HappyGhast(_) => super::happy_ghast::interact(entity, player),
        MobKind::Aquatic(_) => super::aquatic::tadpole_interact(entity, player)
            .or_else(|| super::aquatic::bucket_pickup(entity, player))
            .or_else(|| super::aquatic::dolphin_interact(entity, player)),
        MobKind::Zombie(_) => super::zombie_villager::interact(entity, player),
        MobKind::Chicken(_) | MobKind::Rabbit(_) | MobKind::Frog(_) | MobKind::Sniffer(_) | MobKind::Guardian(_) | MobKind::Bat(_) | MobKind::Villager(_) | MobKind::Trader(_) | MobKind::ArmorStand(_) | MobKind::Mannequin(_) => None,
        MobKind::Cow(_) => cow::milk(mob.baby(), player),
        MobKind::Mooshroom(_) => {
            let baby = mob.baby();
            super::mooshroom::interact(entity, baby, player).or_else(|| cow::milk(baby, player))
        }
        MobKind::Sheep(_) => super::sheep::shear(entity, mob.baby(), player).or_else(|| super::sheep::dye(entity, player)),
    }
}

fn ride(entity: &Entity, player: &Interactor) -> Option<Interacted> {
    let kind = &super::state(entity)?.kind;
    let rides = !is_food(kind, &entity.data, player.held) && is_saddled(entity) && entity.passengers.is_empty() && !player.secondary;
    rides.then(|| Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects: vec![Effect::Ride(player.uuid)] })
}

fn name_with(entity: &mut Entity, stack: &ItemStack) -> Interacted {
    if !entity.name_from_stack(stack) {
        return Interacted::pass();
    }
    mob_mut(&mut entity.behavior).persistence_required = true;
    let effects = super::hostile::is_wither(entity).then_some(Effect::BossRenamed).into_iter().collect();
    Interacted { swing: Some(Swing::Predicted), held: Held::Consumed, effects }
}

fn is_food(kind: &MobKind, data: &crate::game::entities::data::SynchedData, stack: &ItemStack) -> bool {
    !stack.is_empty()
        && match kind {
            MobKind::Nautilus(nautilus) => nautilus.eats(data, stack.item),
            MobKind::Pig(_) => super::pig::is_food(stack.item),
            MobKind::Cow(_) | MobKind::Mooshroom(_) => cow::is_food(stack.item),
            MobKind::Sheep(_) => super::sheep::is_food(stack.item),
            MobKind::Chicken(_) => super::chicken::is_food(stack.item),
            MobKind::Rabbit(_) => super::rabbit::is_food(stack.item),
            MobKind::Armadillo(_) => super::armadillo::is_food(stack.item),
            MobKind::Goat(_) => super::goat::is_food(stack.item),
            MobKind::Frog(_) => super::frog::is_food(stack.item),
            MobKind::Axolotl(_) => super::axolotl::is_food(stack.item),
            MobKind::Sniffer(_) => super::sniffer::is_food(stack.item),
            MobKind::HappyGhast(_) => super::happy_ghast::is_food(stack.item),
            MobKind::Aquatic(_) | MobKind::Allay(_) => false,
            MobKind::Fauna(fauna) => fauna.is_food(stack.item),
            MobKind::Equine(equine) => super::equine::is_food_item(equine.breed, stack.item),
            MobKind::Nether(nether) => nether.is_food(stack.item),
            MobKind::Villager(_) | MobKind::Trader(_) | MobKind::Zombie(_) | MobKind::Hostile(_) | MobKind::Raider(_) | MobKind::Guardian(_) | MobKind::Bat(_) | MobKind::Golem(_) | MobKind::ArmorStand(_) | MobKind::Mannequin(_) => false,
        }
}

pub(super) fn animal_interact(entity: &mut Entity, player: &Interactor) -> Interacted {
    let fed = feed(entity, player);
    if fed.swing.is_some() {
        return fed;
    }
    if let Some(locked) = super::ageable::lock_age_with_dandelion(entity, player.held) {
        return locked;
    }
    let equips_saddle = match mob_mut(&mut entity.behavior).kind {
        MobKind::Pig(_) => equippable_in_slot(entity, player.held, EquipmentSlot::Saddle),
        MobKind::Nether(ref nether) if nether.saddles() => equippable_in_slot(entity, player.held, EquipmentSlot::Saddle),
        _ => false,
    };
    if equips_saddle {
        return equip_on_target(entity, player.held);
    }
    Interacted::pass()
}

pub(super) fn equip_on_target(entity: &mut Entity, stack: &ItemStack) -> Interacted {
    let Some(equippable) = stack.equippable().filter(|equippable| equippable.equip_on_interact) else {
        return Interacted::pass();
    };
    let slot = equippable.slot;
    if !equippable_in_slot(entity, stack, slot) || super::state(entity).is_some_and(|mob| mob.equipment.get(slot).is_some()) {
        return Interacted::pass();
    }
    let mut effects = Vec::new();
    set_item_slot(entity, slot, Some(stack.copy_with_count(1)), &mut effects);
    let mob = mob_mut(&mut entity.behavior);
    if mob.kind.is_mob() {
        mob.equipment.set_guaranteed_drop(slot);
    }
    Interacted { swing: Some(Swing::Predicted), held: Held::Consumed, effects }
}

fn feed(entity: &mut Entity, player: &Interactor) -> Interacted {
    let mob = mob_mut(&mut entity.behavior);
    if !is_food(&mob.kind, &entity.data, player.held) {
        return Interacted::pass();
    }
    let Some(animal) = mob.kind.animal_mut() else {
        return Interacted::pass();
    };
    let age = animal.ageable.age;
    let loves = super::fauna::falls_in_love(&mob.kind, &entity.data) && !super::nether::pacified_hoglin(mob);
    let Some(animal) = mob.kind.animal_mut() else {
        return Interacted::pass();
    };
    let swing = if age == 0 && animal.in_love <= 0 && loves {
        fall_in_love(animal, player.uuid);
        Swing::Server
    } else if age < 0 && animal.ageable.grows() && !Ageable::age_locked(&entity.data) {
        let seconds = feeding_seconds(-age);
        animal.ageable.age_up(&mut entity.data, seconds, true);
        Swing::Predicted
    } else {
        return Interacted::pass();
    };
    let mut effects: Vec<Effect> = super::grew_up(entity, age < 0).into_iter().collect();
    if swing == Swing::Server {
        effects.push(Effect::ToTrackers(play::entity_event(entity.id, LOVE_EVENT)));
    }
    let position = entity.body.position;
    let Entity { data, random, behavior, .. } = entity;
    let mob = mob_mut(behavior);
    effects.extend(mob.make_sound(data, random, (position, false), Voice::Eat));
    let held = match mob.kind {
        MobKind::Axolotl(_) => super::axolotl::used_food(player.held),
        MobKind::Nautilus(_) => super::nautilus::used_food(player.held),
        _ => Held::Used,
    };
    Interacted { swing: Some(swing), held, effects }
}

fn fall_in_love(animal: &mut Animal, cause: u128) {
    animal.in_love = LOVE_TICKS;
    animal.love_cause = Some(cause);
}

pub fn egg_offspring(entity: &mut Entity, player: &Interactor, egg_type: Option<usize>) -> Option<Interacted> {
    if egg_type != Some(entity.kind) {
        return None;
    }
    let mob = super::state(entity)?;
    if mob.kind.ageable().is_some_and(|ageable| ageable.never_baby) {
        return None;
    }
    let baby = if mob.kind.animal().is_some() {
        let draw = super::offspring::draw(&mob.kind);
        let inherit = draw(&mut entity.random, &entity.data, &entity.data);
        let sound = super::fauna::breed_sound(entity.kind, &mut entity.random);
        EggBaby::Animal(inherit, sound)
    } else {
        match &mob.kind {
            MobKind::Villager(_) => EggBaby::Villager { from_biome: entity.random.next_double() < super::villager_social::BIOME_TYPE_ROLL },
            MobKind::Zombie(_) => EggBaby::Zombie { loot_roll: entity.random.next_float() },
            MobKind::Aquatic(_) | MobKind::Hostile(_) if mob.kind.ageable().is_some() => EggBaby::Plain,
            MobKind::Nether(nether) if nether.baby().is_some() => EggBaby::Plain,
            _ => return None,
        }
    };
    let offspring = EggOffspring { baby, stack: player.held.clone(), spawner: player.uuid };
    Some(Interacted { swing: Some(Swing::Server), held: Held::Consumed, effects: vec![Effect::Offspring(Box::new(offspring))] })
}

pub fn egg_wasted(entity: &Entity, egg_type: Option<usize>, random: &mut impl RandomSource) -> bool {
    let Some(mob) = super::state(entity) else {
        return false;
    };
    if egg_type == Some(entity.kind) && matches!(mob.kind, MobKind::Frog(_)) {
        super::frog::bred_offspring(random);
        return true;
    }
    egg_type == Some(entity.kind) && mob.kind.ageable().is_none() && !super::hostile::is_cube(entity) && !matches!(mob.kind, MobKind::ArmorStand(_) | MobKind::Mannequin(_))
}

pub enum EggBaby {
    Animal(super::offspring::Inherit, Option<&'static str>),
    Villager { from_biome: bool },
    Zombie { loot_roll: f32 },
    Plain,
}

pub struct EggOffspring {
    pub baby: EggBaby,
    pub stack: ItemStack,
    pub spawner: u128,
}
