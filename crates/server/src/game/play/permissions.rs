use crate::outbox::Outbox;
use calcite_data::command_tree;
use calcite_protocol::play;


use super::PlayListener;
use crate::game::commands::enabled_features;
use crate::game::send;

const PERMISSION_EVENT_BASE: u8 = 24;

pub fn send_permission_level(commands: &Outbox, entity_id: i32, level: u8) {
    send(commands, play::entity_event(entity_id, PERMISSION_EVENT_BASE + level));
    let tree = crate::game::commands::client_tree(command_tree(level, enabled_features()));
    send(commands, play::commands(&tree));
}

impl PlayListener {
    pub fn send_permission_level(&self, commands: &Outbox, level: u8) {
        send_permission_level(commands, self.entity_id, level);
    }
}
