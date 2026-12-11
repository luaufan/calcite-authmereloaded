use calcite_ai::brain::{Activity, BrainView, Mind, Schedule};
use calcite_random::LegacyRandom;

use super::view::MobCtx;
use crate::game::entities::tick::Effect;

const NO_BRAIN: &str = "only mobs with a brain think with one";

impl BrainView for MobCtx<'_> {
    fn mind(&self) -> &Mind {
        self.mind.as_deref().expect(NO_BRAIN)
    }

    fn mind_mut(&mut self) -> &mut Mind {
        self.mind.as_deref_mut().expect(NO_BRAIN)
    }

    fn level_random(&mut self) -> &mut LegacyRandom {
        self.level_random
    }

    fn take_brain_refresh(&mut self) -> bool {
        std::mem::take(&mut self.refresh_brain)
    }

    fn take_brain_halt(&mut self) -> bool {
        std::mem::take(&mut self.struck)
    }

    fn rebuild_brain(&mut self) {
        super::villager_brain::rebuild(self);
    }

    fn game_time(&self) -> i64 {
        self.me.world.levels[self.me.level].game_time()
    }

    fn update_sensor_ranges(&mut self) {
        self.me.world.sensor_range.set(calcite_ai::CombatView::follow_range(self));
    }

    fn scheduled_activity(&self, schedule: Schedule) -> Activity {
        self.me.world.levels[self.me.level].scheduled_activity(schedule, self.me.body.position)
    }
}

impl MobCtx<'_> {
    pub(super) fn strike(&mut self, effect: Effect) {
        self.struck = true;
        self.effects.push(effect);
    }

    pub(super) fn think_with_brain(&mut self) {
        if let Some(mut brain) = self.brain.take() {
            if brain.take_settled() {
                self.brain = Some(brain);
            } else {
                self.struck = false;
                brain.tick(self);
                let halted = self.brain.is_none() && brain.halted();
                if self.brain.is_none() {
                    self.brain = Some(brain);
                }
                if halted {
                    return;
                }
                (self.after_brain)(self);
                if std::mem::take(&mut self.struck)
                    && let Some(brain) = self.brain.as_mut()
                {
                    brain.halt_settled();
                    return;
                }
            }
        }
        if let Some(super::hostile::Hostile::Cube(cube)) = self.hostile.as_deref_mut()
            && let Some(sulfur) = cube.sulfur_mut()
        {
            sulfur.tick_timers();
        }
        if self.hops.is_some() {
            return calcite_ai::hopping::custom_server_ai_step(self);
        }
        if self.keeps_love_while_aging {
            return;
        }
        if let Some(animal) = self.animal.as_deref_mut() {
            animal.custom_server_ai_step();
        }
    }


}
