use calcite_math::JavaFloat;
use calcite_data::{BlockState, ConditionalHit, HitRequirement, HitSubject, HitTarget, enchantment_attributes, entity_type_id};
use calcite_loot::{Enchanted, EntityParams};
use calcite_items::ItemStack;
use calcite_java::mth::floor;
use calcite_random::RandomSource;

use super::Game;
use super::commands::Target;
use super::enchanted_conditions::enchantment_condition;
use super::entities::{Behavior, Member, mob};
use super::enchanted_effects::{Fired, FiredBreak, FiredStack, InUse, Subject, Use, Wielded};
use super::entities::{Entity, projectile_owner};
use super::play::{Culprit, DamageSource};
use crate::world::predicate_checks::EnchantedUse;
use crate::messages::ConnectionId;
use calcite_items::EquipmentSlot;
use crate::world::interaction::has_tag;

const PLAYER: &str = "minecraft:player";
const PLAYERS: i32 = 7;
const NEUTRAL: i32 = 6;
const BLOCK_MARGIN: f64 = 1.0e-5_f32 as f64;

pub struct BlockStrike {
    pub weapon: ItemStack,
    pub position: [f64; 3],
    pub owner: Option<u128>,
}

#[derive(Clone, Copy)]
pub enum Weapon<'a> {
    Held(&'a ItemStack),
    Fired(&'a ItemStack, i32),
}

pub(super) struct Facts {
    member: Member,
    kind: usize,
    pub(super) position: [f64; 3],
    silent: bool,
    sound_source: i32,
    flying: bool,
    fall_distance: f64,
    fall_flying: bool,
    in_water: bool,
    riding: bool,
    player: Option<(u8, i32)>,
    rotation: [f32; 2],
}

impl Facts {
    pub(super) fn subject(&self) -> Subject {
        Subject { member: self.member, silent: self.silent, sound_source: self.sound_source, rotation: self.rotation, in_water: self.in_water }
    }
}

const GAME_MODES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];

struct Scene<'a> {
    this: Option<&'a Facts>,
    attacker: Option<&'a Facts>,
    direct: Option<&'a Facts>,
    origin: [f64; 3],
    direct_hit: bool,
    wielded: Option<InUse>,
    owner: Option<&'a Culprit>,
    damage: Option<usize>,
    block: Option<BlockState>,
}

pub fn clamped_within(pos: [i32; 3], location: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| {
        let low = f64::from(pos[axis]) + BLOCK_MARGIN;
        location[axis].java_clamp(low, f64::from(pos[axis]) + 1.0 - BLOCK_MARGIN)
    })
}

fn is_direct(source: &DamageSource) -> bool {
    source.causing.as_ref().map(|culprit| culprit.entity_id) == source.direct.as_ref().map(|culprit| culprit.entity_id)
}

impl Game {
    pub(super) fn facts(&self, level: usize, entity_id: i32) -> Option<Facts> {
        let member = self.entities[level].member(entity_id)?;
        match member {
            Member::Player(connection) => self.player(connection).map(|player| Facts {
                member,
                kind: entity_type_id(PLAYER).expect("vanilla has players"),
                position: player.position(),
                silent: false,
                sound_source: PLAYERS,
                flying: player.flying(),
                fall_distance: player.fall_distance(),
                fall_flying: player.fall_flying(),
                in_water: player.in_water(),
                riding: player.vehicle().is_some(),
                player: Some((player.game_mode, player.food_level())),
                rotation: player.rotation(),
            }),
            Member::Entity(id) => self.entities[level].get(id).map(|entity| Facts {
                member,
                kind: entity.kind,
                position: entity.body.position,
                silent: entity.silent(),
                sound_source: match &entity.behavior {
                    Behavior::Mob(mob) => mob.sound_source(),
                    _ => NEUTRAL,
                },
                flying: crate::game::entities::mob::fall_flying(entity),
                fall_distance: entity.body.fall_distance,
                fall_flying: crate::game::entities::mob::fall_flying(entity),
                in_water: entity.in_water(),
                riding: entity.vehicle.is_some(),
                player: None,
                rotation: entity.body.rotation,
            }),
        }
    }

