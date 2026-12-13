mod afflictions;
mod allay;
mod alliance;
mod allay_brain;
pub(in crate::game) mod block_particles;
mod hearing;
mod allay_interact;
mod allay_view;
mod armadillo;
mod armadillo_view;
mod armadillo_produce;
mod goat;
mod goat_view;
mod item_seer;
mod frog;
mod frog_view;
mod axolotl;
mod bat;
mod axolotl_brain;
mod axolotl_view;
pub mod simple_container;
mod sniffer;
mod sniffer_brain;
mod sniffer_view;
mod brain_build;
mod create;
mod reactions;
mod brain_mob;
pub mod thinker;
pub mod armor_stand;
mod physique;
mod poi_seer;
mod implicit_components;
mod brain_view;
mod ageable;
mod aquatic;
mod breath;
mod gliding;
pub use gliding::fall_flying;
mod shielding;
mod fall_on;
mod chicken;
mod combat;
mod conversion;
mod conversion_tracker;
mod hostile;
mod cow;
mod crowding;
mod death;
mod drop_chance;
mod despawn;
pub mod dragon;
mod doors;
mod drowned;
mod frostbite;
mod enchanted_location;
mod equipment;
pub mod equine;
mod falling;
mod flight;
pub(super) mod fauna;
mod frost;
mod gaze;
mod grazing;
mod golem;
mod guardian;
mod hands;
mod happy_ghast;
mod happy_ghast_brain;
mod happy_ghast_life;
mod happy_ghast_view;
mod hostility;
mod hurt;
mod infested;
mod husk_caravan;
mod gear_shearing;
mod seats;
mod interact;
mod kind;
mod leashed;
mod living;
mod merging;
pub(in crate::game::entities) mod mannequin;
mod monster;
pub(super) mod mooshroom;
pub mod nautilus;
mod navigation;
pub mod nether;
mod offspring;
mod pig;
mod ranged;
mod raider;
mod rider_view;
mod reins;
pub(super) mod rabbit;
mod hopper_view;
mod steering;
mod swimming;
mod save;
pub(in crate::game::entities) mod sheep;
mod spawn;
mod spawn_obstruction;
mod spear;
mod provided;
mod spawn_gear;
mod thinking;
mod targeting;
mod tick;
mod totem;
mod undead;
mod using;
mod variants;
mod view;
mod village_view;
pub(crate) mod villager_view;
mod villager_work;
mod villager_rest;
mod villager_social;
mod villager_raid;
mod villager_brain;
mod collections_random;
pub mod gossips;
mod visibility;
#[cfg(test)]
mod visibility_parity;
pub(super) mod villager;
pub(crate) mod trading;
mod villager_life;
mod villager_offers;
mod voice;
mod consuming;
mod controlled;
mod trader_view;
pub mod wandering_trader;
mod walk_value;
mod wear;
mod wearing;
mod zombie;
mod zombie_spawn;
pub mod zombie_villager;
pub mod zombified_piglin;

use calcite_ai::{Controls, Goal, Home, Selectors, Sensing};
use calcite_data::entity_types;

