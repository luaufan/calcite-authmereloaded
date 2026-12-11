use calcite_items::ItemStack;
use calcite_loot::EntityFacts;

use super::{Behavior, Member, arrow, mob};
use crate::game::Game;
use crate::game::commands::{Target, View};

impl Game {
    pub(super) fn award_arrow_kills(&mut self, level: usize, id: i32, target: Member, (owner, weapon): (Option<u128>, Option<&ItemStack>)) {
        let dead = match target {
            Member::Player(connection) => match self.player(connection) {
                Some(player) => !player.is_alive(),
                None => return,
            },
            Member::Entity(victim) => match self.entities[level].get(victim).or_else(|| self.entities[level].last_forgotten(victim)) {
                Some(entity) if matches!(entity.behavior, Behavior::Mob(_)) => entity.removed || mob::health(&entity.data) <= 0.0,
                _ => return,
            },
        };
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let piercing = arrow::pierce_level(&entity.data) > 0;
        let mut victims = if piercing { arrow::state_of(entity).pierced_and_killed.clone() } else { Vec::new() };
        if dead {
            victims.push((target, None));
        } else if !piercing {
            return;
        }
        for (victim, facts) in &mut victims {
            if let Some(fresh) = self.victim_facts(level, *victim) {
                *facts = Some(fresh);
            }
        }
        if piercing && let Some(entity) = self.entities[level].get_mut(id) {
            arrow::state(entity).pierced_and_killed.clone_from(&victims);
        }
        let Some(shooter) = owner.and_then(|owner| self.player_by_profile(owner)) else {
            return;
        };
        let victims: Vec<EntityFacts> = victims.into_iter().filter_map(|(_, facts)| facts).collect();
        self.player_suffers(shooter, |player, arena| player.trigger_killed_by_arrow(&victims, weapon, arena));
    }

    fn victim_facts(&self, level: usize, victim: Member) -> Option<EntityFacts> {
        if let Some(facts) = self.loot_facts(Target::of(level, victim)) {
            return Some(facts);
        }
        let Member::Entity(id) = victim else {
            return None;
        };
        let store = &self.entities[level];
        let mut facts = View::Entity(level, store.last_forgotten(id)?).loot_facts(&self.shared);
        if calcite_loot::loot_reads().entity_data {
            facts.saved = store.save_last_forgotten(id);
        }
        Some(facts)
    }
}
