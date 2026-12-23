mod aftermath;
mod allays;
mod tridents;
pub mod arrow;
mod arrow_kills;
mod attacks;
mod block_strikes;
pub mod boat;
pub mod controlling;
mod breeding;
pub mod bullets;
mod carried_blocks;
mod celebrations;
mod cloud;
mod award;
mod converting;
mod copper_golems;
mod zombie_villagers;
mod crossing;
mod crystal;
pub mod cushion;
pub mod display;
mod cube_offspring;
mod cube_strikes;
mod data;
mod alliance;
mod team_bond;
pub use team_bond::{mirrored_team, mirrored_team_of, tame_owner};
mod effect_hooks;
mod loaded_anger;
mod departed;
mod deflecting;
pub use data::{SILENT, default_stack};
mod dismount;
mod drop;
mod entity;
mod entity_load;
pub(crate) mod load_codecs;
pub mod eye;
mod falling;
mod fangs;
pub mod ominous_spawner;
pub mod falling_land;
mod flying;
mod level_airspace;
mod foxes;
mod jumping;
pub mod fishing;
mod grazing;
mod golem_spawns;
mod withers;
mod dragons;
mod dragon_parts;
mod guardian_hits;
mod hatchlings;
pub mod hanging;
mod hurt;
pub mod interaction;
mod inside;
mod item;
mod slot_writes;
mod swings;
mod knot;
mod landing;
pub mod leash;
mod lingering;
pub mod listening;
pub mod minecart;
mod loading;
pub mod loot_facts;
pub mod slot_items;
mod marks;
pub mod tag_index;
pub mod tag_set;
mod members;
mod merchants;
pub mod mob;
pub mod mob_sleep;
mod mob_problems;
mod mob_minds;
mod piglin_anger;
mod mob_teleport;
mod mob_shots;
pub mod mob_crossbow;
mod llamas;
mod witch_throws;
mod soaking;
mod jockeys;
pub use jockeys::{StoreHost, seat};
mod arrivals;
pub use arrivals::Arrivals;
pub use mob_teleport::Scatter;
mod motion;
mod naming;
mod owners;
pub use owners::{ownable_owner, shot_owner_id, traceable_owner};
pub mod projectile;
pub(in crate::game) mod orb;
mod pearls;
mod pets;
pub mod pick_result;
mod picking;
pub use picking::{attackable, collidable, pickable};
pub mod pushing;
mod pistoned;
mod puffer_stings;
pub mod resize;
mod visibility;
mod wardens;
pub mod wire_values;
pub use pistoned::{ignores_pistons, move_by_piston as move_entity_by_piston, move_by_shulker as move_entity_by_shulker, simulated_on_both_sides};
mod portaling;
mod produce;
mod ramming;
mod box_slots;
mod cells;
pub use box_slots::NO_SLOT;
mod reach;
mod riding;
mod rockets;
mod save;
pub use save::Fields;
pub mod untouched;
mod save_problems;
mod roar;
mod spells;
mod splashing;
mod stinging;
mod sulfur_contacts;
mod hives;
mod homes;
pub mod kind_set;
mod stack_components;
mod sections;
mod shooting;
mod states;
mod storage;
mod tnt;
pub mod wetness;
mod sync;
mod teleport;
pub mod lightning;
mod thunder;
mod skeleton_trap;
mod shulkers;
mod effect;
mod tick;
mod ticking;
mod vibrations;
pub mod vehicle;
pub use vibrations::{ENTITY_DAMAGE, ENTITY_DIE, PROJECTILE_LAND, attributed_event, killed_event, block_landed, game_event, game_event_on, projectile_land, projectile_owner, shot, vibration_source};
mod worldgen;

use std::collections::HashMap;

use crate::world::pos_hash::{PosMap, PosSet};

use calcite_data::{entity_type_id, entity_types};
use calcite_random::RandomSource;

use super::Game;
use crate::messages::ConnectionId;
use crate::physics::Aabb;
use super::sounds::{PlacedSound, SoundEvent, sound_packet};
use crate::world::falling::Fall;
use crate::world::tnt::Primed;
use crate::world::interaction::SOUND_SOURCE_BLOCKS;
use kind_set::KindSet;
use sections::{Sections, block_of, section_key};

