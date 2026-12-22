use serde::{Deserialize, Serialize};
use calcite_protocol::Reader;

use super::join::{Replies, Transcript, play_packet};
use super::normalize::hex;

#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Flags {
    pub defer_confirmation: bool,
    pub mask_player_heads: bool,
    pub mask_mob_heads: bool,
    pub scattered_drops: bool,
    pub mask_note_colors: bool,
    pub chunk_order: bool,
    pub hide_blocks: bool,
    pub hide_system_chat: bool,
    pub hide_player_chat: bool,
    pub masked_data: Option<u8>,
    #[serde(default)]
    pub dropped_data: Vec<u8>,
    #[serde(default)]
    pub hidden_movers: Vec<i32>,
    #[serde(default)]
    pub hidden_mover_kinds: Vec<i32>,
    #[serde(default)]
    pub mask_map_rotations: bool,
    #[serde(default)]
    pub mask_plant_ages: bool,
    #[serde(default)]
    pub mask_hatched: bool,
    #[serde(default)]
    pub drifting_kinds: Vec<i32>,
    #[serde(default)]
    pub refreshed_effect: Option<i32>,
    #[serde(default)]
    pub pulsing_kinds: Vec<i32>,
    #[serde(default)]
    pub attributes_last: bool,
    #[serde(default)]
    pub scattered_kinds: Vec<i32>,
    #[serde(default)]
    pub mask_trails: bool,
    #[serde(default)]
    pub mask_team_members: bool,
    #[serde(default)]
    pub mask_spawn_times: bool,
    #[serde(default)]
    pub mask_equipment: bool,
    #[serde(default)]
    pub hide_mover_gear: bool,
    #[serde(default)]
    pub hide_combat_end: bool,
    #[serde(default)]
    pub exact_pitches: bool,
    #[serde(default)]
    pub exact_items: bool,
    #[serde(default)]
    pub unsettled_end_light: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Taken {
    Flags(Flags),
    Note(String),
    Play(String),
    BurstStart,
    BurstEnd,
}

#[derive(Default)]
pub struct Recording {
    events: Vec<Taken>,
    flags: Option<Flags>,
}

struct Silent;

impl Replies for Silent {
    fn reply(&mut self, _packet: &[u8]) {}
}

impl Recording {
    pub fn push(&mut self, flags: Flags, event: Taken) {
        if self.flags.as_ref() != Some(&flags) {
            self.events.push(Taken::Flags(flags.clone()));
            self.flags = Some(flags);
        }
        self.events.push(event);
    }

    pub fn play(&mut self, flags: Flags, packet: &[u8]) {
        self.push(flags, Taken::Play(hex(packet)));
    }

    pub fn events(&self) -> Vec<Taken> {
        self.events.clone()
    }
}

pub fn replay(events: Vec<Taken>) -> Transcript {
    let mut transcript = Transcript::default();
    for event in events {
        match event {
            Taken::Flags(flags) => transcript.set_flags(flags),
            Taken::Note(note) => transcript.push_note(note),
            Taken::BurstStart => transcript.begin_burst(),
            Taken::BurstEnd => transcript.end_burst(),
            Taken::Play(packet) => {
                let packet = bytes(&packet);
                let mut reader = Reader::new(&packet);
                let id = reader.varint().expect("packet id");
                play_packet(&mut Silent, id, &packet, reader, &mut transcript);
            }
        }
    }
    transcript
}

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("taped packets are hex"))
        .collect()
}
