use calcite_data::{AUTH_COMMAND_TREE, SKIN_COMMAND_TREE};
use calcite_protocol::Reader;
use calcite_protocol::{write_utf, write_varint};

use super::extensions;

const MAX_NAME: usize = 128;

/// One node of a client command tree. The stub (literal name, or argument name plus its parser id
/// and properties) is kept as raw bytes so nothing this server does not model has to be decoded.
struct Node {
    flags: u8,
    children: Vec<usize>,
    stub: Vec<u8>,
}

/// The command tree to send to a client: the vanilla tree, plus the AuthMe and SkinsRestorer
/// replacement commands when their settings are enabled. Those commands were generated into
/// `AUTH_COMMAND_TREE` and `SKIN_COMMAND_TREE` by the vanilla packet serializer at build time, so
/// the merge only has to parse the framing and its own nodes; the vanilla nodes are copied
/// byte-for-byte.
pub fn client_tree(base: &[u8]) -> Vec<u8> {
    let (auth, skins) = extensions();
    match (auth, skins) {
        (false, false) => base.to_vec(),
        (auth, skins) => extended(
            base,
            [auth.then_some(AUTH_COMMAND_TREE), skins.then_some(SKIN_COMMAND_TREE)]
                .into_iter()
                .flatten()
                .collect(),
        )
            .unwrap_or_else(|| {
                crate::log::warn("Could not add the auth or skin commands to the client command tree");
                base.to_vec()
            }),
    }
}

fn extended(base: &[u8], extras: Vec<&[u8]>) -> Option<Vec<u8>> {
    let mut reader = Reader::new(base);
    let count = usize::try_from(reader.varint().ok()?).ok()?;
    // The root node comes first: it is a plain node with no type bits, redirect or stub.
    if reader.u8().ok()? != 0 {
        return None;
    }
    let children = ids(&mut reader)?;
    let middle = &base[base.len() - reader.remaining()..base.len() - 1];
    // The root index closes the packet and is always the root itself, node 0.
    if base.last() != Some(&0) {
        return None;
    }
    let mut parsed = Vec::with_capacity(extras.len());
    for extra in extras {
        parsed.push(parse(extra)?);
    }
    let added: usize = parsed.iter().map(|(nodes, _)| nodes.len() - 1).sum();
    let mut out = Vec::with_capacity(middle.len() + 256);
    write_varint(&mut out, (count + added) as i32);
    out.push(0);
    let top_count = children.len() + parsed.iter().map(|(_, top)| top.len()).sum::<usize>();
    write_varint(&mut out, top_count as i32);
    for child in children {
        write_varint(&mut out, child as i32);
    }
    let mut offset = count;
    for (nodes, top) in &parsed {
        for child in top {
            // The extra tree's own root (local index 0) is dropped, so local index i sits at
            // offset + i - 1 in the merged packet.
            write_varint(&mut out, (offset + child - 1) as i32);
        }
        offset += nodes.len() - 1;
    }
    out.extend_from_slice(middle);
    let mut offset = count;
    for (nodes, _) in &parsed {
        // The extra tree's own root is dropped; its children became the root's children above.
        for node in nodes.iter().skip(1) {
            out.push(node.flags);
            write_varint(&mut out, node.children.len() as i32);
            for child in &node.children {
                write_varint(&mut out, (offset + child - 1) as i32);
            }
            out.extend_from_slice(&node.stub);
        }
        offset += nodes.len() - 1;
    }
    out.push(0);
    Some(out)
}

/// Parses one of this server's own generated command trees: a root node, then only literal nodes
/// and argument nodes whose parser carries no properties and no custom suggestions.
fn parse(blob: &[u8]) -> Option<(Vec<Node>, Vec<usize>)> {
    let mut reader = Reader::new(blob);
    let count = usize::try_from(reader.varint().ok()?).ok()?;
    if count == 0 {
        return None;
    }
    let mut nodes = Vec::with_capacity(count);
    for _ in 0..count {
        let flags = reader.u8().ok()?;
        let children = ids(&mut reader)?;
        if flags & 8 != 0 {
            let redirect = usize::try_from(reader.varint().ok()?).ok()?;
            if redirect >= count {
                return None;
            }
        }
        let mut stub = Vec::new();
        match flags & 3 {
            0 => {}
            1 => {
                let name = reader.utf(MAX_NAME).ok()?;
                write_utf(&mut stub, &name, MAX_NAME).ok()?;
            }
            2 => {
                if flags & 16 != 0 {
                    return None;
                }
                let name = reader.utf(MAX_NAME).ok()?;
                let parser = reader.varint().ok()?;
                write_utf(&mut stub, &name, MAX_NAME).ok()?;
                write_varint(&mut stub, parser);
            }
            _ => return None,
        }
        nodes.push(Node { flags, children, stub });
    }
    if reader.remaining() != 1 || reader.varint().ok()? != 0 {
        return None;
    }
    let top = nodes[0].children.clone();
    Some((nodes, top))
}

fn ids(reader: &mut Reader) -> Option<Vec<usize>> {
    let count = usize::try_from(reader.varint().ok()?).ok()?;
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        let id = usize::try_from(reader.varint().ok()?).ok()?;
        ids.push(id);
    }
    Some(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_trees_parse() {
        for blob in [AUTH_COMMAND_TREE, SKIN_COMMAND_TREE] {
            let (nodes, top) = parse(blob).expect("the generated custom trees are parseable");
            assert_eq!(top.len(), (nodes.len() - 1) / 2);
            assert!(top.iter().all(|id| *id < nodes.len()));
            for node in &nodes {
                assert!(node.children.iter().all(|id| *id < nodes.len()));
            }
        }
    }

    fn entry_count(blob: &[u8]) -> usize {
        usize::try_from(Reader::new(blob).varint().unwrap()).unwrap()
    }

    #[test]
    fn appending_keeps_the_vanilla_nodes() {
        let base = [7, 0, 2, 1, 2, 0, 0x41, 0];
        let merged = extended(&base, vec![AUTH_COMMAND_TREE]).expect("the merge succeeds");
        let mut reader = Reader::new(&merged);
        let count = reader.varint().unwrap();
        assert_eq!(count as usize, 7 + entry_count(AUTH_COMMAND_TREE) - 1);
        assert_eq!(reader.u8().unwrap(), 0);
        let children = ids(&mut reader).unwrap();
        assert!(children.starts_with(&[1, 2]));
        assert_eq!(merged.last(), Some(&0));
        // the vanilla node bytes are copied verbatim after the root
        let middle = &base[5..base.len() - 1];
        assert!(merged.windows(middle.len()).any(|window| window == middle));
    }

    #[test]
    fn appending_both_trees_uses_different_ids() {
        let base = [4, 0, 1, 1, 0, 0x41, 0];
        let merged = extended(&base, vec![AUTH_COMMAND_TREE, SKIN_COMMAND_TREE]).expect("the merge succeeds");
        let mut reader = Reader::new(&merged);
        let count = usize::try_from(reader.varint().unwrap()).unwrap();
        let total = 4 + entry_count(AUTH_COMMAND_TREE) - 1 + entry_count(SKIN_COMMAND_TREE) - 1;
        assert_eq!(count, total);
        let children = ids(&mut reader).unwrap();
        assert!(children.iter().all(|id| *id < count));
    }
}
