use std::any::Any;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use crate::crash_report::Crash;
use crate::log;
use crate::performance::{self, Area, Performance};
use crate::wake::Wake;

use super::chunk_map::{ChunkPos, Step};
use super::light::{LightBlocks, LightEdits};
use super::loader::{Finished, Read, Source, finish};
use calcite_lighting::ChunkSkyLightSources;
use calcite_structures::StructureStart;
use calcite_worldgen::chunk::PoiChange;

use super::proto::{Draft, Proto};

const JAVA_THREAD_ID: u32 = 0;
const JAVA_PRIORITY: u32 = 5;
const JAVA_GROUP: &str = "main";
const IDLE_EXIT: Duration = Duration::from_secs(10);

pub type Job = Box<dyn FnOnce() -> Generated + Send>;

pub enum Returned {
    Draft(Box<Draft>),
    Settled(Box<Proto>, LightEdits, Box<ChunkSkyLightSources>, LightBlocks),
}

pub enum Output {
    Starts(Vec<StructureStart>),
    Chunks(Vec<(ChunkPos, Returned)>),
    Decorated(Vec<(ChunkPos, Returned)>, usize, Vec<PoiChange>),
    Proto(Box<Proto>, Box<ChunkSkyLightSources>, LightBlocks),
    Abandoned(Vec<(ChunkPos, Returned)>, Option<Box<dyn Any + Send>>),
}

impl Output {
    fn take_crash(&mut self) -> Option<Box<dyn Any + Send>> {
        match self {
            Output::Abandoned(_, crash) => crash.take(),
            _ => None,
        }
    }
}

pub struct Generated {
    pub level: usize,
    pub step: Step,
    pub output: Output,
}

pub enum Work {
    Parse(Read),
    Generate(u8, Job),
}

impl Work {
    fn area(&self) -> Area {
        match self {
            Work::Parse(_) => Area::SavedWorld,
            Work::Generate(_, _) => Area::NewTerrain,
        }
    }
}

const GEN_BUCKETS: usize = 12;

#[derive(Default)]
struct Queues {
    running: [usize; 2],
    waiting_parse: VecDeque<Work>,
    waiting_gen: [VecDeque<Work>; GEN_BUCKETS],
    live: usize,
}

impl Queues {
    fn push_waiting(&mut self, work: Work) {
        match work {
            Work::Parse(_) => self.waiting_parse.push_back(work),
            Work::Generate(priority, _) => {
                let bucket = usize::from(priority).min(GEN_BUCKETS - 1);
                self.waiting_gen[bucket].push_back(work);
            }
        }
    }

    fn pop_waiting(&mut self, area: Area) -> Option<Work> {
        match area {
            Area::SavedWorld => self.waiting_parse.pop_front(),
            Area::NewTerrain => {
                for bucket in self.waiting_gen.iter_mut().rev() {
                    if let Some(work) = bucket.pop_front() {
                        return Some(work);
                    }
                }
                None
            }
            _ => None,
        }
    }
}

fn slot(area: Area) -> usize {
    usize::from(area == Area::NewTerrain)
}

#[derive(Clone)]
pub struct Dispatch(Arc<Dispatcher>);

struct Dispatcher {
    work: Sender<Work>,
    queues: Mutex<Queues>,
    threads: usize,
    performance: Arc<Performance>,
    crew: Crew,
}

struct Crew {
    waiting: Mutex<Receiver<Work>>,
    finished: Sender<Sent>,
    dimensions: Vec<Source>,
    seed: i64,
    wake: Wake,
    hired: AtomicUsize,
}

impl Dispatch {
    pub fn send(&self, work: Work) {
        let dispatcher = &self.0;
        let area = work.area();
        let mut queues = dispatcher.queues();
        if queues.running[slot(area)] < dispatcher.limit(area) {
            queues.running[slot(area)] += 1;
            let _ = dispatcher.work.send(work);
            self.staff(&mut queues);
        } else {
            queues.push_waiting(work);
        }
    }

    fn finished(&self, area: Area) {
        let dispatcher = &self.0;
        let mut queues = dispatcher.queues();
        queues.running[slot(area)] -= 1;
        while queues.running[slot(area)] < dispatcher.limit(area) {
            let Some(next) = queues.pop_waiting(area) else {
                break;
            };
            queues.running[slot(area)] += 1;
            let _ = dispatcher.work.send(next);
        }
        self.staff(&mut queues);
    }

    fn staff(&self, queues: &mut Queues) {
        let wanted = queues.running.iter().sum::<usize>().min(self.0.threads);
        while queues.live < wanted {
            if let Err(error) = self.hire() {
                log::error(&format!("Couldn't start a chunk worker thread: {error}"));
                return;
            }
            queues.live += 1;
        }
    }

    fn hire(&self) -> std::io::Result<()> {
        let index = self.0.crew.hired.fetch_add(1, Ordering::Relaxed);
        let dispatch = self.clone();
        thread::Builder::new().name(format!("Worker-Main-{index}")).spawn(move || work_loop(&dispatch)).map(drop)
    }

    fn next_work(&self) -> Option<Work> {
        let waiting = self.0.crew.waiting.lock().expect("a worker thread panicked");
        if let Ok(work) = waiting.recv_timeout(IDLE_EXIT) {
            return Some(work);
        }
        let mut queues = self.0.queues();
        if let Ok(work) = waiting.try_recv() {
            return Some(work);
        }
        queues.live -= 1;
        None
    }
}

impl Dispatcher {
    fn queues(&self) -> MutexGuard<'_, Queues> {
        self.queues.lock().expect("no thread panics while it hands out chunk work")
    }

    fn limit(&self, area: Area) -> usize {
        performance::limit(self.threads, self.performance.share(area)).min(self.threads)
    }
}

