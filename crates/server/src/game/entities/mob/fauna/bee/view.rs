use calcite_ai::brain::ManhattanBox;
use calcite_ai::{BeeMind, BeeView, CombatView, Combatant, Hive, MobView, PathGlance};
use calcite_data::entity_data_ids::BEE_DATA_FLAGS_ID;
use calcite_data::{BlockState, EnvValue, env_ids, tags};
use calcite_protocol::play::EntityValue;
use calcite_world::Occupancy;

use super::super::super::hurt::dead_or_dying;
use super::super::super::view::MobCtx;
use super::super::super::voice::sound_id;
use super::super::super::state;
use super::super::temper::AngerHost;
use super::{FLAG_HAS_NECTAR, FLAG_HAS_STUNG, flagged};
use crate::game::entities::data::SILENT;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::world::blocks::{UPDATE_ALL, UPDATE_CLIENTS};

const BEEHIVES: &str = "minecraft:beehives";
const BEE_ATTRACTIVE: &str = "minecraft:bee_attractive";
const BEE_GROWABLES: &str = "minecraft:bee_growables";
const POI_TYPES: &str = "minecraft:point_of_interest_type";
const BEE_HOME: &str = "minecraft:bee_home";
const SUNFLOWER: &str = "minecraft:sunflower";
const HALF: &str = "half";
const UPPER: &str = "upper";
const WATERLOGGED: &str = "waterlogged";
const AGE: &str = "age";
const BERRIES: &str = "berries";
const SWEET_BERRY_BUSH: &str = "minecraft:sweet_berry_bush";
const CAVE_VINES: [&str; 2] = ["minecraft:cave_vines", "minecraft:cave_vines_plant"];
const CROP_BLOCKS: [&str; 5] = ["minecraft:wheat", "minecraft:carrots", "minecraft:potatoes", "minecraft:beetroots", "minecraft:torchflower_crop"];
const STEM_BLOCKS: [&str; 2] = ["minecraft:melon_stem", "minecraft:pumpkin_stem"];
const MAX_STEM_AGE: usize = 7;
const MAX_BERRY_AGE: usize = 3;
const POLLINATE_SOUND: &str = "minecraft:entity.bee.pollinate";
const NEUTRAL: i32 = 6;
const MAX_OCCUPANTS: usize = 3;
const PEACEFUL: u8 = 0;

fn property_is(state: BlockState, name: &str, value: &str) -> bool {
    state.block().property(name).and_then(|property| state.value(property).map(|index| property.values()[index] == value)).unwrap_or(false)
}

fn aged(state: BlockState, max: Option<usize>) -> Option<BlockState> {
    let property = state.block().property(AGE)?;
    let age = state.value(property)?;
    let max = max.unwrap_or(property.values().len() - 1);
    (age < max).then(|| state.with(property, age + 1)).flatten()
}

pub fn attracts_bees(state: BlockState) -> bool {
    if !state.is_in_tag(BEE_ATTRACTIVE) || property_is(state, WATERLOGGED, "true") {
        return false;
    }
    state.block().name() != SUNFLOWER || property_is(state, HALF, UPPER)
}

#[test]
fn bee_finishes_torchflower_crop() {
    let crop = calcite_data::Block::from_name("minecraft:torchflower_crop").unwrap().default_state();
    let (bud, _) = grown(crop).unwrap();
    assert!(property_is(bud, AGE, "1"));
    let (flower, flags) = grown(bud).unwrap();
    assert_eq!(flower.block().name(), "minecraft:torchflower");
    assert_eq!(flags, UPDATE_ALL);
    assert!(grown(flower).is_none());
}

