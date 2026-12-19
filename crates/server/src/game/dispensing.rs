use calcite_data::{BucketKind, DispenseBehavior, FluidType, ShootProjectile, entity_type_id};
use calcite_items::{ItemStack, Patch};
use calcite_random::RandomSource;

use super::Game;
use super::enchanted_conditions::tool_checks;
use super::entities::arrow::{ArrowKind, Pickup};
use super::entities::projectile::rocket::{new_rocket, shot_at_angle};
use super::entities::projectile::{dispensed_of, shoot, throw_of};
use super::entities::{Behavior, Entity, Member, create_entity, default_stack, mob};
use super::play::body::Footstep;
use super::sounds::NEUTRAL;
use super::spawn_eggs::create_placed;
use crate::physics::Aabb;
use crate::world::dispensing::{DispenseRequest, Outcome, Pouring, Source, pouring};
use crate::world::fluids::Poured;
use crate::world::game_events::Context;
use crate::world::interaction::block_center;

const WEAR: i32 = 1;
const PEACEFUL: u8 = 0;
const TRIDENT: &str = "minecraft:trident";
const ROCKET: &str = "minecraft:firework_rocket";
const SHEAR: &str = "minecraft:shear";
const ITEM_REGISTRY: &str = "minecraft:item";
const SULFUR_CUBE_SWALLOWABLE: &str = "minecraft:sulfur_cube_swallowable";

pub(super) fn block_area([x, y, z]: [i32; 3]) -> Aabb {
    let [x, y, z] = [x, y, z].map(f64::from);
    Aabb::new([x, y, z], [x + 1.0, y + 1.0, z + 1.0])
}

fn has_item_tag(item: u32, tag: &str) -> bool {
    calcite_data::tags().get(ITEM_REGISTRY, tag).is_some_and(|members| members.contains(&item))
}

pub(super) struct Projectile {
    pub entity: Entity,
    spread: Option<f64>,
}

impl Game {
    pub(super) fn dispense_from(&mut self, level: usize, request: DispenseRequest) {
        let DispenseRequest { source, mut stack, behaviors } = request;
        for &behavior in behaviors.iter() {
            let (remaining, success) = match self.dispense_with(level, source, &mut stack, behavior) {
                Outcome::Failure => continue,
                Outcome::Success => (stack, true),
                Outcome::Replaced(remaining) => (remaining, true),
                Outcome::Stopped => (stack, false),
            };
            let world = &mut self.shared.world.levels[level];
            world.dispense_stopped(source, behavior, success);
            world.store_dispensed(source, remaining);
            self.send_level_events(level);
            return;
        }
        let world = &mut self.shared.world.levels[level];
        world.dispense_exhausted(source);
        world.store_dispensed(source, stack);
        self.send_level_events(level);
    }

