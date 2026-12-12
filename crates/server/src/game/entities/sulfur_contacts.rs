use calcite_data::ContactDamage;

use super::Member;
use super::mob::{self, SulfurPusher};
use crate::game::Game;
use crate::game::play::DamageSource;
use crate::messages::ConnectionId;

impl Game {
    pub(in crate::game) fn sulfur_push_player(&mut self, level: usize, cube: i32, connection: ConnectionId) {
        let Some(pusher) = self.sulfur_pusher(level, connection) else {
            return;
        };
        let Some(entity) = self.entities[level].get_mut(cube).filter(|entity| !entity.removed) else {
            return;
        };
        let mut effects = Vec::new();
        let Some(hits) = mob::sulfur_push_by_player(entity, &pusher, &mut effects) else {
            return;
        };
        let position = entity.body.position;
        self.apply_entity_effects(level, cube, position, effects);
        self.sulfur_contact(level, cube, Member::Player(connection), hits);
        self.player_suffers(connection, |player, arena| player.send_touched_health(arena));
    }

    fn sulfur_pusher(&self, level: usize, connection: ConnectionId) -> Option<SulfurPusher> {
        let player = self.player(connection)?;
        let store = &self.entities[level];
        let (position, height) = match player.vehicle() {
            Some(vehicle) => {
                let root = store.get(store.root_vehicle(vehicle))?;
                (root.body.position, f64::from(root.size().height))
            }
            None => (player.position(), f64::from(player.dimensions(&self.shared).height)),
        };
        Some(SulfurPusher { position, height, known_speed: self.player_known_speed(connection), riding: player.vehicle().is_some() })
    }

    pub(in crate::game) fn sulfur_contact_member(&mut self, level: usize, cube: i32, target: i32, hits: Vec<(ContactDamage, f32)>) {
        let victim = match self.entities[level].player_connection(target) {
            Some(connection) => Member::Player(connection),
            None => Member::Entity(target),
        };
        self.sulfur_contact(level, cube, victim, hits);
    }

    fn sulfur_contact(&mut self, level: usize, cube: i32, victim: Member, hits: Vec<(ContactDamage, f32)>) {
        for (damage, amount) in hits {
            let attributed = damage.attribute_to_source || matches!(victim, Member::Player(_));
            let culprit = if attributed { self.mob_culprit(level, cube) } else { None };
            let source = DamageSource {
                kind: damage.damage_type as usize,
                causing: culprit.clone(),
                direct: culprit,
                position: None,
                projectile_motion: None,
                burning_arrow: None,
            };
            match victim {
                Member::Player(connection) => {
                    self.player_suffers(connection, |player, arena| player.hurt(&source, amount, arena));
                }
                Member::Entity(_) => {
                    self.hurt_member(level, victim, &source, amount);
                }
            }
        }
    }
}