fn grown(state: BlockState) -> Option<(BlockState, u32)> {
    if !state.is_in_tag(BEE_GROWABLES) {
        return None;
    }
    let name = state.block().name();
    if name == "minecraft:torchflower_crop" && property_is(state, AGE, "1") {
        return Some((calcite_data::Block::from_name("minecraft:torchflower")?.default_state(), UPDATE_ALL));
    }
    if CROP_BLOCKS.contains(&name) {
        return aged(state, None).map(|grown| (grown, UPDATE_ALL));
    }
    if STEM_BLOCKS.contains(&name) {
        return aged(state, Some(MAX_STEM_AGE)).map(|grown| (grown, UPDATE_ALL));
    }
    if name == SWEET_BERRY_BUSH {
        return aged(state, Some(MAX_BERRY_AGE)).map(|grown| (grown, UPDATE_ALL));
    }
    if CAVE_VINES.contains(&name) && !property_is(state, BERRIES, "true") {
        let property = state.block().property(BERRIES)?;
        let index = property.values().iter().position(|value| *value == "true")?;
        return state.with(property, index).map(|grown| (grown, UPDATE_CLIENTS));
    }
    None
}

impl MobCtx<'_> {
    fn bee_flags(&self) -> u8 {
        match self.pending(BEE_DATA_FLAGS_ID) {
            EntityValue::Byte(flags) => *flags,
            _ => 0,
        }
    }

    fn bee_flag(&self, flag: u8) -> bool {
        self.bee_flags() & flag != 0
    }
}

impl BeeView for MobCtx<'_> {
    fn bee(&self) -> &BeeMind {
        self.bee.as_deref().expect("only bees have a bee mind")
    }

    fn bee_mut(&mut self) -> &mut BeeMind {
        self.bee.as_deref_mut().expect("only bees have a bee mind")
    }

    fn bee_angry(&self) -> bool {
        self.angry()
    }

    fn has_nectar(&self) -> bool {
        self.bee_flag(FLAG_HAS_NECTAR)
    }

    fn set_has_nectar(&mut self, nectar: bool) {
        if nectar {
            self.bee_mut().ticks_without_nectar = 0;
        }
        let flags = flagged(self.bee_flags(), FLAG_HAS_NECTAR, nectar);
        self.synched.push((BEE_DATA_FLAGS_ID, EntityValue::Byte(flags)));
    }

    fn has_stung(&self) -> bool {
        self.bee_flag(FLAG_HAS_STUNG)
    }

    fn raining(&self) -> bool {
        self.me.world.levels[self.me.level].weather.is_raining()
    }

    fn bees_stay_in_hive(&self) -> bool {
        let level = &self.me.world.levels[self.me.level];
        matches!(level.attribute(env_ids::BEES_STAY_IN_HIVE, self.me.body.position), EnvValue::Bool(true))
    }

    fn hive_at(&self, block: [i32; 3]) -> Option<Hive> {
        let room = self.me.world.levels[self.me.level].hive_room(block)?;
        Some(Hive { full: room.occupants == MAX_OCCUPANTS, near_fire: room.near_fire })
    }

    fn is_beehive(&self, block: [i32; 3]) -> bool {
        self.me.world.block_state(self.me.level, block).is_in_tag(BEEHIVES)
    }

    fn bee_homes(&self, radius: i32) -> Vec<[i32; 3]> {
        let tags = tags();
        let homes = tags.get(POI_TYPES, BEE_HOME).unwrap_or(&[]);
        let center = self.me.body.block_position();
        let level = &self.me.world.levels[self.me.level];
        let records = level.poi.borrow_mut().in_range(&|kind: u16| homes.contains(&u32::from(kind)), center, radius, Occupancy::Any);
        records.into_iter().map(|record| record.pos).collect()
    }

    fn enter_hive(&mut self, hive: [i32; 3]) {
        let flower = self.bee().saved_flower_pos;
        self.bee_mut().entering_hive = Some((hive, flower));
    }

    fn bee_flowers(&self, radius: i32) -> Vec<[i32; 3]> {
        let origin = self.me.body.block_position();
        ManhattanBox::new(origin, radius, radius, radius).filter(|&block| attracts_bees(self.me.world.block_state(self.me.level, block))).collect()
    }

    fn attracts_bees(&self, block: [i32; 3]) -> bool {
        attracts_bees(self.me.world.block_state(self.me.level, block))
    }

    fn loaded(&self, block: [i32; 3]) -> bool {
        self.me.world.is_loaded(self.me.level, block)
    }

    fn navigation_in_progress(&self) -> bool {
        !self.navigation_done()
    }

    fn path_glance(&self) -> Option<PathGlance> {
        let path = self.navigation.path.path()?;
        Some(PathGlance {
            nodes: path.nodes().iter().map(|node| [node.x, node.y, node.z]).collect(),
            target: path.target(),
            can_reach: path.can_reach(),
            done: path.is_done(),
        })
    }

    fn create_path_reaches(&mut self, block: [i32; 3], reach: i32) -> bool {
        self.navigate(|path, view, cache, walker| path.create_path_to(view, Some(cache), walker, block, reach)).is_some_and(|path| path.can_reach())
    }

    fn move_to_block(&mut self, block: [i32; 3], reach: i32, speed: f64) -> bool {
        self.navigate(|path, view, cache, walker| {
            let created = path.create_path_to(view, Some(cache), walker, block, reach);
            path.move_to(view, walker, created, speed)
        })
    }

    fn set_max_visited_nodes_multiplier(&mut self, multiplier: f32) {
        self.navigation.path.set_max_visited_nodes_multiplier(multiplier);
    }

    fn reset_max_visited_nodes_multiplier(&mut self) {
        self.navigation.path.reset_max_visited_nodes_multiplier();
    }

    fn grow_crop(&mut self, block: [i32; 3]) -> bool {
        let Some((state, flags)) = grown(self.me.world.block_state(self.me.level, block)) else {
            return false;
        };
        self.effects.push(Effect::BeeGrow(block, state, flags));
        true
    }

    fn pollinate_sound(&mut self) {
        if self.data.boolean(SILENT) {
            return;
        }
        let sound = Footstep { sound: sound_id(POLLINATE_SOUND).into(), volume: 1.0, pitch: 1.0, position: self.me.body.position };
        self.effects.push(Effect::Sound(sound, NEUTRAL));
    }
}

