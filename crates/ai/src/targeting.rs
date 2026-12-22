use crate::controls::Controlled;
use crate::mob::{Glimpse, MobView, PlayerGlimpse};

const MIN_VISIBILITY_DISTANCE: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Targeting {
    range: f64,
    check_line_of_sight: bool,
    test_invisible: bool,
}

impl Targeting {
    pub const fn non_combat() -> Targeting {
        Targeting {
            range: -1.0,
            check_line_of_sight: true,
            test_invisible: true,
        }
    }

    pub const fn range(self, range: f64) -> Targeting {
        Targeting { range, ..self }
    }

    pub const fn ignore_line_of_sight(self) -> Targeting {
        Targeting {
            check_line_of_sight: false,
            ..self
        }
    }

    pub const fn ignore_invisibility_testing(self) -> Targeting {
        Targeting {
            test_invisible: false,
            ..self
        }
    }

    pub fn test<C: MobView>(&self, mob: &mut C, target: &Glimpse, seen_by_anyone: bool, visibility: f64) -> bool {
        if target.id == mob.id() || !seen_by_anyone || !self.reaches(mob, target, visibility) {
            return false;
        }
        !self.check_line_of_sight || mob.has_line_of_sight(target)
    }

    pub fn reaches<C: MobView>(&self, mob: &C, target: &Glimpse, visibility: f64) -> bool {
        if self.range <= 0.0 {
            return true;
        }
        let modifier = if self.test_invisible { visibility } else { 1.0 };
        let distance = (self.range * modifier).max(MIN_VISIBILITY_DISTANCE);
        mob.distance_to_sqr(target.position) <= distance * distance
    }

    pub fn nearest_player<C: MobView>(
        &self,
        mob: &mut C,
        origin: [f64; 3],
        selector: impl Fn(&PlayerGlimpse) -> bool,
    ) -> Option<PlayerGlimpse> {
        let mut best: Option<(f64, PlayerGlimpse)> = None;
        for index in 0..mob.players().len() {
            let player = &mob.players()[index];
            if !player.seen_by_anyone || !self.reaches(mob, &player.glimpse, player.visibility) || !selector(player) {
                continue;
            }
            let player = *player;
            if !self.test(mob, &player.glimpse, player.seen_by_anyone, player.visibility) {
                continue;
            }
            let distance = player.glimpse.distance_to_sqr(origin);
            if best.is_none_or(|(nearest, _)| distance < nearest) {
                best = Some((distance, player));
            }
        }
        best.map(|(_, player)| player)
    }
}

pub fn origin<C: MobView>(mob: &C) -> [f64; 3] {
    mob.body().position()
}

pub fn eye_origin<C: MobView>(mob: &C) -> [f64; 3] {
    let [x, _, z] = mob.body().position();
    [x, mob.body().eye_y(), z]
}
