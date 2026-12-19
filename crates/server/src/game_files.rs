use std::path::Path;
use std::time::Duration;

use calcite_gamefiles::VERSION;

use crate::config::Files;
use crate::log::{self, MAIN_THREAD};
use crate::services::http;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

pub fn load(files: &Files, client_jar: Option<&Path>) -> Result<(), String> {
    let (file, bytes) = match client_jar {
        Some(client_jar) => calcite_gamefiles::client_jar(client_jar)?,
        None => server_jar(files)?,
    };
    calcite_data::install_game_files(calcite_gamefiles::read(file, bytes)?);
    Ok(())
}

fn server_jar(files: &Files) -> Result<(std::fs::File, Vec<u8>), String> {
    let jar = calcite_gamefiles::game_jar(Path::new(""));
    match calcite_gamefiles::cached(&jar) {
        Some(cached) => Ok(cached),
        None => {
            log::info_from(MAIN_THREAD, &files.game_download.replace("{version}", VERSION));
            calcite_gamefiles::download(&http::agent(CONNECT_TIMEOUT, DOWNLOAD_TIMEOUT), &jar)
        }
    }
}