pub use dismount::{Alighting, Dismounted, dismount_location};
pub use drop::{Dropped, throw_movement};
pub use riding::{can_add_passenger, can_ride, could_accept_passenger, turned};
pub use tnt::prime;
pub use slot_writes::SlotWritten;
pub use crossing::{Arriving, Crossing};
pub use crystal::{CrystalLoss, blast as crystal_blast};
pub use crystal::hide_bottom as hide_crystal_bottom;
pub use entity::{Behavior, Entity, insecure_uuid};
pub use naming::Title;
pub use tick::Effect;
pub use flying::lance_airspace;
use falling::FallingState;
use projectile::{ProjectileState, Throwable};
use tnt::TntState;
use cloud::CloudState;
pub use cloud::{owner as cloud_owner, resize as resize_cloud};
use data::SynchedData;
pub use item::ItemState;
pub use knot::{knot_kind, knot_pos, place as place_knot, position as knot_position, push as push_knot, size as knot_size, tied as knot_tied, untied as knot_untied};
pub use loading::{ENTITY_TYPE_LOGGER, LoadHost, ids_taken, join_loaded_team, load_merged, load_tree, load_tree_reporting, read_kind, report_problems};
pub use worldgen::{NO_INHABITED_TIME, create_structure_entity, finalize_placed, finalize_structure_entity, placed_circumstances};
pub use members::{Member, player_kind};
pub use dragon_parts::DragonPart;
pub use orb::{OrbAwards, OrbState, awarded, unstick_orb};
pub use reach::{Hearer, Hearing, Outlets, Reach, Rival};
pub use tick::{DeathNotice, Heard, HeldStep};
pub use effect_hooks::{DeathHooks, Dying};

const ITEM_ENTITY: &str = "minecraft:item";

pub fn item_kind() -> usize {
    static KIND: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *KIND.get_or_init(|| entity_type_id(ITEM_ENTITY).expect("vanilla has item entities"))
}
const EXPERIENCE_ORB: &str = "minecraft:experience_orb";
const FALLING_BLOCK: &str = "minecraft:falling_block";
const TNT: &str = "minecraft:tnt";
const LIGHTNING_BOLT: &str = "minecraft:lightning_bolt";
const AREA_EFFECT_CLOUD: &str = "minecraft:area_effect_cloud";
const FISHING_BOBBER: &str = "minecraft:fishing_bobber";
const END_CRYSTAL: &str = "minecraft:end_crystal";
const MARKER: &str = "minecraft:marker";
const TNT_PRIMED: &str = "minecraft:entity.tnt.primed";
const FULL_TURN: f32 = 360.0;
const CRYSTAL_TIME_BOUND: i32 = 100_000;
const FORGOTTEN_SLACK: usize = 32;

#[derive(Default)]
pub struct Entities {
    order: Vec<members::Listed>,
    player_order: Vec<i32>,
    members: PosMap<i32, Box<Entity>>,
    by_uuid: HashMap<u128, Vec<i32>>,
    sections: Sections,
    residence: storage::Residence,
    players: PosMap<i32, members::Present>,
    tick_list: ticking::TickList,
    ticking_chunks: crate::world::pos_hash::PosSet<(i32, i32)>,
    visibility: visibility::Visibility,
    reaches: box_slots::Reaches,
    departed: departed::Departed,
    listening: listening::Listening,
    dragon_parts: calcite_java::OpenHashMap<i32, i32>,
    limbs: HashMap<i32, Entity>,
    collidable_count: u32,
    order_version: u64,
    forgotten: Vec<i32>,
    last_forgotten: Option<Box<Entity>>,
    kind_counts: Vec<u32>,
    tag_index: std::cell::RefCell<tag_index::TagIndex>,
}

impl Entities {
    pub fn get(&self, id: i32) -> Option<&Entity> {
        self.members.get(&id).map(|entity| &**entity)
    }

