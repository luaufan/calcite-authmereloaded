use calcite_items::{ItemStack, Value};
use calcite_nbt::{Compound, Tag};

use super::int_or;

const WRITTEN_BOOK_CONTENT: &str = "minecraft:written_book_content";
const WRITABLE_BOOK_CONTENT: &str = "minecraft:writable_book_content";
const WRITTEN_PAGES: usize = 3;
const WRITTEN_RESOLVED: usize = 4;
const WRITABLE_PAGES: usize = 0;
const PAGE_KEY: &str = "Page";
const BOOK_KEY: &str = "Book";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lectern {
    pub book: Option<ItemStack>,
    pub page: i32,
    pub page_count: i32,
}

fn pages(stack: &ItemStack, component: &str, field: usize) -> Option<i32> {
    match stack.component(component)? {
        Value::Record(fields) => match fields.get(field)? {
            Value::List(pages) => Some(pages.len() as i32),
            _ => None,
        },
        _ => None,
    }
}

pub fn page_count(book: Option<&ItemStack>) -> i32 {
    let Some(book) = book else {
        return 0;
    };
    pages(book, WRITTEN_BOOK_CONTENT, WRITTEN_PAGES)
        .or_else(|| pages(book, WRITABLE_BOOK_CONTENT, WRITABLE_PAGES))
        .unwrap_or(0)
}

pub fn has_book(book: Option<&ItemStack>) -> bool {
    book.is_some_and(|book| book.component(WRITTEN_BOOK_CONTENT).is_some() || book.component(WRITABLE_BOOK_CONTENT).is_some())
}

pub fn resolve_book(book: &mut ItemStack) {
    let Some(Value::Record(fields)) = book.component(WRITTEN_BOOK_CONTENT) else {
        return;
    };
    if matches!(fields.get(WRITTEN_RESOLVED), Some(Value::Bool(true))) {
        return;
    }
    let mut fields = fields.clone();
    fields[WRITTEN_RESOLVED] = Value::Bool(true);
    book.set_component(WRITTEN_BOOK_CONTENT, Value::Record(fields));
}

pub fn unresolved_written(book: &ItemStack) -> bool {
    matches!(book.component(WRITTEN_BOOK_CONTENT), Some(Value::Record(fields)) if !matches!(fields.get(WRITTEN_RESOLVED), Some(Value::Bool(true))))
}

pub fn clamp_page(page: i32, page_count: i32) -> i32 {
    page.clamp(0, (page_count - 1).max(0))
}

impl Lectern {
    pub fn load(tag: &Compound) -> Lectern {
        let book = tag.get(BOOK_KEY).and_then(ItemStack::decode).filter(|book| !book.is_empty());
        let page_count = page_count(book.as_ref());
        Lectern {
            page: clamp_page(int_or(tag, PAGE_KEY, 0), page_count),
            book,
            page_count,
        }
    }

    pub fn save(&self, tag: &mut Compound) {
        if let Some(book) = &self.book {
            tag.insert(BOOK_KEY.to_owned(), book.encode());
            tag.insert(PAGE_KEY.to_owned(), Tag::Int(self.page));
        }
    }

    pub fn redstone_signal(&self) -> i32 {
        let progress = if self.page_count > 1 { self.page as f32 / (self.page_count as f32 - 1.0) } else { 1.0 };
        (progress * 14.0).floor() as i32 + i32::from(has_book(self.book.as_ref()))
    }
}
