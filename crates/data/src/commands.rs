use std::sync::OnceLock;

pub use crate::generated::{AUTH_COMMAND_TREE, COMMAND_NODES, SKIN_COMMAND_TREE};
use crate::generated::{COMMAND_TREE_FEATURES, COMMAND_TREES, INTEGRATED_COMMAND_NODES, INTEGRATED_COMMAND_TREES};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandNodeKind {
    Root,
    Literal,
    Argument,
}

#[derive(Debug)]
pub struct CommandNodeData {
    pub kind: CommandNodeKind,
    pub name: &'static str,
    pub parser: &'static str,
    pub properties: &'static [(&'static str, &'static str)],
    pub children: &'static [usize],
    pub redirect: Option<usize>,
    pub level: u8,
    pub executable: bool,
    pub fork: bool,
    pub modifier: bool,
    pub suggests: bool,
}

impl CommandNodeData {
    pub fn property(&self, key: &str) -> Option<&'static str> {
        self.properties
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| *value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandSelection {
    Dedicated,
    Integrated,
}

static SELECTION: OnceLock<CommandSelection> = OnceLock::new();

pub fn select_commands(selection: CommandSelection) {
    SELECTION.set(selection).expect("commands are selected once, before their first use");
}

pub fn command_selection() -> CommandSelection {
    *SELECTION.get_or_init(|| CommandSelection::Dedicated)
}

pub fn command_nodes_of(selection: CommandSelection) -> &'static [CommandNodeData] {
    match selection {
        CommandSelection::Dedicated => COMMAND_NODES,
        CommandSelection::Integrated => INTEGRATED_COMMAND_NODES,
    }
}

pub fn command_nodes() -> &'static [CommandNodeData] {
    command_nodes_of(command_selection())
}

pub fn command_tree(permission_level: u8, features: &[&str]) -> &'static [u8] {
    let mask = COMMAND_TREE_FEATURES
        .iter()
        .enumerate()
        .filter(|(_, feature)| features.contains(feature))
        .fold(0, |mask, (bit, _)| mask | 1 << bit);
    let trees = match command_selection() {
        CommandSelection::Dedicated => COMMAND_TREES,
        CommandSelection::Integrated => INTEGRATED_COMMAND_TREES,
    };
    trees[mask][usize::from(permission_level)]
}
