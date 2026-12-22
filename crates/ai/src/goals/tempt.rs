use calcite_random::RandomSource;

use super::cube::{halt_hopping, hop_towards};
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::mob::{Glimpse, MobView};
use crate::selector::{Goal, reduced_tick_delay};
use crate::targeting::{Targeting, origin};

const DEFAULT_STOP_DISTANCE: f64 = 2.5;
const CALM_DOWN_TICKS: i32 = 100;
const SCARE_DISTANCE_SQR: f64 = 36.0;
const STILL_DISTANCE_SQR: f64 = 0.010_000_000_000_000_002;
const STILL_TURN: f64 = 5.0;
const EXTRA_HEAD_TURN: i32 = 20;

pub struct TemptGoal {
    speed_modifier: f64,
    player_position: [f64; 3],
    player_rotation: [f64; 2],
    player: Option<i32>,
    last_seen: Option<Glimpse>,
    calm_down: i32,
    running: bool,
    items: Lure,
    baby_items: Option<Box<dyn Fn(u32) -> bool>>,
    can_scare: bool,
    stop_distance: f64,
    hops: bool,
}

enum Lure {
    Items(Box<dyn Fn(u32) -> bool>),
    Mob,
}

impl TemptGoal {
    pub fn new(speed_modifier: f64, items: Box<dyn Fn(u32) -> bool>, can_scare: bool) -> TemptGoal {
        TemptGoal::with_stop_distance(speed_modifier, items, can_scare, DEFAULT_STOP_DISTANCE)
    }

    pub fn with_stop_distance(
        speed_modifier: f64,
        items: Box<dyn Fn(u32) -> bool>,
        can_scare: bool,
        stop_distance: f64,
    ) -> TemptGoal {
        TemptGoal {
            speed_modifier,
            player_position: [0.0; 3],
            player_rotation: [0.0; 2],
            player: None,
            last_seen: None,
            calm_down: 0,
            running: false,
            items: Lure::Items(items),
            baby_items: None,
            can_scare,
            stop_distance,
            hops: false,
        }
    }

    pub fn for_cube(speed_modifier: f64, items: Box<dyn Fn(u32) -> bool>, baby_items: Box<dyn Fn(u32) -> bool>, stop_distance: f64) -> TemptGoal {
        TemptGoal { baby_items: Some(baby_items), hops: true, ..TemptGoal::with_stop_distance(speed_modifier, items, false, stop_distance) }
    }

    pub fn for_non_pathfinders(speed_modifier: f64, can_scare: bool, stop_distance: f64) -> TemptGoal {
        let mut goal = TemptGoal::with_stop_distance(speed_modifier, Box::new(|_| false), can_scare, stop_distance);
        goal.items = Lure::Mob;
        goal
    }

    fn stop_moving<C: MobView>(&self, mob: &mut C) {
        if self.hops {
            halt_hopping(mob);
            return;
        }
        match self.items {
            Lure::Items(_) => mob.stop_navigation(),
            Lure::Mob => mob.controls().movement.set_wait(),
        }
    }

