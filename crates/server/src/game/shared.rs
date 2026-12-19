use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;
use crate::clock::Moment;

use calcite_java::uuid::random_uuid;

use super::prepare_spawn::SpawnSettings;
use super::tick_rate::TickRate;
use crate::config::{Play, Tracking};
use crate::players::{PlayerLists, UserCache};
use crate::properties::ServerProperties;
use crate::registry_sync::RegistrySync;
use crate::services::Services;
use crate::status::StatusBoard;
use crate::watchdog::TickClock;
use crate::world::World;

const HARD: u8 = 3;
const PERCENT: i32 = 100;

pub struct Settings {
    pub tick: Duration,
    pub compression_threshold: i32,
    pub max_login_ticks: u32,
    pub keep_alive_millis: u64,
    pub play: Play,
    pub tracking: Tracking,
    pub default_game_mode: u8,
    pub brand: String,
    pub first_autosave_ticks: i32,
    pub autosave_seconds: f32,
    pub min_autosave_ticks: i32,
    pub profile_cache_idle: Duration,
    pub profile_cache_size: usize,
    pub demo: bool,
}

impl Settings {
    pub(super) fn spawn(&self) -> SpawnSettings<'_> {
        SpawnSettings {
            default_game_mode: self.default_game_mode,
            size: &self.play.poses.standing,
            chunk_radius: self.play.spawn_chunk_radius,
        }
    }
}

pub struct Startup {
    pub tick_clock: Arc<TickClock>,
    pub status: Arc<StatusBoard>,
    pub code_of_conduct: Vec<(String, String)>,
    pub settings: Settings,
    pub properties: ServerProperties,
    pub players: PlayerLists,
    pub user_cache: UserCache,
    pub sync: Arc<RegistrySync>,
    pub world: World,
    pub favicon: Option<Vec<u8>>,
    pub icon_error: Option<String>,
    pub services: Arc<Services>,
    pub events: crate::messages::EventSender,
    pub notifier: crate::management::Notifier,
    pub live: Arc<crate::network::LiveFlags>,
    pub text_filter: Option<crate::text_filter::TextFilter>,
    pub gui: Option<Arc<crate::gui::Link>>,
    pub host: Option<super::host::Host>,
}

pub struct Shared {
    pub tick_clock: Arc<TickClock>,
    pub status: Arc<StatusBoard>,
    pub code_of_conduct: Vec<(String, String)>,
    pub settings: Settings,
    pub properties: ServerProperties,
    pub players: PlayerLists,
    pub user_cache: UserCache,
    pub sync: Arc<RegistrySync>,
    pub world: World,
    pub favicon: Option<Vec<u8>>,
    pub icon_error: Option<String>,
    pub services: Arc<Services>,
    pub events: crate::messages::EventSender,
    pub notifier: crate::management::Notifier,
    pub live: Arc<crate::network::LiveFlags>,
    pub text_filter: Option<crate::text_filter::TextFilter>,
    pub gui: Option<Arc<crate::gui::Link>>,
    pub host: Option<super::host::Host>,
    pub ready: bool,
    pub tick_rate: TickRate,
    clock: Moment,
    pub(super) session_id: Option<u128>,
    pub(in crate::game) entity_ids: Cell<i32>,
    difficulty: u8,
    pub crossbow_charging: CrossbowCharging,
    pub executing: bool,
}

#[derive(Default)]
pub struct CrossbowCharging {
    pub start_played: bool,
    pub mid_played: bool,
}

impl Shared {
    pub fn new(startup: Startup) -> Shared {
        let difficulty = startup.properties.difficulty;
        let tick_rate = TickRate::new(startup.settings.tick);
        let mut shared = Shared {
            tick_clock: startup.tick_clock,
            status: startup.status,
            code_of_conduct: startup.code_of_conduct,
            settings: startup.settings,
            properties: startup.properties,
            players: startup.players,
            user_cache: startup.user_cache,
            sync: startup.sync,
            world: startup.world,
            favicon: startup.favicon,
            icon_error: startup.icon_error,
            services: startup.services,
            events: startup.events,
            notifier: startup.notifier,
            live: startup.live,
            text_filter: startup.text_filter,
            gui: startup.gui,
            host: startup.host,
            ready: false,
            tick_rate,
            clock: Moment::now(),
            session_id: None,
            entity_ids: Cell::new(0),
            difficulty,
            crossbow_charging: CrossbowCharging::default(),
            executing: false,
        };
        shared.set_difficulty(difficulty);
        for level in &mut shared.world.levels {
            level.blocks.set_max_chained_updates(shared.properties.max_chained_neighbor_updates);
            level.border.set_absolute_max_size(shared.properties.max_world_size);
        }
        shared
    }

