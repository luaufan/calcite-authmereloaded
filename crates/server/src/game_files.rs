use std::path::Path;
use std::time::Duration;

use calcite_gamefiles::VERSION;

use crate::config::Files;
use crate::log::{self, MAIN_THREAD};
use crate::services::http;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

pub fn load(files: &Files) -> Result<(), String> {
    let jar = calcite_gamefiles::game_jar(Path::new(""));
    let (file, bytes) = match calcite_gamefiles::cached(&jar) {
        Some(cached) => cached,
        None => {
            log::info_from(MAIN_THREAD, &files.game_download.replace("{version}", VERSION));
            calcite_gamefiles::download(&http::agent(CONNECT_TIMEOUT, DOWNLOAD_TIMEOUT), &jar)?
        }
    };
    calcite_data::install_game_files(calcite_gamefiles::read(file, bytes)?);
    Ok(())
}
