use crate::outbox::Outbox;
use calcite_data::attribute_ids::LUCK;
use calcite_data::damage_tags::NO_ANGER;
use calcite_data::damage_type_ids::WIND_CHARGE;
use calcite_data::{DamageScaling, DamageTypeData, damage_types, entity_type_id};
use calcite_items::{EquipmentSlot, ItemStack, Patch};
use calcite_loot::{EntityFacts, EntityState};
use crate::game::entities::loot_facts::custom_data_component;
use super::Pose;
use calcite_nbt::{Compound, Tag};
use calcite_world::SavedPlayer;


use super::advancements::{KillingBlow, Hurt};
use super::combat_tracker::CombatTracker;
use super::PlayListener;
use super::scores::Scores;
use crate::game::Shared;
use crate::game::commands::profile_tag;
use crate::world::block_entities::components::read;
use crate::game::item_display::display_name;

const ITEM_REGISTRY: &str = "minecraft:item";
const KNOCKS_BACK_AT_ZERO_DAMAGE: &str = "minecraft:knocks_back_players_even_with_zero_damage";
const LAST_HURT_BY_PLAYER: &str = "last_hurt_by_player";
const LAST_HURT_BY_PLAYER_TIME: &str = "last_hurt_by_player_memory_time";
const LAST_HURT_BY_MOB: &str = "last_hurt_by_mob";
const TICKS_SINCE_HURT_BY_MOB: &str = "ticks_since_last_hurt_by_mob";
const LAST_DEATH_LOCATION: &str = "LastDeathLocation";
const PLAYER_TYPE: &str = "minecraft:player";
pub const WORN_SLOTS: [EquipmentSlot; 6] = [EquipmentSlot::Chest, EquipmentSlot::Legs, EquipmentSlot::Feet, EquipmentSlot::Body, EquipmentSlot::Saddle, EquipmentSlot::OffHand];
const PROFILE: &str = "minecraft:profile";
const ENTITY_TYPES: &str = "minecraft:entity_type";
const NO_ANGER_FROM_WIND_CHARGE: &str = "minecraft:no_anger_from_wind_charge";

impl PlayListener {
    pub fn loot_facts(&self, shared: &Shared) -> EntityFacts {
        let kind = entity_type_id(PLAYER_TYPE).expect("vanilla has players") as u32;
        let empty = || ItemStack::new(0, 0, Patch::default());
        let mut facts = EntityFacts {
            kind,
            on_fire: self.timers.fire > 0,
            mainhand: Some(self.inventory.item_by_slot(EquipmentSlot::MainHand).cloned().unwrap_or_else(empty)),
            head: Some(self.inventory.item_by_slot(EquipmentSlot::Head).cloned().unwrap_or_else(empty)),
            worn: Some(Box::new(WORN_SLOTS.map(|slot| self.inventory.item_by_slot(slot).cloned().unwrap_or_else(empty)))),
            position: self.movement.body.position,
            living: true,
            state: EntityState {
                on_ground: self.movement.body.on_ground,
                crouching: self.entity_data.pose() == Pose::Crouching,
                sprinting: self.entity_data.sprinting(),
                swimming: self.entity_data.swimming(),
                flying: self.entity_data.fall_flying() || self.abilities.flying(),
                fall_flying: self.entity_data.fall_flying(),
                in_water: self.in_water(),
                motion: self.movement.known_movement(),
                fall_distance: self.movement.body.fall_distance,
                tick_count: self.timers.age as i32,
                support: self.movement.body.support(),
            },
            effects: self.effects.loot_facts(),
            components: vec![custom_data_component(None)],
            tags: self.entity_tags().into_iter().map(str::to_owned).collect(),
            profile: read(PROFILE, &Tag::Compound(profile_tag(&self.profile))),
            score_name: self.profile.name.clone(),
            uuid: self.profile.id,
            dimension: Some(shared.world.levels[self.level].name.clone()),
            saved: calcite_loot::loot_reads().entity_data.then(|| self.entity_data(shared, &self.store_facts.attached, &|_| true)),
            slots: if calcite_loot::loot_reads().slots { self.slot_items() } else { calcite_loot::SlotItems::default() },
            player: calcite_loot::loot_reads().player.then(|| Box::new(self.player_facts())),
            ..EntityFacts::default()
        };
        crate::game::loot_facts::Relations::riding(self.store_facts.vehicle.clone()).attach(&mut facts);
        facts
    }

