use calcite_ai::PlayerGlimpse;

use super::orb::Presence;
use super::pushing::Pushee;
use super::{flying, mob};
use crate::game::explosion::Explosion;
use crate::game::play::HeldSound;
use crate::game::play::body::Footstep;

pub enum DeathNotice {
    Named(String),
    Pet(u128),
    Villager(String, Box<crate::game::play::DamageSource>),
}

pub enum Effect {
    Enchanted(&'static calcite_data::EntityEffect, i32, calcite_items::EquipmentSlot),
    EventOf(i32, u8),
    DestroyBlock([i32; 3]),
    Roar,
    Wield(calcite_items::EquipmentSlot, Option<calcite_items::ItemStack>),
    SetBlock([i32; 3], calcite_data::BlockState, u32),
    CompostAtJobSite,
    EnsureOffers,
    CatchUpDemand(i32),
    Reprice(Box<mob::Reprice>),
    Witnessed(Box<mob::Witnessed>),
    StartSleeping([i32; 3]),
    LeaveBed([i32; 3], bool),
    DoorOpen([i32; 3], bool),
    VillagerFood(i32, i32),
    VillagerItemsEaten(i32, usize, i32),
    Gossip(i32, i64, bool),
    VillagerBirth(Box<mob::VillagerBirth>),
    DropChance(calcite_items::EquipmentSlot, f32),
    ThrowGift(String, [f64; 3]),
    Barter([f64; 3]),
    RingBell([i32; 3]),
    ArrowStrike(Box<super::shooting::ArrowStrike>),
    ToTrackers(Vec<u8>),
    Explode(Box<Explosion>),
    Drop(calcite_items::ItemStack),
    Jump(Vec<i32>),
    DropAt(calcite_items::ItemStack, [f64; 3]),
    PickedUp(i32, i32),
    ThrownPickup(i32),
    Discard,
    Die,
    CubeStrike(i32),
    SulfurContact(i32, Vec<(calcite_data::ContactDamage, f32)>),
    Eject,
    Sound(Footstep, i32),
    HeldSound(Box<HeldStep>, i32),
    Loot(Box<mob::DeathLoot>),
    Dying,
    KilledBy(u128, Box<mob::DeathLoot>),
    Cloud(Box<super::lingering::EffectCloud>),
    Experience(([f64; 3], [f64; 3]), i32),
    TeleportOwner([f64; 3]),
    Splash(Box<super::projectile::Splash>, Option<super::members::Member>),
    Breath(Box<super::flying::Breath>),
    Linger(f32),
    Kill(Box<mob::MobKill>),
    Log(String),
    Bred(Box<mob::Breeding>),
    Offspring(Box<mob::EggOffspring>),
    Particle(&'static str, [f64; 3]),
    ParticleAbove(&'static str, f64),
    Particles(Box<calcite_protocol::play::SimpleParticles>),
    Heard(Heard),
    DeflectedBy(i32),
    Convert(Box<mob::Conversion>),
    Shear(Box<mob::Shearing>),
    Brushed(Box<calcite_items::ItemStack>, Option<u128>),
    Graze([i32; 3], calcite_ai::Grazed),
    Lay,
    Raid([i32; 3], i32),
    ToPlayerPassengers(Vec<u8>),
    ToPlayer(crate::messages::ConnectionId, Vec<u8>),
    Ride(u128),
    Board(i32),
    Carried(i32, [f64; 3]),
    BrainHurtBy(i32, i32),
    BlockedRavager(i32),
    PiglinLeftover(Option<Box<calcite_items::ItemStack>>),
    AngerPiglins(u128),
    Alight,
    Outgrew,
    Dealt(u128, crate::game::play::Custom, i32),
    OpenChest(u128),
    Inside(crate::game::inside::Outcome),
    Strike(Box<flying::Strike>),
    Redirect(i32, Option<u128>),
    StrikeBlock(Box<super::projectile::BlockImpact>),
    Hatch(Box<super::projectile::Hatch>),
    LevelEvent(i32, [i32; 3], i32),
    Attack(Box<mob::MobAttack>),
    Alert(Box<mob::Alert>),
    RemoveBlock([i32; 3], Vec<[f64; 3]>, bool),
    WakeInfested([i32; 3], bool),
    Infested([f64; 3], [f64; 3]),
    Shoot(Box<mob::Shot>),
    VehicleLookAt(i32, calcite_ai::Glimpse),
    MergeIntoStone([i32; 3]),
    BlockProgress(Vec<u8>, [i32; 3]),
    BreakDoor([i32; 3], bool),
    Nearby(Vec<u8>, [f64; 3]),
    ReloadedVibration(Vec<u8>, [f64; 3]),
    Pop([i32; 3], calcite_items::ItemStack),
    Loose(calcite_items::ItemStack, [f64; 3]),
    RiderFall(Box<mob::RiderFall>),
    Unleashed(super::leash::Unleashed),
    NotifyLeashHolder(i32),
    ThunderHit(Box<super::lightning::ThunderHit>),
    LightningSeen,
    RocketBlast(Box<super::projectile::RocketBlast>),
    Boost(crate::messages::ConnectionId, [f64; 3]),
    HitBlock(Box<crate::game::enchanted_hits::BlockStrike>),
    FlushLevelEvents,
    Ignite([i32; 3]),
    Trample(crate::game::fall_blocks::Trampled, f64),
    FallingHurt(Box<super::falling_land::FallingHurt>),
    CrackEgg([i32; 3]),
    GatewayCooldown([i32; 3], [i32; 3]),
    Portaled(Box<crate::game::entity_portals::Portaled>),
    GameEvent(calcite_data::GameEvent, [f64; 3], crate::world::game_events::Context),
    OwnerGameEvent(calcite_data::GameEvent, [f64; 3], Option<u128>),
    StruckDrop(calcite_items::ItemStack, [f64; 3]),
    FrameChanged([i32; 3]),
    Pushed(i32, [f64; 3]),
    RemovedFromFrame(i32, [i32; 3]),
    HurtByPlayer(u128, Box<crate::game::play::Hurt>),
    Disk(Box<mob::DiskPlacement>),
    ChangedBlock,
    CrackIce([i32; 3]),
    SulfurBodyChanged(Box<calcite_items::ItemStack>),
    Fuel([f64; 3]),
    CartCommand(Box<super::minecart::CartCommand>),
    Scatter(super::Scatter),
    LevelRoll,
    Remember(Box<mob::Remembered>),
    DeathNotice(DeathNotice),
    RefreshAnger(crate::physics::Aabb),
    Ram(Box<mob::Ram>),
    TeleportRiders,
    Toss(calcite_items::ItemStack, [f64; 3], [f64; 3]),
    LevelPitched(Heard, LevelPitch),
    ThrowPitched(Heard),
    Afflict(i32, Box<crate::game::play::EffectInstance>),
    Breathe(i32, bool),
    Support(i32),
    Bucketed(u128, bool, Box<calcite_items::ItemStack>),
    WearHeld(u128, calcite_items::EquipmentSlot),
    Overlay(u128, &'static str),
    Throw(Box<mob::Thrown>),
    LayEgg(Box<mob::LaidEgg>),
    LaySpawn([i32; 3]),
    Pull(i32, [f64; 3]),
    Devour(Box<mob::MobAttack>),
    Gift(&'static str),
    MorningGift([f64; 3]),
    EnterHive(Box<mob::BeeEntering>),
    BeeGrow([i32; 3], calcite_data::BlockState, u32),
    School(mob::Schooling),
    PufferSting(i32),
    Thorns(i32),
    ElderCurse([f64; 3], bool),
    Tamed(u128),
    ShearedEquipment(u128, Box<calcite_items::ItemStack>),
    PlayerAttack(u128, f32),
    Perch(i32, Box<crate::game::play::body::Body>),
    OpenMount(u128),
    Lob(Box<mob::Lob>),
    Fireball(Box<mob::Fireball>),
    WitchThrow(i32),
    ThrowTrident(i32, [f64; 3]),
    ThrowIceBall(i32, [f64; 3]),
    Cure,
    Zombify(u128, Box<crate::game::play::DamageSource>),
    PatrolTarget(i32, [i32; 3]),
    Rally(Box<super::mob::Alert>),
    ChargeCrossbow(calcite_items::EquipmentSlot, f32, [f64; 3]),
    ShootCrossbow,
    PlaceBlock([i32; 3], calcite_data::BlockState),
    SpawnGolem(i32),
    SpringTrap(Box<mob::equine::TrapSpring>),
    AllayDropped(u128, [i32; 3], Box<calcite_items::ItemStack>),
    Duplicate([f64; 3]),
    Spit(Box<mob::equine::Spit>),
    CaravanTail(i32, Option<i32>),
    Reinforce(i32),
    SummonVexes(Box<mob::VexSummons>),
    LaunchFirework(Box<calcite_items::ItemStack>, [f64; 3]),
    RaidEvent(crate::game::raids::RaidEvent),
    PickUpBanner(i32),
    Fangs(Box<mob::FangVolley>),
    Wololo(i32),
    Hiss(i32),
    FangBite(Box<super::fangs::Bite>),
    SpawnOminousItem,
    PickBerries([i32; 3]),
    CalmFox(i32),
    SpitOut(Box<calcite_items::ItemStack>, [f64; 3]),
    Mouthed(i32),
    TakeCarried([i32; 3], calcite_data::BlockState),
    LeaveCarried([i32; 3]),
    DropCarried(calcite_data::BlockState),
    BossRenamed,
    WitherBlast([f64; 3]),
    GlobalLevelEvent(i32, [i32; 3], i32),
    WitherSkull(Box<mob::SkullShot>),
    WitherBreak(Box<mob::WitherBreak>),
    WitherRose([f64; 3]),
    DropLasting(calcite_items::ItemStack),
    SkullBite(Box<flying::SkullBite>),
    Shulker(Box<mob::ShulkerAct>),
    Copper(Box<mob::CopperAct>),
    GiveFlower(i32),
    BulletStrike(Box<flying::Strike>),
    MomentumDeflect(i32, Option<u128>, [f64; 3]),
    Warden(mob::WardenAct),
    Creaking(mob::CreakingAct),
    Dragon(mob::dragon::DragonAct),
}

pub use calcite_data::particle_id;

impl Effect {
    pub fn particles(name: &str, position: [f64; 3], count: i32, spread: [f32; 3], speed: f32) -> Effect {
        Effect::Particles(Box::new(calcite_protocol::play::SimpleParticles { particle: particle_id(name), position, spread, speed: [speed; 3], count }))
    }

    pub fn portaled_within(&self) -> bool {
        matches!(self, Effect::Portaled(portaled) if matches!(**portaled, crate::game::entity_portals::Portaled::Within(_)))
    }
}

pub struct HeldStep {
    pub sound: HeldSound,
    pub volume: f32,
    pub pitch: f32,
    pub position: [f64; 3],
}

impl HeldStep {
    pub fn effect(self, source: i32) -> Effect {
        match self.sound {
            HeldSound::Registered(sound) => Effect::Sound(Footstep { sound: sound.into(), volume: self.volume, pitch: self.pitch, position: self.position }, source),
            HeldSound::Direct(..) => Effect::HeldSound(Box::new(self), source),
        }
    }
}

#[derive(Clone, Copy)]
pub enum LevelPitch {
    Uniform(f32, f32),
    Triangle(f32),
}

impl LevelPitch {
    pub fn draw(self, random: &mut impl calcite_random::RandomSource) -> f32 {
        match self {
            Self::Uniform(min, max) => random.next_float() * (max - min) + min,
            Self::Triangle(spread) => (random.next_float() - random.next_float()) * spread + 1.0,
        }
    }
}

pub struct Heard {
    pub sound: Footstep,
    pub source: i32,
    pub entity: bool,
    pub except: Option<u128>,
}

#[derive(Default)]
pub struct Onlookers {
    pub presences: Vec<Presence>,
    pub glimpses: Vec<PlayerGlimpse>,
    pub witnesses: Vec<[f64; 3]>,
    pub pushees: Vec<Pushee>,
    pub keepers: Vec<super::mob::Keeper>,
    pub strays: Vec<PlayerGlimpse>,
    pub veils: Vec<super::mob::Veil>,
}

impl Onlookers {
    pub fn note_witnesses(&mut self) {
        self.witnesses.clear();
        self.witnesses.extend(self.glimpses.iter().filter(|player| !player.spectator).map(|player| player.glimpse.position));
    }
}

