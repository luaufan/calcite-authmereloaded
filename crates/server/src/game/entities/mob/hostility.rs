use std::sync::OnceLock;

use calcite_ai::{CombatView, Combatant, Glimpse, MobView, PlayerGlimpse, SwellerView, valid_target};
use calcite_data::attribute_ids::{ATTACK_DAMAGE, FOLLOW_RANGE};
use calcite_data::entity_is;
use calcite_data::entity_data_ids::CREEPER_DATA_SWELL_DIR;
use calcite_data::game_rule_ids::UNIVERSAL_ANGER;
use calcite_items::{EquipmentSlot, ItemStack};
use calcite_protocol::play::{self, EntityValue};

use super::view::{MobCtx, entity_glimpse};
use super::state;
use super::visibility::visibility_percent;
use crate::game::entities::data::INVISIBLE_FLAG;
use crate::game::entities::Entities;
use crate::game::entities::kind_set::KindSet;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::{ATTACK_ANIMATION, AttackRange, MAIN_HAND, SwingAnimation, animation_of};
use crate::physics::Aabb;

const PEACEFUL: u8 = 0;
const GHAST: &str = "minecraft:ghast";
const TAMABLE: &str = "TamableAnimal";
const CREEPER: &str = "minecraft:creeper";
const GOAT: &str = "minecraft:goat";
const PLAYER: &str = "minecraft:player";
const ATTACK_REACH_SQUARED: f32 = 2.04;
const ATTACK_REACH_OFFSET: f32 = 0.6;

fn player_kind() -> Option<usize> {
    static PLAYER_KIND: OnceLock<Option<usize>> = OnceLock::new();
    *PLAYER_KIND.get_or_init(|| calcite_data::entity_types().iter().position(|kind| kind.name == PLAYER))
}

pub fn melee_reaches(attack_area: Aabb, hitbox: &Aabb, weapon: Option<&ItemStack>, trim: f64) -> bool {
    let Some(range) = weapon.and_then(AttackRange::of) else {
        return reaches(attack_area, hitbox, f64::from(ATTACK_REACH_SQUARED).sqrt() - f64::from(ATTACK_REACH_OFFSET), trim);
    };
    let (min, max) = range.mob_reach();
    let within = |reach: f32| reaches(attack_area, hitbox, f64::from(reach), trim);
    within(max) && (min <= 0.0 || !within(min))
}

pub fn main_hand(entity: &Entity) -> Option<&ItemStack> {
    super::state(entity).and_then(|mob| mob.equipment.get(EquipmentSlot::MainHand))
}

fn reaches(attack_area: Aabb, hitbox: &Aabb, reach: f64, trim: f64) -> bool {
    attack_area.inflate([reach - trim, 0.0, reach - trim]).intersects(hitbox)
}

pub struct MobAttack {
    pub target: i32,
    pub damage: f32,
    pub on_fire: bool,
    pub empty_hand: bool,
    pub sting: Option<super::fauna::StingBackup>,
    pub position: [f64; 3],
    pub yaw: f32,
    pub fall_distance: f64,
    pub laser: Option<f32>,
    pub lift: bool,
    pub throw: bool,
    pub own_strike: bool,
}

pub struct Alert {
    pub mobs: Vec<i32>,
    pub target: i32,
    pub alert_others: bool,
}

pub(super) fn target_combatant(target: Option<i32>, (store, players): (&Entities, &[PlayerGlimpse]), peaceful: bool) -> Option<Combatant> {
    let id = target?;
    let target = match players.iter().find(|player| player.glimpse.id == id) {
        Some(player) => Combatant::of_player(player),
        None => mob_combatant(store.get(id)?, None)?,
    };
    let valid = !(target.player && (target.creative_or_spectator || peaceful)) && target.seen_as_enemy;
    valid.then_some(target)
}

pub fn checked_target(entity: &Entity, around: (&Entities, &[PlayerGlimpse]), difficulty: u8) -> Option<Combatant> {
    target_combatant(super::get_target(entity), around, difficulty == PEACEFUL)
}

pub(super) fn seen_by_anyone(entity: &Entity) -> bool {
    match super::armor_stand(entity) {
        Some(stand) => !entity.data.flag(INVISIBLE_FLAG) && !stand.marker(),
        None => entity_glimpse(entity).alive,
    }
}

