use calcite_ai::{AvoiderView, Combatant, HopperView, Hops, Threats};
use calcite_data::entity_is;
use calcite_data::game_rule_ids::MOB_GRIEFING;

use super::rabbit::{JUMP_SOUND, jump_pitch};
use super::hostility::mob_combatant;
use super::view::MobCtx;
use crate::game::entities::kind_set::KindSet;
use crate::game::entities::player_kind;
use crate::game::entities::data::SILENT;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::sound_id;
use crate::physics::Aabb;

const WOLF: &str = "Wolf";
const MONSTER: &str = "Monster";
const OCELOT: &str = "Ocelot";
const CAT: &str = "Cat";
const LLAMA: &str = "Llama";
const GUARDIAN: &str = "Guardian";
const ZOMBIE: &str = "Zombie";
const EVOKER: &str = "Evoker";
const VINDICATOR: &str = "Vindicator";
const VEX: &str = "Vex";
const PILLAGER: &str = "Pillager";
const ILLUSIONER: &str = "Illusioner";
const ZOGLIN: &str = "Zoglin";
const POLAR_BEAR: &str = "PolarBear";
const CREAKING: &str = "Creaking";
const ARMADILLO: &str = "Armadillo";
const CARROTS: &str = "minecraft:carrots";
const SUPPORTS_CROPS: &str = "minecraft:supports_crops";
const BLOCK_REGISTRY: &str = "minecraft:block";
const AGE: &str = "age";
const RIPE_AGE: usize = 7;
const JUMP_VOLUME: f32 = 1.0;

impl MobCtx<'_> {
    fn hopper(&self) -> &Hops {
        self.hops.as_deref().expect("only hoppers ask as hoppers")
    }

    fn carrot_age_at(&self, block: [i32; 3]) -> Option<usize> {
        let state = self.me.world.block_state(self.me.level, block);
        let carrots = state.block();
        if carrots.name() != CARROTS {
            return None;
        }
        state.value(carrots.property(AGE)?)
    }
}

impl AvoiderView for MobCtx<'_> {
    fn avoidable(&self, threats: Threats, inflate: [f64; 3]) -> Vec<Combatant> {
        let area = self.nearby_box(inflate);
        let class = threat_class(threats);
        let wanted = class.map_or_else(|| KindSet::one(player_kind()), |class| KindSet::of_class(class).without(player_kind()));
        self.store
            .search_kinds(&area, wanted)
            .into_iter()
            .filter_map(|id| match self.players.iter().find(|player| player.glimpse.id == id) {
                Some(player) => {
                    let body = Aabb::of_body(player.glimpse.position, player.glimpse.size[0], player.glimpse.size[1]);
                    (threats == Threats::Players && body.intersects(&area)).then(|| Combatant::of_player(player))
                }
                None => {
                    let entity = self.store.get(id)?;
                    let class = class?;
                    let feared = threats != Threats::UnscaredArmadillos || !super::armadillo::scared_in(&entity.data);
                    (feared && entity_is(entity.kind, class)).then(|| mob_combatant(entity, Some(self.kind))).flatten()
                }
            })
            .collect()
    }

    fn create_path_to_point(&mut self, target: [f64; 3], accuracy: i32) -> bool {
        let created = self.navigate(|path, view, cache, walker| path.create_path_to_point(view, Some(cache), walker, target, accuracy));
        let found = created.is_some();
        self.navigation.created = created;
        found
    }

    fn set_navigation_speed(&mut self, speed: f64) {
        self.navigation.path.set_speed_modifier(speed);
    }
}

impl HopperView for MobCtx<'_> {
    fn hops(&mut self) -> &mut Hops {
        self.hops.as_deref_mut().expect("only hoppers ask as hoppers")
    }

    fn hops_ref(&self) -> &Hops {
        self.hopper()
    }

    fn jumping(&self) -> bool {
        self.me.living.jumping
    }

    fn next_path_position(&self) -> Option<[f64; 3]> {
        let path = self.navigation.path.path()?;
        (!path.is_done()).then(|| path.next_entity_pos(self.me.size.width))
    }

    fn jump_sound(&mut self) {
        let pitch = jump_pitch(self.random);
        if self.data.boolean(SILENT) {
            return;
        }
        let sound = Footstep { sound: sound_id(JUMP_SOUND).into(), volume: JUMP_VOLUME, pitch, position: self.me.body.position };
        let source = if self.hopper().evil { super::monster::HOSTILE } else { crate::game::sounds::NEUTRAL };
        self.effects.push(Effect::Sound(sound, source));
    }

    fn mob_griefing(&self) -> bool {
        self.me.world.rules.boolean(MOB_GRIEFING)
    }

    fn supports_crops(&self, block: [i32; 3]) -> bool {
        let state = self.me.world.block_state(self.me.level, block);
        calcite_data::tags()
            .get(BLOCK_REGISTRY, SUPPORTS_CROPS)
            .is_some_and(|blocks| blocks.contains(&u32::from(state.block().id())))
    }

    fn carrot_age(&self, block: [i32; 3]) -> Option<i32> {
        self.carrot_age_at(block).map(|age| age as i32)
    }

    fn ripe_carrot(&self, block: [i32; 3]) -> bool {
        self.carrot_age_at(block).is_some_and(|age| age >= RIPE_AGE)
    }

    fn raid_carrot(&mut self, block: [i32; 3], age: i32) {
        self.effects.push(Effect::Raid(block, age));
    }
}

fn threat_class(threats: Threats) -> Option<&'static str> {
    match threats {
        Threats::Players => None,
        Threats::Wolves => Some(WOLF),
        Threats::Monsters => Some(MONSTER),
        Threats::Ocelots => Some(OCELOT),
        Threats::Cats => Some(CAT),
        Threats::Llamas => Some(LLAMA),
        Threats::Guardians => Some(GUARDIAN),
        Threats::Zombies => Some(ZOMBIE),
        Threats::Evokers => Some(EVOKER),
        Threats::Vindicators => Some(VINDICATOR),
        Threats::Vexes => Some(VEX),
        Threats::Pillagers => Some(PILLAGER),
        Threats::Illusioners => Some(ILLUSIONER),
        Threats::Zoglins => Some(ZOGLIN),
        Threats::PolarBears => Some(POLAR_BEAR),
        Threats::Creakings => Some(CREAKING),
        Threats::UnscaredArmadillos => Some(ARMADILLO),
    }
}
