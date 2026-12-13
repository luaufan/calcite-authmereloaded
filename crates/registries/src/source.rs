#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KnownPack {
    pub namespace: String,
    pub id: String,
    pub version: String,
}

pub struct File {
    pub id: String,
    pub pack: String,
    pub known: Option<KnownPack>,
    pub text: Result<String, String>,
}

pub trait Source {
    fn files(&self, folder: &str) -> Vec<File>;
    fn tag_exists(&self, registry: &str, tag: &str) -> bool;
    fn tag_elements(&self, _registry: &str) -> Vec<String> {
        Vec::new()
    }
    fn tag_values(&self, _registry: &str, _tag: &str) -> Vec<String> {
        Vec::new()
    }
    fn log_error(&self, _message: &str) {}
}

pub fn registry_folder(registry: &str) -> &str {
    registry.strip_prefix("minecraft:").unwrap_or(registry)
}