pub(super) fn mob_combatant(entity: &Entity, viewer: Option<usize>) -> Option<Combatant> {
    let mob = state(entity)?;
    let glimpse = entity_glimpse(entity);
    let seen_by_anyone = seen_by_anyone(entity);
    Some(Combatant {
        glimpse,
        seen_by_anyone,
        seen_as_enemy: seen_by_anyone && !entity.invulnerable && entity.definition().name != GHAST && !(super::axolotl::is_axolotl(entity) && super::axolotl::playing_dead(&entity.data)),
        visibility: visibility_percent(entity, mob, viewer),
        player: false,
        creative_or_spectator: false,
        baby: mob.baby(),
        in_water: entity.wetness.in_water(),
        tame: entity_is(entity.kind, TAMABLE) && super::fauna::is_tame(&entity.data),
    })
}

pub fn swing(living: &mut super::living::Living, id: i32, hand: i32, animation: SwingAnimation) -> Option<Effect> {
    living.swinging.start_if_able(&living.effects, animation).then(|| Effect::ToTrackers(play::swing_animation(id, hand, animation.kind as i32, animation.duration)))
}

impl MobCtx<'_> {
    pub(super) fn melee_attack(&mut self, target: i32) -> MobAttack {
        let attack_damage = self.me.living.attributes.value(ATTACK_DAMAGE);
        let damage = if self.bee.is_some() { attack_damage as i32 as f32 } else { attack_damage as f32 };
        let sting = self.bee.is_some().then(|| super::fauna::tentative_sting(self));
        let empty_hand = self.equipment.get(EquipmentSlot::MainHand).is_none();
        MobAttack { target, damage, on_fire: self.on_fire, empty_hand, sting, position: self.me.body.position, yaw: self.me.body.rotation[0], fall_distance: self.me.body.fall_distance, laser: None, lift: false, throw: false, own_strike: false }
    }

    pub fn swing_main_hand(&mut self) {
        let animation = self
            .equipment
            .get(EquipmentSlot::MainHand)
            .map_or(SwingAnimation::DEFAULT, |stack| animation_of(stack, ATTACK_ANIMATION));
        self.effects.extend(swing(&mut self.me.living, self.id, MAIN_HAND, animation));
    }

    fn combatant_of_kinds(&self, id: i32, kinds: &[&str]) -> Option<Combatant> {
        if let Some(player) = self.players.iter().find(|player| player.glimpse.id == id) {
            return Some(Combatant::of_player(player));
        }
        let entity = self.store.get(id).filter(|entity| kinds.contains(&entity.definition().name))?;
        mob_combatant(entity, Some(self.kind))
    }

    fn attackable_combatant(&self, id: i32, spared_tag: &str) -> Option<Combatant> {
        if let Some(player) = self.players.iter().find(|player| player.glimpse.id == id) {
            return Some(Combatant::of_player(player));
        }
        let entity = self.store.get(id).filter(|entity| !super::hurt::in_entity_tag(entity.kind, spared_tag) && super::armor_stand(entity).is_none())?;
        mob_combatant(entity, Some(self.kind))
    }

    pub(super) fn attackable_living_in(&self, area: &Aabb, spared_tag: &str) -> Vec<Combatant> {
        self.store.search_with_players(area).into_iter().filter_map(|id| self.attackable_combatant(id, spared_tag)).collect()
    }

    fn refuses_target(&self, target: Option<i32>) -> bool {
        let goat = target.and_then(|id| self.store.get(id)).is_some_and(|entity| entity.definition().name == GOAT);
        goat && calcite_data::entity_types()[self.kind].name == CREEPER
    }

    fn attack_area(&self) -> Aabb {
        let own = self.me.body.area(self.me.size);
        let Some(vehicle) = self.vehicle.and_then(|id| self.store.get(id)) else {
            return own;
        };
        let mount = vehicle.bounding_box();
        Aabb {
            min: [own.min[0].min(mount.min[0]), own.min[1], own.min[2].min(mount.min[2])],
            max: [own.max[0].max(mount.max[0]), own.max[1], own.max[2].max(mount.max[2])],
        }
    }
}

