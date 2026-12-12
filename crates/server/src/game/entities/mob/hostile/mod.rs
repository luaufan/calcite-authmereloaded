mod archer;
mod blink;
mod bogged;
mod breeze;
mod breeze_brain;
mod breeze_view;
mod creaking;
mod creaking_brain;
mod creaking_life;
mod creaking_view;
mod creeper;
mod creeper_life;
mod cube;
mod cube_life;
mod cube_view;
mod enderman;
mod enderman_life;
mod enderman_view;
mod endermite;
mod giant;
mod life;
mod phantom;
mod phantom_view;
mod silverfish;
mod skeleton;
mod spider;
mod sulfur;
mod sulfur_fuse;
mod sulfur_goals;
mod sulfur_hurt;
mod sulfur_interact;
mod sulfur_knockback;
mod sulfur_push;
mod sulfur_life;
mod sulfur_locations;
mod sulfur_swallow;
mod vex;
mod vex_view;
mod warden;
mod warden_anger;
mod warden_brain;
mod warden_hearing;
mod warden_view;
mod warden_wrath;
mod wither;
mod wither_life;
mod wither_view;

use calcite_nbt::{Compound, Tag};

use calcite_items::ItemStack;

use super::interact::{Interacted, Interactor};
use super::voice::Voice;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::world::interaction::SOUND_SOURCE_BLOCKS;
use super::{MobKind, MobState};
use crate::game::entities::data::SynchedData;
use crate::game::play::body::StepSound;
use cube::Cube;
pub use archer::{Shot, shoot_arrow};
pub use breeze::{Breeze, immune_to as breeze_immune_to, HEAD_ROT_SPEED as BREEZE_HEAD_ROT_SPEED, MAX_HEAD_Y_ROT as BREEZE_MAX_HEAD_Y_ROT, LAND_SOUND as BREEZE_LAND_SOUND, is_breeze, lands_loudly as breeze_lands_loudly};
pub use breeze_brain::make_brain as make_breeze_brain;
pub use breeze_view::after_brain as after_breeze_brain;
pub use creaking::{Creaking, home as creaking_home, is_creaking, load_home as load_creaking_home};
pub use creaking_brain::make_brain as make_creaking_brain;
pub use creaking_life::{
    CreakingAct, ai_step_start as creaking_ai_step_start, attack_sound as creaking_attack_sound, death_effects as creaking_death_effects, frozen as creaking_frozen,
    heart_bound as creaking_heart_bound, hurt as creaking_hurt, placed_by_heart as creaking_placed_by_heart, stuck_in as creaking_stuck_in, tear_down as creaking_tear_down, tick_death as creaking_tick_death,
    tick_start as creaking_tick_start,
};
pub use creaking_view::after_brain as after_creaking_brain;
pub use creeper::Creeper;
pub use bogged::mark_sheared;
pub use creeper_life::{charge, dropped_skulls, drops_skulls, fell};
pub use cube_life::{
    after_merge as cube_after_merge, attack_damage as cube_attack_damage, attack_sound as cube_attack_sound, before_merge as cube_before_merge, cube_size, deals_damage as cube_deals_damage, finalize_cube, is_cube,
    jump_from_ground as cube_jump_from_ground, jump_in_lava as cube_jump_in_lava, land as cube_land, place_split, seat as cube_seat, set_size as set_cube_size, size_sulfur_spawn, split as split_cube,
};
pub use enderman::{
    Enderman, EndermanMind, aim_entity as aim_enderman, carried as carried_block, carries_block, drop_carried, is_enderman, set_carried as set_carried_block,
};
pub use enderman_life::hurt as enderman_hurt;
pub use endermite::Endermite;
pub use phantom::{Phantom, finalize as finalize_phantom, flapping as phantom_flapping, travel};
pub use silverfish::Silverfish;
pub use life::{ai_step, climbing, finalize_skeleton, finalize_spider, tick_end, tick_start};
pub use skeleton::{Breed as SkeletonBreed, Skeleton, never_freezes, reassess_weapon_goal, settle_bow_interval, settle_weapon_goal};
pub use spider::Spider;
pub use warden::{
    BLOCKING_DISABLE_SECONDS as WARDEN_BLOCKING_DISABLE_SECONDS, SOUND_VOLUME as WARDEN_SOUND_VOLUME, VIBRATION_RADIUS as WARDEN_VIBRATION_RADIUS, Warden,
    emerging as warden_emerging, finalize as finalize_warden, hidden as warden_hidden, is_warden,
    shielded_from as warden_shielded_from, struck as warden_struck,
};
pub use warden_brain::make_brain as make_warden_brain;
pub use warden_hearing::{hear as warden_hear, tick_start as warden_tick_start, touched as warden_touched};
pub use warden_view::{WardenAct, after_brain as after_warden_brain};
pub use warden_wrath::{Surroundings as WardenSurroundings, attack_target_of as warden_attack_target, wrath_of as warden_wrath_of};
pub use wither::{Wither, boss_bar, boss_bar_added, boss_bar_name, renamed_boss_bar, is_wither, make_invulnerable, refresh_boss_name, constructed as constructed_wither};
pub use wither_life::{Aim, SkullShot, WitherBreak, ai_step_end as wither_ai_step_end, ai_step_start as wither_ai_step_start, drop_nether_star, killed_by_wither, normalize as normalize_direction, refuses_hurt as wither_refuses_hurt};
pub use sulfur_swallow::{apply_content as apply_sulfur_content, can_hold as sulfur_can_hold, content_component as sulfur_content_component, equip as sulfur_equip, pick_up as sulfur_pick_up};
pub use sulfur_fuse::{can_explode as sulfur_can_explode, invulnerable_to_piercing_weapon, prime as prime_sulfur, tick_start as sulfur_tick_start};
pub use sulfur::set_from_bucket as set_sulfur_from_bucket;
pub use sulfur_hurt::hurt as sulfur_hurt;
pub use sulfur_knockback::knock_back as sulfur_knock_back;
pub use sulfur_push::{Pusher as SulfurPusher, contact_hits as sulfur_contact_hits, push_by_player as sulfur_push_by_player};
pub use sulfur_locations::{body_changed as sulfur_body_changed, changed_block as sulfur_changed_block};
pub use sulfur_life::{follow_age as follow_sulfur_age, follow_body as follow_sulfur_body, float_in_fluid as sulfur_float_in_fluid, is_sulfur, is_sulfur_cube, persists as sulfur_persists, sulfur_of_mut, swallowed as sulfur_swallowed};
pub use vex::{Vex, bind as bind_vex, finalize as finalize_vex, is_vex, owner as vex_owner, tick_end as vex_tick_end, tick_start as vex_tick_start};

pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if sulfur_life::is_sulfur_cube(entity) {
        return sulfur_interact::interact(entity, player);
    }
    creeper_life::ignite_with(entity, player).or_else(|| bogged::shear_with(entity, player))
}

static SULFUR_CUBE_KIND: std::sync::LazyLock<Option<usize>> = std::sync::LazyLock::new(|| calcite_data::entity_type_id(cube::SULFUR_CUBE));

pub fn fluid_jump_threshold(kind: usize, size: crate::physics::Dimensions) -> f64 {
    if breeze::is_breeze_kind(kind) {
        return f64::from(size.eye_height);
    }
    if *SULFUR_CUBE_KIND == Some(kind) {
        return f64::from(size.height) * sulfur::FLUID_JUMP_SCALE;
    }
    crate::game::entities::wetness::fluid_jump_threshold(size.eye_height)
}

pub fn sheared_by_dispenser(entity: &mut Entity, tool: &ItemStack) -> Option<Vec<Effect>> {
    if sulfur_life::is_sulfur_cube(entity) {
        return sulfur_interact::sheared_by_dispenser(entity);
    }
    bogged::ready_for_shearing(entity).then(|| bogged::shear_effects(entity, SOUND_SOURCE_BLOCKS, tool))
}

pub enum Hostile {
    Enderman(Enderman),
    Endermite(Endermite),
    Creeper(Creeper),
    Silverfish(Silverfish),
    Spider(Spider),
    Skeleton(Skeleton),
    Giant,
    Cube(Cube),
    Vex(Vex),
    Phantom(Phantom),
    Wither(Box<Wither>),
    Breeze(Breeze),
    Warden(Box<Warden>),
    Creaking(Creaking),
    Dragon(Box<super::dragon::Dragon>),
}