    pub fn difficulty(&self) -> u8 {
        self.difficulty
    }

    pub fn set_difficulty(&mut self, difficulty: u8) {
        self.difficulty = if self.world.data.hardcore { HARD } else { difficulty };
        self.world.difficulty = self.difficulty;
        super::spawning::update_mob_spawning_flags(&mut self.world);
        super::spawning::update_spawning_monsters(&mut self.world);
    }

    pub fn host_paused(&self) -> bool {
        self.host.as_ref().is_some_and(super::host::Host::paused)
    }

    pub fn is_published(&self) -> bool {
        self.host.as_ref().is_none_or(super::host::Host::published)
    }

    pub fn scaled_tracking_range(&self, range: i32) -> i32 {
        match &self.host {
            Some(host) => host.tracking_distance(range),
            None => self.properties.entity_broadcast_range_percentage * range / PERCENT,
        }
    }

    pub fn forced_game_type(&self) -> Option<u8> {
        let forced = match &self.host {
            Some(host) => host.force_game_mode() && host.published() && !self.world.data.hardcore,
            None => self.properties.force_game_mode,
        };
        forced.then_some(self.settings.default_game_mode)
    }

    pub(super) fn game_mode_for_new_player(&self, id: u128, loaded: Option<u8>) -> u8 {
        match self.forced_game_type() {
            Some(forced) if self.host.is_none() || self.players.op_level(id) < super::play::GAME_MASTER_LEVEL => forced,
            _ => loaded.unwrap_or(self.settings.default_game_mode),
        }
    }

    pub(super) fn millis(&self, at: Moment) -> u64 {
        at.saturating_duration_since(self.clock).as_millis() as u64
    }

    pub(super) fn session_id(&mut self) -> u128 {
        *self.session_id.get_or_insert_with(|| {
            random_uuid().expect("the operating system provides random numbers")
        })
    }

    pub(super) fn next_entity_id(&self) -> i32 {
        next_id(&self.entity_ids)
    }

    pub(super) fn profile_named(&mut self, name: &str) -> Option<crate::messages::Profile> {
        let services = Arc::clone(&self.services);
        let resolve_offline = !self.properties.online_mode;
        self.user_cache.get(name, |lowered| super::commands::profiles::lookup_game_profile(&services, lowered, resolve_offline))
    }

    pub(super) fn world_and_ids(&mut self) -> (&mut World, &Cell<i32>) {
        (&mut self.world, &self.entity_ids)
    }

    pub(super) fn world_and_arrivals(&mut self) -> (&mut World, &Cell<i32>, ProfileLookup<'_>) {
        (
            &mut self.world,
            &self.entity_ids,
            ProfileLookup {
                services: &self.services,
                user_cache: &mut self.user_cache,
                online_mode: self.properties.online_mode,
            },
        )
    }
}

pub(super) struct ProfileLookup<'a> {
    services: &'a Arc<Services>,
    user_cache: &'a mut UserCache,
    online_mode: bool,
}

impl ProfileLookup<'_> {
    pub(super) fn profile_id(&mut self, name: &str) -> Option<u128> {
        let services = Arc::clone(self.services);
        let resolve_offline = !self.online_mode;
        if let Some(profile) = self.user_cache.get(name, |lowered| {
            super::commands::profiles::lookup_game_profile(&services, lowered, resolve_offline)
        }) {
            return Some(profile.id);
        }
        if !self.online_mode {
            return Some(crate::messages::Profile::offline(name.to_owned()).id);
        }
        crate::players::mob_owner(&services, self.user_cache, name)
    }
}

impl super::entities::LoadHost for Shared {
    fn next_id(&mut self) -> i32 {
        self.next_entity_id()
    }

    fn profile_id(&mut self, name: &str) -> Option<u128> {
        ProfileLookup {
            services: &self.services,
            user_cache: &mut self.user_cache,
            online_mode: self.properties.online_mode,
        }
        .profile_id(name)
    }
}

pub fn next_id(ids: &Cell<i32>) -> i32 {
    let id = match ids.get().wrapping_add(1) {
        0 => 1,
        id => id,
    };
    ids.set(id);
    id
}
