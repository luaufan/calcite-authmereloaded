use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, RwLock};

use calcite_data::Snapshot;

pub struct LootTable {
    pub name: Box<str>,
    pub params: Box<str>,
    pub random_sequence: Option<Box<str>>,
    pub pools: Box<[LootPool]>,
    pub modifier: Box<[LootFunction]>,
}

pub struct LootPool {
    pub condition: Option<Box<LootCondition>>,
    pub modifier: Box<[LootFunction]>,
    pub rolls: IntProvider,
    pub bonus_rolls: LootFloat,
    pub entries: Box<[LootEntry]>,
}

pub struct LootEntry {
    pub kind: EntryKind,
    pub weight: i32,
    pub quality: i32,
    pub condition: Option<Box<LootCondition>>,
    pub modifier: Box<[LootFunction]>,
}

pub enum NestedTable {
    Named(Box<str>),
    Inline(Box<LootTable>),
}

pub enum EntryKind {
    Item(u32),
    Dynamic(Box<str>),
    Alternatives(Box<[LootEntry]>),
    Sequence(Box<[LootEntry]>),
    Group(Box<[LootEntry]>),
    Tables { tables: Box<[NestedTable]>, expand: bool },
    Tag { items: Box<[u32]>, expand: bool },
    Slots(Box<super::slots::SlotSource>),
    Empty,
}

#[derive(Clone)]
pub enum IntProvider {
    Constant(i32),
    Uniform(i32, i32),
    Binomial(i32, f32),
    Expr(Arc<super::numbers::IntExpr>),
}