    pub fn search_rank(&self, entity: &Entity) -> crate::world::containers::SearchRank {
        self.sections.search_rank(entity.section, entity.id)
    }

    pub fn all(&self) -> impl Iterator<Item = &Entity> {
        self.members.values().map(|entity| &**entity)
    }

    pub(in crate::game) fn collidables(&self) -> bool {
        self.collidable_count > 0
    }

    pub fn of_kinds(&self, wanted: impl Fn(usize) -> bool) -> impl Iterator<Item = &Entity> {
        let chosen: Vec<bool> = self.kind_counts.iter().enumerate().map(|(kind, &count)| count > 0 && wanted(kind)).collect();
        let listed = if chosen.contains(&true) { self.order.as_slice() } else { &[] };
        listed.iter().filter(move |listed| chosen.get(listed.kind as usize) == Some(&true)).filter_map(|listed| self.get(listed.id))
    }

    pub(in crate::game) fn all_mut(&mut self) -> impl Iterator<Item = &mut Entity> {
        let reaches = &self.reaches;
        self.members
            .values_mut()
            .map(move |entity| reaches.lent(entity))
    }

    pub fn get_mut(&mut self, id: i32) -> Option<&mut Entity> {
        let reaches = &self.reaches;
        self.members.get_mut(&id).map(|entity| reaches.lent(entity))
    }

    pub(in crate::game) fn unmoved_mut(&mut self, id: i32) -> Option<&mut Entity> {
        let reaches = &self.reaches;
        self.members.get_mut(&id).map(|entity| {
            reaches.forget_facts(entity.slot);
            &mut **entity
        })
    }

    pub(in crate::game) fn tracked_mut(&mut self, id: i32) -> Option<&mut dyn crate::game::tracking::Subject> {
        self.members.get_mut(&id).map(|entity| &mut **entity as &mut dyn crate::game::tracking::Subject)
    }

    pub fn has_uuid(&self, uuid: u128) -> bool {
        self.members.values().any(|entity| entity.uuid == uuid)
    }

    pub(in crate::game) fn insert(&mut self, mut entity: Entity) {
        entity.section = section_key(block_of(entity.body.position));
        entity.slot = self.reaches.claim();
        let group = self.sections.insert(entity.section, entity.id, entity.slot, entity.kind);
        self.reaches.join(entity.slot, group);
        self.order.push(members::Listed { id: entity.id, kind: entity.kind as u32, slot: entity.slot });
        self.order_version += 1;
        self.tag_index.get_mut().appended((self.order_version - 1, self.order_version), entity.id, Some(entity.tags.iter()));
        self.start_ticking_in(entity.id, entity.section);
        self.index_parts(&entity);
        let id = entity.id;
        self.by_uuid.entry(entity.uuid).or_default().push(id);
        if self.kind_counts.len() <= entity.kind {
            self.kind_counts.resize(entity.kind + 1, 0);
        }
        self.kind_counts[entity.kind] += 1;
        self.collidable_count += u32::from(collidable_kind(entity.kind));
        self.members.insert(id, Box::new(entity));
        self.listen(id);
    }

    pub(in crate::game) fn take(&mut self, id: i32) -> Option<Box<Entity>> {
        let entity = self.members.remove(&id)?;
        self.reaches.unlist(entity.slot);
        Some(entity)
    }

    pub(in crate::game) fn resettle(&mut self, id: i32) {
        let Some(entity) = self.members.get(&id) else {
            return;
        };
        self.reaches.settle(entity);
        if section_key(block_of(entity.body.position)) != entity.section
            && let Some(entity) = self.take(id)
        {
            self.restore(entity);
        }
    }

    pub(in crate::game) fn restore(&mut self, mut entity: Box<Entity>) {
        entity.own_parts = None;
        self.reaches.settle(&entity);
        self.index_restored_tags(entity.id, &entity.tags);
        let section = section_key(block_of(entity.body.position));
        if section != entity.section {
            self.sections.remove(entity.section, entity.id);
            let group = self.sections.insert(section, entity.id, entity.slot, entity.kind);
            self.reaches.join(entity.slot, group);
            self.follow_section(entity.id, entity.section, section);
            entity.section = section;
            let id = entity.id;
            self.follow_parts(&entity);
            self.members.insert(id, entity);
            self.listen(id);
            return;
        }
        self.follow_parts(&entity);
        self.members.insert(entity.id, entity);
    }