use super::data::SynchedData;
pub use create::create_mob;
pub use thinking::think_with;
pub use reactions::{ate, attack_sound, grew_up, hatched, laid, make_baby, mark_sheared, on_hit, pushed_by_fluid, set_axolotl_variant, set_frog_variant};
use super::entity::{Behavior, Entity};
use crate::physics::Dimensions;
pub use afflictions::{add_effect, apply_instant_effect, can_be_affected, heal, remove_all_effects, remove_effect, update_dirty_effects};
use combat::MobCombat;
pub use combat::uuid_of;
pub use breath::dismounts_underwater;
pub use infested::{Launch, launches as infested_launches};
pub use chicken::{LAY_TABLE, VARIANTS as CHICKEN_VARIANTS, make_jockey};
pub use conversion::{Conversion, Shearing, Shorn, convert, convert_common};
pub use death::{DeathLoot, MobKill, death_table, describe, loot_facts, perish};
pub use brain_mob::{mob_living, player_living};
pub use allay::{VIBRATION_RADIUS as ALLAY_VIBRATION_RADIUS, duplicated, is_allay};
pub use alliance::{Stance, allied};
pub use allay_view::set_jukebox_playing;
pub use hearing::{hear_vibration as allay_hear_vibration, keep_reloading_vibration};
pub use armadillo_produce::{BRUSH_TABLE, brush_by_dispenser, sheds_soon};
pub use equipment::{MobEquipment, count_limit};
pub use hostility::{Alert, MobAttack, checked_target, main_hand, melee_reaches, swing};
pub use monster::ignite;
pub use zombie::{Hit, aim_reinforcement, charge_callee, charge_caller};
pub use zombie_spawn::settle_conversion as settle_zombie_conversion;
pub use zombified_piglin::aim;
pub use despawn::{check_despawn, remove_when_far_away, requires_custom_persistence};
pub use falling::{RiderFall, cause_fall_damage, land, smash_lift};
pub use mannequin::apply_stack_profile as apply_mannequin_profile;
pub use fauna::{is_cat, sitting_cat};
pub use fauna::{Keeper, MORNING_GIFT_TABLE, apply_stack_components as apply_fauna_components, forget_and_refresh as forget_and_refresh_anger, stepping_carefully};
pub use fauna::{PARROT, PARROT_IMITATION_VOLUME, Perch, adopt, imitate_nearby_mobs, parrot_ambient_sound, parrot_pitch, shoulder_variant};
pub use enchanted_location::{DiskPlacement, changed_block};
pub use villager_offers::awaits_trades;
use crate::game::play::Located;
pub use hurt::{Place, brain_hurt_by, dead_or_dying, hurt, in_entity_tag, hurt_with_clean_water, invulnerable_to, knock_back};
pub use mooshroom::struck_by_lightning;
pub use interact::{EggBaby, EggOffspring, Held, egg_wasted, Interacted, Interactor, Swing, egg_offspring, held_is, interact, interactive, name_tag, sheared_by_dispenser, stack_of};
pub use gear_shearing::shear_equipment;
pub use wear::{equipment_broken, hurt_and_break};
pub use wearing::{can_equip_with_dispenser, equip_with_dispenser, pick_up_banner, set_item_slot, slot_for_item, worn_value_enchantments};
pub use living::{Living, health, left_handed, no_ai, set_aggressive, set_no_ai};
use navigation::Navigation;
pub use offspring::pass_on;
pub use hostile::charge as charge_creeper;
pub use hostile::{cube_attack_damage, cube_attack_sound, cube_deals_damage, cube_seat, is_cube, place_split, set_cube_size, split_cube};
pub use merging::{after_merge, before_merge};
#[cfg(test)]
pub use hostile::cube_size;
pub use hostile::is_wither;
pub use hostile::{Aim, SkullShot, WitherBreak, boss_bar, boss_bar_added, boss_bar_name, renamed_boss_bar, killed_by_wither, make_invulnerable, normalize_direction, refresh_boss_name};
pub use hostile::{SulfurPusher, apply_sulfur_content, sulfur_body_changed, fluid_jump_threshold, invulnerable_to_piercing_weapon, is_sulfur_cube, prime_sulfur, sulfur_can_explode, sulfur_equip, sulfur_push_by_player, sulfur_swallowed};
pub use hostile::{Shot, bind_vex, vex_owner, carried_block, is_breeze, dropped_skulls, drops_skulls, is_vex, never_freezes, set_carried_block, settle_bow_interval};
pub use hostile::{WARDEN_VIBRATION_RADIUS, WardenAct, WardenSurroundings, is_warden, warden_emerging, warden_hear, warden_hidden, warden_wrath_of};
pub use hostile::{
    CreakingAct, creaking_death_effects, creaking_frozen, creaking_heart_bound, creaking_placed_by_heart, creaking_stuck_in, creaking_tear_down, is_creaking,
};
pub use nether::{Fireball, throw_push, throw_power};
pub use targeting::get_target;
pub use pig::Pig;
pub use steering::{boost, saddle_controller, start_jump, steering_passenger};
pub use happy_ghast_life::{goggles_on_leaving as happy_ghast_goggles_on_leaving, notify_leash_holder as happy_ghast_notify_leash_holder, passengers_changed as happy_ghast_passengers_changed, player_above as happy_ghast_player_above};
pub use sniffer::is_sniffer;
pub use happy_ghast::{flying_vehicle as happy_ghast_flying_vehicle, LEASH_ELASTIC_DISTANCE as HAPPY_GHAST_LEASH_ELASTIC, LEASH_SNAP_DISTANCE as HAPPY_GHAST_LEASH_SNAP, MAX_PASSENGERS as HAPPY_GHAST_PASSENGERS, collidable as happy_ghast_collidable, controller as happy_ghast_controller, is_happy_ghast, precise as happy_ghast_precise};
pub use rabbit::{set_variant as set_rabbit_variant, variant as rabbit_variant};
pub use spawn::{
    Circumstances, Jockey, NoHost, Spot, face, SpawnGroup, SpawnHost, SpawnReason, spawns_in_liquid, finalize_spawn, finalize_spawn_grouped, finalize_spawn_in,
};
pub use equine::{CAMEL_HUSK, MAX_CLUSTER_SIZE as EQUINE_MAX_CLUSTER_SIZE};
pub use happy_ghast::{HAPPY_GHAST, MAX_CLUSTER_SIZE as HAPPY_GHAST_MAX_CLUSTER_SIZE};
pub use spawn_gear::{Hazard, enchant_from_provider};
pub use provided::enchant_from_provider as enchant_with_provider;
pub use visibility::{Veil, veiled_glimpses, visibility, visibility_percent};
pub use physique::{gravity, grip, is_crouching, motion_effects, physique};
pub use tick::{Paused, play_ambient_sound, resume as resume_tick, tick};
pub use walk_value::walk_target;
pub use villager::enter_level;
pub use villager_work::make_bread;
pub use villager_social::{VillagerBirth, thrown_from};
pub use villager::{Reprice, VILLAGER, VillagerData, sleeping_pos_of, type_of_biome as villager_type_of_biome};
pub use villager_life::{Witnessed, learn_murder, struck_into_witch};
pub use brain_mob::Remembered;
pub use voice::{sound_effect, sound_id};
pub use view::{Breeding, Brood, MobCtx, entity_glimpse};
pub use sniffer::egg as sniffer_egg;
pub use ageable::baby_start_age;
pub use goat_view::Ram;
pub use aquatic::{Aquatic, Thrown, probe_treasure};
pub use guardian::THORNS_DAMAGE;
pub use bat::is_bat;
pub use raider::{RaidBuffs, Raider, apply_raid_buffs, join_raid, make_raid_leader, raider_of, raider_of_mut, wear_raid_banner};
pub use raider::{RAVAGER_ROAR_EVENT, illager_entity as is_illager, is_ravager, ravager_blocked, FangVolley, PotionThrow, VexSummons, check_gear as check_raider_gear, illager_named, lead_patrol, is_raider, set_patrol_target, throw_potion};
pub use spawn_obstruction::{SpawnObstruction, spawn_obstruction};
pub use golem::{Lob, SHULKER, ShulkerAct, is_shulker, shulker_attach_axis, split_shulker, teleport_shulker, settle_shulker, shulker_box, shulker_collidable, shulker_started_riding, set_player_created as set_golem_player_created, set_shulker_color, wants_golem};
pub use golem::{COPPER_GOLEM, COPPER_WEATHER_STATES, CopperAct, copper_container_user, copper_spawn_sound, copper_thunder_hit, receive_flower, set_copper_weather, become_statue_sound, drop_preserved_equipment, statue_of, update_weathering};
pub use fauna::{BeeEntering, LaidEgg, attracts_bees, bee_mind, is_bee, calm_fox, hiss, is_fox, is_turtle, spend_panda_gene_pick, trust_fox};
pub use fauna::{Temperament, tame_wolf_owner, anger_unsettled, forgive_dead_player, is_tame, pet_owner, settle_loaded_anger};
pub use aquatic::{Schooling, add_follower, apply_fish_components, fish_of, grown_on_load, grows_on_load, load_bucket_data, is_pufferfish, puff_state, school, schooled};

