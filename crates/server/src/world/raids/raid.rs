use std::collections::BTreeMap;

use calcite_java::{JavaHash, JavaHashSet, uuid_hash};
use calcite_random::{LegacyRandom, RandomSource, unique_seed};

use super::bar::{Outbox, RaidBar};

pub const MAX_OMEN_LEVEL: i32 = 5;
pub const PRE_RAID_TICKS: i32 = 300;
pub const POST_RAID_TICK_LIMIT: i32 = 40;
pub const RAID_TIMEOUT_TICKS: i64 = 48000;
pub const MAX_CELEBRATION_TICKS: i32 = 600;
pub const LOW_MOB_THRESHOLD: usize = 2;
pub const HERO_DURATION: i32 = 48000;
const PEACEFUL: u8 = 0;
const EASY: u8 = 1;
const NORMAL: u8 = 2;
const HARD: u8 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Ongoing,
    Victory,
    Loss,
    Stopped,
}

pub const STATUSES: [(Status, &str); 4] = [(Status::Ongoing, "ongoing"), (Status::Victory, "victory"), (Status::Loss, "loss"), (Status::Stopped, "stopped")];

impl Status {
    pub fn name(self) -> &'static str {
        STATUSES.iter().find(|(status, _)| *status == self).map(|(_, name)| *name).expect("every status has a name")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hero(pub u128);

impl JavaHash for Hero {
    fn java_hash(&self) -> i32 {
        uuid_hash(self.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RaiderType {
    Vindicator,
    Evoker,
    Pillager,
    Witch,
    Ravager,
}

impl RaiderType {
    pub const VALUES: [RaiderType; 5] = [RaiderType::Vindicator, RaiderType::Evoker, RaiderType::Pillager, RaiderType::Witch, RaiderType::Ravager];

    pub fn entity(self) -> &'static str {
        match self {
            RaiderType::Vindicator => "minecraft:vindicator",
            RaiderType::Evoker => "minecraft:evoker",
            RaiderType::Pillager => "minecraft:pillager",
            RaiderType::Witch => "minecraft:witch",
            RaiderType::Ravager => "minecraft:ravager",
        }
    }

    fn spawns_per_wave(self) -> [i32; 8] {
        match self {
            RaiderType::Vindicator => [0, 0, 2, 0, 1, 4, 2, 5],
            RaiderType::Evoker => [0, 0, 0, 0, 0, 1, 1, 2],
            RaiderType::Pillager => [0, 4, 3, 3, 4, 4, 4, 2],
            RaiderType::Witch => [0, 0, 0, 0, 3, 0, 0, 1],
            RaiderType::Ravager => [0, 0, 0, 1, 0, 1, 0, 2],
        }
    }
}

pub fn num_groups(difficulty: u8) -> i32 {
    match difficulty {
        PEACEFUL => 0,
        EASY => 3,
        NORMAL => 5,
        _ => 7,
    }
}

pub fn normal_groups() -> i32 {
    num_groups(NORMAL)
}

pub fn hard_groups() -> i32 {
    num_groups(HARD)
}

pub fn easy_groups() -> i32 {
    num_groups(EASY)
}

pub fn bonus_spawns(kind: RaiderType, random: &mut impl RandomSource, wave: i32, difficulty: u8, bonus_wave: bool) -> i32 {
    let (easy, normal) = (difficulty == EASY, difficulty == NORMAL);
    let bonus = match kind {
        RaiderType::Vindicator | RaiderType::Pillager if easy => random.next_int_bounded(2),
        RaiderType::Vindicator | RaiderType::Pillager if normal => 1,
        RaiderType::Vindicator | RaiderType::Pillager => 2,
        RaiderType::Evoker => return 0,
        RaiderType::Witch if easy || wave <= 2 || wave == 4 => return 0,
        RaiderType::Witch => 1,
        RaiderType::Ravager => i32::from(!easy && bonus_wave),
    };
    if bonus > 0 { random.next_int_bounded(bonus + 1) } else { 0 }
}

pub fn clamp_progress(value: f32) -> f32 {
    if value < 0.0 {
        0.0
    } else if value.is_nan() {
        value
    } else {
        value.min(1.0)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Member {
    pub id: i32,
    pub uuid: u128,
    pub health: f32,
}

pub struct Raid {
    pub started: bool,
    pub active: bool,
    pub ticks_active: i64,
    pub omen_level: i32,
    pub groups_spawned: i32,
    pub cooldown_ticks: i32,
    pub post_raid_ticks: i32,
    pub total_health: f32,
    pub num_groups: i32,
    pub status: Status,
    pub center: [i32; 3],
    pub heroes: JavaHashSet<Hero>,
    pub celebration_ticks: i32,
    pub wave_spawn_pos: Option<[i32; 3]>,
    pub groups: BTreeMap<i32, Vec<Member>>,
    pub leaders: BTreeMap<i32, i32>,
    pub random: LegacyRandom,
    pub bar: RaidBar,
}

impl Raid {
    pub fn new(center: [i32; 3], difficulty: u8) -> Raid {
        let mut raid = Raid::loaded(center, num_groups(difficulty));
        raid.active = true;
        raid.cooldown_ticks = PRE_RAID_TICKS;
        raid.bar.set_progress(0.0, &mut Outbox::new());
        raid
    }

    pub fn loaded(center: [i32; 3], num_groups: i32) -> Raid {
        let mut random = LegacyRandom::new(unique_seed());
        let bar = RaidBar::new(&mut random);
        calcite_random::seed_fixed(&mut random, 0);
        Raid {
            started: false,
            active: false,
            ticks_active: 0,
            omen_level: 0,
            groups_spawned: 0,
            cooldown_ticks: 0,
            post_raid_ticks: 0,
            total_health: 0.0,
            num_groups,
            status: Status::Ongoing,
            center,
            heroes: JavaHashSet::default(),
            celebration_ticks: 0,
            wave_spawn_pos: None,
            groups: BTreeMap::new(),
            leaders: BTreeMap::new(),
            random,
            bar,
        }
    }

    pub fn is_over(&self) -> bool {
        self.is_victory() || self.is_loss()
    }

    pub fn is_victory(&self) -> bool {
        self.status == Status::Victory
    }

    pub fn is_loss(&self) -> bool {
        self.status == Status::Loss
    }

    pub fn is_stopped(&self) -> bool {
        self.status == Status::Stopped
    }

    pub fn is_between_waves(&self) -> bool {
        self.has_first_wave_spawned() && self.raiders_alive() == 0 && self.cooldown_ticks > 0
    }

    pub fn has_first_wave_spawned(&self) -> bool {
        self.groups_spawned > 0
    }

    pub fn raiders_alive(&self) -> usize {
        self.groups.values().map(Vec::len).sum()
    }

    pub fn members(&self) -> impl Iterator<Item = Member> + '_ {
        self.groups.values().flatten().copied()
    }

    pub fn refresh_health(&mut self, raider: i32, health: f32) {
        for member in self.groups.values_mut().flatten().filter(|member| member.id == raider) {
            member.health = health;
        }
    }

    pub fn living_health(&self) -> f32 {
        self.members().map(|member| member.health).sum()
    }

    pub fn has_more_waves(&self) -> bool {
        if self.has_bonus_wave() { !self.has_spawned_bonus_wave() } else { !self.is_final_wave() }
    }

    fn is_final_wave(&self) -> bool {
        self.groups_spawned == self.num_groups
    }

    fn has_bonus_wave(&self) -> bool {
        self.omen_level > 1
    }

    fn has_spawned_bonus_wave(&self) -> bool {
        self.groups_spawned > self.num_groups
    }

    pub fn should_spawn_bonus_group(&self) -> bool {
        self.is_final_wave() && self.raiders_alive() == 0 && self.has_bonus_wave()
    }

    pub fn should_spawn_group(&self) -> bool {
        self.cooldown_ticks == 0 && (self.groups_spawned < self.num_groups || self.should_spawn_bonus_group()) && self.raiders_alive() == 0
    }

    pub fn default_spawns(&self, kind: RaiderType, wave: i32, bonus_wave: bool) -> i32 {
        let index = if bonus_wave { self.num_groups } else { wave };
        kind.spawns_per_wave()[index as usize]
    }

    pub fn enchant_odds(&self) -> f32 {
        match self.omen_level {
            2 => 0.1,
            3 => 0.25,
            4 => 0.5,
            5 => 0.75,
            _ => 0.0,
        }
    }

    pub fn absorb_omen(&mut self, amplifier: i32) -> bool {
        self.omen_level = (self.omen_level + amplifier + 1).clamp(0, MAX_OMEN_LEVEL);
        !self.has_first_wave_spawned()
    }

    pub fn stop(&mut self, out: &mut Outbox) {
        self.active = false;
        self.bar.remove_all_players(out);
        self.status = Status::Stopped;
    }

    pub fn leader(&self, wave: i32) -> Option<i32> {
        self.leaders.get(&wave).copied()
    }

    pub fn set_leader(&mut self, wave: i32, raider: i32) {
        self.leaders.insert(wave, raider);
    }

    pub fn remove_leader(&mut self, wave: i32) {
        self.leaders.remove(&wave);
    }

    pub fn add_member(&mut self, wave: i32, member: Member, update_health: bool) {
        let members = self.groups.entry(wave).or_default();
        match members.iter_mut().find(|known| known.uuid == member.uuid) {
            Some(known) => *known = member,
            None => members.push(member),
        }
        if update_health {
            self.total_health += member.health;
        }
    }

    pub fn remove_member(&mut self, wave: i32, raider: i32) -> Option<Member> {
        let members = self.groups.get_mut(&wave)?;
        let index = members.iter().position(|member| member.id == raider)?;
        Some(members.remove(index))
    }

    pub fn wave_of(&self, raider: i32) -> Option<i32> {
        self.groups.iter().find(|(_, members)| members.iter().any(|member| member.id == raider)).map(|(wave, _)| *wave)
    }

    pub fn update_bar(&mut self, out: &mut Outbox) {
        let progress = clamp_progress(self.living_health() / self.total_health);
        self.bar.set_progress(progress, out);
    }

    pub fn add_hero(&mut self, uuid: u128) {
        self.heroes.insert(Hero(uuid));
    }
}
