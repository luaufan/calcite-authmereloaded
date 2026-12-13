use calcite_random::LegacyRandom;

use super::enchanted_conditions::StruckVictim;
use super::entities::{Member, player_kind};
use super::play::DamageSource;
use super::commands::Target;
use super::{Game, Listener};

impl Game {
    pub(super) fn with_struck<R>(&mut self, level: usize, victim: Member, (source, reads): (&DamageSource, bool), run: impl FnOnce(&StruckVictim, &mut LegacyRandom) -> R) -> Option<R> {
        let facts = reads.then(|| self.loot_facts(match victim {
            Member::Player(connection) => Target::Player(connection),
            Member::Entity(id) => Target::Entity(level, id),
        }));
        let Game { peers, entities, shared, .. } = self;
        let place = &shared.world.levels[level];
        match victim {
            Member::Player(connection) => {
                let peer = peers.get_mut(&connection)?;
                let Listener::Play(player) = &mut peer.listener else {
                    return None;
                };
                let struck = StruckVictim { level: place, source, kind: player_kind(), origin: player.position(), facts: facts.flatten() };
                Some(run(&struck, player.random()))
            }
            Member::Entity(id) => {
                let store = &mut entities[level];
                if store.get(id).is_none() {
                    let limb = store.limb_mut(id)?;
                    let struck = StruckVictim::of_entity(limb, place, source, reads);
                    return Some(run(&struck, &mut limb.random));
                }
                let entity = store.get_mut(id)?;
                let struck = StruckVictim { level: place, source, kind: entity.kind, origin: entity.body.position, facts: facts.flatten() };
                Some(run(&struck, &mut entity.random))
            }
        }
    }
}
