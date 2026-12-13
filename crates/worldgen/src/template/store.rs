use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, RwLock};

use super::{Template, TemplateId, decode_file};
use crate::names::{intern, name};

pub type Loader = Box<dyn Fn(&str) -> Arc<Template> + Send + Sync>;

static LOADER: RwLock<Option<Loader>> = RwLock::new(None);
static CACHE: LazyLock<RwLock<HashMap<TemplateId, Arc<Template>>>> = LazyLock::new(RwLock::default);
static GENERATION: AtomicU64 = AtomicU64::new(0);

pub fn install_loader(loader: Loader) {
    *LOADER.write().expect("no thread panics while it installs the template loader") = Some(loader);
    forget_all();
}

pub fn template_id(name: &str) -> TemplateId {
    intern(name)
}

pub fn template_name(id: TemplateId) -> &'static str {
    name(id)
}

fn load(name: &str) -> Arc<Template> {
    match &*LOADER.read().expect("no thread panics while it installs the template loader") {
        Some(loader) => loader(name),
        None => Arc::new(vanilla(name)),
    }
}

fn vanilla(name: &str) -> Template {
    calcite_data::vanilla_structure(name)
        .and_then(Result::ok)
        .and_then(|bytes| decode_file(&bytes).ok())
        .map(|decoded| Template::new(decoded.size, decoded.palettes, decoded.entities))
        .unwrap_or_default()
}

pub fn template(id: TemplateId) -> Arc<Template> {
    if let Some(found) = CACHE.read().expect("no thread panics while it holds the templates").get(&id) {
        return Arc::clone(found);
    }
    let generation = GENERATION.load(Ordering::Acquire);
    let loaded = load(name(id));
    let mut cache = CACHE.write().expect("no thread panics while it holds the templates");
    if let Some(found) = cache.get(&id) {
        return Arc::clone(found);
    }
    if GENERATION.load(Ordering::Acquire) == generation {
        cache.insert(id, Arc::clone(&loaded));
    }
    loaded
}

pub fn forget(name: &str) {
    GENERATION.fetch_add(1, Ordering::AcqRel);
    if let Some(id) = crate::names::find(name) {
        CACHE.write().expect("no thread panics while it holds the templates").remove(&id);
    }
}

pub fn forget_all() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
    CACHE.write().expect("no thread panics while it holds the templates").clear();
}
