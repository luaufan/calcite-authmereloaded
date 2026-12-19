use crate::outbox::Outbox;
use calcite_nbt::{Compound, Tag};



use super::entities::load_codecs::uuid;
use super::entities::{Entity, Fields, load_tree_reporting, read_kind};
use super::value_input::Input;
use super::mounting::{Mount, dismount};
use super::play::{Attached, PlayListener, StoreFacts};
use super::Game;
use crate::log;
use crate::messages::ConnectionId;

const ATTACH: &str = "Attach";
const ROOT_VEHICLE: &str = "RootVehicle";
const ENDER_PEARLS: &str = "ender_pearls";
const ENTITY: &str = "Entity";
const COULD_NOT_REATTACH: &str = "Couldn't reattach entity to player";

impl Game {
    pub(super) fn save_player(&self, player: &PlayListener) {
        player.save(&self.shared, &self.attached(player));
    }

    pub(super) fn player_data(&self, player: &PlayListener) -> Compound {
        self.player_data_to_match(player, Fields::All)
    }

    pub(super) fn player_data_to_match(&self, player: &PlayListener, fields: Fields) -> Compound {
        let wants = |key: &str| fields.wants(key);
        player.entity_data(&self.shared, &self.attached_for(player, &wants), &wants)
    }

    pub(super) fn store_facts(&self, id: ConnectionId, turned: Option<[f32; 2]>, rolls: bool) -> StoreFacts {
        let Some(player) = self.player(id) else {
            return StoreFacts::default();
        };
        StoreFacts {
            attached: if calcite_loot::loot_reads().entity_data { self.attached(player) } else { Attached::default() },
            vehicle: self.player_vehicle_facts(id),
            looking_at: if Self::reads_looking_at(player) { self.looking_at_facts(id, turned) } else { None },
            texts: if rolls { self.own_texts(super::commands::Target::Player(id)) } else { Vec::new() },
            hard_colliders: self.teleport_colliders(id),
            leaving: self.teleport_leaving(id),
        }
    }

    fn reads_looking_at(player: &PlayListener) -> bool {
        calcite_loot::loot_reads().looking_at || (player.is_using_item() && calcite_loot::looking_at_while_using())
    }

    pub(super) fn attached(&self, player: &PlayListener) -> Attached {
        self.attached_for(player, &|_| true)
    }

    fn attached_for(&self, player: &PlayListener, wants: &dyn Fn(&str) -> bool) -> Attached {
        let vehicle = player.vehicle().and_then(|vehicle| self.entities[player.level_index()].get(vehicle));
        let vehicle_spot = vehicle.map(|vehicle| [vehicle.body.position[0], vehicle.body.position[2]]);
        Attached {
            vehicle_spot,
            root_vehicle: if wants(ROOT_VEHICLE) { self.root_vehicle_tag(player) } else { None },
            ender_pearls: if wants(ENDER_PEARLS) { self.saved_pearls(player.uuid()) } else { Vec::new() },
        }
    }

    pub(super) fn root_vehicle_tag(&self, player: &PlayListener) -> Option<Compound> {
        let vehicle = player.vehicle()?;
        let store = &self.entities[player.level_index()];
        let root = store.root_vehicle(vehicle);
        if !store.carries_one_player(root) {
            return None;
        }
        let mut tag = Compound::new();
        tag.insert(ATTACH.to_owned(), Tag::from_uuid(store.get(vehicle)?.uuid));
        tag.insert(ENTITY.to_owned(), Tag::Compound(store.save_root(root).unwrap_or_default()));
        Some(tag)
    }

    pub(super) fn unride_leaver(&mut self, id: ConnectionId, player: &mut PlayListener, commands: &Outbox) {
        let Some(vehicle) = player.vehicle() else {
            return;
        };
        let level = player.level_index();
        let root = self.entities[level].root_vehicle(vehicle);
        let alone = self.entities[level].carries_one_player(root);
        dismount(&mut self.entities[level], &self.shared, player, commands);
        self.ghast_riders_changed(level, vehicle, None);
        self.flush_leaver_moves(id, player);
        if alone {
            self.unload_tree(level, root);
        }
    }

    pub(super) fn load_parent_vehicle(&mut self, id: ConnectionId, saved: &mut Input) {
        saved.child(ROOT_VEHICLE, |root| self.load_vehicle_tree(id, root));
    }

    fn vehicle_tree(&mut self, input: &mut Input) -> Option<Vec<Entity>> {
        let kind = read_kind(input)?;
        let difficulty = self.shared.difficulty();
        let shared = &mut self.shared;
        load_tree_reporting(kind, input.tag, (None, &mut *shared), input.problems, Some(difficulty))
    }

    fn load_vehicle_tree(&mut self, id: ConnectionId, root: &mut Input) {
        let Some(level) = self.player(id).map(PlayListener::level_index) else {
            return;
        };
        let tree = match root.child(ENTITY, |entity| self.vehicle_tree(entity)) {
            Some(tree) => tree,
            None => {
                log::warn("Skipping Entity with id [invalid]");
                None
            }
        };
        let Some(tree) = tree.filter(|tree| !self.entities[level].has_uuid(tree[0].uuid)) else {
            return;
        };
        let root_id = tree[0].id;
        let attach = root.read(ATTACH, uuid);
        let target = tree.iter().find(|entity| Some(entity.uuid) == attach).map(|entity| entity.id);
        self.add_loaded_trees(level, tree);
        if !target.is_some_and(|vehicle| self.start_player_riding(id, vehicle, Mount::Restore)) {
            log::warn(COULD_NOT_REATTACH);
            self.discard_entity(level, root_id);
        }
    }
}
