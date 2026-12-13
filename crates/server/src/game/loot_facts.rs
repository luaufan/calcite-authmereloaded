use calcite_loot::{EntityFacts, LightningFacts, SlotItems};

use super::Game;
use super::commands::Target;
use super::enchanted::{EQUIPMENT_DROPS, wears_equipment_drops};
use calcite_random::LegacyRandom;
use super::play::{DamageSource, KillingBlow};
use super::entities::mob;
use super::entities::slot_items::entity_slots;

#[derive(Clone, Default)]
pub struct Relations {
    vehicle: Option<Box<EntityFacts>>,
    passengers: Vec<EntityFacts>,
    target: Option<Box<EntityFacts>>,
}

impl Relations {
    pub fn riding(vehicle: Option<Box<EntityFacts>>) -> Relations {
        Relations { vehicle, ..Relations::default() }
    }

    pub fn attach(self, facts: &mut EntityFacts) {
        let related = self.vehicle.is_some() || !self.passengers.is_empty() || self.target.is_some();
        facts.vehicle = self.vehicle;
        facts.passengers = self.passengers;
        facts.target = self.target;
        if !related {
            return;
        }
        let live = EntityFacts { vehicle: None, passengers: Vec::new(), target: None, lightning: None, ..facts.clone() };
        for related in facts.vehicle.as_deref_mut().into_iter().chain(&mut facts.passengers).chain(facts.target.as_deref_mut()) {
            relink_self(related, &live);
        }
    }
}

fn relink_self(facts: &mut EntityFacts, live: &EntityFacts) {
    if facts.uuid == live.uuid {
        let (vehicle, passengers, target, lightning) = (facts.vehicle.take(), std::mem::take(&mut facts.passengers), facts.target.take(), facts.lightning.take());
        *facts = EntityFacts { vehicle, passengers, target, lightning, ..live.clone() };
    }
    for related in facts.vehicle.as_deref_mut().into_iter().chain(&mut facts.passengers).chain(facts.target.as_deref_mut()) {
        relink_self(related, live);
    }
}

pub struct OwnParts {
    relations: Relations,
    saved_passengers: Option<calcite_nbt::Tag>,
}

impl OwnParts {
    pub fn complete(&self, facts: &mut EntityFacts) {
        if let (Some(saved), Some(passengers)) = (facts.saved.as_mut(), self.saved_passengers.as_ref()) {
            saved.insert(PASSENGERS.to_owned(), passengers.clone());
        }
        self.relations.clone().attach(facts);
    }
}

const PASSENGERS: &str = "Passengers";

impl Game {
    pub(in crate::game) fn loot_facts(&self, target: Target) -> Option<EntityFacts> {
        let mut facts = self.related_facts(target)?;
        if let (true, Target::Player(id), Some(player)) = (calcite_loot::loot_reads().looking_at, target, facts.player.as_mut()) {
            player.looking_at = self.looking_at_facts(id, None);
        }
        Some(facts)
    }

    pub(in crate::game) fn with_drop_facts(&mut self, source: &DamageSource) -> Option<DamageSource> {
        let attacker = source.causing.as_ref().filter(|attacker| attacker.living && wears_equipment_drops(&attacker.worn_enchantments))?;
        let random = self.culprit_random(attacker.uuid).map(|random| std::sync::Arc::new(std::sync::Mutex::new(random)));
        let reads = calcite_data::reads_loot(&attacker.worn_enchantments, EQUIPMENT_DROPS);
        let mut detailed = source.clone();
        for culprit in [detailed.causing.as_mut(), detailed.direct.as_mut()].into_iter().flatten().filter(|_| reads) {
            culprit.loot_facts = self.target_by_uuid(culprit.uuid).and_then(|target| self.loot_facts(target)).map(std::sync::Arc::new);
        }
        if let Some(causing) = detailed.causing.as_mut() {
            causing.drop_random = random;
        }
        Some(detailed)
    }

    fn culprit_random(&mut self, uuid: u128) -> Option<LegacyRandom> {
        match self.target_by_uuid(uuid)? {
            Target::Player(connection) => self.player_mut(connection).map(|player| player.random().clone()),
            Target::Entity(level, id) => self.entities[level].get(id).map(|entity| entity.random.clone()),
        }
    }

    pub(in crate::game) fn return_drop_random(&mut self, source: &DamageSource) {
        let Some(causing) = source.causing.as_ref() else {
            return;
        };
        let Some(random) = causing.drop_random.as_ref().map(|random| random.lock().expect("a drop random is never poisoned").clone()) else {
            return;
        };
        match self.target_by_uuid(causing.uuid) {
            Some(Target::Player(connection)) => {
                if let Some(player) = self.player_mut(connection) {
                    *player.random() = random;
                }
            }
            Some(Target::Entity(level, id)) => {
                if let Some(entity) = self.entities[level].get_mut(id) {
                    entity.random = random;
                }
            }
            None => {}
        }
    }

    pub(in crate::game) fn full_blow(&self, blow: &KillingBlow) -> KillingBlow {
        let full = |culprit: &Option<EntityFacts>| {
            culprit.as_ref().map(|culprit| self.target_by_uuid(culprit.uuid).and_then(|target| self.loot_facts(target)).unwrap_or_else(|| culprit.clone()))
        };
        KillingBlow { kind: blow.kind, source: full(&blow.source), direct: full(&blow.direct) }
    }