    fn requirement_holds(&mut self, level: usize, (requirement, enchantment_level): (&'static HitRequirement, i32), scene: &Scene) -> bool {
        if let HitRequirement::Chance(chance) = requirement {
            return self.shared.world.levels[level].random.next_float() < chance.calculate(enchantment_level);
        }
        let place = &self.shared.world.levels[level];
        let subject = |subject: HitSubject| match subject {
            HitSubject::This => scene.this,
            HitSubject::Attacker => scene.attacker,
            HitSubject::DirectAttacker => scene.direct,
        };
        match requirement {
            HitRequirement::Thundering(thundering) => place.is_thundering() == *thundering,
            HitRequirement::EntityIs { subject: who, entity_type } => subject(*who).is_some_and(|facts| facts.kind == *entity_type as usize),
            HitRequirement::SeesSky { subject: who, sees } => subject(*who).is_some_and(|facts| place.can_see_sky(facts.position.map(floor)) == *sees),
            HitRequirement::BlockIn { tag, sees_sky } => {
                let pos = scene.origin.map(floor);
                has_tag(place.block(pos), tag) && sees_sky.is_none_or(|sees| place.can_see_sky(pos) == sees)
            }
            HitRequirement::Direct(direct) => scene.direct_hit == *direct,
            HitRequirement::Flying { subject: who, flying } => subject(*who).is_some_and(|facts| facts.flying == *flying),
            HitRequirement::FallDistanceAtLeast { subject: who, min } => subject(*who).is_some_and(|facts| facts.fall_distance >= *min),
            HitRequirement::FallFlying { subject: who, flying } => subject(*who).is_some_and(|facts| facts.fall_flying == *flying),
            HitRequirement::InWater { subject: who, in_water } => subject(*who).is_some_and(|facts| facts.in_water == *in_water),
            HitRequirement::Riding { subject: who } => subject(*who).is_some_and(|facts| facts.riding),
            HitRequirement::IsPlayer { subject: who } => subject(*who).is_some_and(|facts| facts.player.is_some()),
            HitRequirement::GameModeIn { subject: who, modes } => {
                subject(*who).and_then(|facts| facts.player).is_some_and(|(mode, _)| modes.contains(&GAME_MODES[usize::from(mode)]))
            }
            HitRequirement::FoodLevel { subject: who, min, max } => subject(*who)
                .and_then(|facts| facts.player)
                .is_some_and(|(_, food)| min.is_none_or(|min| min <= food) && max.is_none_or(|max| food <= max)),
            HitRequirement::Not(terms) => !terms.iter().all(|term| self.requirement_holds(level, (term, enchantment_level), scene)),
            HitRequirement::AnyOf(alternatives) => alternatives
                .iter()
                .any(|terms| terms.iter().all(|term| self.requirement_holds(level, (term, enchantment_level), scene))),
            HitRequirement::Loot(json) => self.loot_requirement_holds(level, (json, enchantment_level), scene),
            HitRequirement::Chance(_) => false,
        }
    }

    fn loot_requirement_holds(&mut self, level: usize, (json, enchantment_level): (&'static str, i32), scene: &Scene) -> bool {
        let Some(condition) = enchantment_condition(json) else {
            return false;
        };
        let facts = |facts: Option<&Facts>| facts.and_then(|facts| self.loot_facts(Target::of(level, facts.member)));
        let this = facts(scene.this);
        let params = EntityParams {
            this_absent: this.is_none(),
            this: this.unwrap_or_default(),
            attacker: facts(scene.attacker),
            direct_attacker: facts(scene.direct),
            damage_type: scene.damage,
            ..EntityParams::default()
        };
        let enchanted = EnchantedUse { enchantment: Enchanted { level: enchantment_level, active: None }, state: scene.block };
        let place = &mut self.shared.world.levels[level];
        let mut random = place.random.clone();
        let holds = place.enchanted_holds(condition, scene.origin, &params, &enchanted, &mut random);
        place.random = random;
        holds
    }

    fn apply_enchanted_hit(&mut self, level: usize, (hit, enchantment_level): (&'static ConditionalHit, i32), scene: &Scene, (target, at): (&Facts, [f64; 3])) {
        if !hit.requirements.iter().all(|requirement| self.requirement_holds(level, (requirement, enchantment_level), scene)) {
            return;
        }
        let item = Use { wielded: scene.wielded, owner: scene.owner };
        for effect in hit.effects {
            self.run_entity_effect(level, (effect, enchantment_level), &item, (&target.subject(), at));
        }
    }

    fn victim_equipment(&self, level: usize, victim: Member) -> Vec<(EquipmentSlot, ItemStack)> {
        let worn = |slot: EquipmentSlot| match victim {
            Member::Player(connection) => self.player(connection).and_then(|player| player.equipped(slot)).cloned(),
            Member::Entity(id) => self.entities[level].get(id).and_then(mob::state).and_then(|mob| mob.equipment.get(slot)).cloned(),
        };
        EquipmentSlot::VALUES.into_iter().filter_map(|slot| worn(slot).filter(|stack| !stack.is_empty()).map(|stack| (slot, stack))).collect()
    }

    fn run_post_attack(&mut self, level: usize, (stack, slot): (&ItemStack, Option<EquipmentSlot>), enchanted: HitTarget, scene: &Scene) {
        let enchantments = match slot {
            Some(slot) => stack.enchantments_in(slot),
            None => stack.enchantments(),
        };
        for (enchantment, enchantment_level) in enchantments {
            for targeted in enchantment_attributes(enchantment).post_attack.iter().filter(|targeted| targeted.enchanted == enchanted) {
                let target = match targeted.affected {
                    HitTarget::Attacker => scene.attacker,
                    HitTarget::DamagingEntity => scene.direct,
                    HitTarget::Victim => scene.this,
                };
                if let Some(target) = target {
                    self.apply_enchanted_hit(level, (&targeted.hit, enchantment_level), scene, (target, target.position));
                }
            }
        }
    }

    pub(in crate::game) fn post_attack_effects(&mut self, level: usize, victim: Member, source: &DamageSource) {
        let weapon = source.causing.as_ref().and_then(|culprit| self.entities[level].member(culprit.entity_id)).and_then(|attacker| self.weapon_of(level, attacker));
        self.post_attack_with_item(level, victim, source, weapon.as_ref().map(Weapon::Held), false);
    }

    pub(in crate::game) fn post_attack_with_item(&mut self, level: usize, victim: Member, source: &DamageSource, weapon: Option<Weapon>, attackerless: bool) {
        let victim_id = match victim {
            Member::Player(connection) => self.player(connection).map(|player| player.entity_id()),
            Member::Entity(id) => Some(id),
        };
        let Some(victim_facts) = victim_id.and_then(|id| self.facts(level, id)) else {
            return;
        };
        let attacker = source.causing.as_ref().and_then(|culprit| self.facts(level, culprit.entity_id));
        let direct = source.direct.as_ref().and_then(|culprit| self.facts(level, culprit.entity_id));
        let victim_culprit = self.culprit_of_member(level, victim);
        for (slot, stack) in self.victim_equipment(level, victim) {
            let scene = Scene {
                this: Some(&victim_facts),
                attacker: attacker.as_ref(),
                direct: direct.as_ref(),
                origin: victim_facts.position,
                direct_hit: is_direct(source),
                wielded: Some(InUse::Worn(Wielded { owner: victim, slot })),
                owner: victim_culprit.as_ref(),
                damage: Some(source.kind),
                block: None,
            };
            self.run_post_attack(level, (&stack, Some(slot)), HitTarget::Victim, &scene);
        }
        let Some(weapon) = weapon else {
            return;
        };
        let living_cause = source.causing.as_ref().is_some_and(|culprit| culprit.living);
        if (attacker.is_none() || !living_cause) && !attackerless {
            return;
        }
        let holder = attacker.as_ref().filter(|_| living_cause).map(|attacker| attacker.member);
        let (stack, wielded) = match (weapon, holder) {
            (Weapon::Held(stack), Some(holder)) => (stack, Some(InUse::Worn(Wielded { owner: holder, slot: EquipmentSlot::MainHand }))),
            (Weapon::Held(stack), None) => (stack, None),
            (Weapon::Fired(stack, projectile), Some(holder)) => (stack, Some(InUse::Fired(Fired { projectile, stack: FiredStack::Weapon, on_break: FiredBreak::Equipped(holder) }))),
            (Weapon::Fired(stack, projectile), None) => (stack, Some(InUse::Fired(Fired { projectile, stack: FiredStack::Weapon, on_break: FiredBreak::Own }))),
        };
        let scene = Scene {
            this: Some(&victim_facts),
            attacker: attacker.as_ref(),
            direct: direct.as_ref(),
            origin: victim_facts.position,
            direct_hit: is_direct(source),
            wielded,
            owner: source.causing.as_ref().filter(|_| living_cause),
            damage: Some(source.kind),
            block: None,
        };
        self.run_post_attack(level, (stack, holder.map(|_| EquipmentSlot::MainHand)), HitTarget::Attacker, &scene);
    }

    pub(in crate::game) fn post_piercing_attack(&mut self, level: usize, attacker: Member) {
        let found = match attacker {
            Member::Player(origin) => self.player(origin).map(|player| (player.entity_id(), player.weapon())),
            Member::Entity(id) => self.entities[level].get(id).map(|entity| (id, mob::main_hand(entity).cloned().unwrap_or_else(ItemStack::empty))),
        };
        let Some((id, weapon)) = found else {
            return;
        };
        let Some(user) = self.facts(level, id) else {
            return;
        };
        let owner = self.culprit_of_member(level, attacker);
        let scene = Scene {
            this: Some(&user),
            attacker: None,
            direct: None,
            origin: user.position,
            direct_hit: true,
            wielded: Some(InUse::Worn(Wielded { owner: attacker, slot: EquipmentSlot::MainHand })),
            owner: owner.as_ref(),
            damage: None,
            block: None,
        };
        for (enchantment, enchantment_level) in weapon.enchantments_in(EquipmentSlot::MainHand) {
            for hit in enchantment_attributes(enchantment).post_piercing_attack {
                self.apply_enchanted_hit(level, (hit, enchantment_level), &scene, (&user, user.position));
            }
        }
    }

    pub(in crate::game) fn player_hit_block(&mut self, origin: ConnectionId, pos: [i32; 3], state: BlockState) {
        let Some((level, id, weapon)) = self.player(origin).map(|player| (player.level_index(), player.entity_id(), player.weapon())) else {
            return;
        };
        let Some(user) = self.facts(level, id) else {
            return;
        };
        let owner = self.culprit_of_member(level, Member::Player(origin));
        let center = pos.map(|axis| f64::from(axis) + 0.5);
        let scene = Scene {
            this: Some(&user),
            attacker: None,
            direct: None,
            origin: center,
            direct_hit: true,
            wielded: Some(InUse::Worn(Wielded { owner: Member::Player(origin), slot: EquipmentSlot::MainHand })),
            owner: owner.as_ref(),
            damage: None,
            block: Some(state),
        };
        for (enchantment, enchantment_level) in weapon.enchantments() {
            for hit in enchantment_attributes(enchantment).hit_block {
                self.apply_enchanted_hit(level, (hit, enchantment_level), &scene, (&user, center));
            }
        }
    }

    pub(in crate::game) fn launch_entity(&mut self, level: usize, entity: Entity, item: &ItemStack) {
        let projectile = entity.id;
        self.spawn_entity(level, entity);
        self.projectile_spawned(level, projectile, item);
    }

    pub(in crate::game) fn projectile_spawned(&mut self, level: usize, projectile: i32, item: &ItemStack) {
        self.spawning_item = Some(item.clone());
        self.run_spawned_effects(level, item, Fired { projectile, stack: FiredStack::Spawn, on_break: FiredBreak::Nothing });
        self.spawning_item = None;
        let weapon = self.entities[level].get(projectile).and_then(|entity| match &entity.behavior {
            Behavior::Arrow(arrow) => arrow.weapon.clone(),
            _ => None,
        });
        if let Some(weapon) = weapon.filter(|weapon| !weapon.is_empty() && weapon.item != item.item) {
            self.run_spawned_effects(level, &weapon, Fired { projectile, stack: FiredStack::Weapon, on_break: FiredBreak::Own });
        }
    }

    fn run_spawned_effects(&mut self, level: usize, stack: &ItemStack, fired: Fired) {
        let Some(this) = self.facts(level, fired.projectile) else {
            return;
        };
        let owner = self.entities[level].get(fired.projectile).and_then(projectile_owner);
        let owner = owner.and_then(|owner| self.culprit_of(level, owner)).filter(|owner| owner.mob || owner.player);
        let scene = Scene { this: Some(&this), attacker: None, direct: None, origin: this.position, direct_hit: true, wielded: Some(InUse::Fired(fired)), owner: owner.as_ref(), damage: None, block: None };
        for (enchantment, enchantment_level) in stack.enchantments() {
            for hit in enchantment_attributes(enchantment).projectile_spawned {
                self.apply_enchanted_hit(level, (hit, enchantment_level), &scene, (&this, this.position));
            }
        }
    }

    pub(in crate::game) fn hit_block_effects(&mut self, level: usize, projectile: i32, strike: &BlockStrike) {
        let Some(this) = self.facts(level, projectile) else {
            return;
        };
        let owner = strike.owner.and_then(|owner| self.culprit_of(level, owner)).filter(|owner| owner.mob || owner.player);
        let block = Some(self.shared.world.levels[level].block(strike.position.map(floor)));
        let scene = Scene { this: Some(&this), attacker: None, direct: None, origin: strike.position, direct_hit: true, wielded: Some(InUse::Fired(Fired { projectile, stack: FiredStack::Weapon, on_break: FiredBreak::Own })), owner: owner.as_ref(), damage: None, block };
        for (enchantment, enchantment_level) in strike.weapon.enchantments() {
            for hit in enchantment_attributes(enchantment).hit_block {
                self.apply_enchanted_hit(level, (hit, enchantment_level), &scene, (&this, strike.position));
            }
        }
    }
}
