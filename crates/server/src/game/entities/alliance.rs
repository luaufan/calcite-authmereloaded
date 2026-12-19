use calcite_data::entity_is;

use super::Member;
use super::mob::{self, Stance};
use crate::game::Game;

const TAMABLE: &str = "TamableAnimal";

impl Game {
    fn stance(&self, level: usize, member: Member) -> Option<Stance> {
        let teams = &self.shared.world.loot.scores;
        match member {
            Member::Player(connection) => self.player(connection).map(|player| Stance::of_player(player.profile.id, teams)),
            Member::Entity(id) => self.entities[level].get(id).map(|entity| Stance::of_entity(entity, self.entity_team(entity).map(|team| team.name.clone()))),
        }
    }

    pub(in crate::game) fn allied(&self, level: usize, one: Member, other: Member) -> bool {
        self.allied_across((level, one), (level, other))
    }

    pub(in crate::game) fn allied_across(&self, (one_level, one): (usize, Member), (level, other): (usize, Member)) -> bool {
        let find = |uuid: u128| self.member_with_uuid(level, uuid).and_then(|member| self.stance(level, member));
        match (self.stance(one_level, one), self.stance(level, other)) {
            (Some(one), Some(other)) => mob::allied(&one, &other, &find),
            _ => false,
        }
    }

    pub(in crate::game) fn tamed_by(&self, level: usize, pet: i32, owner: Member) -> bool {
        let Some(entity) = self.entities[level].get(pet) else {
            return false;
        };
        entity_is(entity.kind, TAMABLE) && mob::is_tame(&entity.data) && mob::pet_owner(&entity.data).is_some_and(|uuid| self.member_uuid(level, owner) == Some(uuid))
    }

    pub(in crate::game) fn member_uuid(&self, level: usize, member: Member) -> Option<u128> {
        match member {
            Member::Player(connection) => self.player(connection).map(|player| player.profile.id),
            Member::Entity(id) => self.entities[level].get(id).map(|entity| entity.uuid),
        }
    }

    pub(in crate::game) fn member_with_uuid(&self, level: usize, uuid: u128) -> Option<Member> {
        match self.player_by_uuid(uuid) {
            Some(connection) => Some(Member::Player(connection)),
            None => self.entities[level].entity_with_uuid(uuid).map(Member::Entity),
        }
    }
}
