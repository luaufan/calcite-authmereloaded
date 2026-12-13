use calcite_data::damage_tags::{ALWAYS_MOST_SIGNIFICANT_FALL, IS_FALL};
use calcite_data::{BlockState, DeathMessageType, FellFromRule};
use calcite_nbt::Tag;

use super::combat::{Culprit, DamageSource};
use crate::game::text::Text;

const DAMAGE_RESET_TICKS: u32 = 100;
const COMBAT_RESET_TICKS: u32 = 300;
const SIGNIFICANT_FALL: f32 = 5.0;
const SIGNIFICANT_DAMAGE: f32 = 5.0;
const BUG_LINK: &str = "https://bugs.mojang.com/browse/MCPE-28723";
const BUG_ID: &str = "MCPE-28723";

#[derive(Clone, Copy)]
pub enum FallLocation {
    Ladder,
    Vines,
    WeepingVines,
    TwistingVines,
    Scaffolding,
    OtherClimbable,
    Water,
}

impl FallLocation {
    pub fn current(climbed: Option<BlockState>, in_water: bool) -> Option<FallLocation> {
        match climbed {
            Some(state) => Some(FallLocation::of_block(state)),
            None => in_water.then_some(FallLocation::Water),
        }
    }

    fn of_block(state: BlockState) -> FallLocation {
        match state.block().fell_from_rule() {
            FellFromRule::Ladder => FallLocation::Ladder,
            FellFromRule::Vines => FallLocation::Vines,
            FellFromRule::WeepingVines => FallLocation::WeepingVines,
            FellFromRule::TwistingVines => FallLocation::TwistingVines,
            FellFromRule::Scaffolding => FallLocation::Scaffolding,
            FellFromRule::OtherClimbable => FallLocation::OtherClimbable,
        }
    }

    fn id(self) -> &'static str {
        match self {
            FallLocation::Ladder => "ladder",
            FallLocation::Vines => "vines",
            FallLocation::WeepingVines => "weeping_vines",
            FallLocation::TwistingVines => "twisting_vines",
            FallLocation::Scaffolding => "scaffolding",
            FallLocation::OtherClimbable => "other_climbable",
            FallLocation::Water => "water",
        }
    }
}

pub struct Fall {
    pub distance: f32,
    pub location: Option<FallLocation>,
}

struct CombatEntry {
    source: DamageSource,
    damage: f32,
    fall_location: Option<FallLocation>,
    fall_distance: f32,
}

pub enum CombatChange {
    Entered,
    Left(i32),
}

#[derive(Default)]
pub struct CombatTracker {
    entries: Vec<CombatEntry>,
    last_damage_time: u32,
    combat_start_time: u32,
    combat_end_time: u32,
    in_combat: bool,
    taking_damage: bool,
}

pub struct Victim<'a> {
    pub name: &'a Tag,
    pub alive: bool,
    pub age: u32,
    pub kill_credit: Option<&'a Culprit>,
}

impl CombatTracker {
    pub fn record_damage(&mut self, source: &DamageSource, damage: f32, fall: Fall, victim: &Victim) -> Vec<CombatChange> {
        let mut changes = self.recheck_status(victim);
        self.entries.push(CombatEntry {
            source: source.clone(),
            damage,
            fall_location: fall.location,
            fall_distance: fall.distance,
        });
        self.last_damage_time = victim.age;
        self.taking_damage = true;
        if !self.in_combat && victim.alive && source.causing.as_ref().is_some_and(Culprit::living) {
            self.in_combat = true;
            self.combat_start_time = victim.age;
            self.combat_end_time = self.combat_start_time;
            changes.push(CombatChange::Entered);
        }
        changes
    }

    pub fn recheck_status(&mut self, victim: &Victim) -> Vec<CombatChange> {
        let reset = if self.in_combat { COMBAT_RESET_TICKS } else { DAMAGE_RESET_TICKS };
        let expired = victim.age.wrapping_sub(self.last_damage_time) as i32 > reset as i32;
        if !self.taking_damage || victim.alive && !expired {
            return Vec::new();
        }
        let was_in_combat = self.in_combat;
        self.taking_damage = false;
        self.in_combat = false;
        self.combat_end_time = victim.age;
        self.entries.clear();
        if was_in_combat {
            vec![CombatChange::Left(self.combat_duration(victim.age))]
        } else {
            Vec::new()
        }
    }

    fn combat_duration(&self, age: u32) -> i32 {
        if self.in_combat {
            age.wrapping_sub(self.combat_start_time) as i32
        } else {
            self.combat_end_time.wrapping_sub(self.combat_start_time) as i32
        }
    }