    pub fn forget(&mut self, id: i32) {
        if let Some(entity) = self.members.remove(&id) {
            self.kind_counts[entity.kind] -= 1;
            self.collidable_count -= u32::from(collidable_kind(entity.kind));
            self.unindex_uuid(entity.uuid, id);
            self.tag_index.get_mut().forgotten(self.order_version, id, entity.tags.iter());
            self.unindex_parts(&entity);
            self.stop_listening(id);
            self.departed.depart(&entity);
            self.sections.remove(entity.section, id);
            self.reaches.release(entity.slot);
            self.stop_ticking(id);
            self.forgotten.push(id);
            if self.forgotten.len() >= FORGOTTEN_SLACK {
                let forgotten: crate::world::pos_hash::PosSet<i32> = self.forgotten.drain(..).collect();
                self.drop_absent_from_order(|id| forgotten.contains(id));
            }
            self.last_forgotten = Some(entity);
        }
    }

    pub fn last_forgotten(&self, id: i32) -> Option<&Entity> {
        self.last_forgotten.as_deref().filter(|entity| entity.id == id)
    }

    pub(super) fn drop_absent_from_order(&mut self, candidate: impl Fn(&i32) -> bool) {
        let (members, players) = (&self.members, &self.players);
        let mut removed = Vec::new();
        self.order.retain(|&members::Listed { id, .. }| {
            let kept = !candidate(&id) || members.contains_key(&id) || players.contains_key(&id);
            if !kept {
                removed.push(id);
            }
            kept
        });
        if !removed.is_empty() {
            self.order_version += 1;
            self.tag_index.get_mut().removed((self.order_version - 1, self.order_version), &removed);
        }
    }

    pub fn holds(&self, kind: usize) -> bool {
        self.kind_counts.get(kind).is_some_and(|&count| count > 0)
    }

    pub fn sections_holding(&self, kind: usize) -> PosSet<i64> {
        self.sections.holding(kind)
    }

    pub fn may_hold(area: &Aabb, sections: &PosSet<i64>) -> bool {
        Sections::reaches_any(area, sections)
    }

    pub fn search_with_players(&self, area: &Aabb) -> Vec<i32> {
        let mut found = Vec::new();
        self.sections.visit(area, |section, group, ids, slots, index| {
            let accessible = self.accessible_section(section) && self.section_reaches(group, ids, slots, area);
            self.each_candidate((section, group), (ids, slots), index, area, |at| {
                if slots[at] == NO_SLOT || accessible && self.reaches(ids[at], slots[at], area) {
                    found.push(ids[at]);
                }
            });
        });
        found
    }

    pub fn search_kinds(&self, area: &Aabb, wanted: KindSet) -> Vec<i32> {
        let mut found = Vec::new();
        self.sections.visit_wanted(area, &wanted, |section, group, ids, slots, kinds| {
            let accessible = self.accessible_section(section) && self.section_reaches(group, ids, slots, area);
            for ((&id, &slot), &kind) in ids.iter().zip(slots).zip(kinds) {
                if wanted.contains(usize::from(kind)) && (slot == NO_SLOT || accessible && self.reaches(id, slot, area)) {
                    found.push(id);
                }
            }
        });
        found
    }

    pub fn search_touching(&self, area: &Aabb, rivals: &[Rival]) -> Vec<Member> {
        let mut found = Vec::new();
        self.sections.visit(area, |section, group, ids, slots, _| {
            let accessible = self.accessible_section(section) && self.section_reaches(group, ids, slots, area);
            found.extend(ids.iter().zip(slots).filter_map(|(&id, &slot)| {
                if slot == NO_SLOT {
                    rivals
                        .iter()
                        .find(|rival| rival.entity_id == id)
                        .and_then(|rival| rival.area.intersects(area).then_some(Member::Player(rival.connection)))
                } else {
                    (accessible && self.reaches(id, slot, area)).then_some(Member::Entity(id))
                }
            }));
        });
        found
    }