    fn dispense_with(&mut self, level: usize, source: Source, stack: &mut ItemStack, behavior: DispenseBehavior) -> Outcome {
        let peaceful = self.shared.difficulty() == PEACEFUL;
        let world = &mut self.shared.world.levels[level];
        match behavior {
            DispenseBehavior::BrushArmadillo => self.brush_from_dispenser(level, source, stack),
            DispenseBehavior::ChargeRespawnAnchor => world.charge_anchor_from_dispenser(source, stack),
            DispenseBehavior::ConvertToMud => world.convert_to_mud(source, stack),
            DispenseBehavior::DropItem => world.drop_dispensed(source, stack),
            DispenseBehavior::EmptyBucket => match pouring(stack) {
                Pouring::Mob => self.dispense_mob_bucket(level, source, stack),
                Pouring::Fluid(_) | Pouring::Solid | Pouring::Not => world.pour_bucket(source, stack),
            },
            DispenseBehavior::Equip => self.equip_from_dispenser(level, source, stack),
            DispenseBehavior::EquipChest => self.chest_from_dispenser(level, source, stack),
            DispenseBehavior::EquipSulfurCube => self.feed_from_dispenser(level, source, stack),
            DispenseBehavior::FillBottle => world.fill_bottle(source, stack),
            DispenseBehavior::FillBucket => world.fill_bucket(source, stack),
            DispenseBehavior::GrowPlant => world.grow_plant(source, stack),
            DispenseBehavior::Ignite => self.ignite_from_dispenser(level, source, stack),
            DispenseBehavior::InsertIntoContainer => world.insert_dispensed(source, stack),
            DispenseBehavior::PlaceArmorStand => self.dispense_armor_stand(level, source, stack),
            DispenseBehavior::PlaceBoat => self.dispense_boat(level, source, stack),
            DispenseBehavior::PlaceMinecart => self.dispense_minecart(level, source, stack),
            DispenseBehavior::PlaceBlock => {
                let obstacles = self.building_blockers(level, &block_area(source.target()));
                self.shared.world.levels[level].dispense_block(source, stack, &obstacles)
            }
            DispenseBehavior::Shear => self.shear_from_dispenser(level, source, stack),
            DispenseBehavior::ShootProjectile(shot) => self.shoot_from_dispenser(level, source, stack, &shot),
            DispenseBehavior::SpawnGolemFromCarvedPumpkin => world.place_golem_head(source, stack),
            DispenseBehavior::SpawnMob => self.dispense_spawn_egg(level, source, stack),
            DispenseBehavior::SpawnTnt => world.spawn_tnt_from_dispenser(source, stack),
            DispenseBehavior::SpawnWitherFromWitherSkeletonSkull => world.dispense_wither_skull(source, stack, peaceful),
            DispenseBehavior::TransformBlock(transformer) => self.transform_from_dispenser(level, source, stack, transformer),
        }
    }

    pub(in crate::game) fn building_blockers(&self, level: usize, area: &Aabb) -> Vec<Aabb> {
        let mut blockers = Vec::new();
        for member in self.entities[level].members_near(area) {
            match member {
                Member::Player(connection) => {
                    if let Some(player) = self.player(connection).filter(|player| player.blocks_building()) {
                        blockers.push(player.bounding_box(&self.shared));
                    }
                }
                Member::Entity(id) => {
                    if let Some(entity) = self.entities[level].get(id).filter(|entity| entity.blocks_building()) {
                        blockers.push(entity.bounding_box());
                    }
                }
            }
        }
        blockers
    }

    fn shoot_from_dispenser(&mut self, level: usize, source: Source, stack: &mut ItemStack, shot: &ShootProjectile) -> Outcome {
        let Some(projectile) = self.dispensed_projectile(stack) else {
            return Outcome::Failure;
        };
        let step = source.facing.offset().map(f64::from);
        let center = source.center();
        let position = std::array::from_fn(|axis| center[axis] + (shot.scale * step[axis] + shot.offset[axis]));
        self.launch_projectile(level, projectile, shot, (position, step), stack);
        stack.count -= 1;
        Outcome::Success
    }

    pub(super) fn launch_projectile(&mut self, level: usize, projectile: Projectile, shot: &ShootProjectile, (position, step): ([f64; 3], [f64; 3]), stack: &ItemStack) {
        let Projectile { mut entity, spread } = projectile;
        entity.body.position = position;
        super::entities::arrow::settle_loyalty(&mut entity, &self.shared.world.levels[level]);
        if let Some(spread) = spread {
            let random = &mut self.shared.world.levels[level].random;
            for axis in step {
                random.triangle(axis, spread);
            }
        }
        shoot(&mut entity, step, shot.power, shot.uncertainty);
        self.launch_entity(level, entity, stack);
    }

