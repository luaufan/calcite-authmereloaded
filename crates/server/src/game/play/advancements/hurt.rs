use calcite_advancements::{HurtCriterion, Trigger};
use calcite_loot::{EntityFacts, Place, damage_source_matches, entity_matches};

use super::kills::{KillingBlow, entity_conditions_hold};
use super::{PlayerAdvancements, Rewards};

#[derive(Clone)]
pub struct Hurt {
    pub dealt: f32,
    pub taken: f32,
    pub blocked: bool,
    pub blow: KillingBlow,
}

fn hurt_matches(criterion: &HurtCriterion, hurt: &Hurt, place: &Place) -> bool {
    let blow = &hurt.blow;
    criterion.dealt.matches(f64::from(hurt.dealt))
        && criterion.taken.matches(f64::from(hurt.taken))
        && criterion.source_entity.as_ref().is_none_or(|test| blow.source.as_ref().is_some_and(|source| entity_matches(test, source, place)))
        && criterion.blocked.is_none_or(|blocked| blocked == hurt.blocked)
        && criterion.kind.as_ref().is_none_or(|kind| damage_source_matches(kind, (blow.kind, blow.source.as_ref(), blow.direct.as_ref()), place))
}

impl PlayerAdvancements {
    pub fn player_hurt_entity(&mut self, hurt: &Hurt, victim: Option<&EntityFacts>, rewards: &mut Rewards) {
        let place = Place { origin: rewards.position, level: rewards.here };
        let matched = self.registered_matching(&self.set.listeners.player_hurt_entity, rewards, |trigger| {
            matches!(trigger, Trigger::PlayerHurtEntity { damage, entity }
                if hurt_matches(damage, hurt, &place)
                    && entity.as_ref().is_none_or(|entity| victim.is_some_and(|victim| entity_conditions_hold(std::slice::from_ref(entity), (victim, place.origin, rewards.here)))))
        });
        self.award_all(matched, rewards);
    }

    pub fn entity_hurt_player(&mut self, hurt: &Hurt, rewards: &mut Rewards) {
        let place = Place { origin: rewards.position, level: rewards.here };
        let matched = self.registered_matching(&self.set.listeners.entity_hurt_player, rewards, |trigger| matches!(trigger, Trigger::EntityHurtPlayer(criterion) if hurt_matches(criterion, hurt, &place)));
        self.award_all(matched, rewards);
    }

    pub fn channeled_lightning(&mut self, victims: &[EntityFacts], rewards: &mut Rewards) {
        let (origin, level) = (rewards.position, rewards.here);
        let matched = self.registered_matching(&self.set.listeners.channeled_lightning, rewards, |trigger| {
            matches!(trigger, Trigger::ChanneledLightning(wanted)
                if wanted.iter().all(|condition| victims.iter().any(|victim| entity_conditions_hold(std::slice::from_ref(condition), (victim, origin, level)))))
        });
        self.award_all(matched, rewards);
    }

    pub fn spear_mobs(&mut self, stabbed: i32, rewards: &mut Rewards) {
        let matched = self.registered_matching(&self.set.listeners.spear_mobs, rewards, |trigger| {
            matches!(trigger, Trigger::SpearMobs(count) if count.is_none_or(|count| stabbed >= count))
        });
        self.award_all(matched, rewards);
    }
}
