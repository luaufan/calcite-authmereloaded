use calcite_data::effect_ids::RAID_OMEN;
use tokio::sync::oneshot;

use super::{PlayListener, Signal};
use super::combat::Arena;
use super::effects::EffectInstance;
use crate::game::spawning::is_village;
use crate::messages::Command;
use crate::outbox::Outbox;
use crate::world::raids::MAX_OMEN_LEVEL;

const PEACEFUL: u8 = 0;
const RAID_OMEN_DURATION: i32 = 600;

impl PlayListener {
    pub(super) fn bad_omen_turns(&mut self, amplifier: i32, arena: &mut Arena) -> bool {
        if self.is_spectator() || arena.shared.difficulty() == PEACEFUL {
            return false;
        }
        let block = self.position().map(|value| value.floor() as i32);
        let level = &arena.shared.world.levels[self.level];
        if !is_village(level, block) {
            return false;
        }
        if level.raids.raid_at(block).and_then(|raid| level.raids.get(raid)).is_some_and(|raid| raid.omen_level >= MAX_OMEN_LEVEL) {
            return false;
        }
        self.add_effect(EffectInstance::new(RAID_OMEN, RAID_OMEN_DURATION, amplifier, false, true), arena);
        self.carried.set_raid_omen_position(block);
        true
    }

    pub(super) fn raid_omen_ends(&mut self, amplifier: i32, commands: &Outbox) -> bool {
        if self.is_spectator() {
            return false;
        }
        let Some(origin) = self.carried.raid_omen_position() else {
            return false;
        };
        let (packets, reserved) = oneshot::channel();
        let _ = commands.send(Command::Reserved(reserved));
        self.signal(Signal::RaidOmen { origin, amplifier, packets });
        self.carried.clear_raid_omen_position();
        true
    }
}