    fn move_towards<C: MobView>(&self, mob: &mut C, player: &Glimpse) {
        if self.hops {
            hop_towards(mob, player);
            return;
        }
        match self.items {
            Lure::Items(_) => {
                mob.move_to_seen(player, self.speed_modifier);
            }
            Lure::Mob => {
                let position = mob.body().position();
                let eye = [player.position[0], player.eye_y, player.position[2]];
                let scale = mob.random().next_double();
                let target = [0, 1, 2].map(|axis| (eye[axis] - position[axis]) * scale + position[axis]);
                mob.controls().movement.set_wanted_position(target, self.speed_modifier);
            }
        }
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn player(&self) -> Option<i32> {
        self.player
    }

    pub fn can_scare(&self) -> bool {
        self.can_scare
    }

    pub fn continue_with<C: MobView>(&mut self, mob: &mut C, scares: bool) -> bool {
        if scares && !self.still_tempting(mob) {
            return false;
        }
        Goal::<C>::can_use(self, mob)
    }

    fn still_tempting<C: MobView>(&mut self, mob: &mut C) -> bool {
        let Some(player) = self.player.and_then(|id| mob.glimpse(id)) else {
            return true;
        };
        if mob.distance_to_sqr(player.position) < SCARE_DISTANCE_SQR {
            if player.distance_to_sqr(self.player_position) > STILL_DISTANCE_SQR {
                return false;
            }
            let [y_rot, x_rot] = player.rotation;
            if (f64::from(x_rot) - self.player_rotation[0]).abs() > STILL_TURN
                || (f64::from(y_rot) - self.player_rotation[1]).abs() > STILL_TURN
            {
                return false;
            }
        } else {
            self.player_position = player.position;
        }
        self.player_rotation = [f64::from(player.rotation[1]), f64::from(player.rotation[0])];
        true
    }
}

impl<C: MobView> Goal<C> for TemptGoal {
    fn debug_name(&self) -> &'static str {
        match self.items {
            Lure::Mob => "ForNonPathfinders",
            Lure::Items(_) if self.hops => "SulfurCubeTemptGoal",
            Lure::Items(_) => "TemptGoal",
        }
    }

    fn flags(&self) -> Flags {
        if self.hops { Flags::of(&[Flag::Look]) } else { Flags::of(&[Flag::Move, Flag::Look]) }
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if self.calm_down > 0 {
            self.calm_down -= 1;
            return false;
        }
        let targeting = Targeting::non_combat().ignore_line_of_sight().range(mob.tempt_range());
        let origin = origin(mob);
        let player = match &self.items {
            Lure::Items(items) => {
                let items = match &self.baby_items {
                    Some(baby_items) if mob.is_baby() => baby_items,
                    _ => items,
                };
                targeting.nearest_player(mob, origin, |player| items(player.hands[0]) || items(player.hands[1]))
            }
            Lure::Mob => {
                let ids: Vec<i32> = mob
                    .players()
                    .iter()
                    .filter(|player| targeting.reaches(mob, &player.glimpse, player.visibility) && (mob.lures(player.hands[0]) || mob.lures(player.hands[1])))
                    .map(|player| player.glimpse.id)
                    .collect();
                targeting.nearest_player(mob, origin, |player| ids.contains(&player.glimpse.id))
            }
        };
        self.player = player.map(|player| player.glimpse.id);
        self.last_seen = player.map(|player| player.glimpse);
        self.player.is_some()
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        let scares = self.can_scare;
        self.continue_with(mob, scares)
    }

    fn start(&mut self, mob: &mut C) {
        if let Some(player) = self.player.and_then(|id| mob.glimpse(id)) {
            self.player_position = player.position;
        }
        self.running = true;
    }

    fn stop(&mut self, mob: &mut C) {
        self.player = None;
        self.last_seen = None;
        self.stop_moving(mob);
        self.calm_down = reduced_tick_delay(CALM_DOWN_TICKS);
        self.running = false;
    }

    fn halts_hopping_on_stop(&self) -> bool {
        self.hops
    }

    fn held_entity(&self) -> Option<i32> {
        self.player
    }

    fn tick(&mut self, mob: &mut C) {
        if let Some(seen) = self.player.and_then(|id| mob.glimpse(id)) {
            self.last_seen = Some(seen);
        }
        let Some(player) = self.last_seen else {
            return;
        };
        let (body, controls) = mob.parts();
        let wanted = [player.position[0], player.eye_y, player.position[2]];
        let (speed, angle) = ((body.max_head_y_rot() + EXTRA_HEAD_TURN) as f32, body.max_head_x_rot() as f32);
        controls.look.set_look_at_with(wanted, speed, angle);
        if mob.distance_to_sqr(player.position) < self.stop_distance * self.stop_distance {
            self.stop_moving(mob);
        } else {
            self.move_towards(mob, &player);
        }
    }
}