const ANIMAL_AMBIENT_INTERVAL: i32 = 120;
const DEFAULT_MAX_HEAD_Y_ROT: i32 = 75;
const DEFAULT_HEAD_ROT_SPEED: i32 = 10;
const MOB_AMBIENT_INTERVAL: i32 = 80;

pub type MobGoal = dyn for<'a> Goal<MobCtx<'a>>;
pub type MobBehavior = dyn for<'a> calcite_ai::brain::Behavior<MobCtx<'a>>;
pub type MobSensor = dyn for<'a> calcite_ai::brain::Sensor<MobCtx<'a>>;
pub type MobBrain = calcite_ai::brain::Brain<MobBehavior, MobSensor>;

pub enum MobKind {
    Pig(Pig),
    Cow(cow::Cow),
    Mooshroom(mooshroom::Mooshroom),
    Sheep(sheep::Sheep),
    Chicken(chicken::Chicken),
    Rabbit(rabbit::Rabbit),
    Armadillo(armadillo::Armadillo),
    Goat(goat::Goat),
    Frog(frog::Frog),
    Axolotl(axolotl::Axolotl),
    Sniffer(sniffer::Sniffer),
    Allay(allay::Allay),
    Zombie(zombie::Zombie),
    Hostile(hostile::Hostile),
    Fauna(fauna::Fauna),
    Equine(equine::Equine),
    Aquatic(aquatic::Aquatic),
    Guardian(guardian::Guardian),
    Bat(bat::Bat),
    Golem(golem::Golem),
    Raider(raider::Raider),
    Villager(Box<villager::Villager>),
    Trader(Box<wandering_trader::WanderingTrader>),
    Nether(nether::Nether),
    Nautilus(nautilus::Nautilus),
    HappyGhast(happy_ghast::HappyGhast),
    ArmorStand(armor_stand::ArmorStand),
    Mannequin(mannequin::Mannequin),
}