    pub fn luck(&self) -> f32 {
        self.attributes.value(LUCK) as f32
    }

    pub fn last_hurt_by_mob(&self) -> Option<u128> {
        self.combat.last_hurt_by_mob.map(|(uuid, _)| uuid)
    }

    pub fn hurt_by_mob_since(&self) -> (i32, i32) {
        (self.combat.last_hurt_by_mob_stamp as i32, self.timers.age as i32)
    }
}

pub struct Arena<'a, 'b> {
    pub commands: &'a Outbox,
    pub shared: &'a Shared,
    pub scores: &'a mut Scores<'b>,
}

impl Culprit {
    pub fn living(&self) -> bool {
        self.living
    }

    pub fn facts(&self) -> EntityFacts {
        EntityFacts { kind: self.kind as u32, position: self.position, mainhand: self.weapon.clone(), score_name: self.score_name.clone(), uuid: self.uuid, ..EntityFacts::default() }
    }

    pub fn held_name(main_hand: Option<&ItemStack>) -> Option<Tag> {
        main_hand.filter(|stack| !stack.is_empty() && stack.has_custom_name()).map(display_name)
    }

    pub fn wielding(mut self, weapon: &ItemStack) -> Culprit {
        if !weapon.is_empty() {
            self.held_name = Culprit::held_name(Some(weapon));
            self.weapon = Some(weapon.clone());
            self.disables_blocking = weapon.disable_blocking_seconds();
        }
        self
    }

    pub fn aimed(mut self, aim: Aim) -> Culprit {
        self.aim = Some(aim);
        self
    }

