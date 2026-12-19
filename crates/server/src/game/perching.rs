use calcite_nbt::Tag;

use crate::game::entities::mob::adopt;
use crate::game::entities::{load_tree_reporting, report_problems};
use crate::game::play::ShoulderRespawn;
use crate::game::play::body::Body;
use crate::game::{Game, Problems};

const SERVER_PLAYER_LOGGER: &str = "net.minecraft.server.level.ServerPlayer";
const SHOULDER_PATH: &str = ".shoulder";

impl Game {
    pub(in crate::game) fn perch_on_shoulder(&mut self, level: usize, id: i32, owner: i32, body: Body) -> bool {
        let Some(connection) = self.entities[level].player_connection(owner) else {
            return false;
        };
        let Some(name) = self.entities[level].get(id).map(|entity| entity.definition().name) else {
            return false;
        };
        let Some(mut tag) = self.save_at_goal_time(level, id, body) else {
            return false;
        };
        tag.insert("id".to_owned(), Tag::String(name.to_owned()));
        let game_time = self.shared.world.levels[level].game_time();
        let perched = self.player_mut(connection).is_some_and(|player| player.set_entity_on_shoulder(tag, game_time));
        if perched {
            self.discard_entity(level, id);
        }
        perched
    }

    fn save_at_goal_time(&mut self, level: usize, id: i32, mut body: Body) -> Option<calcite_nbt::Compound> {
        std::mem::swap(&mut self.entities[level].get_mut(id)?.body, &mut body);
        let tag = self.entities[level].save_without_id(id);
        if let Some(entity) = self.entities[level].get_mut(id) {
            std::mem::swap(&mut entity.body, &mut body);
        }
        tag
    }

    pub(in crate::game) fn respawn_from_shoulder(&mut self, level: usize, respawn: ShoulderRespawn) {
        let mut problems = Problems::new(&respawn.described);
        let difficulty = self.shared.difficulty();
        let tree = problems.within(SHOULDER_PATH.to_owned(), |problems| load_tree_reporting(respawn.kind, &respawn.tag, (None, &mut self.shared), problems, Some(difficulty)));
        report_problems(SERVER_PLAYER_LOGGER, &problems);
        let Some(mut entity) = tree.and_then(|mut tree| (!tree.is_empty()).then(|| tree.swap_remove(0))) else {
            return;
        };
        adopt(&mut entity, respawn.owner);
        entity.body.position = respawn.position;
        self.add_with_uuid(level, entity);
    }
}