impl Hostile {
    pub fn create(name: &str) -> Option<Hostile> {
        match name {
            enderman::ENDERMAN => Some(Hostile::Enderman(Enderman::default())),
            endermite::ENDERMITE => Some(Hostile::Endermite(Endermite::default())),
            creeper::CREEPER => Some(Hostile::Creeper(Creeper::default())),
            silverfish::SILVERFISH => Some(Hostile::Silverfish(Silverfish::default())),
            spider::SPIDER => Some(Hostile::Spider(Spider { cave: false })),
            spider::CAVE_SPIDER => Some(Hostile::Spider(Spider { cave: true })),
            giant::GIANT => Some(Hostile::Giant),
            cube::SLIME | cube::MAGMA_CUBE | cube::SULFUR_CUBE => Cube::create(name).map(Hostile::Cube),
            vex::VEX => Some(Hostile::Vex(Vex::default())),
            phantom::PHANTOM => Some(Hostile::Phantom(Phantom::default())),
            wither::WITHER => Some(Hostile::Wither(Box::default())),
            breeze::BREEZE => Some(Hostile::Breeze(Breeze::default())),
            warden::WARDEN => Some(Hostile::Warden(Box::default())),
            creaking::CREAKING => Some(Hostile::Creaking(Creaking::default())),
            super::dragon::ENDER_DRAGON => Some(Hostile::Dragon(Box::default())),
            name => Skeleton::create(name).map(Hostile::Skeleton),
        }
    }

