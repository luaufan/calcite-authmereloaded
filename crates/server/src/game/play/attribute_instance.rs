use std::cell::Cell;

use calcite_data::AttributeDefinition;
use calcite_java::{JavaHash, OpenHashMap, identifier_hash};

const ADD_VALUE: u8 = 0;
const ADD_MULTIPLIED_BASE: u8 = 1;
const ADD_MULTIPLIED_TOTAL: u8 = 2;
const OPERATIONS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ModifierKey(String);

impl JavaHash for ModifierKey {
    fn java_hash(&self) -> i32 {
        identifier_hash(&self.0)
    }
}

pub(super) struct Modifier {
    pub(super) id: String,
    pub(super) amount: f64,
    pub(super) operation: u8,
    pub(super) permanent: bool,
}

#[repr(C)]
pub(super) struct Instance {
    valued: Cell<Option<(u64, f64)>>,
    pub(super) base: f64,
    pub(super) syncable: bool,
    pub(super) to_sync: bool,
    pub(super) to_update: bool,
    pub(super) modifiers: Vec<Modifier>,
    by_operation: [OpenHashMap<ModifierKey, f64>; OPERATIONS],
}

impl Instance {
    pub(super) fn new(base: f64, syncable: bool) -> Instance {
        Instance {
            base,
            modifiers: Vec::new(),
            syncable,
            to_sync: syncable,
            to_update: true,
            by_operation: std::array::from_fn(|_| OpenHashMap::default()),
            valued: Cell::new(None),
        }
    }

    pub(super) fn dirty(&mut self) {
        self.to_sync |= self.syncable;
        self.to_update = true;
    }

    pub(super) fn is_settled(&self) -> bool {
        !self.to_sync && !self.to_update
    }

    pub(super) fn has_modifier(&self, id: &str) -> bool {
        self.modifiers.iter().any(|modifier| modifier.id == id)
    }

    pub(super) fn put(&mut self, modifier: Modifier) {
        self.valued.set(None);
        if let Some(operation) = self.by_operation.get_mut(usize::from(modifier.operation)) {
            operation.insert(ModifierKey(modifier.id.clone()), modifier.amount);
        }
        match self.modifiers.iter_mut().find(|old| old.id == modifier.id) {
            Some(old) => *old = modifier,
            None => self.modifiers.push(modifier),
        }
    }

    pub(super) fn add_or_update(&mut self, id: &str, amount: f64, operation: u8) {
        let unchanged = self.modifiers.iter().any(|old| {
            old.id == id && old.amount.to_bits() == amount.to_bits() && old.operation == operation
        });
        if !unchanged {
            self.put(Modifier {
                id: id.to_owned(),
                amount,
                operation,
                permanent: false,
            });
            self.dirty();
        }
    }

    pub(super) fn remove(&mut self, id: &str) -> bool {
        let Some(index) = self.modifiers.iter().position(|modifier| modifier.id == id) else {
            return false;
        };
        let removed = self.modifiers.remove(index);
        self.valued.set(None);
        if let Some(operation) = self.by_operation.get_mut(usize::from(removed.operation)) {
            operation.remove(&ModifierKey(removed.id));
        }
        self.dirty();
        true
    }

    #[inline]
    pub(super) fn value(&self, definition: &AttributeDefinition) -> f64 {
        if let Some((base, value)) = self.valued.get()
            && base == self.base.to_bits()
        {
            return value;
        }
        let value = self.computed(definition);
        self.valued.set(Some((self.base.to_bits(), value)));
        value
    }

    fn computed(&self, definition: &AttributeDefinition) -> f64 {
        let amounts = |operation: u8| self.by_operation[usize::from(operation)].values().copied();
        let mut base = self.base;
        for amount in amounts(ADD_VALUE) {
            base += amount;
        }
        let mut result = base;
        for amount in amounts(ADD_MULTIPLIED_BASE) {
            result += base * amount;
        }
        for amount in amounts(ADD_MULTIPLIED_TOTAL) {
            result *= 1.0 + amount;
        }
        definition.sanitize(result)
    }
}

const ABSENT: u8 = u8::MAX;

pub(super) struct Instances {
    present: u64,
    index: Vec<u8>,
    list: Vec<Instance>,
}

impl Instances {
    pub(super) fn new(count: usize) -> Instances {
        assert!(count <= 64, "an entity has at most 64 attribute kinds");
        Instances { present: 0, index: vec![ABSENT; count], list: Vec::new() }
    }

    #[inline]
    pub(super) fn get(&self, id: usize) -> Option<&Instance> {
        if self.present & (1u64 << id) == 0 {
            return None;
        }
        Some(&self.list[usize::from(self.index[id])])
    }

    #[inline]
    pub(super) fn get_mut(&mut self, id: usize) -> Option<&mut Instance> {
        if self.present & (1u64 << id) == 0 {
            return None;
        }
        Some(&mut self.list[usize::from(self.index[id])])
    }

    pub(super) fn get_or_insert_with(&mut self, id: usize, make: impl FnOnce() -> Instance) -> &mut Instance {
        if self.present & (1u64 << id) == 0 {
            self.index[id] = u8::try_from(self.list.len()).expect("an entity has fewer than 255 attributes");
            self.present |= 1u64 << id;
            self.list.push(make());
        }
        &mut self.list[usize::from(self.index[id])]
    }

    pub(super) fn present(&self) -> impl Iterator<Item = (usize, &Instance)> {
        self.index.iter().enumerate().filter(|(_, at)| **at != ABSENT).map(|(id, &at)| (id, &self.list[usize::from(at)]))
    }
}
