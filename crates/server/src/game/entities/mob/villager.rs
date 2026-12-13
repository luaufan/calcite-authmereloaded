use calcite_ai::brain::Schedule;
use calcite_data::data_serializers;
use calcite_data::entity_data_ids::{
    ABSTRACT_VILLAGER_DATA_UNHAPPY_COUNTER, VILLAGER_DATA_VILLAGER_DATA, VILLAGER_DATA_VILLAGER_DATA_FINALIZED,
};
use calcite_data::villager_type_of_biome;
use calcite_items::MerchantOffer;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::ageable::Ageable;
use super::gossips::{Gossips, TRADING};
use crate::game::entities::tick::Effect;
use super::simple_container::SimpleContainer;
use super::view::MobCtx;
use super::MobKind;
use crate::game::entities::entity::{Behavior, Entity};
use crate::world::World;
use super::voice::{Voice, sound_id};
use crate::game::entities::data::SynchedData;
use crate::physics::Dimensions;
use crate::world::registry_entries;

pub const VILLAGER: &str = "minecraft:villager";
pub const BABY_DIMENSIONS: Dimensions = Dimensions {
    width: 0.49,
    height: 0.98,
    eye_height: 0.63,
};
pub const AMBIENT_INTERVAL: i32 = 80;
const FIRE_NEIGHBOR_MALUS: f32 = 16.0;
const FIRE_MALUS: f32 = -1.0;
const TYPES: &str = "minecraft:villager_type";
const PROFESSIONS: &str = "minecraft:villager_profession";
const BIOMES: &str = "minecraft:worldgen/biome";
const DEFAULT_TYPE: &str = "minecraft:plains";
const DEFAULT_PROFESSION: &str = "minecraft:none";
const MIN_LEVEL: i32 = 1;
const INVENTORY_SIZE: usize = 8;
const GOSSIP_DECAY_INTERVAL: i64 = 24000;
const VILLAGER_FOOD: &str = "minecraft:villager_food";
const ITEMS: &str = "minecraft:item";
const PICKS_UP: &str = "minecraft:villager_picks_up";

fn entry_id(registry: &str, name: &str) -> Option<i32> {
    calcite_data::registry(registry)?.id_of(name).map(|id| id as i32)
}

fn entry_name(registry: &str, id: i32) -> &'static str {
    calcite_data::registry(registry)
        .and_then(|registry| registry.name_of(id as usize))
        .expect("villager data holds registered ids")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VillagerData {
    pub kind: i32,
    pub profession: i32,
    pub level: i32,
}

impl VillagerData {
    pub fn of(data: &SynchedData, slot: u8) -> VillagerData {
        match *data.get(slot) {
            EntityValue::Villager(_, [kind, profession, level]) => VillagerData { kind, profession, level },
            _ => unreachable!("villager data slots hold villager data"),
        }
    }

    pub fn store(self, data: &mut SynchedData, slot: u8) {
        data.set(slot, self.value());
    }

    pub fn define(self, data: &mut SynchedData, slot: u8) {
        data.redefine(slot, self.value());
    }

    fn value(self) -> EntityValue {
        let serializer = i32::from(data_serializers::VILLAGER_DATA);
        EntityValue::Villager(serializer, [self.kind, self.profession, self.level.max(MIN_LEVEL)])
    }

    pub fn default_data() -> VillagerData {
        VillagerData {
            kind: entry_id(TYPES, DEFAULT_TYPE).expect("plains is a villager type"),
            profession: entry_id(PROFESSIONS, DEFAULT_PROFESSION).expect("none is a profession"),
            level: MIN_LEVEL,
        }
    }

    pub fn load(tag: &Tag) -> Option<VillagerData> {
        let Tag::Compound(tag) = tag else {
            return None;
        };
        let defaults = VillagerData::default_data();
        let named = |key: &str, registry: &str| tag.string(key).and_then(calcite_data::identifier::parse).and_then(|name| entry_id(registry, &name));
        Some(VillagerData {
            kind: named("type", TYPES).unwrap_or(defaults.kind),
            profession: named("profession", PROFESSIONS).unwrap_or(defaults.profession),
            level: tag.int("level").unwrap_or(MIN_LEVEL).max(MIN_LEVEL),
        })
    }