impl AngerHost for MobCtx<'_> {
    fn slain_held_target(&self) -> bool {
        let anger = self.held_anger();
        let Some(entity) = self.target.and_then(|target| self.store.get(target)) else {
            return false;
        };
        state(entity).is_some_and(|mob| mob.kind.is_mob()) && dead_or_dying(entity) && anger == Some(entity.uuid)
    }

    fn valid_target(&self) -> Option<(Combatant, Option<u128>)> {
        let target = CombatView::target(self)?;
        let combatant = self.combatant(target)?;
        Some((combatant, self.uuid_of(target)))
    }

    fn held_anger(&self) -> Option<u128> {
        self.anger.as_ref()?.anger.target
    }

    fn hold_anger(&mut self, uuid: Option<u128>) {
        if let Some(anger) = self.anger.as_mut() {
            anger.anger.target = uuid;
        }
    }

    fn restart_anger_timer(&mut self) {
        self.start_anger_timer();
    }

    fn still_angry(&self) -> bool {
        self.angry()
    }

    fn calm_down(&mut self) {
        self.stop_being_angry();
    }

    fn attackable_player(&self, target: &Combatant) -> bool {
        self.valid_player_target(target)
    }

    fn held_player_calm(&self, uuid: u128) -> bool {
        let Some(keeper) = self.keepers.iter().find(|keeper| keeper.uuid == uuid) else {
            return false;
        };
        let peaceful = self.me.world.difficulty == PEACEFUL;
        self.players.iter().find(|player| player.glimpse.id == keeper.id).is_some_and(|player| player.creative || player.spectator || peaceful)
    }
}
