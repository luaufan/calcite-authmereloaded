use std::io;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug)]
pub struct Stored {
    pub offset: u64,
    pub length: u32,
    pub deflated: bool,
}

pub trait GameJar: Send + Sync {
    fn read(&self, stored: Stored) -> io::Result<Vec<u8>>;
}

#[derive(Debug)]
pub struct PackFile {
    pub namespace: &'static str,
    pub path: &'static str,
    pub stored: Stored,
}

impl PackFile {
    pub fn bytes(&self) -> io::Result<Vec<u8>> {
        game_files().jar.read(self.stored)
    }

    pub fn text(&self) -> io::Result<String> {
        self.bytes().map(|bytes| String::from_utf8(bytes).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()))
    }
}

pub struct FeaturePack {
    pub name: &'static str,
    pub metadata: &'static str,
    pub files: Vec<PackFile>,
}

pub struct GameFiles {
    pub vanilla: Vec<PackFile>,
    pub features: Vec<FeaturePack>,
    pub structures: Vec<(&'static str, Stored)>,
    pub translations: Vec<(&'static str, &'static str)>,
    pub jar: Box<dyn GameJar>,
}

static GAME_FILES: OnceLock<GameFiles> = OnceLock::new();

pub fn install_game_files(files: GameFiles) {
    let _ = GAME_FILES.set(files);
}

pub(crate) fn game_files() -> &'static GameFiles {
    GAME_FILES.get().expect("the vanilla game files are installed before anything reads them")
}

pub fn vanilla_pack_files() -> &'static [PackFile] {
    &game_files().vanilla
}

pub fn feature_packs() -> &'static [FeaturePack] {
    &game_files().features
}

pub fn vanilla_structure(id: &str) -> Option<io::Result<Vec<u8>>> {
    let files = game_files();
    let index = files.structures.binary_search_by(|(known, _)| (*known).cmp(id)).ok()?;
    Some(files.jar.read(files.structures[index].1))
}

pub fn vanilla_structure_names() -> impl Iterator<Item = &'static str> {
    game_files().structures.iter().map(|(id, _)| *id)
}