    pub fn save(self) -> Tag {
        let mut tag = Compound::new();
        tag.insert("type".to_owned(), Tag::String(entry_name(TYPES, self.kind).to_owned()));
        tag.insert("profession".to_owned(), Tag::String(entry_name(PROFESSIONS, self.profession).to_owned()));
        tag.insert("level".to_owned(), Tag::Int(self.level));
        Tag::Compound(tag)
    }
}

pub fn type_of_biome(biome: Option<u32>) -> i32 {
    let biome = biome.and_then(|biome| registry_entries(BIOMES)?.get(biome as usize).copied());
    let kind = biome.and_then(villager_type_of_biome).unwrap_or(DEFAULT_TYPE);
    entry_id(TYPES, kind).expect("villager types by biome are registered")
}

pub fn finalize_type(data: &mut SynchedData, finalized_slot: u8, data_slot: u8, biome: Option<u32>) {
    if data.boolean(finalized_slot) {
        return;
    }
    let mut villager = VillagerData::of(data, data_slot);
    villager.kind = type_of_biome(biome);
    villager.store(data, data_slot);
    data.set(finalized_slot, EntityValue::Bool(true));
}

pub struct Reprice {
    pub trader: i32,
    pub source: Option<u128>,
    pub offers: Option<Vec<MerchantOffer>>,
}

pub struct Villager {
    pub ageable: Ageable,
    pub food_level: i8,
    pub gossips: Gossips,
    pub xp: i32,
    pub last_restock: i64,
    pub last_gossip_decay: i64,
    pub restocks_today: i32,
    pub offers: Option<Vec<MerchantOffer>>,
    pub inventory: SimpleContainer,
    pub last_restock_check_day: i64,
    pub last_gossip_time: i64,
    pub trading_player: Option<i32>,
    pub last_traded_player: Option<u128>,
    pub trade_facts: Option<Box<calcite_loot::EntityParams>>,
    pub retired_brain: Option<Box<super::MobBrain>>,
}

impl Default for Villager {
    fn default() -> Villager {
        Villager {
            ageable: Ageable::default(),
            food_level: 0,
            gossips: Gossips::default(),
            xp: 0,
            last_restock: 0,
            last_gossip_decay: 0,
            restocks_today: 0,
            offers: None,
            inventory: SimpleContainer::new(INVENTORY_SIZE),
            last_restock_check_day: 0,
            last_gossip_time: 0,
            trading_player: None,
            last_traded_player: None,
            trade_facts: None,
            retired_brain: None,
        }
    }
}

impl Villager {
    pub fn repricing(&self, source: Option<u128>, snapshot: bool) -> Option<Reprice> {
        let trader = self.trading_player?;
        let offers = if snapshot { self.offers.clone() } else { None };
        Some(Reprice { trader, source, offers })
    }

    pub fn reprice(&self, source: Option<u128>, snapshot: bool) -> Option<Effect> {
        self.repricing(source, snapshot).map(|reprice| Effect::Reprice(Box::new(reprice)))
    }

    pub fn needs_restock(&self) -> bool {
        self.offers.iter().flatten().any(MerchantOffer::needs_restock)
    }

    fn offers_mut(&mut self) -> impl Iterator<Item = &mut MerchantOffer> {
        self.offers.iter_mut().flatten()
    }

    pub fn restock(&mut self, game_time: i64) {
        self.offers_mut().for_each(MerchantOffer::update_demand);
        self.offers_mut().for_each(|offer| offer.uses = 0);
        self.last_restock = game_time;
        self.restocks_today += 1;
    }