    pub fn search(&self, area: &Aabb) -> Vec<i32> {
        let mut found = Vec::new();
        self.sections.visit(area, |section, group, ids, slots, index| {
            if self.accessible_section(section) && self.section_reaches(group, ids, slots, area) {
                self.each_candidate((section, group), (ids, slots), index, area, |at| {
                    if self.reaches(ids[at], slots[at], area) {
                        found.push(ids[at]);
                    }
                });
            }
        });
        found
    }

    pub fn search_around(&self, area: &Aabb, me: i32) -> Vec<i32> {
        let mut found = Vec::new();
        self.sections.visit(area, |section, group, ids, slots, _| {
            let accessible = self.accessible_section(section) && self.section_reaches(group, ids, slots, area);
            found.extend(
                ids.iter()
                    .zip(slots)
                    .filter(|&(&id, &slot)| id == me || accessible && self.reaches(id, slot, area))
                    .map(|(&id, _)| id),
            );
        });
        found
    }
}

pub fn create_entity(kind: usize, id: i32) -> Option<Entity> {
    match entity_types()[kind].name {
        ITEM_ENTITY => {
            let (item, data) = ItemState::new();
            let mut entity = Entity::new(id, kind, Behavior::Item(item), data);
            let _bob_offset = entity.random.next_float();
            entity.body.rotation[0] = entity.random.next_float() * FULL_TURN;
            Some(entity)
        }
        EXPERIENCE_ORB => {
            let (orb, data) = OrbState::new();
            Some(Entity::new(id, kind, Behavior::Orb(orb), data))
        }
        FALLING_BLOCK => {
            let (falling, data) = FallingState::new();
            Some(Entity::new(id, kind, Behavior::Falling(falling), data))
        }
        TNT => {
            let (tnt, data) = TntState::new();
            Some(Entity::new(id, kind, Behavior::Tnt(tnt), data))
        }
        AREA_EFFECT_CLOUD => {
            let (cloud, data) = CloudState::new();
            Some(Entity::new(id, kind, Behavior::Cloud(cloud), data))
        }
        LIGHTNING_BOLT => {
            let (bolt, data) = lightning::LightningState::new();
            let mut entity = Entity::new(id, kind, Behavior::Lightning(bolt), data);
            if let Behavior::Lightning(bolt) = &mut entity.behavior {
                bolt.construct(&mut entity.random);
            }
            Some(entity)
        }
        knot::LEASH_KNOT => Some(Entity::new(id, kind, Behavior::Knot(knot::KnotState::new()), data::SynchedData::of_type(kind)?)),
        END_CRYSTAL => {
            let mut crystal = Entity::new(id, kind, Behavior::Crystal, SynchedData::of_type(kind)?);
            let _time = crystal.random.next_int_bounded(CRYSTAL_TIME_BOUND);
            Some(crystal)
        }
        MARKER => {
            let mut marker = Entity::new(id, kind, Behavior::Marker, SynchedData::of_type(kind)?);
            marker.no_physics = true;
            Some(marker)
        }
        fangs::EVOKER_FANGS => {
            let (fangs, data) = fangs::FangsState::new();
            Some(Entity::new(id, kind, Behavior::Fangs(fangs), data))
        }
        ominous_spawner::OMINOUS_ITEM_SPAWNER => {
            let mut spawner = Entity::new(id, kind, Behavior::ItemSpawner(ominous_spawner::SpawnerState::new()), SynchedData::of_type(kind)?);
            spawner.no_physics = true;
            Some(spawner)
        }
        interaction::INTERACTION => {
            let mut entity = Entity::new(id, kind, Behavior::Interaction(interaction::InteractionState::new()), SynchedData::of_type(kind)?);
            entity.no_physics = true;
            Some(entity)
        }
        name @ (display::BLOCK_DISPLAY | display::ITEM_DISPLAY | display::TEXT_DISPLAY) => {
            let mut entity = Entity::new(id, kind, Behavior::Display(display::create(name)?), SynchedData::of_type(kind)?);
            entity.no_physics = true;
            Some(entity)
        }
        cushion::CUSHION => Some(Entity::new(id, kind, Behavior::Cushion(cushion::CushionState::new()), SynchedData::of_type(kind)?)),
        eye::EYE_OF_ENDER => Some(Entity::new(id, kind, Behavior::Eye(eye::EyeState::new()), SynchedData::of_type(kind)?)),
        hanging::frame::ITEM_FRAME => Some(Entity::new(id, kind, Behavior::Frame(hanging::frame::FrameState::new(false)), SynchedData::of_type(kind)?)),
        hanging::PAINTING => {
            let data = SynchedData::of_type(kind)?;
            Some(Entity::new(id, kind, Behavior::Painting(hanging::painting::PaintingState::new(&data)), data))
        }
        hanging::frame::GLOW_ITEM_FRAME => Some(Entity::new(id, kind, Behavior::Frame(hanging::frame::FrameState::new(true)), SynchedData::of_type(kind)?)),
        FISHING_BOBBER => {
            let (hook, data) = fishing::HookState::new(kind)?;
            Some(Entity::new(id, kind, Behavior::Hook(Box::new(hook)), data))
        }
        _ if boat::is_boat(kind) => boat::create(id, kind),
        _ if minecart::is_minecart(kind) => minecart::create(id, kind),
        name => match Throwable::of(name) {
            Some(throwable) => {
                let (projectile, data) = ProjectileState::new(throwable, kind)?;
                let mut entity = Entity::new(id, kind, Behavior::Projectile(projectile), data);
                entity.no_physics = throwable == Throwable::ShulkerBullet;
                Some(entity)
            }
            None if arrow::ArrowKind::of(name).is_some() => {
                let arrow_kind = arrow::ArrowKind::of(name)?;
                let (state, data) = arrow::ArrowState::new(arrow_kind, kind)?;
                Some(Entity::new(id, kind, Behavior::Arrow(Box::new(state)), data))
            }
            None => mob::create_mob(kind, id),
        },
    }
}