pub enum Background {
    Loaded(Finished),
    Generated(Generated),
}

impl Background {
    pub fn level(&self) -> usize {
        match self {
            Background::Loaded(finished) => finished.level,
            Background::Generated(generated) => generated.level,
        }
    }
}

pub struct Relayed(pub Box<dyn Any + Send>);

enum Sent {
    Done(Background),
    Crashed(Box<dyn Any + Send>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Crashes {
    Surface,
    Hold,
}

pub struct Results {
    receiver: Mutex<Receiver<Sent>>,
    stash: Mutex<VecDeque<Background>>,
    delayed: Mutex<Option<Box<dyn Any + Send>>>,
}

impl Results {
    fn receiver(&self) -> MutexGuard<'_, Receiver<Sent>> {
        self.receiver.lock().expect("no thread panics while it waits for chunk results")
    }

    fn stash(&self) -> MutexGuard<'_, VecDeque<Background>> {
        self.stash.lock().expect("no thread panics while it keeps chunk results")
    }

    fn delayed(&self) -> MutexGuard<'_, Option<Box<dyn Any + Send>>> {
        self.delayed.lock().expect("no thread panics while it keeps a worker's crash")
    }

    fn keep(&self, sent: Sent) -> Option<Background> {
        match sent {
            Sent::Done(result) => Some(result),
            Sent::Crashed(panic) => {
                self.delayed().get_or_insert(panic);
                None
            }
        }
    }

    fn throw_delayed(&self) {
        let delayed = self.delayed().take();
        if let Some(panic) = delayed {
            resume_unwind(Box::new(Relayed(panic)));
        }
    }

    fn take(&self, crashes: Crashes, receive: impl FnOnce(&Receiver<Sent>) -> Option<Sent>) -> Option<Background> {
        if crashes == Crashes::Surface {
            self.throw_delayed();
        }
        let stashed = self.stash().pop_front();
        if stashed.is_some() {
            return stashed;
        }
        let sent = receive(&self.receiver())?;
        let result = self.keep(sent);
        if crashes == Crashes::Surface {
            self.throw_delayed();
        }
        result
    }

    pub fn wait_for(&self, level: usize, timeout: Duration) -> Option<Background> {
        let sent = self.receiver().recv_timeout(timeout).ok()?;
        self.of_level(sent, level)
    }

    pub fn ready_for(&self, level: usize) -> Option<Background> {
        let sent = self.receiver().try_recv().ok()?;
        self.of_level(sent, level)
    }

    fn of_level(&self, sent: Sent, level: usize) -> Option<Background> {
        let result = self.keep(sent)?;
        if result.level() == level {
            return Some(result);
        }
        self.stash().push_back(result);
        None
    }
}

pub struct Workers {
    work: Dispatch,
    results: Arc<Results>,
}

impl Workers {
    pub fn start(dimensions: Vec<Source>, seed: i64, threads: usize, wake: &Wake, performance: Arc<Performance>) -> std::io::Result<Workers> {
        let (work, waiting) = channel::<Work>();
        let (finished, results) = channel();
        let crew = Crew { waiting: Mutex::new(waiting), finished, dimensions, seed, wake: wake.clone(), hired: AtomicUsize::new(0) };
        let work = Dispatch(Arc::new(Dispatcher { work, queues: Mutex::default(), threads, performance, crew }));
        for _ in 0..threads {
            work.hire()?;
            work.0.queues().live += 1;
        }
        Ok(Workers { work, results: Arc::new(Results { receiver: Mutex::new(results), stash: Mutex::default(), delayed: Mutex::default() }) })
    }

    pub fn sender(&self) -> Dispatch {
        self.work.clone()
    }

    pub fn results(&self) -> Arc<Results> {
        Arc::clone(&self.results)
    }

    pub fn try_next(&self, crashes: Crashes) -> Option<Background> {
        self.results.take(crashes, |receiver| receiver.try_recv().ok())
    }

    pub fn wait(&self, timeout: Duration, crashes: Crashes) -> Option<Background> {
        self.results.take(crashes, |receiver| receiver.recv_timeout(timeout).ok())
    }
}

fn work_loop(dispatch: &Dispatch) {
    let crew = &dispatch.0.crew;
    while let Some(next) = dispatch.next_work() {
        let area = next.area();
        let mut crash = None;
        let result = match next {
            Work::Parse(read) => {
                let source = &crew.dimensions[read.request.level];
                Some(Background::Loaded(finish(read, source, crew.seed)))
            }
            Work::Generate(_, job) => match catch_unwind(AssertUnwindSafe(job)) {
                Ok(mut generated) => {
                    crash = generated.output.take_crash();
                    Some(Background::Generated(generated))
                }
                Err(panic) => {
                    crash = Some(panic);
                    None
                }
            },
        };
        if let Some(panic) = &crash {
            report_caught(panic.as_ref());
        }
        let sent = result.map(Sent::Done).into_iter().chain(crash.map(Sent::Crashed));
        for message in sent {
            if crew.finished.send(message).is_err() {
                dispatch.0.queues().live -= 1;
                return;
            }
        }
        dispatch.finished(area);
        crew.wake.wake();
    }
}

fn report_caught(panic: &(dyn Any + Send)) {
    let current = thread::current();
    let name = current.name().unwrap_or_default();
    let trace = Crash::of(panic).trace();
    log::error_from(name, &format!("Caught exception in thread Thread[#{JAVA_THREAD_ID},{name},{JAVA_PRIORITY},{JAVA_GROUP}]\n{trace}"));
}