    pub fn blamed_player(&self) -> Option<(Option<u128>, Option<&Culprit>)> {
        if self.player {
            return Some((Some(self.uuid), Some(self)));
        }
        match self.tamer.as_ref()? {
            Tamer::Owner(owner, credit) => Some((Some(*owner), credit.as_deref())),
            Tamer::Unowned => Some((None, None)),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Aim {
    pub eye: [f64; 3],
    pub look: [f64; 3],
}

impl Aim {
    pub fn of([x, y, z]: [f64; 3], eye_height: f64, [y_rot, x_rot]: [f32; 2]) -> Aim {
        Aim { eye: [x, y + eye_height, z], look: super::body::view_vector(x_rot, y_rot) }
    }
}

#[derive(Clone)]
pub struct Culprit {
    pub aim: Option<Aim>,
    pub entity_id: i32,
    pub kind: usize,
    pub uuid: u128,
    pub score_name: String,
    pub name: Tag,
    pub position: [f64; 3],
    pub creative: bool,
    pub team: Option<String>,
    pub held_name: Option<Tag>,
    pub mob: bool,
    pub living: bool,
    pub player: bool,
    pub may_build: bool,
    pub weapon: Option<ItemStack>,
    pub worn_enchantments: Vec<(u32, i32)>,
    pub loot_facts: Option<std::sync::Arc<EntityFacts>>,
    pub drop_random: Option<std::sync::Arc<std::sync::Mutex<calcite_random::LegacyRandom>>>,
    pub pierces: bool,
    pub disables_blocking: f32,
    pub throws: Option<f64>,
    pub projectile_fire: Option<bool>,
    pub tamer: Option<Tamer>,
}

#[derive(Clone)]
pub enum Tamer {
    Unowned,
    Owner(u128, Option<Box<Culprit>>),
}

#[derive(Clone)]
pub struct DamageSource {
    pub kind: usize,
    pub causing: Option<Culprit>,
    pub direct: Option<Culprit>,
    pub position: Option<[f64; 3]>,
    pub projectile_motion: Option<[f64; 2]>,
    pub burning_arrow: Option<[f64; 3]>,
}

impl DamageSource {
    pub fn blow(&self) -> KillingBlow {
        KillingBlow { kind: self.kind as u32, source: self.causing.as_ref().map(Culprit::facts), direct: self.direct.as_ref().map(Culprit::facts) }
    }

    pub fn catalyst_blow(&self) -> crate::world::game_events::Blow {
        let uuid = |culprit: &Option<Culprit>| culprit.as_ref().map(|culprit| culprit.uuid);
        crate::world::game_events::Blow { kind: self.kind as u32, causing: uuid(&self.causing), direct: uuid(&self.direct) }
    }

    pub fn of(kind: usize) -> DamageSource {
        DamageSource {
            kind,
            causing: None,
            direct: None,
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        }
    }

    pub fn data(&self) -> &'static DamageTypeData {
        &damage_types()[self.kind]
    }

    pub fn is(&self, tag: calcite_data::DamageTag) -> bool {
        self.data().is(tag)
    }

    pub fn knocks_back_at_zero_damage(&self) -> bool {
        let weapon = self.direct.as_ref().and_then(|direct| direct.weapon.as_ref());
        weapon.is_some_and(|weapon| calcite_data::tagged(ITEM_REGISTRY, KNOCKS_BACK_AT_ZERO_DAMAGE, weapon.item))
    }

    pub fn hurt(&self, (dealt, taken, blocked): (f32, f32, bool)) -> Hurt {
        Hurt { dealt, taken, blocked, blow: self.blow() }
    }

    pub fn player_cause(&self) -> Option<u128> {
        self.causing.as_ref().filter(|causing| causing.player).map(|causing| causing.uuid)
    }

    pub fn source_position(&self) -> Option<[f64; 3]> {
        self.position.or_else(|| self.direct.as_ref().map(|direct| direct.position))
    }

    pub fn knockback_direction(&self, [x, _, z]: [f64; 3]) -> (f64, f64) {
        if let Some([dx, dz]) = self.projectile_motion {
            return (-dx, -dz);
        }
        match self.source_position() {
            Some(position) => (position[0] - x, position[2] - z),
            None => (0.0, 0.0),
        }
    }

    pub fn scales_with_difficulty(&self) -> bool {
        match self.data().scaling {
            DamageScaling::Never => false,
            DamageScaling::WhenCausedByLivingNonPlayer => self.causing.as_ref().is_some_and(|causing| causing.living && !causing.player),
            DamageScaling::Always => true,
        }
    }

    pub fn angers(&self, victim_kind: usize) -> bool {
        !self.is(NO_ANGER) && !(self.kind == WIND_CHARGE.get() && calcite_data::tagged(ENTITY_TYPES, NO_ANGER_FROM_WIND_CHARGE, victim_kind as u32))
    }

    pub fn is_creative_player(&self) -> bool {
        self.causing.as_ref().is_some_and(|causing| causing.creative)
    }

    pub fn is_direct(&self) -> bool {
        self.causing.as_ref().map(|causing| causing.entity_id) == self.direct.as_ref().map(|direct| direct.entity_id)
    }
}

pub struct DeathPlace {
    pub dimension: String,
    pub position: [i32; 3],
}

#[derive(Clone, Default)]
pub struct Attackers {
    pub mob: Option<(Culprit, bool)>,
    pub player: Option<Culprit>,
    pub tracked: Vec<Culprit>,
}

pub struct Combat {
    pub damage_cooldown: i32,
    pub last_hurt: f32,
    pub hurt_dir: f32,
    pub death_time: i32,
    pub removed: bool,
    pub sync_velocity: bool,
    pub last_hurt_by_player: Option<(u128, i32)>,
    pub last_hurt_by_mob: Option<(u128, u32)>,
    pub last_hurt_by_mob_stamp: u32,
    pub last_hurt_mob: Option<(i32, u32)>,
    pub last_damage: Option<(usize, i64)>,
    pub last_blow: Option<(crate::world::game_events::Blow, i64)>,
    pub last_blow_worn: Option<Vec<(u32, i32)>>,
    pub attackers: Attackers,
    pub last_death: Option<DeathPlace>,
    pub tracker: CombatTracker,
    pub experience_consumed: bool,
}

fn uuid_of(tag: Option<&Tag>) -> Option<u128> {
    let Some(Tag::IntArray(parts)) = tag else {
        return None;
    };
    let [a, b, c, d] = parts[..] else {
        return None;
    };
    Some([a, b, c, d].iter().fold(0u128, |uuid, part| (uuid << 32) | u128::from(*part as u32)))
}

impl Combat {
    pub fn load(saved: Option<&SavedPlayer>, kept: &mut Compound) -> Combat {
        let player = uuid_of(kept.get(LAST_HURT_BY_PLAYER));
        let player_time = kept.int(LAST_HURT_BY_PLAYER_TIME).unwrap_or(0);
        let mob = uuid_of(kept.get(LAST_HURT_BY_MOB));
        let mob_ticks = kept.int(TICKS_SINCE_HURT_BY_MOB).unwrap_or(0);
        let last_death = kept.compound(LAST_DEATH_LOCATION).and_then(|place| {
            let dimension = place.string("dimension")?.to_owned();
            let [x, y, z] = place.int_array("pos")? else {
                return None;
            };
            Some(DeathPlace {
                dimension,
                position: [*x, *y, *z],
            })
        });
        for key in [LAST_HURT_BY_PLAYER, LAST_HURT_BY_PLAYER_TIME, LAST_HURT_BY_MOB, TICKS_SINCE_HURT_BY_MOB, LAST_DEATH_LOCATION] {
            kept.remove(key);
        }
        Combat {
            damage_cooldown: 0,
            last_hurt: 0.0,
            hurt_dir: 0.0,
            death_time: saved.and_then(|saved| saved.death_time).map_or(0, i32::from),
            removed: false,
            sync_velocity: false,
            last_hurt_by_player: player.map(|uuid| (uuid, player_time)),
            last_hurt_by_mob: mob.map(|uuid| (uuid, 0u32.wrapping_sub(mob_ticks as u32))),
            last_hurt_by_mob_stamp: 0u32.wrapping_sub(mob_ticks as u32),
            last_hurt_mob: None,
            last_damage: None,
            last_blow: None,
            last_blow_worn: None,
            attackers: Attackers::default(),
            last_death,
            tracker: CombatTracker::default(),
            experience_consumed: false,
        }
    }

    pub fn reborn(last_death: Option<DeathPlace>) -> Combat {
        let mut combat = Combat::load(None, &mut Compound::new());
        combat.last_death = last_death;
        combat
    }

    pub fn save(&self, age: u32, out: &mut Compound) {
        if let Some((uuid, memory)) = self.last_hurt_by_player {
            out.insert(LAST_HURT_BY_PLAYER.to_owned(), Tag::from_uuid(uuid));
            out.insert(LAST_HURT_BY_PLAYER_TIME.to_owned(), Tag::Int(memory));
        }
        if let Some((uuid, stamp)) = self.last_hurt_by_mob {
            out.insert(LAST_HURT_BY_MOB.to_owned(), Tag::from_uuid(uuid));
            out.insert(TICKS_SINCE_HURT_BY_MOB.to_owned(), Tag::Int(age.wrapping_sub(stamp) as i32));
        }
        if let Some(place) = &self.last_death {
            let mut location = Compound::new();
            location.insert("dimension".to_owned(), Tag::String(place.dimension.clone()));
            location.insert("pos".to_owned(), Tag::IntArray(place.position.to_vec()));
            out.insert(LAST_DEATH_LOCATION.to_owned(), Tag::Compound(location));
        }
    }

    pub fn tick_memories(&mut self, age: u32, hurt_by_mob_timeout: u32) {
        match &mut self.last_hurt_by_player {
            Some((_, memory)) if *memory > 0 => *memory -= 1,
            _ => self.last_hurt_by_player = None,
        }
        if let Some((uuid, stamp)) = self.last_hurt_by_mob
            && let Some((found, alive)) = &self.attackers.mob
            && found.uuid == uuid
            && (!*alive || age.wrapping_sub(stamp) > hurt_by_mob_timeout)
        {
            self.last_hurt_by_mob = None;
            self.last_hurt_by_mob_stamp = age;
        }
    }

    pub fn remember(&mut self, culprit: &Culprit, age: u32, memory: i32, anger: bool) {
        if anger && culprit.living() {
            self.last_hurt_by_mob = Some((culprit.uuid, age));
            self.last_hurt_by_mob_stamp = age;
            self.attackers.mob = Some((culprit.clone(), true));
        }
        if let Some((blamed, credit)) = culprit.blamed_player() {
            self.last_hurt_by_player = blamed.map(|uuid| (uuid, memory));
            self.attackers.player = credit.cloned();
        }
    }

    pub fn kill_credit(&self) -> Option<&Culprit> {
        if let Some((uuid, _)) = self.last_hurt_by_player {
            return self.attackers.player.as_ref().filter(|credit| credit.uuid == uuid);
        }
        let (uuid, _) = self.last_hurt_by_mob?;
        self.attackers.mob.as_ref().map(|(credit, _)| credit).filter(|credit| credit.uuid == uuid)
    }
}