    pub fn class_name(&self) -> &'static str {
        match self {
            Hostile::Enderman(_) => "Enderman",
            Hostile::Endermite(_) => "Endermite",
            Hostile::Creeper(_) => "Creeper",
            Hostile::Silverfish(_) => "Silverfish",
            Hostile::Spider(spider) if spider.cave => "CaveSpider",
            Hostile::Spider(_) => "Spider",
            Hostile::Skeleton(skeleton) => skeleton.class_name(),
            Hostile::Giant => "Giant",
            Hostile::Cube(cube) => cube.class_name(),
            Hostile::Vex(_) => "Vex",
            Hostile::Phantom(_) => "Phantom",
            Hostile::Wither(_) => "WitherBoss",
            Hostile::Breeze(_) => "Breeze",
            Hostile::Warden(_) => "Warden",
            Hostile::Creaking(_) => "Creaking",
            Hostile::Dragon(_) => "EnderDragon",
        }
    }

    pub fn experience(&self) -> i32 {
        match self {
            Hostile::Endermite(_) => endermite::EXPERIENCE,
            Hostile::Vex(_) => vex::EXPERIENCE,
            Hostile::Phantom(_) => phantom::EXPERIENCE,
            Hostile::Wither(_) => wither::EXPERIENCE,
            Hostile::Breeze(_) => breeze::EXPERIENCE,
            Hostile::Warden(_) => warden::EXPERIENCE,
            Hostile::Creaking(_) | Hostile::Dragon(_) => 0,
            Hostile::Enderman(_) | Hostile::Creeper(_) | Hostile::Silverfish(_) | Hostile::Spider(_) | Hostile::Skeleton(_) | Hostile::Giant => super::monster::EXPERIENCE,
            Hostile::Cube(cube) => cube.size(),
        }
    }

    pub fn experience_roll(&self, baby: bool, random: &mut impl calcite_random::RandomSource) -> Option<i32> {
        match self {
            Hostile::Cube(cube) => cube.sulfur().map(|_| sulfur::experience(baby, random)),
            _ => None,
        }
    }

    pub fn ageable(&self) -> Option<&super::ageable::Ageable> {
        match self {
            Hostile::Cube(cube) => cube.sulfur().map(|sulfur| &sulfur.ageable),
            _ => None,
        }
    }

    pub fn ageable_mut(&mut self) -> Option<&mut super::ageable::Ageable> {
        match self {
            Hostile::Cube(cube) => cube.sulfur_mut().map(|sulfur| &mut sulfur.ageable),
            _ => None,
        }
    }

    pub fn neutral_sounds(&self) -> bool {
        matches!(self, Hostile::Cube(cube) if cube.sulfur().is_some())
    }

    pub fn monster(&self) -> bool {
        !matches!(self, Hostile::Cube(_) | Hostile::Phantom(_) | Hostile::Dragon(_))
    }

    pub fn sound_volume(&self) -> Option<f32> {
        match self {
            Hostile::Cube(cube) => Some(cube.sound_volume()),
            Hostile::Dragon(_) => Some(super::dragon::SOUND_VOLUME),
            _ => None,
        }
    }

    pub fn dimensions(&self, adult: crate::physics::Dimensions, data: &SynchedData) -> Option<crate::physics::Dimensions> {
        match self {
            Hostile::Cube(cube) => Some(cube.dimensions(adult)),
            Hostile::Phantom(_) => Some(phantom::dimensions(adult, data)),
            Hostile::Warden(_) => Some(warden::dimensions(adult, data)),
            _ => None,
        }
    }

    pub fn grown_by(&self, data: &SynchedData) -> Option<f32> {
        match self {
            Hostile::Cube(cube) => Some(cube.size() as f32),
            Hostile::Phantom(_) => Some(phantom::scale(data)),
            _ => None,
        }
    }

    pub fn buried(&self, data: &SynchedData) -> bool {
        matches!(self, Hostile::Warden(_)) && warden::hidden_pose(data.pose())
    }

    pub fn max_head_x_rot(&self) -> Option<i32> {
        matches!(self, Hostile::Cube(_)).then_some(0)
    }

    pub fn spawns_jockeys(&self) -> bool {
        matches!(self, Hostile::Spider(spider) if !spider.cave)
    }

    pub fn climbs(&self) -> bool {
        matches!(self, Hostile::Spider(_))
    }

    pub fn step_sound(&self) -> StepSound {
        match self {
            Hostile::Spider(spider) => spider.step_sound(),
            Hostile::Skeleton(skeleton) => skeleton.step_sound(),
            Hostile::Warden(_) => warden::step_sound(),
            Hostile::Creaking(_) => creaking::step_sound(),
            Hostile::Enderman(_) | Hostile::Endermite(_) | Hostile::Creeper(_) | Hostile::Silverfish(_) | Hostile::Giant | Hostile::Cube(_) | Hostile::Vex(_) | Hostile::Phantom(_) | Hostile::Wither(_) | Hostile::Breeze(_) | Hostile::Dragon(_) => StepSound::Block,
        }
    }

    pub fn hit_effect(&self, difficulty: u8) -> Option<(usize, i32)> {
        match self {
            Hostile::Spider(spider) => spider.poison_ticks(difficulty).map(|ticks| (calcite_data::effect_ids::POISON, ticks)),
            Hostile::Skeleton(skeleton) => skeleton.hit_effect(),
            Hostile::Enderman(_) | Hostile::Endermite(_) | Hostile::Creeper(_) | Hostile::Silverfish(_) | Hostile::Giant | Hostile::Cube(_) | Hostile::Vex(_) | Hostile::Phantom(_) | Hostile::Wither(_) | Hostile::Breeze(_) | Hostile::Warden(_) | Hostile::Creaking(_) | Hostile::Dragon(_) => None,
        }
    }

    pub fn quiet_steps(&self) -> bool {
        match self {
            Hostile::Endermite(_) | Hostile::Silverfish(_) | Hostile::Breeze(_) => true,
            Hostile::Enderman(_) | Hostile::Creeper(_) | Hostile::Spider(_) | Hostile::Skeleton(_) | Hostile::Giant | Hostile::Cube(_) | Hostile::Vex(_) | Hostile::Phantom(_) | Hostile::Wither(_) | Hostile::Warden(_) | Hostile::Creaking(_) | Hostile::Dragon(_) => false,
        }
    }

    pub fn walk_target(&self) -> fn(&dyn crate::game::spawning::SpawnView, [i32; 3]) -> f32 {
        match self {
            Hostile::Silverfish(_) => silverfish::walk_target_value,
            Hostile::Enderman(_) => enderman::walk_target_value,
            Hostile::Giant => giant::walk_target_value,
            Hostile::Cube(_) => super::aquatic::walk_target_value,
            Hostile::Phantom(_) => phantom::walk_target_value,
            Hostile::Warden(_) => warden::walk_target_value,
            Hostile::Creaking(_) => creaking::walk_target_value,
            Hostile::Dragon(_) => |_, _| 0.0,
            Hostile::Endermite(_) | Hostile::Creeper(_) | Hostile::Spider(_) | Hostile::Skeleton(_) | Hostile::Vex(_) | Hostile::Wither(_) | Hostile::Breeze(_) => {
                super::monster::walk_target_value
            }
        }
    }

    pub fn always_bright(&self) -> bool {
        matches!(self, Hostile::Vex(_))
    }

    pub fn hurt_by(&mut self, source: &crate::game::play::DamageSource) {
        if let Hostile::Silverfish(silverfish) = self {
            silverfish.hurt_by(source);
        }
    }

    pub fn voice(&self, data: &SynchedData, voice: Voice) -> Option<u32> {
        match self {
            Hostile::Enderman(enderman) => enderman.voice(data, voice),
            Hostile::Endermite(endermite) => endermite.voice(voice),
            Hostile::Creeper(creeper) => creeper.voice(voice),
            Hostile::Silverfish(silverfish) => silverfish.voice(voice),
            Hostile::Spider(spider) => spider.voice(voice),
            Hostile::Skeleton(skeleton) => skeleton.voice(voice),
            Hostile::Giant => giant::voice(voice),
            Hostile::Cube(cube) => cube.voice(voice),
            Hostile::Vex(vex) => vex.voice(voice),
            Hostile::Phantom(phantom) => phantom.voice(voice),
            Hostile::Wither(wither) => wither.voice(voice),
            Hostile::Breeze(breeze) => breeze.voice(voice),
            Hostile::Warden(warden) => warden.voice(data, voice, None),
            Hostile::Creaking(creaking) => creaking.voice(data, voice),
            Hostile::Dragon(dragon) => dragon.voice(voice),
        }
    }

    pub fn save(&self, data: &SynchedData, freezing: bool, put: &mut impl FnMut(&str, Tag)) {
        match self {
            Hostile::Enderman(enderman) => enderman.save(data, put),
            Hostile::Endermite(endermite) => endermite.save(put),
            Hostile::Creeper(creeper) => creeper.save(data, put),
            Hostile::Skeleton(skeleton) => skeleton.save(data, freezing, put),
            Hostile::Cube(cube) => cube.save(data, put),
            Hostile::Vex(vex) => vex.save(put),
            Hostile::Phantom(phantom) => phantom.save(data, put),
            Hostile::Warden(warden) => warden.save(put),
            Hostile::Creaking(creaking) => creaking.save(data, put),
            Hostile::Wither(wither) => wither.save(data, put),
            Hostile::Dragon(dragon) => dragon.save(put),
            Hostile::Silverfish(_) | Hostile::Spider(_) | Hostile::Giant | Hostile::Breeze(_) => {}
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, attributes: &mut crate::game::play::attributes::Attributes) {
        match self {
            Hostile::Enderman(enderman) => enderman.load(tag, data),
            Hostile::Endermite(endermite) => endermite.load(tag),
            Hostile::Creeper(creeper) => creeper.load(tag, data),
            Hostile::Skeleton(skeleton) => skeleton.load(tag, data),
            Hostile::Cube(cube) => cube.load(tag),
            Hostile::Vex(vex) => vex.load(tag),
            Hostile::Phantom(phantom) => phantom.load(tag, data, attributes),
            Hostile::Warden(warden) => warden.load(tag, data),
            Hostile::Wither(wither) => wither.load(tag, data),
            Hostile::Dragon(dragon) => dragon.load(tag, data),
            Hostile::Silverfish(_) | Hostile::Spider(_) | Hostile::Giant | Hostile::Breeze(_) | Hostile::Creaking(_) => {}
        }
    }

    pub fn load_size(&mut self, tag: &Compound, data: &mut SynchedData, attributes: &mut crate::game::play::attributes::Attributes) {
        if let Hostile::Cube(cube) = self {
            cube.load_size(tag, data, attributes);
        }
    }
}