    pub fn catch_up_demand(&mut self, missed: i32) {
        if missed > 0 {
            self.offers_mut().for_each(|offer| offer.uses = 0);
        }
        for _ in 0..missed {
            self.offers_mut().for_each(MerchantOffer::update_demand);
        }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put("VillagerData", VillagerData::of(data, VILLAGER_DATA_VILLAGER_DATA).save());
        put("VillagerDataFinalized", Tag::Byte(i8::from(data.boolean(VILLAGER_DATA_VILLAGER_DATA_FINALIZED))));
        put("FoodLevel", Tag::Byte(self.food_level));
        put("Gossips", self.gossips.save());
        put("Xp", Tag::Int(self.xp));
        put("LastRestock", Tag::Long(self.last_restock));
        put("LastGossipDecay", Tag::Long(self.last_gossip_decay));
        put("RestocksToday", Tag::Int(self.restocks_today));
        if let Some(offers) = &self.offers {
            put("Offers", calcite_items::encode_offers(offers));
        }
        put("Inventory", self.inventory.save());
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        let villager = tag.get("VillagerData").and_then(VillagerData::load);
        if tag.boolean("VillagerDataFinalized").unwrap_or(false) || villager.is_some() {
            data.set(VILLAGER_DATA_VILLAGER_DATA_FINALIZED, EntityValue::Bool(true));
            villager.unwrap_or_else(VillagerData::default_data).store(data, VILLAGER_DATA_VILLAGER_DATA);
        }
        self.food_level = tag.byte("FoodLevel").unwrap_or(0);
        self.gossips.clear();
        if let Some(saved) = tag.list("Gossips") {
            self.gossips.put_all(&Gossips::load(saved));
        }
        self.xp = tag.int("Xp").unwrap_or(0);
        self.last_restock = tag.long("LastRestock").unwrap_or(0);
        self.last_gossip_decay = tag.long("LastGossipDecay").unwrap_or(0);
        self.restocks_today = tag.int("RestocksToday").unwrap_or(0);
        self.offers = tag.get("Offers").and_then(calcite_items::decode_offers);
        self.inventory.load(tag.list("Inventory").unwrap_or_default());
    }

    pub fn tick(&mut self, data: &mut SynchedData, game_time: i64) {
        let unhappy = data.int(ABSTRACT_VILLAGER_DATA_UNHAPPY_COUNTER);
        if unhappy > 0 {
            data.set(ABSTRACT_VILLAGER_DATA_UNHAPPY_COUNTER, EntityValue::Int(unhappy - 1));
        }
        if self.last_gossip_decay == 0 {
            self.last_gossip_decay = game_time;
        } else if game_time >= self.last_gossip_decay + GOSSIP_DECAY_INTERVAL {
            self.gossips.decay();
            self.last_gossip_decay = game_time;
        }
    }
}

pub fn nutrition(stack: &calcite_items::ItemStack) -> Option<i32> {
    match stack.component(VILLAGER_FOOD) {
        Some(calcite_items::Value::Record(fields)) => match fields.first() {
            Some(calcite_items::Value::Int(nutrition)) => Some(*nutrition),
            _ => None,
        },
        _ => None,
    }
}

pub fn wants_to_pick_up(villager: &Villager, data: &SynchedData, stack: &calcite_items::ItemStack) -> bool {
    let picks_up = calcite_data::tags().get(ITEMS, PICKS_UP).is_some_and(|items| items.contains(&stack.item));
    let profession = VillagerData::of(data, VILLAGER_DATA_VILLAGER_DATA).profession;
    let requested = calcite_data::professions().get(profession as usize).is_some_and(|profession| profession.requested_items.contains(&stack.item));
    (picks_up || nutrition(stack).is_some() || requested) && villager.inventory.can_add(stack)
}

pub fn sleeping_pos_of(data: &SynchedData) -> Option<[i32; 3]> {
    match data.get(calcite_data::entity_data_ids::LIVING_ENTITY_SLEEPING_POS_ID) {
        EntityValue::PresentBlockPos(_, packed) => Some(calcite_protocol::play::unpack_block_position(*packed)),
        _ => None,
    }
}

pub fn voice(villager: &Villager, data: &SynchedData, voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Ambient if sleeping_pos_of(data).is_some() => return None,
        Voice::Ambient if villager.trading_player.is_some() => "minecraft:entity.villager.trade",
        Voice::Ambient => "minecraft:entity.villager.ambient",
        Voice::Hurt => "minecraft:entity.villager.hurt",
        Voice::Death => "minecraft:entity.villager.death",
        Voice::Eat | Voice::Step => return None,
    };
    Some(sound_id(name))
}

pub fn finalize_spawn(data: &mut SynchedData, biome: Option<u32>) {
    finalize_type(data, VILLAGER_DATA_VILLAGER_DATA_FINALIZED, VILLAGER_DATA_VILLAGER_DATA, biome);
}

