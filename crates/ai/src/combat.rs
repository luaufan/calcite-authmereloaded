use crate::controls::Controlled;
use crate::mob::{Glimpse, MobView, PlayerGlimpse};

const MIN_VISIBILITY_DISTANCE: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Combatant {
    pub glimpse: Glimpse,
    pub seen_by_anyone: bool,
    pub seen_as_enemy: bool,
    pub visibility: f64,
    pub player: bool,
    pub creative_or_spectator: bool,
    pub baby: bool,
    pub in_water: bool,
    pub tame: bool,
}

impl Combatant {
    pub fn of_player(player: &PlayerGlimpse) -> Combatant {
        Combatant {
            glimpse: player.glimpse,
            seen_by_anyone: player.seen_by_anyone,
            seen_as_enemy: player.seen_by_anyone && !player.invulnerable,
            visibility: player.visibility,
            player: true,
            creative_or_spectator: player.spectator || player.creative,
            baby: false,
            in_water: player.in_water,
            tame: false,
        }
    }

    pub fn block(&self) -> [i32; 3] {
        self.glimpse.position.map(|axis| axis.floor() as i32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prey {
    Players,
    Kinds(&'static [&'static str]),
    Class(&'static str),
    LivingExcept(&'static str),
}

pub trait CombatView: MobView {
    fn target_unchecked(&self) -> Option<i32>;

    fn target(&self) -> Option<i32>
    where
        Self: Sized,
    {
        valid_target(self, self.target_unchecked())
    }

    fn set_target(&mut self, target: Option<i32>);

    fn combatant(&self, id: i32) -> Option<Combatant>;

    fn combatants_of(&self, kinds: &'static [&'static str], inflate: f64) -> Vec<Combatant>;

    fn combatants_of_class(&self, class: &'static str, inflate: f64) -> Vec<Combatant>;

    fn attackable_living_except(&self, tag: &'static str, inflate: f64) -> Vec<Combatant>;

    fn peaceful(&self) -> bool;

    fn allied(&self, target: i32) -> bool;

    fn same_team(&self, target: i32) -> bool;

    fn follow_range(&self) -> f64;

    fn last_hurt_by_mob(&self) -> Option<(i32, i32)>;

    fn universal_anger(&self) -> bool;

    fn game_time(&self) -> i64;

    fn set_aggressive(&mut self, aggressive: bool);

    fn create_path_to(&mut self, target: i32) -> bool;

    fn follow_created_path(&mut self, speed: f64) -> bool;

    fn move_to_entity_within(&mut self, target: i32, reach: i32, speed: f64) -> bool;

    fn within_melee_range(&self, target: i32) -> bool;

    fn swing(&mut self);

    fn hurt_target(&mut self, target: i32);

    fn attack(&mut self, target: i32) {
        self.swing();
        self.hurt_target(target);
    }

    fn bite(&mut self, target: i32) {
        self.hurt_target(target);
    }

    fn stand(&mut self, _standing: bool) {}

    fn warn(&mut self) {}

    fn alert_others(&mut self, hurt_by: i32, area: [f64; 6], ignored: &'static [&'static str]);

    fn entity_is(&self, id: i32, class: &'static str) -> bool;

    fn angry_at(&self, target: &Combatant) -> bool;

    fn owned_by(&self, target: i32) -> bool;

    fn refuses_attacks(&self) -> bool {
        false
    }

    fn spares(&self, target: &Combatant) -> bool;

    fn attack_rule(&self, _target: &Combatant) -> Option<bool> {
        None
    }
}

pub fn valid_target<C: CombatView>(mob: &C, target: Option<i32>) -> Option<i32> {
    let id = target?;
    let target = mob.combatant(id)?;
    let valid = !(target.player && target.creative_or_spectator) && can_attack(mob, &target);
    valid.then_some(id)
}

pub fn can_attack<C: CombatView>(mob: &C, target: &Combatant) -> bool {
    if let Some(allowed) = mob.attack_rule(target) {
        return allowed;
    }
    !mob.refuses_attacks() && !mob.spares(target) && !mob.owned_by(target.glimpse.id) && !(target.player && mob.peaceful()) && target.seen_as_enemy
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observer {
    pub id: i32,
    pub position: [f64; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CombatTargeting {
    pub range: f64,
    pub check_line_of_sight: bool,
    pub test_invisible: bool,
}

impl CombatTargeting {
    pub const fn new() -> CombatTargeting {
        CombatTargeting {
            range: -1.0,
            check_line_of_sight: true,
            test_invisible: true,
        }
    }

    pub const fn range(self, range: f64) -> CombatTargeting {
        CombatTargeting { range, ..self }
    }

    pub const fn ignore_line_of_sight(self) -> CombatTargeting {
        CombatTargeting {
            check_line_of_sight: false,
            ..self
        }
    }

    pub const fn ignore_invisibility_testing(self) -> CombatTargeting {
        CombatTargeting {
            test_invisible: false,
            ..self
        }
    }

    pub fn test<C: CombatView>(&self, mob: &mut C, target: &Combatant, selector: impl Fn(&Combatant) -> bool) -> bool {
        let observer = Observer { id: mob.id(), position: mob.body().position() };
        let allied = |mob: &C| mob.allied(target.glimpse.id);
        let sight = |mob: &mut C| mob.has_line_of_sight(&target.glimpse);
        self.test_from(mob, observer, target, (selector, allied, sight))
    }

    pub fn test_from<C: CombatView>(
        &self,
        mob: &mut C,
        observer: Observer,
        target: &Combatant,
        (selector, allied, sight): (impl Fn(&Combatant) -> bool, impl FnOnce(&C) -> bool, impl FnOnce(&mut C) -> bool),
    ) -> bool {
        if target.glimpse.id == observer.id || !target.seen_by_anyone {
            return false;
        }
        if self.range > 0.0 {
            let modifier = if self.test_invisible { target.visibility } else { 1.0 };
            let distance = (self.range * modifier).max(MIN_VISIBILITY_DISTANCE);
            if target.glimpse.distance_to_sqr(observer.position) > distance * distance {
                return false;
            }
        }
        if !selector(target) || !can_attack(mob, target) || allied(mob) {
            return false;
        }
        !self.check_line_of_sight || sight(mob)
    }

    pub fn nearest<C: CombatView>(
        &self,
        mob: &mut C,
        candidates: Vec<Combatant>,
        origin: [f64; 3],
        selector: impl Fn(&Combatant) -> bool,
    ) -> Option<Combatant> {
        let mut best: Option<(f64, Combatant)> = None;
        for candidate in candidates {
            if !self.test(mob, &candidate, &selector) {
                continue;
            }
            let distance = candidate.glimpse.distance_to_sqr(origin);
            if best.is_none_or(|(nearest, _)| distance < nearest) {
                best = Some((distance, candidate));
            }
        }
        best.map(|(_, candidate)| candidate)
    }
}

impl Default for CombatTargeting {
    fn default() -> CombatTargeting {
        CombatTargeting::new()
    }
}
