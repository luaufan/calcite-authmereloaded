use crate::brain::Activity;
use crate::brain::behavior::BrainView;
use crate::brain::behaviors::{Interaction, TARGET_INTERACTION_TIME, TransportTarget, TransportView};

pub const PANIC_SPEED: f32 = 1.5;
pub const IDLE_SPEED: f32 = 1.0;
pub const SEARCH_HORIZONTAL: i32 = 32;
pub const SEARCH_VERTICAL: i32 = 8;
pub const STROLL_DISTANCE: i32 = 2;
pub const SPAWN_COOLDOWN: (i32, i32) = (60, 100);
const OPEN_TICK: i32 = 1;
const SOUND_TICK: i32 = 9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GolemState {
    Idle,
    GettingItem,
    GettingNoItem,
    DroppingItem,
    DroppingNoItem,
}

impl GolemState {
    pub fn id(self) -> i32 {
        self as i32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GolemSound {
    ItemGet,
    ItemNoGet,
    ItemDrop,
    ItemNoDrop,
}

pub trait CopperGolemView: TransportView {
    fn set_golem_state(&mut self, state: GolemState);

    fn open_container(&mut self, container: &[[i32; 3]]);

    fn close_container_if_open(&mut self, container: &[[i32; 3]]);

    fn set_opened_chest(&mut self, pos: Option<[i32; 3]>);

    fn play_golem_sound(&mut self, sound: GolemSound);
}

pub fn update_activity<C: BrainView>(mob: &mut C) {
    mob.mind_mut().set_active_activity_to_first_valid(&[Activity::Idle]);
}

fn reaction(interaction: Interaction) -> (GolemState, GolemSound) {
    match interaction {
        Interaction::PickupItem => (GolemState::GettingItem, GolemSound::ItemGet),
        Interaction::PickupNoItem => (GolemState::GettingNoItem, GolemSound::ItemNoGet),
        Interaction::PlaceItem => (GolemState::DroppingItem, GolemSound::ItemDrop),
        Interaction::PlaceNoItem => (GolemState::DroppingNoItem, GolemSound::ItemNoDrop),
    }
}

pub fn on_target_interaction<C: CopperGolemView>(mob: &mut C, interaction: Interaction, target: &TransportTarget, ticks: i32) {
    let Some(container) = mob.target_container(target) else {
        return;
    };
    let (state, sound) = reaction(interaction);
    if ticks == OPEN_TICK {
        mob.open_container(&container);
        mob.set_opened_chest(Some(target.pos));
        mob.set_golem_state(state);
    }
    if ticks == SOUND_TICK {
        mob.play_golem_sound(sound);
    }
    if ticks == TARGET_INTERACTION_TIME {
        mob.close_container_if_open(&container);
        mob.set_opened_chest(None);
    }
}

pub fn on_start_travelling<C: CopperGolemView>(mob: &mut C) {
    mob.set_opened_chest(None);
    mob.set_golem_state(GolemState::Idle);
}
