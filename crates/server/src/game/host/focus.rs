use super::super::player_files::load_player;
use crate::messages::Profile;
use crate::world::World;

const OWNER_FILE_NAME: &str = "<single player owner>";
const CHUNK_SHIFT: i32 = 4;

pub fn owner_focus(world: &World) -> Option<(usize, (i32, i32))> {
    let id = world.data.singleplayer_owner()?;
    let saved = load_player(&world.dir, &Profile { id, name: OWNER_FILE_NAME.to_owned(), properties: Vec::new() })?;
    let level = world.level_index(saved.dimension.as_deref()?)?;
    let [x, _, z] = saved.position?;
    Some((level, ((x.floor() as i32) >> CHUNK_SHIFT, (z.floor() as i32) >> CHUNK_SHIFT)))
}