    pub(super) fn dispensed_projectile(&mut self, stack: &ItemStack) -> Option<Projectile> {
        let trident = entity_type_id(TRIDENT).filter(|_| default_stack(TRIDENT).is_some_and(|trident| trident.item == stack.item));
        if let Some(kind) = ArrowKind::of_item(stack.item).map(ArrowKind::entity).or(trident) {
            let mut entity = create_entity(kind, self.shared.next_entity_id())?;
            if let Behavior::Arrow(state) = &mut entity.behavior {
                let single = stack.copy_with_count(1);
                state.set_item(&mut entity.data, &single);
                state.pick_up_components(&single);
                state.pickup = Pickup::Allowed;
                if trident.is_some() {
                    state.hold_trident(&mut entity.data, &single);
                    state.weapon = Some(single);
                }
            }
            return Some(Projectile { entity, spread: None });
        }
        if default_stack(ROCKET).is_some_and(|rocket| rocket.item == stack.item) {
            let mut entity = new_rocket(self.shared.next_entity_id(), [0.0; 3], &stack.copy_with_count(1), None)?;
            shot_at_angle(&mut entity);
            return Some(Projectile { entity, spread: None });
        }
        if let Some(dispensed) = dispensed_of(stack.item) {
            let mut entity = create_entity(dispensed.entity, self.shared.next_entity_id())?;
            if let Behavior::Projectile(projectile) = &mut entity.behavior {
                projectile.set_item(&mut entity.data, stack);
            }
            return Some(Projectile { entity, spread: Some(dispensed.spread) });
        }
        let throw = throw_of(stack.item)?;
        let mut entity = create_entity(throw.entity, self.shared.next_entity_id())?;
        if let Behavior::Projectile(projectile) = &mut entity.behavior {
            projectile.set_item(&mut entity.data, stack);
        }
        Some(Projectile { entity, spread: throw.dispense_spread })
    }

    fn equip_from_dispenser(&mut self, level: usize, source: Source, stack: &mut ItemStack) -> Outcome {
        let area = block_area(source.target());
        for member in self.entities[level].members_near(&area) {
            match member {
                Member::Player(connection) => {
                    let reached = self
                        .player(connection)
                        .is_some_and(|player| player.bounding_box(&self.shared).intersects(&area) && player.can_equip_with_dispenser(stack));
                    if !reached {
                        continue;
                    }
                    let equip = stack.split(1);
                    let Some(player) = self.player_mut(connection) else {
                        continue;
                    };
                    if let Some(sound) = player.equip_with_dispenser(equip) {
                        self.send_sound(&sound, None);
                    }
                    self.flush_signals(connection);
                    return Outcome::Success;
                }
                Member::Entity(id) => {
                    let reached = self.entities[level]
                        .get(id)
                        .is_some_and(|entity| entity.bounding_box().intersects(&area) && mob::can_equip_with_dispenser(entity, stack));
                    if !reached {
                        continue;
                    }
                    let equip = stack.split(1);
                    self.affect_mob(level, id, |entity, _, effects| mob::equip_with_dispenser(entity, equip, effects));
                    return Outcome::Success;
                }
            }
        }
        Outcome::Failure
    }

    fn sulfur_cubes_in(&self, level: usize, area: &Aabb) -> Vec<i32> {
        self.entities[level]
            .members_near(area)
            .into_iter()
            .filter_map(|member| match member {
                Member::Entity(id) => Some(id),
                Member::Player(_) => None,
            })
            .filter(|id| self.entities[level].get(*id).is_some_and(|entity| entity.bounding_box().intersects(area) && mob::is_sulfur_cube(entity)))
            .collect()
    }

    fn feed_from_dispenser(&mut self, level: usize, source: Source, stack: &mut ItemStack) -> Outcome {
        if !has_item_tag(stack.item, SULFUR_CUBE_SWALLOWABLE) {
            return Outcome::Failure;
        }
        for id in self.sulfur_cubes_in(level, &block_area(source.target())) {
            if self.affect_mob(level, id, |entity, _, effects| mob::sulfur_equip(entity, stack, effects)) == Some(true) {
                stack.count -= 1;
                return Outcome::Success;
            }
        }
        Outcome::Failure
    }

