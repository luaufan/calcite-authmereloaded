use std::thread;
use std::time::Duration;

use super::clock;
use super::join::{Awaited, Session, Transcript, compare_transcripts, join_deferred};
use super::login::Target;
use super::tape::on_vanilla;
use super::waits::STEP;
use super::window::{Window, harness_failures};

pub type Plot = fn(&mut Party);

pub struct Party<'a> {
    target: Target<'a>,
    present: Vec<(&'static str, Session)>,
    finished: Vec<(&'static str, Transcript)>,
}

impl Party<'_> {
    pub fn join(&mut self, name: &'static str) {
        let label = format!("{name} joins");
        self.mark_all(&label);
        let mut session = join_deferred(self.target, name);
        session.confirm_teleport();
        self.present.push((name, session));
        self.listen_all(&label);
    }

    pub fn record_chunk_order(&mut self, name: &str, record: bool) {
        self.session(name).transcript.chunk_order = record;
    }

    pub fn skip_unsettled_end_light(&mut self, name: &str) {
        self.session(name).transcript.unsettled_end_light = true;
    }

    pub fn confirm_teleports(&mut self, name: &str) {
        self.session(name).transcript.confirm_teleports = true;
    }

    pub fn step(&mut self, actor: &str, label: &str, packets: &[Vec<u8>]) {
        self.step_for(actor, label, packets, STEP);
    }

    pub fn mask_mob_heads(&mut self, on: bool) {
        for (_, session) in &mut self.present {
            session.transcript.mask_mob_heads = on;
        }
    }

    pub fn scatter_drops(&mut self) {
        for (_, session) in &mut self.present {
            session.transcript.scattered_drops = true;
        }
    }

    pub fn step_for(&mut self, actor: &str, label: &str, packets: &[Vec<u8>], quiet: Duration) {
        self.act(actor, label, packets, quiet, None);
    }

    pub fn step_awaiting(&mut self, actor: &str, label: &str, packets: &[Vec<u8>], awaited: Awaited) {
        self.act(actor, label, packets, STEP, Some(awaited));
    }

    pub fn step_while_generating(&mut self, actor: &str, label: &str, packets: &[Vec<u8>], settled: Duration) {
        let label = format!("{actor} {label}");
        self.mark_all(&label);
        self.session(actor).send_now(packets);
        self.listen_in(&label, &Window::of_chunks(settled), None);
    }

    fn act(&mut self, actor: &str, label: &str, packets: &[Vec<u8>], quiet: Duration, awaited: Option<Awaited>) {
        let label = format!("{actor} {label}");
        self.mark_all(&label);
        let sent = self.session(actor).send_now(packets);
        let awaited = awaited.filter(|_| sent);
        let quiet = clock::scaled(self.target.0, quiet);
        let window = Window::new(quiet, quiet, usize::from(awaited.is_some()));
        self.listen_in(&label, &window, awaited.map(|awaited| (actor, awaited)));
    }

    pub fn session(&mut self, name: &str) -> &mut Session {
        let (_, session) = self
            .present
            .iter_mut()
            .find(|(present, _)| *present == name)
            .expect("the player is present");
        session
    }

    pub fn leave(&mut self, leaver: &str) {
        let label = format!("{leaver} leaves");
        self.mark_all(&label);
        let index = self
            .present
            .iter()
            .position(|(name, _)| *name == leaver)
            .expect("the leaver is present");
        let (name, session) = self.present.remove(index);
        self.finished.push((name, session.into_transcript()));
        self.listen_all(&label);
    }

    pub fn mask_player_heads(&mut self, name: &str) {
        if let Some((_, session)) = self.present.iter_mut().find(|(present, _)| *present == name) {
            session.transcript.mask_player_heads = true;
        }
    }

    pub fn scatter_drops_for(&mut self, name: &str) {
        if let Some((_, session)) = self.present.iter_mut().find(|(present, _)| *present == name) {
            session.transcript.scattered_drops = true;
        }
    }

    fn mark_all(&mut self, label: &str) {
        for (_, session) in &mut self.present {
            session.mark(label);
        }
    }

    fn listen_all(&mut self, label: &str) {
        let quiet = clock::scaled(self.target.0, STEP);
        self.listen_in(label, &Window::new(quiet, quiet, 0), None);
    }

    fn listen_in(&mut self, label: &str, window: &Window, awaited: Option<(&str, Awaited)>) {
        thread::scope(|scope| {
            for (name, session) in &mut self.present {
                let awaited = awaited.filter(|(actor, _)| actor == name).map(|(_, awaited)| awaited);
                scope.spawn(move || session.receive_in(label, window, awaited));
            }
        });
    }

    fn transcripts(mut self) -> Vec<(&'static str, Transcript)> {
        for (name, session) in self.present.drain(..) {
            self.finished.push((name, session.into_transcript()));
        }
        self.finished.sort_by_key(|(name, _)| *name);
        self.finished
    }
}

pub fn compare_parties(vanilla: Target, ours: Target, group: &str, plot: Plot) -> Vec<String> {
    let (vanilla, ours) = thread::scope(|scope| {
        let vanilla = scope.spawn(|| on_vanilla(vanilla.0, &format!("party {group}"), || play(vanilla, plot)));
        let ours = play(ours, plot);
        (vanilla.join().expect("vanilla party"), ours)
    });
    let mut failures = Vec::new();
    if vanilla.len() != ours.len() {
        failures.push(format!("{group}: {} transcripts against {}", vanilla.len(), ours.len()));
    }
    for ((name, vanilla), (_, ours)) in vanilla.iter().zip(&ours) {
        failures.extend(compare_transcripts(&format!("{group} {name}"), vanilla, ours));
    }
    failures
}

pub fn drive_parties(vanilla: Target, ours: Target, group: &str, plot: Plot) -> Vec<String> {
    let (vanilla, ours) = thread::scope(|scope| {
        let vanilla = scope.spawn(|| on_vanilla(vanilla.0, "driven party", || play(vanilla, plot)));
        let ours = play(ours, plot);
        (vanilla.join().expect("vanilla party"), ours)
    });
    let mut failures = Vec::new();
    for (side, transcripts) in [("vanilla", &vanilla), ("ours", &ours)] {
        for (name, transcript) in transcripts {
            failures.extend(harness_failures(&format!("{group} {name}"), side, &transcript.packets));
        }
    }
    failures
}

fn play(target: Target, plot: Plot) -> Vec<(&'static str, Transcript)> {
    let mut party = Party {
        target,
        present: Vec::new(),
        finished: Vec::new(),
    };
    plot(&mut party);
    party.transcripts()
}