#[repr(C)]
pub struct MobState {
    pub persistence_required: bool,
    pub can_pick_up_loot: bool,
    pub panicking: bool,
    pub ambient_sound_time: i32,
    pub target: Option<i32>,
    pub thinker: Option<Box<thinker::Thinker>>,
    pub reins: Option<Box<reins::Reins>>,
    pub located: Located,
    pub home: Option<Home>,
    pub kind: MobKind,
    pub living: Living,
    pub controls: Controls,
    pub selectors: Selectors<MobGoal>,
    pub sensing: Sensing,
    pub navigation: Navigation,
    pub equipment: MobEquipment,
    pub combat: MobCombat,
}

impl MobState {
    pub fn max_head_y_rot(&self) -> i32 {
        match &self.kind {
            MobKind::Armadillo(armadillo) => armadillo.shell.max_head_y_rot(),
            MobKind::Goat(_) => goat::MAX_HEAD_Y_ROT,
            MobKind::Equine(equine) if equine.breed.camel() => equine::CAMEL_MAX_HEAD_Y_ROT,
            MobKind::Frog(_) => frog::MAX_HEAD_Y_ROT,
            MobKind::Axolotl(_) => axolotl::MAX_HEAD_ROT,
            MobKind::Sniffer(_) => sniffer::MAX_HEAD_Y_ROT,
            MobKind::Aquatic(aquatic::Aquatic::Dolphin(_)) => aquatic::DOLPHIN_MAX_HEAD_ROT,
            MobKind::Golem(golem::Golem::Shulker(_)) => golem::SHULKER_MAX_HEAD_ROT,
            MobKind::Raider(raider) if raider.ravager().is_some() => raider::RAVAGER_MAX_HEAD_Y_ROT,
            MobKind::Hostile(hostile::Hostile::Breeze(_)) => hostile::BREEZE_MAX_HEAD_Y_ROT,
            _ => DEFAULT_MAX_HEAD_Y_ROT,
        }
    }