    fn ignite_from_dispenser(&mut self, level: usize, source: Source, stack: &mut ItemStack) -> Outcome {
        let tnt_explodes = self.shared.world.rules.boolean(calcite_data::game_rule_ids::TNT_EXPLODES);
        let area = block_area(source.target());
        let cube = self.sulfur_cubes_in(level, &area).into_iter().find(|id| self.entities[level].get(*id).is_some_and(mob::sulfur_can_explode));
        let primed = cube.is_some_and(|id| self.affect_mob(level, id, |entity, _, effects| mob::prime_sulfur(entity, false, tnt_explodes, effects)) == Some(true));
        if !primed && !self.shared.world.levels[level].ignite_block(source) {
            return Outcome::Failure;
        }
        self.wear_dispensed(level, stack, WEAR);
        Outcome::Success
    }

    pub(super) fn wear_dispensed(&mut self, level: usize, stack: &mut ItemStack, amount: i32) {
        let tool = stack.clone();
        stack.hurt_and_break_unowned(amount, &mut tool_checks(&self.shared.world.levels[level], &tool));
    }

    fn dispense_mob_bucket(&mut self, level: usize, source: Source, stack: &mut ItemStack) -> Outcome {
        let Some(filled) = calcite_data::bucket(stack.item) else {
            return Outcome::Failure;
        };
        let BucketKind::Mob { entity: kind, empty_sound } = filled.kind else {
            return Outcome::Failure;
        };
        let fluid: FluidType = filled.fluid;
        let target = source.target();
        let Some(poured) = self.shared.world.levels[level].pour_mob_bucket(source, fluid) else {
            return Outcome::Failure;
        };
        if poured == Poured::Placed {
            self.send_level_events(level);
            let step = Footstep { sound: empty_sound.into(), volume: 1.0, pitch: 1.0, position: block_center(target) };
            self.play_footstep(level, &step, NEUTRAL, None);
        }
        let id = self.shared.next_entity_id();
        if let Some(mut entity) = create_placed(stack, kind as usize, (target, true, false), (&mut self.shared.world, level, id), mob::SpawnReason::Bucket) {
            mob::load_bucket_data(&mut entity, stack);
            self.place_hatched_at(level, (entity, None), (block_center(target), Context::of(None, None)));
        }
        let bucket = ItemStack::new(calcite_data::empty_bucket(), 1, Patch::default());
        self.shared.world.levels[level].consume_with_remainder(source, stack, bucket)
    }

    fn shearable_member(&self, level: usize, member: Member, area: &Aabb) -> Option<i32> {
        match member {
            Member::Entity(id) => self.entities[level].get(id).filter(|entity| entity.bounding_box().intersects(area)).map(|entity| entity.id),
            Member::Player(connection) => self
                .player(connection)
                .filter(|player| !player.is_spectator() && player.bounding_box(&self.shared).intersects(area))
                .map(|player| player.entity_id()),
        }
    }

    fn shear_from_dispenser(&mut self, level: usize, source: Source, stack: &mut ItemStack) -> Outcome {
        if !self.shared.world.levels[level].shear_hive(source, stack) && !self.shear_entity(level, source.target(), stack) {
            return Outcome::Failure;
        }
        self.wear_dispensed(level, stack, WEAR);
        Outcome::Success
    }

    fn shear_entity(&mut self, level: usize, target: [i32; 3], stack: &ItemStack) -> bool {
        let area = &block_area(target);
        for member in self.entities[level].members_near(area) {
            let Some(id) = self.shearable_member(level, member, area) else {
                continue;
            };
            if self.shear_off_leashes(level, id, None) {
                return true;
            }
            let Some(entity) = self.entities[level].get_mut(id) else {
                continue;
            };
            if !matches!(entity.behavior, Behavior::Mob(_)) {
                continue;
            }
            let Some(effects) = mob::sheared_by_dispenser(entity, stack) else {
                continue;
            };
            let position = entity.body.position;
            self.apply_entity_effects(level, id, position, effects);
            self.shared.world.levels[level].block_game_event(SHEAR, target, Context::default());
            return true;
        }
        false
    }
}