    pub fn death_message(&self, victim: &Victim) -> Tag {
        let Some(killing) = self.entries.last() else {
            return Text::translatable("death.attack.generic", vec![victim.name.clone()]).into_tag();
        };
        let source = &killing.source;
        let data = source.data();
        match (data.death_message, self.most_significant_fall()) {
            (DeathMessageType::FallVariants, Some(knock_off)) => fall_message(knock_off, source.causing.as_ref(), victim),
            (DeathMessageType::IntentionalGameDesign, _) => {
                let key = format!("death.attack.{}", data.message_id);
                let link = Text::translatable(&format!("{key}.link"), Vec::new()).into_tag();
                let bracketed = Text::translatable("chat.square_brackets", vec![link])
                    .open_url(BUG_LINK)
                    .hover_text(Text::literal(BUG_ID).into_tag())
                    .into_tag();
                Text::translatable(&format!("{key}.message"), vec![victim.name.clone(), bracketed]).into_tag()
            }
            _ => localized_death_message(source, victim),
        }
    }

    pub fn attacker_uuids(&self) -> Vec<u128> {
        let mut uuids: Vec<u128> = Vec::new();
        for uuid in self.entries.iter().filter_map(|entry| entry.source.causing.as_ref().map(|causing| causing.uuid)) {
            if !uuids.contains(&uuid) {
                uuids.push(uuid);
            }
        }
        uuids
    }

    pub fn refresh_attackers(&mut self, current: &[Culprit]) {
        for causing in self.entries.iter_mut().filter_map(|entry| entry.source.causing.as_mut()) {
            if let Some(found) = current.iter().find(|found| found.uuid == causing.uuid) {
                causing.name = found.name.clone();
                causing.held_name = found.held_name.clone();
            }
        }
    }

    fn most_significant_fall(&self) -> Option<&CombatEntry> {
        let mut result = None;
        let mut alternative: Option<&CombatEntry> = None;
        let mut best_fall = 0.0f32;
        for (index, entry) in self.entries.iter().enumerate() {
            let fake = entry.source.is(ALWAYS_MOST_SIGNIFICANT_FALL);
            let fall_distance = if fake { f32::MAX } else { entry.fall_distance };
            if (entry.source.is(IS_FALL) || fake) && fall_distance > 0.0 && (result.is_none() || fall_distance > best_fall) {
                result = Some(if index > 0 { &self.entries[index - 1] } else { entry });
                best_fall = fall_distance;
            }
            if entry.fall_location.is_some() && alternative.is_none_or(|best| entry.damage > best.damage) {
                alternative = Some(entry);
            }
        }
        if best_fall > SIGNIFICANT_FALL && result.is_some() {
            return result;
        }
        alternative.filter(|entry| entry.damage > SIGNIFICANT_DAMAGE)
    }
}

fn with_item(key: &str, victim: &Victim, attacker: &Culprit) -> Tag {
    match &attacker.held_name {
        Some(item) => Text::translatable(&format!("{key}.item"), vec![victim.name.clone(), attacker.name.clone(), item.clone()]).into_tag(),
        None => Text::translatable(key, vec![victim.name.clone(), attacker.name.clone()]).into_tag(),
    }
}

fn fall_message(knock_off: &CombatEntry, killer: Option<&Culprit>, victim: &Victim) -> Tag {
    let source = &knock_off.source;
    if source.is(IS_FALL) || source.is(ALWAYS_MOST_SIGNIFICANT_FALL) {
        let location = knock_off.fall_location.map_or("generic", FallLocation::id);
        return Text::translatable(&format!("death.fell.accident.{location}"), vec![victim.name.clone()]).into_tag();
    }
    if let Some(attacker) = &source.causing
        && killer.is_none_or(|killer| killer.name != attacker.name)
    {
        return with_item("death.fell.assist", victim, attacker);
    }
    match killer {
        Some(killer) => with_item("death.fell.finish", victim, killer),
        None => Text::translatable("death.fell.killer", vec![victim.name.clone()]).into_tag(),
    }
}

pub fn localized_death_message(source: &DamageSource, victim: &Victim) -> Tag {
    let key = format!("death.attack.{}", source.data().message_id);
    match source.causing.as_ref().or(source.direct.as_ref()) {
        None => match victim.kill_credit {
            Some(credit) => Text::translatable(&format!("{key}.player"), vec![victim.name.clone(), credit.name.clone()]).into_tag(),
            None => Text::translatable(&key, vec![victim.name.clone()]).into_tag(),
        },
        Some(named) => {
            let held = source.causing.as_ref().and_then(|causing| causing.held_name.clone());
            match held {
                Some(item) => Text::translatable(&format!("{key}.item"), vec![victim.name.clone(), named.name.clone(), item]).into_tag(),
                None => Text::translatable(&key, vec![victim.name.clone(), named.name.clone()]).into_tag(),
            }
        }
    }
}