#[derive(Clone)]
pub enum LootFloat {
    Constant(f32),
    Uniform(f32, f32),
    Expr(Arc<super::numbers::FloatExpr>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EntityTarget {
    This,
    Attacker,
    DirectAttacker,
    AttackingPlayer,
    TargetEntity,
    InteractingEntity,
}

pub struct EntityPredicate {
    pub types: Option<Box<[u32]>>,
    pub mainhand: Option<ToolTest>,
    pub head: Option<ToolTest>,
    pub distance: Option<DistanceTest>,
    pub vehicle: Option<Box<EntityPredicate>>,
    pub sheep_sheared: Option<Option<bool>>,
    pub cube_size: Option<(Option<i32>, Option<i32>)>,
    pub raider: Option<(bool, bool)>,
    pub fishing_hook: Option<Option<bool>>,
    pub components: Box<[(u16, calcite_items::Value)]>,
    pub parts: Box<[super::predicates::EntityPart]>,
}

pub struct DistanceTest {
    pub x: calcite_data::DoubleBounds,
    pub y: calcite_data::DoubleBounds,
    pub z: calcite_data::DoubleBounds,
    pub horizontal: calcite_data::DoubleBounds,
    pub absolute: calcite_data::DoubleBounds,
}

pub struct DamageSourcePredicate {
    pub tags: Box<[(Box<[u32]>, bool)]>,
    pub source_entity: Option<Box<EntityPredicate>>,
    pub direct_entity: Option<Box<EntityPredicate>>,
    pub is_direct: Option<bool>,
}

pub enum LootCondition {
    SurvivesExplosion,
    MatchBlock(BlockTest),
    AllOf(Box<[LootCondition]>),
    AnyOf(Box<[LootCondition]>),
    Inverted(Box<LootCondition>),
    TableBonus { enchantment: u32, chances: Box<[f32]> },
    RandomChance(LootFloat),
    Location { offset: [i32; 3], test: Option<Box<super::predicates::LocationTest>> },
    EntityPresent,
    EntityUnchecked(EntityTarget),
    MatchTool(Option<ToolTest>),
    KilledByPlayer,
    Entity { target: EntityTarget, predicate: Box<EntityPredicate> },
    DamageSource(Option<Box<DamageSourcePredicate>>),
    RandomChanceWithEnchantedBonus { enchantment: u32, unenchanted: f32, enchanted: calcite_registries::value::Value },
    Reference(Box<str>),
    Weather { raining: Option<bool>, thundering: Option<bool> },
    IntValue { value: IntProvider, range: RangeTest<IntProvider> },
    FloatValue { value: LootFloat, range: RangeTest<LootFloat> },
    EnchantmentActive(bool),
    EntityScores { target: EntityTarget, scores: Box<[(Box<str>, RangeTest<IntProvider>)]> },
    TimeCheck { clock: u32, period: Option<i64>, range: RangeTest<IntProvider> },
    EnvironmentAttribute { attribute: usize, value: calcite_data::EnvValue },
}

impl LootCondition {
    pub fn reads_entity(&self) -> bool {
        match self {
            LootCondition::SurvivesExplosion | LootCondition::MatchBlock(_) | LootCondition::Location { .. } | LootCondition::Weather { .. } => false,
            LootCondition::AllOf(conditions) | LootCondition::AnyOf(conditions) => conditions.iter().any(LootCondition::reads_entity),
            LootCondition::Inverted(condition) => condition.reads_entity(),
            _ => true,
        }
    }
}

pub enum RangeTest<T> {
    Point(T),
    Line { min: Option<T>, max: Option<T> },
}

#[derive(Default)]
pub struct BlockTest {
    pub blocks: Option<Box<[u16]>>,
    pub properties: StateTest,
    pub nbt: Option<Box<calcite_nbt::Compound>>,
    pub components: Box<[(u16, calcite_items::Value)]>,
    pub predicates: Box<[calcite_items::ItemTest]>,
}

pub type StateTest = Box<[(Box<str>, ValueTest)]>;

pub enum ValueTest {
    Exact(Box<str>),
    Range(Option<Box<str>>, Option<Box<str>>),
}

pub enum ItemFilter {
    MapId,
    Test(ToolTest),
}

pub struct ToolTest {
    pub items: Option<Box<[u32]>>,
    pub count: calcite_data::IntBounds,
    pub components: Option<Box<[u8]>>,
    pub predicates: Box<[calcite_items::ItemTest]>,
}

pub struct LootFunction {
    pub condition: Option<Box<LootCondition>>,
    pub kind: FunctionKind,
}

pub enum FunctionKind {
    SetCount { count: IntProvider, add: bool },
    ExplosionDecay,
    LimitCount { min: Option<IntProvider>, max: Option<IntProvider> },
    ApplyBonus { enchantment: u32, formula: BonusFormula },
    CopyState { block: u16, properties: Box<[Box<str>]> },
    CopyComponents { source: super::items::ContextSource, include: Option<Box<[u16]>>, exclude: Option<Box<[u16]>> },
    CopyName(super::items::ContextSource),
    FillPlayerHead(EntityTarget),
    SetContents { kind: super::items::ContainerKind, entries: Box<[LootEntry]> },
    ModifyContents { kind: super::items::ContainerKind, modifier: Box<LootFunction> },
    EnchantedCountIncrease { enchantment: u32, count: LootFloat, limit: i32 },
    FurnaceSmelt { use_input_count: bool },
    SetPotion(u32),
    SetOminousBottleAmplifier(IntProvider),
    SetDamage { damage: LootFloat, add: bool },
    EnchantWithLevels { levels: IntProvider, options: Option<Box<[u32]>>, additional_cost: bool },
    EnchantRandomly { options: Option<Box<[u32]>>, only_compatible: bool, additional_cost: bool },
    SetEnchantments { enchantments: Box<[(u32, IntProvider)]>, add: bool },
    SetInstrument(Box<[u32]>),
    SetName { name: Option<calcite_nbt::Tag>, target: NameTarget, entity: Option<EntityTarget>, text: Option<super::texts::SharedText> },
    SetStewEffect(Box<[(u32, IntProvider)]>),
    Filtered { filter: ItemFilter, on_pass: Option<Box<LootFunction>>, on_fail: Option<Box<LootFunction>> },
    Discard,
    SetComponents(calcite_items::Patch),
    ExplorationMap { destination: Box<[u16]>, decoration: Box<str>, zoom: i32, search_radius: i32, skip_existing_chunks: bool },
    Sequence(Box<[LootFunction]>),
    Reference(Box<str>),
    SetItem(u32),
    SetCustomData(Box<calcite_nbt::Compound>),
    CopyCustomData { source: super::items::NbtSource, operations: Box<[super::items::CopyOperation]> },
    Edit(Box<super::items::ItemEdit>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NameTarget {
    CustomName,
    ItemName,
}

pub enum BonusFormula {
    OreDrops,
    UniformBonusCount(i32),
    BinomialWithBonusCount { extra: i32, probability: f32 },
}

#[derive(Clone, Copy, Default, Debug)]
pub struct LootReads {
    pub entity_data: bool,
    pub block_entity_data: bool,
    pub passengers: bool,
    pub targets: bool,
    pub slots: bool,
    pub player: bool,
    pub lightning: bool,
    pub looking_at: bool,
    pub components: bool,
    pub score_name: bool,
    pub vehicle: bool,
    pub tags: bool,
    pub relation_depth: u8,
}

impl LootReads {
    pub const NONE: LootReads = LootReads {
        entity_data: false,
        block_entity_data: false,
        passengers: false,
        targets: false,
        slots: false,
        player: false,
        lightning: false,
        looking_at: false,
        components: false,
        score_name: false,
        vehicle: false,
        tags: false,
        relation_depth: 0,
    };

    pub const ALL: LootReads = LootReads {
        entity_data: true,
        block_entity_data: true,
        passengers: true,
        targets: true,
        slots: true,
        player: true,
        lightning: true,
        looking_at: true,
        components: true,
        score_name: true,
        vehicle: true,
        tags: true,
        relation_depth: 0,
    };

    pub(crate) fn with(self, other: LootReads) -> LootReads {
        LootReads {
            entity_data: self.entity_data || other.entity_data,
            block_entity_data: self.block_entity_data || other.block_entity_data,
            passengers: self.passengers || other.passengers,
            targets: self.targets || other.targets,
            slots: self.slots || other.slots,
            player: self.player || other.player,
            lightning: self.lightning || other.lightning,
            looking_at: self.looking_at || other.looking_at,
            components: self.components || other.components,
            score_name: self.score_name || other.score_name,
            vehicle: self.vehicle || other.vehicle,
            tags: self.tags || other.tags,
            relation_depth: self.relation_depth.max(other.relation_depth),
        }
    }
}

thread_local! {
    static NARROWED: Cell<Option<LootReads>> = const { Cell::new(None) };
}

pub fn with_reads<T>(reads: LootReads, build: impl FnOnce() -> T) -> T {
    let outer = NARROWED.with(|narrowed| narrowed.replace(Some(reads)));
    let built = build();
    NARROWED.with(|narrowed| narrowed.set(outer));
    built
}

static INLINE: RwLock<(LootReads, super::players::PlayerQueries)> = RwLock::new((LootReads::NONE, super::players::PlayerQueries::NONE));

#[derive(Default)]
pub struct LootData {
    pub reads: LootReads,
    pub looking_at_while_using: bool,
    pub tables: Vec<LootTable>,
    pub predicates: Vec<(Box<str>, LootCondition)>,
    pub modifiers: Vec<(Box<str>, LootFunction)>,
    pub slot_sources: Vec<(Box<str>, super::slots::SlotSource)>,
    pub queries: super::players::PlayerQueries,
    pub ints: Vec<(Box<str>, IntProvider)>,
    pub floats: Vec<(Box<str>, LootFloat)>,
    pub texts: Vec<super::texts::SharedText>,
    pub tags: LootTags,
    pub element_reads: ElementReads,
    pub predicate_reads: HashMap<Box<str>, LootReads>,
}

pub type ElementKey = (String, String);
pub type ElementReads = BTreeMap<ElementKey, (LootReads, Vec<ElementKey>)>;

fn resolved_reads(key: &ElementKey, elements: &ElementReads, visited: &mut Vec<ElementKey>) -> LootReads {
    if visited.contains(key) {
        return LootReads::NONE;
    }
    visited.push(key.clone());
    let Some((own, referred)) = elements.get(key) else {
        return LootReads::ALL;
    };
    referred.iter().fold(*own, |reads, referred| reads.with(resolved_reads(referred, elements, visited)))
}

fn resolve_predicate_reads(data: &mut LootData) {
    let elements = &data.element_reads;
    data.predicate_reads = elements
        .keys()
        .filter(|(registry, _)| registry == crate::validate::PREDICATES)
        .map(|key| (key.1.as_str().into(), resolved_reads(key, elements, &mut Vec::new())))
        .collect();
}

pub type LootTags = std::collections::HashMap<(&'static str, String), Vec<String>>;

pub type Loot<T> = Snapshot<LootData, T>;

static CURRENT: RwLock<Option<Arc<LootData>>> = RwLock::new(None);
static EMPTY_TABLES: Mutex<Vec<Arc<LootData>>> = Mutex::new(Vec::new());

pub(crate) fn current() -> Arc<LootData> {
    let current = CURRENT.read().expect("the loot data lock is never poisoned");
    current.clone().unwrap_or_default()
}

pub fn install_loot(mut data: LootData) {
    data.tables.sort_by(|left, right| left.name.cmp(&right.name));
    data.predicates.sort_by(|left, right| left.0.cmp(&right.0));
    data.modifiers.sort_by(|left, right| left.0.cmp(&right.0));
    data.slot_sources.sort_by(|left, right| left.0.cmp(&right.0));
    data.ints.sort_by(|left, right| left.0.cmp(&right.0));
    data.floats.sort_by(|left, right| left.0.cmp(&right.0));
    resolve_predicate_reads(&mut data);
    *CURRENT.write().expect("the loot data lock is never poisoned") = Some(Arc::new(data));
}

fn find<T>(entries: &[(Box<str>, T)], name: &str) -> Option<usize> {
    entries.binary_search_by(|(known, _)| (**known).cmp(name)).ok()
}

pub fn loot_table(name: &str) -> Option<Loot<LootTable>> {
    let data = current();
    let index = data.tables.binary_search_by(|table| (*table.name).cmp(name)).ok()?;
    Some(Snapshot::new(data, index, |data, index| &data.tables[index]))
}

pub fn loot_table_or_empty(name: &str) -> Loot<LootTable> {
    if let Some(table) = loot_table(name) {
        return table;
    }
    let mut empty = EMPTY_TABLES.lock().expect("the empty table lock is never poisoned");
    let data = match empty.iter().find(|data| &*data.tables[0].name == name) {
        Some(data) => data.clone(),
        None => {
            let table = LootTable { name: name.into(), params: "minecraft:empty".into(), random_sequence: None, pools: Box::new([]), modifier: Box::new([]) };
            let data = Arc::new(LootData { tables: vec![table], ..LootData::default() });
            empty.push(data.clone());
            data
        }
    };
    Snapshot::new(data, 0, |data, index| &data.tables[index])
}

pub fn loot_tag(registry: &'static str, name: &str) -> Option<Vec<String>> {
    current().tags.get(&(registry, name.to_owned())).cloned()
}

pub fn entity_texts() -> Loot<[super::texts::SharedText]> {
    Snapshot::new(current(), 0, |data, _| &data.texts[..])
}

pub fn loot_reads() -> LootReads {
    if let Some(narrowed) = NARROWED.with(Cell::get) {
        return narrowed;
    }
    let reads = current().reads.with(INLINE.read().expect("the inline reads lock is never poisoned").0);
    LootReads { components: true, score_name: true, vehicle: true, tags: true, ..reads }
}

pub fn looking_at_while_using() -> bool {
    current().looking_at_while_using
}

pub fn predicate_reads(name: &str) -> Option<LootReads> {
    current().predicate_reads.get(name).copied()
}

pub fn note_inline_reads(reads: LootReads, queries: &super::players::PlayerQueries) {
    let mut inline = INLINE.write().expect("the inline reads lock is never poisoned");
    inline.0 = inline.0.with(reads);
    inline.1.add(queries);
}

pub fn block_loot_table(block: calcite_data::Block) -> Option<Loot<LootTable>> {
    block.loot_table_name().map(loot_table_or_empty)
}

pub fn loot_tables() -> Loot<[LootTable]> {
    Snapshot::new(current(), 0, |data, _| &data.tables[..])
}

pub fn loot_predicates() -> Loot<[(Box<str>, LootCondition)]> {
    Snapshot::new(current(), 0, |data, _| &data.predicates[..])
}

pub fn item_modifiers() -> Loot<[(Box<str>, LootFunction)]> {
    Snapshot::new(current(), 0, |data, _| &data.modifiers[..])
}

pub fn context_provider_names(floats: bool) -> Vec<Box<str>> {
    let data = current();
    let names: Vec<&Box<str>> = if floats { data.floats.iter().map(|(name, _)| name).collect() } else { data.ints.iter().map(|(name, _)| name).collect() };
    names.into_iter().cloned().collect()
}

pub fn loot_predicate(name: &str) -> Option<Loot<LootCondition>> {
    let data = current();
    let index = find(&data.predicates, name)?;
    Some(Snapshot::new(data, index, |data, index| &data.predicates[index].1))
}

pub fn item_modifier(name: &str) -> Option<Loot<LootFunction>> {
    let data = current();
    let index = find(&data.modifiers, name)?;
    Some(Snapshot::new(data, index, |data, index| &data.modifiers[index].1))
}

pub fn player_queries() -> super::players::PlayerQueries {
    let mut queries = current().queries.clone();
    queries.add(&INLINE.read().expect("the inline reads lock is never poisoned").1);
    queries
}

pub fn slot_source(name: &str) -> Option<Loot<super::slots::SlotSource>> {
    let data = current();
    let index = find(&data.slot_sources, name)?;
    Some(Snapshot::new(data, index, |data, index| &data.slot_sources[index].1))
}

pub fn context_int_provider(name: &str) -> Option<IntProvider> {
    let data = current();
    find(&data.ints, name).map(|index| data.ints[index].1.clone())
}

pub fn context_float_provider(name: &str) -> Option<LootFloat> {
    let data = current();
    find(&data.floats, name).map(|index| data.floats[index].1.clone())
}
