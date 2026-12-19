use std::io::{self, BufRead};

use serde::Deserialize;

use super::launch::ClientOptions;
use crate::log;
use crate::messages::{Event, EventSender};

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum GameMode {
    Survival,
    Creative,
    Adventure,
    Spectator,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    Pause { paused: bool },
    Options { options: ClientOptions },
    Publish { port: i32 },
    Unpublish,
    WorldGameMode { game_mode: GameMode },
    PersonalGameMode { game_mode: GameMode },
    AllowCommands { allowed: bool },
    GuestCommandAccess { allowed: bool },
    ForceGameMode { forced: bool },
}

pub enum Control {
    Pause(bool),
    Options(ClientOptions),
    Publish(i32),
    Unpublish,
    WorldGameMode(u8),
    PersonalGameMode(u8),
    AllowCommands(bool),
    GuestCommandAccess(bool),
    ForceGameMode(bool),
}

impl From<Message> for Control {
    fn from(message: Message) -> Control {
        match message {
            Message::Pause { paused } => Control::Pause(paused),
            Message::Options { options } => Control::Options(options),
            Message::Publish { port } => Control::Publish(port),
            Message::Unpublish => Control::Unpublish,
            Message::WorldGameMode { game_mode } => Control::WorldGameMode(game_mode as u8),
            Message::PersonalGameMode { game_mode } => Control::PersonalGameMode(game_mode as u8),
            Message::AllowCommands { allowed } => Control::AllowCommands(allowed),
            Message::GuestCommandAccess { allowed } => Control::GuestCommandAccess(allowed),
            Message::ForceGameMode { forced } => Control::ForceGameMode(forced),
        }
    }
}

pub fn read_control(events: &EventSender) {
    let mut input = io::stdin().lock();
    let mut line = String::new();
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) => {
                let _ = events.send(Event::Stop);
                return;
            }
            Ok(_) => match serde_json::from_str::<Message>(line.trim_end()).and_then(checked) {
                Ok(message) => {
                    if events.send(Event::Control(message.into())).is_err() {
                        return;
                    }
                }
                Err(error) => log::warn(&format!("Ignoring control message {:?}: {error}", line.trim_end())),
            },
            Err(error) => {
                log::error(&format!("Exception handling control input: {error}"));
                let _ = events.send(Event::Stop);
                return;
            }
        }
    }
}

fn checked(message: Message) -> serde_json::Result<Message> {
    match &message {
        Message::Options { options } => options.validate().map(|()| message).map_err(serde::de::Error::custom),
        _ => Ok(message),
    }
}
