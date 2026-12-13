use std::cmp::Ordering;
use std::collections::VecDeque;

#[derive(Clone, Debug)]
pub struct PriorityQueue<T> {
    items: Vec<T>,
    order: fn(&T, &T) -> Ordering,
}

impl<T: Clone + PartialEq> PriorityQueue<T> {
    pub fn new(order: fn(&T, &T) -> Ordering) -> Self {
        PriorityQueue { items: Vec::new(), order }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn peek(&self) -> Option<&T> {
        self.items.first()
    }

    pub fn as_slice(&self) -> &[T] {
        &self.items
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn shrink_spare(&mut self, kept: usize) {
        let capacity = self.items.capacity();
        if capacity > kept && self.items.len() * 4 < capacity {
            self.items.shrink_to(self.items.len() * 2);
        }
    }

    pub fn add(&mut self, item: T) {
        self.items.push(item.clone());
        let last = self.items.len() - 1;
        self.rise(last, item);
    }

    pub fn poll(&mut self) -> Option<T> {
        let tail = self.items.pop()?;
        if self.items.is_empty() {
            return Some(tail);
        }
        let head = std::mem::replace(&mut self.items[0], tail.clone());
        self.sink(0, tail);
        Some(head)
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        let mut cursor = 0;
        let mut skipped = VecDeque::new();
        while cursor < self.items.len() {
            let index = cursor;
            cursor += 1;
            if keep(&self.items[index]) {
                continue;
            }
            match self.remove_at(index) {
                Some(moved) => skipped.push_back(moved),
                None => cursor -= 1,
            }
        }
        while let Some(item) = skipped.pop_front() {
            if !keep(&item)
                && let Some(index) = self.items.iter().position(|other| *other == item)
            {
                self.remove_at(index);
            }
        }
    }

    fn remove_at(&mut self, index: usize) -> Option<T> {
        let tail = self.items.pop()?;
        if index == self.items.len() {
            return None;
        }
        self.items[index] = tail.clone();
        if self.sink(index, tail.clone()) != index {
            return None;
        }
        (self.rise(index, tail.clone()) != index).then_some(tail)
    }

    fn rise(&mut self, mut index: usize, item: T) -> usize {
        while index > 0 {
            let parent = (index - 1) / 2;
            if (self.order)(&item, &self.items[parent]) != Ordering::Less {
                break;
            }
            self.items.swap(index, parent);
            index = parent;
        }
        index
    }

    fn sink(&mut self, mut index: usize, item: T) -> usize {
        let len = self.items.len();
        while index < len / 2 {
            let left = index * 2 + 1;
            let right = left + 1;
            let child = if right < len && (self.order)(&self.items[left], &self.items[right]) == Ordering::Greater { right } else { left };
            if (self.order)(&item, &self.items[child]) != Ordering::Greater {
                break;
            }
            self.items.swap(index, child);
            index = child;
        }
        index
    }
}
