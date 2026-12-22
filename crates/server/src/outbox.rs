use std::cell::Cell;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

use crate::messages::Command;

thread_local! {
    static GAME_THREAD: Cell<bool> = const { Cell::new(false) };
}

pub fn mark_game_thread() {
    GAME_THREAD.with(|game| game.set(true));
}

fn on_game_thread() -> bool {
    GAME_THREAD.with(Cell::get)
}

#[derive(Default)]
struct Queue {
    commands: Vec<Command>,
    held: bool,
    woken: bool,
    closed: bool,
}

#[derive(Default)]
struct State {
    queue: Mutex<Queue>,
    ready: Notify,
}

#[derive(Clone, Default)]
pub struct Outbox(Arc<State>);

pub struct Closed;

impl Outbox {
    pub fn new() -> Outbox {
        Outbox::default()
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.0.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn send(&self, command: Command) -> Result<(), Closed> {
        let mut queue = self.queue();
        if queue.closed {
            return Err(Closed);
        }
        queue.commands.push(command);
        if !queue.woken && !(queue.held && on_game_thread()) {
            queue.woken = true;
            drop(queue);
            self.0.ready.notify_one();
        }
        Ok(())
    }

    pub fn send_with_tick(&self, command: Command) {
        let mut queue = self.queue();
        if !queue.closed {
            queue.commands.push(command);
        }
    }

    pub fn hold(&self) {
        self.queue().held = true;
    }

    pub fn release(&self) {
        let mut queue = self.queue();
        queue.held = false;
        if !queue.woken && !queue.commands.is_empty() {
            queue.woken = true;
            drop(queue);
            self.0.ready.notify_one();
        }
    }

    pub fn take(&self) -> Vec<Command> {
        std::mem::take(&mut self.queue().commands)
    }

    pub(crate) fn swap(&self, spare: &mut Vec<Command>) {
        let mut queue = self.queue();
        queue.woken = false;
        std::mem::swap(&mut queue.commands, spare);
    }

    pub(crate) async fn ready(&self) {
        self.0.ready.notified().await;
    }

    pub(crate) fn close(&self) {
        let mut queue = self.queue();
        queue.closed = true;
        queue.commands.clear();
    }
}
