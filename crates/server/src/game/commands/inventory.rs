use std::collections::BTreeMap;

use calcite_data::command_nodes;

use super::{COMMANDS, node_paths};

fn missing(id: usize) -> Vec<String> {
    let node = &command_nodes()[id];
    let mut gaps = Vec::new();
    if node.executable && COMMANDS.executor(id).is_none() && COMMANDS.custom_executor(id).is_none() {
        gaps.push("executor".to_owned());
    }
    if node.suggests && COMMANDS.suggester(id).is_none() {
        gaps.push("suggestions".to_owned());
    }
    gaps
}

#[test]
#[ignore = "prints the command nodes that are not ported"]
fn print_command_inventory() {
    let (_, paths) = node_paths(command_nodes());
    let mut by_command: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut totals: BTreeMap<&str, usize> = BTreeMap::new();
    for (id, path) in paths.iter().enumerate().skip(1) {
        let root = path.split(' ').next().unwrap_or_default();
        *totals.entry(root).or_default() += 1;
        let gaps = missing(id);
        if !gaps.is_empty() {
            by_command.entry(root).or_default().push(format!("{path}: {}", gaps.join(", ")));
        }
    }
    for (command, lines) in &by_command {
        println!("== {command} ({} of {} nodes)", lines.len(), totals[command]);
        for line in lines {
            println!("  {line}");
        }
    }
}