    pub fn head_rot_speed(&self) -> i32 {
        match &self.kind {
            MobKind::Frog(_) => frog::HEAD_ROT_SPEED,
            MobKind::Hostile(hostile::Hostile::Breeze(_)) => hostile::BREEZE_HEAD_ROT_SPEED,
            _ => DEFAULT_HEAD_ROT_SPEED,
        }
    }

    pub fn set_head(&self, body: &mut crate::game::play::body::Body, head: f32) {
        body.head = if matches!(self.kind, MobKind::Goat(_)) { goat::clamped_head(self.living.y_body_rot, head) } else { head };
    }

    pub fn turns_head_only(&self) -> bool {
        matches!(&self.kind, MobKind::Armadillo(armadillo) if armadillo.shell.scared())
    }

    pub fn can_be_leashed(&self) -> bool {
        if hostile::is_sulfur(self) {
            return self.equipment.get(calcite_items::EquipmentSlot::Body).is_some();
        }
        !self.kind.monster()
            && !matches!(&self.kind, MobKind::Hostile(_))
            && !matches!(&self.kind, MobKind::Nether(nether) if nether.enemy())
            && !matches!(
                self.kind,
                MobKind::Villager(_) | MobKind::Trader(_) | MobKind::Bat(_) | MobKind::Golem(golem::Golem::Shulker(_)) | MobKind::ArmorStand(_) | MobKind::Mannequin(_) | MobKind::Aquatic(aquatic::Aquatic::Fish(_)) | MobKind::Fauna(fauna::Fauna::Turtle(_)) | MobKind::Fauna(fauna::Fauna::Panda(_))
            )
    }

    pub fn type_name(&self, data: &SynchedData) -> Option<String> {
        match &self.kind {
            MobKind::Villager(_) => Some(villager::type_name(data)),
            _ => None,
        }
    }

    pub fn vehicle_attachment(&self, adult: [f64; 3], narrow_vehicle: bool, data: &SynchedData) -> [f64; 3] {
        let scale = f64::from(self.scale());
        if narrow_vehicle
            && let MobKind::Hostile(hostile::Hostile::Spider(spider)) = &self.kind
        {
            return [0.0, spider.narrow_vehicle_lift() * scale, 0.0];
        }
        self.default_vehicle_attachment(adult, data).map(|axis| axis * scale)
    }

    fn default_vehicle_attachment(&self, adult: [f64; 3], data: &SynchedData) -> [f64; 3] {
        if let MobKind::Hostile(hostile) = &self.kind
            && let Some(grown) = hostile.grown_by(data)
        {
            return adult.map(|axis| axis * f64::from(grown));
        }
        if !self.baby() {
            return adult;
        }
        match &self.kind {
            MobKind::Zombie(zombie) => zombie.baby_vehicle_attachment(),
            MobKind::Nether(nether) => nether.baby_vehicle_attachment(adult),
            MobKind::HappyGhast(_) => adult.map(|axis| axis * f64::from(happy_ghast::BABY_SCALE)),
            _ => adult,
        }
    }

    pub fn scale(&self) -> f32 {
        self.sanitize_scale(self.living.attributes.scale())
    }