pub fn bear(data: &mut SynchedData, kind: i32) {
    let mut villager = VillagerData::of(data, VILLAGER_DATA_VILLAGER_DATA);
    villager.kind = kind;
    villager.profession = entry_id(PROFESSIONS, DEFAULT_PROFESSION).expect("none is a profession");
    villager.store(data, VILLAGER_DATA_VILLAGER_DATA);
    data.set(VILLAGER_DATA_VILLAGER_DATA_FINALIZED, EntityValue::Bool(true));
}

pub fn set_type(data: &mut SynchedData, kind: i32) {
    let mut villager = VillagerData::of(data, VILLAGER_DATA_VILLAGER_DATA);
    villager.kind = kind;
    villager.store(data, VILLAGER_DATA_VILLAGER_DATA);
    data.set(VILLAGER_DATA_VILLAGER_DATA_FINALIZED, EntityValue::Bool(true));
}

pub fn variant_name(data: &SynchedData) -> &'static str {
    variant_name_in(data, VILLAGER_DATA_VILLAGER_DATA)
}

pub fn variant_name_in(data: &SynchedData, slot: u8) -> &'static str {
    entry_name(TYPES, VillagerData::of(data, slot).kind)
}

pub fn type_name(data: &SynchedData) -> String {
    let profession = entry_name(PROFESSIONS, VillagerData::of(data, VILLAGER_DATA_VILLAGER_DATA).profession);
    let (namespace, path) = profession.split_once(':').unwrap_or(("minecraft", profession));
    format!("entity.{namespace}.villager.{path}")
}

const TRADE_GOSSIP: i32 = 2;
const HAPPY_EVENT: u8 = 14;
pub const REQUIRED_PATH_LENGTH: f32 = 48.0;

pub fn avoid_fire(mob: &mut super::MobState) {
    mob.navigation.malus.set(calcite_pathfinding::PathType::FireInNeighbor, FIRE_NEIGHBOR_MALUS);
    mob.navigation.malus.set(calcite_pathfinding::PathType::Fire, FIRE_MALUS);
}

pub fn constructed(mob: &mut super::MobState) {
    avoid_fire(mob);
    let follow_range = mob.living.attributes.value(calcite_data::attribute_ids::FOLLOW_RANGE);
    mob.navigation.path.set_can_open_doors(true);
    mob.navigation.path.set_can_float(true);
    mob.navigation.path.set_required_path_length_for(REQUIRED_PATH_LENGTH, follow_range);
    mob.can_pick_up_loot = true;
}

pub fn age_boundary_reached(mob: &mut super::MobState, data: &SynchedData, random: &mut calcite_random::LegacyRandom) {
    if !matches!(mob.kind, MobKind::Villager(_)) {
        return;
    }
    let old = mob.thinker.as_deref_mut().map(|thinker| Box::new(std::mem::take(&mut thinker.brain)));
    super::thinker::remake_brain(mob, data, random);
    if let MobKind::Villager(villager) = &mut mob.kind {
        villager.retired_brain = old;
    }
}

pub fn enter_level(entity: &mut Entity, world: &World, level: usize) {
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return;
    };
    let baby = mob.baby();
    let (MobKind::Villager(_), Some(thinker)) = (&mob.kind, mob.thinker.as_deref_mut()) else {
        return;
    };
    let schedule = if baby { Schedule::BabyVillager } else { Schedule::Villager };
    thinker.mind.set_schedule(schedule);
    let at = &world.levels[level];
    let position = entity.body.position;
    thinker.mind.update_activity_from_schedule(at.game_time(), |schedule| at.scheduled_activity(schedule, position));
}

pub fn after_brain(ctx: &mut MobCtx<'_>) {
    if let Some(villager) = ctx.villager.as_deref_mut()
        && let Some(traded) = villager.last_traded_player.take()
    {
        villager.gossips.add(traded, TRADING, TRADE_GOSSIP);
        ctx.effects.extend(villager.reprice(Some(traded), false));
        ctx.effects.push(Effect::ToTrackers(calcite_protocol::play::entity_event(ctx.id, HAPPY_EVENT)));
    }
    super::villager_raid::raid_check(ctx);
    if let Some(villager) = ctx.villager.as_deref_mut()
        && villager.offers.as_ref().is_none_or(Vec::is_empty)
    {
        villager.trading_player = None;
    }
}
