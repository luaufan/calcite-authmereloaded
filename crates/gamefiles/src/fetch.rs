use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};
use sha2::Sha256;
use ureq::Agent;

use crate::zip::ZipArchive;
use crate::{GAME_CRC32, GAME_SHA256, SERVER_SHA1, SERVER_URL, VERSION};

const VERSIONS: &str = "versions";
const PARTIAL: &str = "part";
const DOWNLOAD_LIMIT: u64 = 256 * 1024 * 1024;
const CLIENT_VERSION: &str = "version.json";
const VERSION_ID: &str = "id";

pub fn game_jar(root: &Path) -> PathBuf {
    root.join(VERSIONS).join(VERSION).join(format!("server-{VERSION}.jar"))
}

pub fn cached(jar: &Path) -> Option<(File, Vec<u8>)> {
    let mut file = File::open(jar).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    (crc32fast::hash(&bytes) == GAME_CRC32).then_some((file, bytes))
}

pub fn client_jar(jar: &Path) -> Result<(File, Vec<u8>), String> {
    let failed = |error: String| format!("{}: {error}", jar.display());
    let mut file = File::open(jar).map_err(|error| failed(error.to_string()))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|error| failed(error.to_string()))?;
    let archive = ZipArchive::from_bytes(bytes).map_err(failed)?;
    let entry = archive.entry(CLIENT_VERSION).ok_or_else(|| failed(format!("no {CLIENT_VERSION}")))?;
    let version: serde_json::Value = serde_json::from_slice(&archive.read(entry).map_err(failed)?).map_err(|error| failed(error.to_string()))?;
    let id = version.get(VERSION_ID).and_then(serde_json::Value::as_str).unwrap_or_default();
    if id != VERSION {
        return Err(failed(format!("Minecraft {id}, expected {VERSION}")));
    }
    Ok((file, archive.into_bytes()))
}

pub fn download(agent: &Agent, jar: &Path) -> Result<(File, Vec<u8>), String> {
    let mut response = agent.get(SERVER_URL).call().map_err(|error| format!("{SERVER_URL}: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("{SERVER_URL} answered {status}"));
    }
    let server = response.body_mut().with_config().limit(DOWNLOAD_LIMIT).read_to_vec().map_err(|error| format!("{SERVER_URL}: {error}"))?;
    let sha1 = hex(&Sha1::digest(&server));
    if sha1 != SERVER_SHA1 {
        return Err(format!("{SERVER_URL} has sha1 {sha1}, expected {SERVER_SHA1}"));
    }
    let bundle = ZipArchive::from_bytes(server)?;
    let name = format!("META-INF/versions/{VERSION}/server-{VERSION}.jar");
    let entry = bundle.entry(&name).ok_or_else(|| format!("{SERVER_URL} has no {name}"))?;
    let game = bundle.read(entry)?;
    let sha256 = hex(&Sha256::digest(&game));
    if sha256 != GAME_SHA256 {
        return Err(format!("{name} has sha256 {sha256}, expected {GAME_SHA256}"));
    }
    let file = save(jar, &game).map_err(|error| format!("{}: {error}", jar.display()))?;
    Ok((file, game))
}

fn save(jar: &Path, game: &[u8]) -> std::io::Result<File> {
    if let Some(parent) = jar.parent() {
        fs::create_dir_all(parent)?;
    }
    let partial = jar.with_extension(PARTIAL);
    fs::write(&partial, game)?;
    fs::rename(&partial, jar)?;
    File::open(jar)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