    fn sanitize_scale(&self, scale: f32) -> f32 {
        match &self.kind {
            MobKind::HappyGhast(_) => scale.min(happy_ghast::MAX_SCALE),
            MobKind::Golem(golem::Golem::Shulker(_)) => golem::shulker_scale(scale),
            MobKind::Hostile(hostile::Hostile::Dragon(_)) => 1.0,
            _ => scale,
        }
    }

    pub fn dimensions(&self, adult: Dimensions, data: &SynchedData) -> Dimensions {
        if data.pose() == crate::game::entities::mob_sleep::SLEEPING {
            return SLEEPING_DIMENSIONS;
        }
        self.default_dimensions(adult, data).scaled(self.sanitize_scale(self.living.applied_scale))
    }

    fn default_dimensions(&self, adult: Dimensions, data: &SynchedData) -> Dimensions {
        match &self.kind {
            MobKind::ArmorStand(stand) => return stand.dimensions(adult),
            MobKind::Mannequin(_) => return mannequin::dimensions(data),
            MobKind::Goat(_) => return goat::dimensions(adult, self.baby(), data),
            MobKind::Equine(horse) if horse.breed.camel() => return equine::camel_dimensions(adult, self.baby(), data.pose() == equine::CAMEL_SITTING_POSE),
            MobKind::Sniffer(_) => return sniffer::dimensions(adult, self.baby(), data),
            MobKind::Aquatic(fish @ aquatic::Aquatic::Fish(_)) => return fish.dimensions(adult, data),
            MobKind::Hostile(hostile) if let Some(scaled) = hostile.dimensions(adult, data) => return scaled,
            MobKind::Golem(golem::Golem::Shulker(shulker)) => return shulker.dimensions(adult, data),
            _ => {}
        }
        if !self.baby() {
            return adult;
        }
        match &self.kind {
            MobKind::Pig(_) => pig::BABY_DIMENSIONS,
            MobKind::Cow(_) | MobKind::Mooshroom(_) => cow::BABY_DIMENSIONS,
            MobKind::Sheep(_) => sheep::BABY_DIMENSIONS,
            MobKind::Chicken(_) => chicken::BABY_DIMENSIONS,
            MobKind::Rabbit(_) => rabbit::BABY_DIMENSIONS,
            MobKind::Armadillo(_) => armadillo::BABY_DIMENSIONS,
            MobKind::Goat(_) => goat::BABY_DIMENSIONS,
            MobKind::Frog(_) => adult,
            MobKind::Axolotl(_) => axolotl::BABY_DIMENSIONS,
            MobKind::Nautilus(_) => adult.scaled(nautilus::BABY_SCALE),
            MobKind::Sniffer(_) | MobKind::Allay(_) => adult,
            MobKind::Zombie(zombie) => zombie.baby_dimensions(),
            MobKind::Aquatic(aquatic) => aquatic.baby_dimensions(),
            MobKind::Hostile(_) | MobKind::Raider(_) | MobKind::Guardian(_) | MobKind::Bat(_) | MobKind::Golem(_) => adult,
            MobKind::Fauna(fauna) => fauna.baby_dimensions(),
            MobKind::Equine(equine) => equine.breed.baby_dimensions(adult),
            MobKind::Villager(_) => villager::BABY_DIMENSIONS,
            MobKind::Trader(_) => adult.scaled(ageable::DEFAULT_BABY_SCALE),
            MobKind::Nether(nether) => nether.baby_dimensions(adult),
            MobKind::HappyGhast(_) => happy_ghast::dimensions(adult, true),
            MobKind::ArmorStand(_) | MobKind::Mannequin(_) => adult,
        }
    }
}

const SUBCLASSES: [(&str, &[&str]); 1] = [(
    zombie::ZOMBIE,
    &[zombie::ZOMBIE, zombie::HUSK, "minecraft:drowned", "minecraft:zombie_villager", zombified_piglin::ZOMBIFIED_PIGLIN, zombie::FROSTBITE],
)];

