use calcite_data::{PackFile, vanilla_pack_files};

use crate::source::{File, KnownPack, Source};

pub struct VanillaSource {
    pub version: String,
}

fn core(version: &str) -> KnownPack {
    KnownPack { namespace: "minecraft".to_owned(), id: "core".to_owned(), version: version.to_owned() }
}

impl Source for VanillaSource {
    fn files(&self, folder: &str) -> Vec<File> {
        let prefix = format!("{folder}/");
        let mut files: Vec<&PackFile> = vanilla_pack_files().iter().filter(|file| file.path.starts_with(&prefix)).collect();
        files.sort_by(|left, right| (left.path, left.namespace).cmp(&(right.path, right.namespace)));
        files
            .into_iter()
            .map(|file| File {
                id: format!("{}:{}", file.namespace, &file.path[prefix.len()..]),
                pack: "vanilla".to_owned(),
                known: Some(core(&self.version)),
                text: file.text().map_err(|error| error.to_string()),
            })
            .collect()
    }

    fn tag_exists(&self, registry: &str, tag: &str) -> bool {
        let Some((namespace, path)) = tag.split_once(':') else {
            return false;
        };
        let folder = registry.strip_prefix("minecraft:").unwrap_or(registry);
        let wanted = format!("tags/{folder}/{path}.json");
        vanilla_pack_files().binary_search_by(|file| (file.namespace, file.path).cmp(&(namespace, wanted.as_str()))).is_ok()
    }
}
