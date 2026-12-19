use std::fmt::Write;
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::extractor::Extraction;

pub const EXTRACTION: Extraction = Extraction { source: "build/CommandTrees.java", outputs: &["."] };
const PERMISSION_LEVELS: usize = 5;
const TREE_FILE: &str = "command_tree.json";
const FEATURES_FILE: &str = "command_features.txt";
const SELECTIONS: [(&str, &str); 2] = [("", ""), ("integrated_", "INTEGRATED_")];

struct Flat {
    kind: &'static str,
    name: String,
    parser: String,
    properties: Vec<(String, String)>,
    children: Vec<usize>,
    redirect: Option<Vec<String>>,
    level: u64,
    executable: bool,
    fork: bool,
    modifier: bool,
    suggests: bool,
}

pub fn generate(out_dir: &Path, out: &mut String) {
    let features_text = fs::read_to_string(out_dir.join(FEATURES_FILE))
        .unwrap_or_else(|error| panic!("{} wrote no {FEATURES_FILE}: {error}", EXTRACTION.source));
    let features: Vec<&str> = features_text.lines().filter(|line| !line.is_empty()).collect();
    writeln!(out, "pub static COMMAND_TREE_FEATURES: &[&str] = &{features:?};").unwrap();
    for (file_prefix, name_prefix) in SELECTIONS {
        generate_selection(out_dir, out, features.len(), (file_prefix, name_prefix));
    }
    for (constant, file) in [("AUTH_COMMAND_TREE", "auth_commands.bin"), ("SKIN_COMMAND_TREE", "skin_commands.bin")] {
        assert!(out_dir.join(file).is_file(), "{} wrote no {file}", EXTRACTION.source);
        writeln!(
            out,
            "pub static {constant}: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{file}\"));"
        )
        .unwrap();
    }
}

fn generate_selection(out_dir: &Path, out: &mut String, feature_count: usize, (file_prefix, name_prefix): (&str, &str)) {
    let sets: Vec<String> = (0..1usize << feature_count)
        .map(|mask| {
            let trees: Vec<String> = (0..PERMISSION_LEVELS)
                .map(|level| {
                    let file = format!("{file_prefix}commands_{mask}_{level}.bin");
                    assert!(out_dir.join(&file).is_file(), "{} wrote no tree {file}", EXTRACTION.source);
                    format!("include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{file}\"))")
                })
                .collect();
            format!("[{}]", trees.join(", "))
        })
        .collect();
    writeln!(out, "pub static {name_prefix}COMMAND_TREES: &[[&[u8]; {PERMISSION_LEVELS}]] = &[{}];", sets.join(", ")).unwrap();
    let tree_file = format!("{file_prefix}{TREE_FILE}");
    let text = fs::read_to_string(out_dir.join(&tree_file))
        .unwrap_or_else(|error| panic!("{} wrote no {tree_file}: {error}", EXTRACTION.source));
    let tree: Value = serde_json::from_str(&text).expect("the command tree is JSON");
    let mut nodes = Vec::new();
    flatten(&tree, &mut nodes);
    writeln!(out, "pub static {name_prefix}COMMAND_NODES: &[crate::CommandNodeData] = &[").unwrap();
    for node in &nodes {
        let redirect = match &node.redirect {
            None => "None".to_owned(),
            Some(path) => format!("Some({})", resolve(&nodes, path)),
        };
        let properties: Vec<String> = node
            .properties
            .iter()
            .map(|(key, value)| format!("({key:?}, {value:?})"))
            .collect();
        writeln!(
            out,
            "    crate::CommandNodeData {{ kind: crate::CommandNodeKind::{}, name: {:?}, parser: {:?}, properties: &[{}], children: &{:?}, redirect: {redirect}, level: {}, executable: {}, fork: {}, modifier: {}, suggests: {} }},",
            node.kind,
            node.name,
            node.parser,
            properties.join(", "),
            node.children,
            node.level,
            node.executable,
            node.fork,
            node.modifier,
            node.suggests
        )
        .unwrap();
    }
    writeln!(out, "];").unwrap();
}

fn flatten(value: &Value, nodes: &mut Vec<Flat>) -> usize {
    let field = |key: &str| &value[key];
    let flag = |key: &str| field(key).as_bool().unwrap_or_else(|| panic!("command node {key} is a bool"));
    let kind = match field("type").as_str() {
        Some("root") => "Root",
        Some("literal") => "Literal",
        Some("argument") => "Argument",
        other => panic!("unknown command node type {other:?}"),
    };
    let properties = field("properties")
        .as_object()
        .map(|object| {
            object
                .iter()
                .map(|(key, value)| {
                    let text = match value {
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    };
                    (key.clone(), text)
                })
                .collect()
        })
        .unwrap_or_default();
    let id = nodes.len();
    nodes.push(Flat {
        kind,
        name: field("name").as_str().expect("command node name").to_owned(),
        parser: field("parser").as_str().unwrap_or_default().to_owned(),
        properties,
        children: Vec::new(),
        redirect: field("redirect").as_array().map(|path| {
            path.iter()
                .map(|piece| piece.as_str().expect("redirect path names").to_owned())
                .collect()
        }),
        level: field("level").as_u64().expect("command node level"),
        executable: flag("executable"),
        fork: flag("fork"),
        modifier: flag("modifier"),
        suggests: field("suggests").as_bool().unwrap_or(false),
    });
    let children: Vec<usize> = field("children")
        .as_array()
        .expect("command node children")
        .iter()
        .map(|child| flatten(child, nodes))
        .collect();
    nodes[id].children = children;
    id
}

fn resolve(nodes: &[Flat], path: &[String]) -> usize {
    path.iter().fold(0, |node, name| {
        nodes[node]
            .children
            .iter()
            .copied()
            .find(|&child| nodes[child].name == *name)
            .unwrap_or_else(|| panic!("redirect to unknown command node {path:?}"))
    })
}