pub fn instance_of(kind: usize, class: usize) -> bool {
    let types = entity_types();
    let name = types[kind].name;
    match SUBCLASSES.iter().find(|(parent, _)| *parent == types[class].name) {
        Some((_, members)) => members.contains(&name),
        None => kind == class,
    }
}

pub(super) fn mob_mut(behavior: &mut Behavior) -> &mut MobState {
    match behavior {
        Behavior::Mob(mob) => mob,
        _ => unreachable!("only mobs act as mobs"),
    }
}

pub fn affected_by_potions(entity: &Entity) -> bool {
    armor_stand(entity).is_none() && !dead_or_dying(entity)
}

pub fn is_frostbite(entity: &Entity) -> bool {
    state(entity).is_some_and(|mob| frostbite::is_frostbite(&mob.kind))
}

pub fn held_by_webs(entity: &Entity) -> bool {
    !matches!(state(entity).map(|mob| &mob.kind), Some(MobKind::Hostile(hostile)) if hostile.climbs())
}

pub fn sensitive_to_water(entity: &Entity) -> bool {
    match state(entity).map(|mob| &mob.kind) {
        Some(MobKind::Golem(golem)) => golem.sensitive_to_water(),
        Some(MobKind::Nether(nether)) => nether.sensitive_to_water(),
        Some(MobKind::Hostile(hostile)) => matches!(hostile, hostile::Hostile::Enderman(_)),
        _ => false,
    }
}

pub fn projectile_receives_side_effects(entity: &Entity, was_hurt: bool) -> bool {
    was_hurt || !hostile::is_enderman(entity)
}

pub fn is_axolotl(entity: &Entity) -> bool {
    matches!(state(entity).map(|mob| &mob.kind), Some(MobKind::Axolotl(_)))
}

pub fn is_mob(entity: &Entity) -> bool {
    state(entity).is_some_and(|mob| mob.kind.is_mob())
}

pub fn armor_stand(entity: &Entity) -> Option<&armor_stand::ArmorStand> {
    match &state(entity)?.kind {
        MobKind::ArmorStand(stand) => Some(stand),
        _ => None,
    }
}

pub fn mannequin(entity: &Entity) -> Option<&mannequin::Mannequin> {
    match &state(entity)?.kind {
        MobKind::Mannequin(mannequin) => Some(mannequin),
        _ => None,
    }
}

pub fn swap_on_stand(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    armor_stand(entity)?;
    armor_stand::interact(entity, player)
}

const SLEEPING_DIMENSIONS: Dimensions = Dimensions { width: 0.2, height: 0.2, eye_height: 0.2 };

pub fn villager_mind_mut(entity: &mut Entity) -> Option<&mut calcite_ai::brain::Mind> {
    match &mut entity.behavior {
        Behavior::Mob(mob) if matches!(mob.kind, MobKind::Villager(_)) => mob.thinker.as_deref_mut().map(|thinker| &mut thinker.mind),
        _ => None,
    }
}

pub fn may_take_job(entity: &Entity) -> bool {
    match &entity.behavior {
        Behavior::Mob(mob) => mob.thinker.as_deref().is_some_and(|thinker| thinker.mind.memories.has(calcite_ai::brain::MemoryKind::PotentialJobSite)),
        _ => false,
    }
}

pub fn villager_of(entity: &Entity) -> Option<&villager::Villager> {
    match &state(entity)?.kind {
        MobKind::Villager(villager) => Some(villager),
        _ => None,
    }
}

pub fn villager_profession(entity: &Entity) -> Option<i32> {
    villager_of(entity)?;
    Some(villager::VillagerData::of(&entity.data, calcite_data::entity_data_ids::VILLAGER_DATA_VILLAGER_DATA).profession)
}

