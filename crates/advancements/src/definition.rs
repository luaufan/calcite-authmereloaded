use std::collections::HashMap;

use calcite_data::{DoubleBounds, IntBounds};
use calcite_loot::{BlockTest, DamageSourcePredicate, DistanceTest, EffectTest, EntityPredicate, LocationTest, LootCondition, NestedTable, ToolTest};
use calcite_nbt::Tag;

use crate::listeners::Listeners;

pub type Key = (u16, usize);

pub struct AdvancementSet {
    pub definitions: Box<[AdvancementDefinition]>,
    pub listeners: Listeners,
    pub(crate) by_name: HashMap<Box<str>, u16>,
    pub(crate) player_conditions: bool,
}

impl AdvancementSet {
    pub fn len(&self) -> usize {
        self.definitions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
    }

    pub fn id_of(&self, name: &str) -> Option<u16> {
        self.by_name.get(name).copied()
    }

    pub fn get(&self, advancement: u16) -> &AdvancementDefinition {
        &self.definitions[usize::from(advancement)]
    }

    pub fn trigger(&self, (advancement, criterion): Key) -> &Trigger {
        &self.get(advancement).criteria[criterion].trigger
    }

    pub fn player(&self, (advancement, criterion): Key) -> Option<&LootCondition> {
        self.get(advancement).criteria[criterion].player.as_ref()
    }

    pub fn has_player_conditions(&self) -> bool {
        self.player_conditions
    }

    pub fn key_hash(&self, (advancement, criterion): Key) -> i32 {
        let definition = self.get(advancement);
        definition.hash.wrapping_mul(31).wrapping_add(definition.criteria[criterion].hash)
    }
}

pub struct AdvancementDefinition {
    pub name: Box<str>,
    pub hash: i32,
    pub parent: Option<u16>,
    pub root: u16,
    pub in_tree: bool,
    pub children: Box<[u16]>,
    pub display: Option<AdvancementDisplay>,
    pub criteria: Box<[Criterion]>,
    pub requirements: Box<[Box<[u16]>]>,
    pub rewards: Rewards,
    pub entry: Box<[u8]>,
}

pub struct AdvancementDisplay {
    pub frame: u8,
    pub hidden: bool,
    pub announce_to_chat: bool,
    pub title: Tag,
    pub description: Tag,
}

#[derive(Default)]
pub struct Rewards {
    pub experience: i32,
    pub loot: Box<[NestedTable]>,
    pub recipes: Box<[Box<str>]>,
    pub function: Option<Box<str>>,
}

pub struct Criterion {
    pub name: Box<str>,
    pub hash: i32,
    pub trigger: Trigger,
    pub player: Option<LootCondition>,
}

pub struct Instance {
    pub trigger: Trigger,
    pub player: Option<LootCondition>,
}

pub enum Trigger {
    Impossible,
    Tick,
    RecipeUnlocked(Box<[Box<str>]>),
    RecipeCrafted { recipes: Box<[Box<str>]>, ingredients: Box<[ToolTest]> },
    CrafterRecipeCrafted { recipes: Box<[Box<str>]>, ingredients: Box<[ToolTest]> },
    InventoryChanged(InventoryChange),
    ConsumeItem(Option<ToolTest>),
    FishingRodHooked { rod: Option<ToolTest>, entity: Option<LootCondition>, item: Option<ToolTest> },
    ShotCrossbow(Option<ToolTest>),
    UsedTotem(Option<ToolTest>),
    FilledBucket(Option<ToolTest>),
    Location(Option<LootCondition>),
    ItemUsedOnBlock(Option<LootCondition>),
    AllayDropItemOnBlock(Option<LootCondition>),
    PlacedBlock(Option<LootCondition>),
    AnyBlockUse(Option<LootCondition>),
    DefaultBlockUse(Option<LootCondition>),
    KilledEntity(KillCriterion),
    KilledByEntity(KillCriterion),
    EnchantedItem { item: Option<ToolTest>, levels: IntBounds },
    BrewedPotion(Option<ToolTest>),
    SleptInBed,
    BeeNestDestroyed { block: BlockTest, item: Option<ToolTest>, bees: IntBounds },
    UsedEnderEye(DoubleBounds),
    ItemDurabilityChanged { item: Option<ToolTest>, durability: IntBounds, delta: IntBounds },
    BredAnimals { parent: Box<[LootCondition]>, partner: Box<[LootCondition]>, child: Box<[LootCondition]> },
    StartedRiding,
    UsingItem(Option<ToolTest>),
    AvoidVibration,
    HeroOfTheVillage,
    VoluntaryExile,
    KillMobNearSculkCatalyst(KillCriterion),
    ConstructBeacon(IntBounds),
    EnterBlock(BlockTest),
    SlideDownBlock(BlockTest),
    ChangedDimension { from: Option<Box<str>>, to: Option<Box<str>> },
    NetherTravel(Box<Travel>),
    FallFromHeight(Box<Travel>),
    RideEntityInLava(Box<Travel>),
    FallAfterExplosion { travel: Box<Travel>, cause: Box<[LootCondition]> },
    TargetHit { signal: IntBounds, projectile: Option<LootCondition> },
    GeneratesContainerLoot(Box<[Box<str>]>),
    PlayerHurtEntity { damage: Box<HurtCriterion>, entity: Option<LootCondition> },
    EntityHurtPlayer(Box<HurtCriterion>),
    ChanneledLightning(Box<[LootCondition]>),
    SpearMobs(Option<i32>),
    InteractedWithEntity { item: Option<ToolTest>, entity: Box<[LootCondition]> },
    TameAnimal(Box<[LootCondition]>),
    SummonedEntity(Box<[LootCondition]>),
    ThrownItemPickedUpByEntity { item: Option<ToolTest>, entity: Box<[LootCondition]> },
    KilledByArrow { victims: Box<[LootCondition]>, unique_entity_types: IntBounds, fired_from_weapon: Option<ToolTest> },
    ThrownItemPickedUpByPlayer { item: Option<ToolTest>, entity: Box<[LootCondition]> },
    ShearedEquipment { item: Option<ToolTest>, entity: Box<[LootCondition]> },
    VillagerTrade { item: Option<ToolTest>, villager: Box<[LootCondition]> },
    LightningStrike { lightning: Box<[LootCondition]>, bystander: Box<[LootCondition]> },
    Levitation { distance: Option<DistanceTest>, duration: IntBounds },
    EffectsChanged { effects: Option<Box<[EffectTest]>>, source: Box<[LootCondition]> },
    CuredZombieVillager { zombie: Box<[LootCondition]>, villager: Box<[LootCondition]> },
    Unfired(&'static str),
}

pub struct KillCriterion {
    pub entity: Box<[LootCondition]>,
    pub killing_blow: Option<DamageSourcePredicate>,
}

pub struct HurtCriterion {
    pub dealt: DoubleBounds,
    pub taken: DoubleBounds,
    pub source_entity: Option<EntityPredicate>,
    pub blocked: Option<bool>,
    pub kind: Option<DamageSourcePredicate>,
}

pub struct InventoryChange {
    pub occupied: IntBounds,
    pub full: IntBounds,
    pub empty: IntBounds,
    pub items: Box<[ToolTest]>,
}

pub struct Travel {
    pub start: Option<LocationTest>,
    pub distance: Option<DistanceTest>,
}
