use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use tokio::sync::oneshot;

use crate::crash_report::CrashReports;
use crate::game::{Game, Packs, Shared, Startup, StartupPacks, Stop};
use crate::log;
use crate::messages::Event;
use crate::wake::Wake;

const SERVER_THREAD: &str = "Server thread";
const SERVER_THREAD_STACK: usize = 16 * 1024 * 1024;
const CRASHED: i32 = 1;

pub type StartMessage = (Receiver<Event>, Wake, Arc<AtomicUsize>, Startup, Packs);

pub struct ServerThread {
    pub handle: JoinHandle<Stop>,
    pub resources: Receiver<Result<StartupPacks, String>>,
    pub start: Sender<StartMessage>,
    pub ready: Receiver<Result<(), String>>,
    pub announce: Sender<()>,
    pub finished: oneshot::Receiver<()>,
}

pub fn spawn(
    startup_packs: StartupPacks,
    (function_permission_level, load_failed): (u8, &'static str),
    reports: CrashReports,
    init: impl FnOnce(&mut Game) + Send + 'static,
) -> io::Result<ServerThread> {
    let (finished, game_finished) = oneshot::channel::<()>();
    let (resources_sent, resources_loaded) = mpsc::channel();
    let (start, start_received) = mpsc::channel::<StartMessage>();
    let (ready, loaded) = mpsc::channel::<Result<(), String>>();
    let (announce, announced) = mpsc::channel::<()>();
    let handle = thread::Builder::new().name(SERVER_THREAD.to_owned()).stack_size(SERVER_THREAD_STACK).spawn(move || {
        let _finished = finished;
        let resources = match crate::game::load_startup_resources(&startup_packs.packs, &startup_packs.world, function_permission_level) {
            Ok(resources) => {
                let _ = resources_sent.send(Ok(startup_packs));
                resources
            }
            Err(errors) => {
                let _ = resources_sent.send(Err(crate::game::failure_with(load_failed, &errors)));
                return Stop::Clean;
            }
        };
        let Ok((received, wake, game_open, startup, packs)) = start_received.recv() else {
            return Stop::Clean;
        };
        let mut game = match Game::new(received, wake, game_open, Shared::new(startup), (packs, resources)) {
            Ok(game) => game,
            Err(error) => {
                let _ = ready.send(Err(error));
                return Stop::Clean;
            }
        };
        init(&mut game);
        let _ = ready.send(Ok(()));
        let _ = announced.recv();
        match catch_unwind(AssertUnwindSafe(|| game.run(&reports))) {
            Ok(stop) => stop,
            Err(_) => {
                log::error("The server thread crashed");
                process::exit(CRASHED);
            }
        }
    })?;
    Ok(ServerThread { handle, resources: resources_loaded, start, ready: loaded, announce, finished: game_finished })
}