impl Game {
    pub(in crate::game) fn spawn_fall(&mut self, level: usize, fall: &Fall) {
        let kind = entity_type_id(FALLING_BLOCK).expect("vanilla has falling blocks");
        let Some(mut entity) = create_entity(kind, self.shared.next_entity_id()) else {
            return;
        };
        falling::start_falling(&mut entity, fall);
        self.spawn_entity(level, entity);
    }

    pub(in crate::game) fn spawn_primed(&mut self, level: usize, primed: &Primed) {
        let kind = entity_type_id(TNT).expect("vanilla has primed tnt");
        let Some(mut entity) = create_entity(kind, self.shared.next_entity_id()) else {
            return;
        };
        tnt::prime(&mut entity, primed);
        self.spawn_entity(level, entity);
        if let Some(seed) = primed.sound_seed {
            self.play_primed_sound(level, primed.position, seed);
        }
    }

    fn play_primed_sound(&self, level: usize, position: [f64; 3], seed: i64) {
        let event = SoundEvent { name: TNT_PRIMED, source: SOUND_SOURCE_BLOCKS };
        let packet = sound_packet(&event, position, 1.0, 1.0, seed);
        self.send_sound(&PlacedSound { range: None, level, position, volume: 1.0, packet }, None);
    }

    pub(super) fn spawn_entity(&mut self, level: usize, entity: Entity) {
        self.spawn_entity_seen(level, entity, None);
    }

    pub(in crate::game) fn spawn_entity_seen(&mut self, level: usize, entity: Entity, seen: Option<ConnectionId>) {
        if let Some(id) = self.admit_entity(level, entity) {
            self.start_admitted(level, id, seen);
        }
    }

    pub(super) fn admit_entity(&mut self, level: usize, mut entity: Entity) -> Option<i32> {
        self.settle_admitted(level, &mut entity);
        let (id, name) = (entity.id, entity.definition().name);
        self.entities[level].insert(entity);
        self.resolve_arrived_display_text(level, id);
        self.confirm_admitted(level, id, name).then_some(id)
    }