    pub(super) fn related_facts(&self, target: Target) -> Option<EntityFacts> {
        self.facts_to_depth(target, calcite_loot::loot_reads().relation_depth)
    }

    pub(super) fn facts_to_depth(&self, target: Target, depth: u8) -> Option<EntityFacts> {
        let mut facts = self.own_facts(target)?;
        if calcite_loot::loot_reads().lightning {
            facts.lightning = self.lightning_facts(target, depth.checked_sub(1)).map(Box::new);
        }
        self.relations(target, depth).attach(&mut facts);
        Some(facts)
    }

    pub(super) fn relations(&self, target: Target, depth: u8) -> Relations {
        let Some(below) = depth.checked_sub(1) else {
            return Relations::default();
        };
        let reads = calcite_loot::loot_reads();
        let related = |other: Target| self.facts_to_depth(other, below);
        Relations {
            vehicle: reads.vehicle.then(|| self.vehicle_of(target).and_then(related).map(Box::new)).flatten(),
            passengers: match reads.passengers {
                true => self.passengers_of(target).into_iter().filter_map(related).collect(),
                false => Vec::new(),
            },
            target: reads.targets.then(|| self.mob_target(target).and_then(related).map(Box::new)).flatten(),
        }
    }

    pub(in crate::game) fn target_slots(&self, target: Target) -> SlotItems {
        let slots = match target {
            Target::Player(id) => self.player(id).map(|player| player.slot_items()),
            Target::Entity(level, id) => self.entities.get(level).and_then(|store| store.get(id)).map(entity_slots),
        };
        slots.unwrap_or_default()
    }

    fn own_facts(&self, target: Target) -> Option<EntityFacts> {
        let mut facts = self.view(target)?.loot_facts(&self.shared);
        if calcite_loot::loot_reads().entity_data {
            facts.saved = self.target_data(target);
        }
        Some(facts)
    }

    pub(in crate::game) fn complete_own_facts(&self, level: usize, id: i32, facts: &mut EntityFacts) {
        self.own_parts(level, id).complete(facts);
    }

    pub(in crate::game) fn own_parts(&self, level: usize, id: i32) -> OwnParts {
        let relations = self.relations(Target::Entity(level, id), calcite_loot::loot_reads().relation_depth);
        OwnParts { relations, saved_passengers: self.entities[level].passengers_tag(id) }
    }

    pub(in crate::game) fn take_related(&mut self, level: usize, id: i32) -> Option<Box<super::entities::Entity>> {
        let parts = self.taken_parts(level, id);
        let mut entity = self.entities[level].take(id)?;
        entity.own_parts = parts;
        Some(entity)
    }

    fn taken_parts(&self, level: usize, id: i32) -> Option<Box<OwnParts>> {
        let entity = self.entities[level].get(id)?;
        if entity.vehicle.is_none() && entity.passengers.is_empty() && mob::state(entity).is_none_or(|mob| mob.target.is_none()) {
            return None;
        }
        let reads = calcite_loot::loot_reads();
        let wanted = reads.relation_depth > 0 || (reads.entity_data && !entity.passengers.is_empty());
        wanted.then(|| Box::new(self.own_parts(level, id)))
    }

    fn lightning_facts(&self, target: Target, below: Option<u8>) -> Option<LightningFacts> {
        let Target::Entity(level, id) = target else {
            return None;
        };
        let store = &self.entities[level];
        let (fire, hit) = super::entities::lightning::bolt_record(store.get(id)?)?;
        let struck = match below {
            Some(below) => hit.iter().filter_map(|member| self.facts_to_depth(Target::of(level, *member), below)).collect(),
            None => Vec::new(),
        };
        Some(LightningFacts { fire, struck })
    }

    fn level_of(&self, target: Target) -> Option<usize> {
        match target {
            Target::Player(id) => self.player(id).map(|player| player.level_index()),
            Target::Entity(level, _) => Some(level),
        }
    }

    fn vehicle_of(&self, target: Target) -> Option<Target> {
        let level = self.level_of(target)?;
        let vehicle = match target {
            Target::Player(id) => self.player(id)?.vehicle()?,
            Target::Entity(level, id) => self.entities[level].get(id)?.vehicle?,
        };
        Some(Target::Entity(level, vehicle))
    }

    pub(super) fn player_vehicle_facts(&self, id: crate::messages::ConnectionId) -> Option<Box<EntityFacts>> {
        self.relations(Target::Player(id), calcite_loot::loot_reads().relation_depth).vehicle
    }

    fn passengers_of(&self, target: Target) -> Vec<Target> {
        let (Some(level), Target::Entity(_, id)) = (self.level_of(target), target) else {
            return Vec::new();
        };
        let store = &self.entities[level];
        let passengers = store.get(id).map(|entity| entity.passengers.clone()).unwrap_or_default();
        passengers.into_iter().filter_map(|passenger| store.member(passenger)).map(|member| Target::of(level, member)).collect()
    }

    pub(in crate::game) fn mob_target(&self, target: Target) -> Option<Target> {
        let Target::Entity(level, id) = target else {
            return None;
        };
        let store = &self.entities[level];
        let aimed = mob::state(store.get(id)?)?.target?;
        store.member(aimed).map(|member| Target::of(level, member))
    }
}
