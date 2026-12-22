use std::ops::Deref;

use calcite_java::{JavaHash, grown_capacity, hash_map_order_in, new_set_capacity};

#[derive(Clone, Debug, PartialEq)]
pub struct TagSet {
    names: Vec<String>,
    summary: u64,
    capacity: usize,
}

impl Default for TagSet {
    fn default() -> TagSet {
        TagSet { names: Vec::new(), summary: 0, capacity: new_set_capacity() }
    }
}

fn bit(tag: &str) -> u64 {
    let bytes = tag.as_bytes();
    let first = bytes.first().map_or(0, |&byte| u64::from(byte));
    let last = bytes.last().map_or(0, |&byte| u64::from(byte));
    1 << ((bytes.len() as u64).wrapping_mul(31).wrapping_add(first * 7).wrapping_add(last) & 63)
}

fn summary_of(names: &[String]) -> u64 {
    names.iter().fold(0, |summary, name| summary | bit(name))
}

impl TagSet {
    pub fn copied(from: &TagSet) -> TagSet {
        let mut tags = TagSet::default();
        for name in from.java_order() {
            tags.push(name.clone());
        }
        tags
    }

    pub fn replace(&mut self, names: Vec<String>) {
        self.summary = summary_of(&names);
        self.capacity = grown_capacity(self.capacity, names.len());
        self.names = names;
    }

    pub fn java_order(&self) -> impl Iterator<Item = &String> {
        let hashes: Vec<i32> = self.names.iter().map(JavaHash::java_hash).collect();
        hash_map_order_in(&hashes, self.capacity).into_iter().map(|index| &self.names[index])
    }

    pub fn contains(&self, tag: &str) -> bool {
        self.summary & bit(tag) != 0 && self.names.iter().any(|name| name == tag)
    }

    pub fn push(&mut self, tag: String) {
        self.summary |= bit(&tag);
        self.names.push(tag);
        self.capacity = grown_capacity(self.capacity, self.names.len());
    }

    pub fn remove(&mut self, tag: &str) -> bool {
        if self.summary & bit(tag) == 0 {
            return false;
        }
        let before = self.names.len();
        self.names.retain(|name| name != tag);
        if self.names.len() == before {
            return false;
        }
        self.summary = summary_of(&self.names);
        true
    }
}

impl Deref for TagSet {
    type Target = [String];

    fn deref(&self) -> &[String] {
        &self.names
    }
}