    pub(in crate::game) fn apply_loaded_team(&mut self, entity: &mut Entity) {
        let Some(team) = entity.pending_team.take() else {
            return;
        };
        let packets = join_loaded_team(&mut self.scoreboard, entity.uuid, &team);
        self.scoreboard_packets(packets);
    }

    pub(super) fn settle_admitted(&mut self, level: usize, entity: &mut Entity) {
        self.apply_loaded_team(entity);
        mob::enter_level(entity, &self.shared.world, level);
        arrow::settle_loyalty(entity, &self.shared.world.levels[level]);
        self.settle_loaded_anger(level, entity);
        self.resolve_kill_credit(level, entity);
        self.resolve_loaded_raid(level, entity);
        self.resolve_boss_name(entity);
    }

    pub(super) fn confirm_admitted(&mut self, level: usize, id: i32, name: &str) -> bool {
        let removed = self.grow_loaded(level, id);
        if removed {
            crate::log::warn(&format!("Tried to add entity {name} but it was marked as removed already"));
        }
        !removed
    }

    pub(super) fn start_admitted(&mut self, level: usize, id: i32, seen: Option<ConnectionId>) {
        self.track_created_waypoint(level, id);
        self.play_frame_load_sound(level, id);
        self.sync_frame(level, id);
        if self.entities[level].accessible(id) {
            self.start_tracking_entity(level, id, seen);
        }
    }

    pub(in crate::game) fn add_with_uuid(&mut self, level: usize, entity: Entity) -> bool {
        let player = self.in_game().any(|(_, player)| player.level_index() == level && player.uuid() == entity.uuid);
        if player || self.entities[level].has_uuid(entity.uuid) {
            let described = entity.described(&self.shared.world.data.level_name);
            crate::log::warn(&format!("UUID of added entity already exists: {described}"));
            return false;
        }
        self.spawn_entity(level, entity);
        true
    }

    pub(in crate::game) fn grow_loaded(&mut self, level: usize, id: i32) -> bool {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return false;
        };
        let position = entity.body.position;
        let Some(growth) = mob::grown_on_load(entity) else {
            return false;
        };
        self.apply_entity_effects(level, id, position, vec![growth]);
        true
    }

    pub(super) fn discard_entity(&mut self, level: usize, id: i32) {
        self.remove_entity(level, id, false);
    }

    pub(super) fn remove_killed(&mut self, level: usize, id: i32) {
        self.remove_entity(level, id, true);
    }

    fn remove_entity(&mut self, level: usize, id: i32, killed: bool) {
        self.split_dying_cube(level, id);
        if killed {
            self.trigger_death_effects(level, id);
        }
        self.spill_destroyed(level, id);
        self.boat_removed(level, id);
        let holder = self.entities[level].get(id).map(|entity| entity.uuid);
        if let Some(entity) = self.entities[level].get_mut(id) {
            entity.removed = true;
        }
        self.stop_entity_riding(level, id);
        self.eject_passengers(level, id);
        let leaving = self.leaving_waypoint(level, id);
        self.entities[level].forget(id);
        self.sync_frame(level, id);
        self.stop_tracking_entity(level, id);
        self.untrack_left_waypoint(level, id, leaving);
        if let Some(uuid) = holder {
            self.forget_scores(uuid);
        }
    }

    fn spill_destroyed(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let position = entity.body.position;
        let Behavior::Item(item) = &mut entity.behavior else {
            return;
        };
        for stack in std::mem::take(&mut item.spilled) {
            if let Some(spilled) = crate::game::block_drops::item_entity(&self.shared, position, None, stack, 0) {
                self.spawn_entity(level, spilled);
            }
        }
    }

    pub(in crate::game) fn entity_ticking(&self, level: usize, chunk: (i32, i32)) -> bool {
        self.shared.world.levels[level].chunk_map.in_entity_ticking_range(chunk)
    }
}

fn collidable_kind(kind: usize) -> bool {
    boat::is_boat(kind) || minecart::is_minecart(kind) || [mob::SHULKER, mob::HAPPY_GHAST].contains(&calcite_data::entity_types()[kind].name)
}