pub fn stride(kind: &MobKind) -> Option<f32> {
    matches!(kind, MobKind::Hostile(Hostile::Warden(_))).then_some(warden::STRIDE)
}

pub fn register_goals(mob: &mut MobState) {
    let MobKind::Hostile(hostile) = &mob.kind else {
        return;
    };
    match hostile {
        Hostile::Enderman(_) => enderman::register_goals(mob),
        Hostile::Endermite(_) => endermite::register_goals(mob),
        Hostile::Creeper(_) => creeper::register_goals(mob),
        Hostile::Silverfish(_) => silverfish::register_goals(mob),
        Hostile::Spider(_) => spider::register_goals(mob),
        Hostile::Skeleton(_) => skeleton::register_goals(mob),
        Hostile::Cube(_) => cube::register_goals(mob),
        Hostile::Giant => {}
        Hostile::Vex(_) => vex::register_goals(mob),
        Hostile::Phantom(_) => phantom::register_goals(mob),
        Hostile::Wither(_) => wither::register_goals(mob),
        Hostile::Breeze(_) => breeze::register_goals(mob),
        Hostile::Warden(_) => warden::register_goals(mob),
        Hostile::Creaking(_) => creaking::register_goals(mob),
        Hostile::Dragon(_) => {}
    }
    reassess_weapon_goal(mob);
}

