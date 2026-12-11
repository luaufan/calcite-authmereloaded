use calcite_data::game_rule_ids::{ADVANCE_TIME, IMMEDIATE_RESPAWN, LIMITED_CRAFTING, LOCATOR_BAR, REDUCED_DEBUG_INFO, SHOW_ADVANCEMENT_MESSAGES, SPAWN_MOBS, SPAWN_MONSTERS, TNT_EXPLODES};
use calcite_protocol::play;
use calcite_world::RuleValue;

use super::clocks::clock_updates;
use super::{Game, send};

const REDUCED_DEBUG_INFO_ON: u8 = 22;
const REDUCED_DEBUG_INFO_OFF: u8 = 23;
const IMMEDIATE_RESPAWN_EVENT: u8 = 11;
const LIMITED_CRAFTING_EVENT: u8 = 12;

impl Game {
    pub(in crate::game) fn apply_announce_player_achievements(&mut self) {
        if let Some(announce) = self.shared.properties.announce_player_achievements {
            self.set_game_rule(SHOW_ADVANCEMENT_MESSAGES, RuleValue::Bool(announce));
        }
    }

    pub(in crate::game) fn set_game_rule(&mut self, id: usize, value: RuleValue) {
        self.shared.world.rules.set(id, value);
        let key = format!("minecraft:{}", calcite_data::game_rules()[id].name);
        self.shared.notifier.notify("gamerules/updated", Some(crate::management::dto::game_rule(&key, value)));
        let enabled = value == RuleValue::Bool(true);
        match id {
            REDUCED_DEBUG_INFO => {
                let event = if enabled { REDUCED_DEBUG_INFO_ON } else { REDUCED_DEBUG_INFO_OFF };
                for (other, player) in self.in_game() {
                    send(&self.peers[&other].commands, play::entity_event(player.entity_id(), event));
                }
            }
            LIMITED_CRAFTING | IMMEDIATE_RESPAWN => {
                let event = if id == LIMITED_CRAFTING { LIMITED_CRAFTING_EVENT } else { IMMEDIATE_RESPAWN_EVENT };
                let packet = play::game_event(event, if enabled { 1.0 } else { 0.0 });
                self.broadcast(&packet);
            }
            ADVANCE_TIME => {
                let packet = play::set_time(self.shared.world.data.game_time, &clock_updates(&self.shared.world));
                self.broadcast(&packet);
            }
            LOCATOR_BAR => self.locator_bar_changed(enabled),
            SPAWN_MONSTERS => {
                super::spawning::update_mob_spawning_flags(&mut self.shared.world);
                super::spawning::update_spawning_monsters(&mut self.shared.world);
            }
            SPAWN_MOBS => super::spawning::update_spawning_monsters(&mut self.shared.world),
            TNT_EXPLODES => {
                for level in &mut self.shared.world.levels {
                    level.fire.tnt_explodes = enabled;
                }
            }
            _ => {}
        }
    }
}