pub fn carried_items(entity: &Entity) -> Option<Vec<&calcite_items::ItemStack>> {
    match &state(entity)?.kind {
        MobKind::Villager(villager) => Some(villager.inventory.stacks().flatten().collect()),
        MobKind::Trader(trader) => Some(trader.inventory.stacks().flatten().collect()),
        MobKind::Allay(allay) => Some(allay.inventory.iter().collect()),
        MobKind::Nether(nether::Nether::Piglin(piglin)) => Some(piglin.inventory.stacks().flatten().collect()),
        _ => None,
    }
}

pub fn warden_anger(entity: &Entity) -> Option<i32> {
    if !is_warden(entity) {
        return None;
    }
    match entity.data.get(calcite_data::entity_data_ids::WARDEN_CLIENT_ANGER_LEVEL) {
        calcite_protocol::play::EntityValue::Int(anger) => Some(*anger),
        _ => None,
    }
}

pub fn bear_villager(child: &mut Entity, kind: i32, age: i32) {
    villager::bear(&mut child.data, kind);
    set_villager_age(child, age);
}

pub fn villager_type(entity: &Entity) -> i32 {
    VillagerData::of(&entity.data, calcite_data::entity_data_ids::VILLAGER_DATA_VILLAGER_DATA).kind
}

pub fn set_villager_age(entity: &mut Entity, age: i32) {
    let Entity { behavior, data, random, .. } = entity;
    if let Behavior::Mob(mob) = behavior
        && let MobKind::Villager(villager) = &mut mob.kind
    {
        let was_baby = villager.ageable.age < 0;
        villager.ageable.set_age(data, age);
        if (age < 0) != was_baby {
            villager::age_boundary_reached(mob, data, random);
        }
    }
}

pub fn remember_home(entity: &mut Entity, dimension: String, bed: [i32; 3]) {
    if let Some(mind) = villager_mind_mut(entity) {
        mind.memories.set(calcite_ai::brain::keys::HOME, calcite_ai::brain::GlobalPos { dimension, pos: bed });
    }
}

pub fn villager_of_mut(entity: &mut Entity) -> Option<&mut villager::Villager> {
    match &mut entity.behavior {
        Behavior::Mob(mob) => match &mut mob.kind {
            MobKind::Villager(villager) => Some(villager),
            _ => None,
        },
        _ => None,
    }
}


pub fn stop_trading(entity: &mut Entity) {
    match state_mut(entity).map(|mob| &mut mob.kind) {
        Some(MobKind::Villager(villager)) => villager.trading_player = None,
        Some(MobKind::Trader(trader)) => trader.trading_player = None,
        _ => {}
    }
}

pub fn state_mut(entity: &mut Entity) -> Option<&mut MobState> {
    match &mut entity.behavior {
        Behavior::Mob(mob) => Some(mob),
        _ => None,
    }
}

pub fn overridden_pushable(entity: &Entity) -> Option<bool> {
    match &state(entity)?.kind {
        MobKind::Equine(_) => Some(entity.passengers.is_empty()),
        MobKind::Fauna(fauna::Fauna::Parrot(_)) => Some(true),
        _ => None,
    }
}

pub fn state(entity: &Entity) -> Option<&MobState> {
    match &entity.behavior {
        Behavior::Mob(mob) => Some(mob),
        _ => None,
    }
}

pub fn disables_blocking(entity: &Entity) -> f32 {
    if hostile::is_warden(entity) {
        return hostile::WARDEN_BLOCKING_DISABLE_SECONDS;
    }
    let Some(mob) = state(entity) else {
        return 0.0;
    };
    let flags = using::flags(&entity.data);
    if using::is_using(flags) && using::used_hand(flags) != calcite_items::EquipmentSlot::MainHand {
        return 0.0;
    }
    mob.equipment.get(calcite_items::EquipmentSlot::MainHand).map_or(0.0, calcite_items::ItemStack::disable_blocking_seconds)
}