impl MobCtx<'_> {
    fn hitbox_of(&self, target: &Glimpse) -> Aabb {
        let mut hitbox = Aabb::of_body(target.position, target.size[0], target.size[1]);
        let vehicle = match self.players.iter().find(|player| player.glimpse.id == target.id) {
            Some(player) => player.vehicle,
            None => self.store.get(target.id).and_then(|entity| entity.vehicle),
        };
        let game_time = self.me.world.levels[self.me.level].game_time();
        if let Some(seat) = vehicle.and_then(|vehicle| self.store.rider_position(vehicle, target.id, [0.0; 3], game_time)) {
            hitbox.min[1] = hitbox.min[1].max(seat[1]);
        }
        hitbox
    }
}

impl CombatView for MobCtx<'_> {
    fn target_unchecked(&self) -> Option<i32> {
        self.target
    }

    fn set_target(&mut self, target: Option<i32>) {
        super::zombified_piglin::alarm(self, target);
        self.fox_set_target(target);
        if self.refuses_target(target) {
            return;
        }
        self.target = valid_target(self, target);
        self.enderman_aim(target);
    }

    fn combatant(&self, id: i32) -> Option<Combatant> {
        if let Some(player) = self.players.iter().find(|player| player.glimpse.id == id) {
            return Some(Combatant::of_player(player));
        }
        self.store.get(id).and_then(|entity| mob_combatant(entity, Some(self.kind)))
    }

    fn combatants_of(&self, kinds: &'static [&'static str], inflate: f64) -> Vec<Combatant> {
        let area = self.nearby_box([inflate; 3]);
        self.store
            .search_kinds(&area, KindSet::named(kinds))
            .into_iter()
            .filter_map(|id| self.combatant_of_kinds(id, kinds))
            .collect()
    }

    fn combatants_of_class(&self, class: &'static str, inflate: f64) -> Vec<Combatant> {
        let area = self.nearby_box([inflate; 3]);
        let player = crate::game::entities::player_kind();
        self.store
            .search_kinds(&area, KindSet::of_class(class).without(player))
            .into_iter()
            .filter_map(|id| self.store.get(id))
            .filter_map(|entity| mob_combatant(entity, Some(self.kind)))
            .collect()
    }

    fn attackable_living_except(&self, tag: &'static str, inflate: f64) -> Vec<Combatant> {
        self.attackable_living_in(&self.nearby_box([inflate; 3]), tag)
    }

    fn peaceful(&self) -> bool {
        self.me.world.difficulty == PEACEFUL
    }

    fn allied(&self, target: i32) -> bool {
        self.allied_with(target)
    }

    fn same_team(&self, target: i32) -> bool {
        self.on_same_team(target)
    }

    fn follow_range(&self) -> f64 {
        self.me.living.attributes.value(FOLLOW_RANGE)
    }

    fn last_hurt_by_mob(&self) -> Option<(i32, i32)> {
        self.last_hurt_by
    }

    fn universal_anger(&self) -> bool {
        self.me.world.rules.boolean(UNIVERSAL_ANGER)
    }

    fn game_time(&self) -> i64 {
        self.me.world.levels[self.me.level].game_time()
    }

    fn set_aggressive(&mut self, aggressive: bool) {
        self.aggression.push(aggressive);
    }

    fn create_path_to(&mut self, target: i32) -> bool {
        let Some(target) = self.glimpse(target) else {
            return false;
        };
        let block = target.position.map(|value| value.floor() as i32);
        let created = self.navigate(|path, view, cache, walker| path.create_path_to_entity(view, Some(cache), walker, block, 0));
        let found = created.is_some();
        self.navigation.created = created;
        found
    }

    fn follow_created_path(&mut self, speed: f64) -> bool {
        let created = self.navigation.created.take();
        self.navigate(|path, view, _, walker| path.move_to(view, walker, created, speed))
    }

    fn move_to_entity_within(&mut self, target: i32, reach: i32, speed: f64) -> bool {
        let Some(target) = self.glimpse(target) else {
            return false;
        };
        let block = target.position.map(|value| value.floor() as i32);
        self.navigate(|path, view, cache, walker| path.move_to_entity_within(view, Some(cache), walker, block, reach, speed))
    }

    fn within_melee_range(&self, target: i32) -> bool {
        let Some(target) = self.glimpse(target) else {
            return false;
        };
        let hitbox = self.hitbox_of(&target);
        let trim = self.melee_reach_trim();
        melee_reaches(self.attack_area(), &hitbox, self.active_item(), trim)
    }

    fn swing(&mut self) {
        self.swing_main_hand();
    }

    fn hurt_target(&mut self, target: i32) {
        if self.is_iron_golem() {
            return self.golem_hurt_target(target);
        }
        if super::nether::hurt_target(self, target) {
            return;
        }
        if !deals_melee_damage(self.kind) {
            return;
        }
        self.warden_strike();
        self.creaking_strike();
        self.ravager_strike();
        self.panda_bites();
        let attack = self.melee_attack(target);
        self.strike(Effect::Attack(Box::new(attack)));
    }

    fn bite(&mut self, target: i32) {
        self.hurt_target(target);
        calcite_ai::FoxView::fox_sound(self, calcite_ai::FoxSound::Bite);
    }

    fn stand(&mut self, standing: bool) {
        self.stand_bear(standing);
    }

    fn warn(&mut self) {
        self.warn_bear();
    }

    fn alert_others(&mut self, hurt_by: i32, [x0, y0, z0, x1, y1, z1]: [f64; 6], ignored: &'static [&'static str]) {
        let area = Aabb::new([x0, y0, z0], [x1, y1, z1]);
        if self.bee.is_some() && !self.glimpse(hurt_by).is_some_and(|attacker| self.line_of_sight(&attacker)) {
            return;
        }
        let mobs = self
            .store
            .search(&area)
            .into_iter()
            .filter(|&id| id != self.id)
            .filter_map(|id| self.store.get(id))
            .filter(|other| super::instance_of(other.kind, self.kind) && !ignored.contains(&other.definition().name))
            .filter(|other| state(other).is_some())
            .filter(|other| super::fauna::alert_allowed(self, other.id, hurt_by))
            .map(|other| other.id)
            .collect();
        self.effects.push(Effect::Alert(Box::new(Alert { mobs, target: hurt_by, alert_others: true })));
    }

    fn entity_is(&self, id: i32, class: &'static str) -> bool {
        if self.players.iter().any(|player| player.glimpse.id == id) {
            return player_kind().is_some_and(|kind| entity_is(kind, class));
        }
        self.store.get(id).is_some_and(|entity| entity_is(entity.kind, class))
    }

    fn owned_by(&self, target: i32) -> bool {
        super::fauna::owned_by(self, target)
    }

    fn spares(&self, target: &Combatant) -> bool {
        self.golem_spares(target) || self.illager_spares(target) || self.breeze_spares(target)
    }

    fn attack_rule(&self, target: &Combatant) -> Option<bool> {
        self.warden_attack_rule(target)
    }

    fn refuses_attacks(&self) -> bool {
        self.baby && matches!(self.aquatic.as_deref(), Some(super::aquatic::Aquatic::Dolphin(_)))
    }

    fn angry_at(&self, target: &Combatant) -> bool {
        super::fauna::angry_at(self, target)
    }
}

impl SwellerView for MobCtx<'_> {
    fn swell_dir(&self) -> i32 {
        match self.synched.iter().rev().find(|(slot, _)| *slot == CREEPER_DATA_SWELL_DIR) {
            Some((_, EntityValue::Int(dir))) => *dir,
            _ => self.data.int(CREEPER_DATA_SWELL_DIR),
        }
    }

    fn set_swell_dir(&mut self, dir: i32) {
        self.synched.push((CREEPER_DATA_SWELL_DIR, EntityValue::Int(dir)));
    }

    fn dead_or_dying(&self, target: i32) -> bool {
        if let Some(player) = self.players.iter().find(|player| player.glimpse.id == target) {
            return !player.glimpse.alive;
        }
        match self.store.get(target) {
            Some(entity) => super::health(&entity.data) <= 0.0,
            None => !self.store.departed_intact(target),
        }
    }
}

fn deals_melee_damage(kind: usize) -> bool {
    calcite_data::entity_types()[kind].name != CREEPER
}
