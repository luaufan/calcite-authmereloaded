use crate::clock::Moment;

use calcite_world::{dimension_folder, write_saved_data};

use super::boss_bars::{BOSS_BARS_FILE, BossBars};
use super::functions::{SCHEDULED_FILE, TimerQueue};
use super::packs::Packs;
use super::scoreboard::{SCOREBOARD_FILE, Scoreboard, ScoreboardFile};
use super::{Game, send, translatable};
use calcite_protocol::play;
use crate::log;
use crate::nbt_strings;
use crate::messages::ConnectionId;
use crate::log::SERVER_THREAD;
use crate::world::saved_reads::{MINECRAFT, load_saved, read_saved};
use crate::world::{ChunkSave, World};
use crate::world::chunk_map::TICKETS_FILE;
use crate::world::dragon_fight::SAVED_FIGHT;

pub(super) const SAVED_DATA_FOLDER: &str = "data";
const ADMIN_LEVEL: u8 = 3;

type Saved = (&'static str, std::io::Result<()>);

pub struct Unstarted<'a> {
    pub world: &'a mut World,
    pub packs: &'a Packs,
    pub game_type: u8,
    pub demo: bool,
    pub owner: Option<u128>,
}

impl Unstarted<'_> {
    pub fn save(self) {
        let folder = self.world.dir.join(SAVED_DATA_FOLDER);
        let mut scoreboard = Scoreboard::mirrored(self.world.loot.scores.clone());
        let mut results = Vec::new();
        let stored_scoreboard = read_saved(SERVER_THREAD, &folder, MINECRAFT, SCOREBOARD_FILE);
        let mut file = ScoreboardFile::load(stored_scoreboard.as_ref(), &mut scoreboard);
        results.push(("scoreboard.dat", file.save_if_dirty(&folder, &mut scoreboard)));
        results.push(("custom_boss_events.dat", load_saved(SERVER_THREAD, &folder, BOSS_BARS_FILE, BossBars::load).save_if_dirty(&folder)));
        let mut scheduled = load_saved(SERVER_THREAD, &folder, SCHEDULED_FILE, TimerQueue::load);
        results.push(("scheduled_events.dat", scheduled.save_if_dirty(&folder)));
        let played = (self.game_type, self.world.data.saved_difficulty);
        let level = self.packs.level_save(None, played, (self.demo && self.world.created, self.owner));
        if let Err(error) = self.world.data.save(&self.world.dir, &level) {
            log::error(&format!("Failed to save level {}\n{error}", self.world.dir.display()));
        }
        results.extend(server_data(self.world, &folder));
        report(results);
    }
}

fn server_data(world: &mut World, folder: &std::path::Path) -> Vec<Saved> {
    vec![
        ("world_gen_settings.dat", world.take_encoded_settings().map_or(Ok(()), |settings| settings.save(folder))),
        ("game_rules.dat", world.rules.save_if_dirty(folder)),
        ("world_clocks.dat", world.clocks.save_if_dirty(folder)),
        ("weather.dat", world.weather.save_if_dirty(folder)),
        ("random_sequences.dat", world.random_sequences.lock().save_if_dirty(folder)),
    ]
}

fn report(results: Vec<Saved>) {
    for (file, result) in results {
        if let Err(error) = result {
            log::error(&format!("Could not save data to {file}\n{error}"));
        }
    }
}

impl Game {
    pub(super) fn save_all(&mut self, flush: bool, force: bool) {
        for (_, player) in self.in_game() {
            self.save_player(player);
        }
        let levels = force || !self.no_save;
        self.save_saved_data(levels);
        if !levels {
            return;
        }
        if flush {
            self.close_entities();
        } else {
            self.save_entities();
        }
    }

    pub(super) fn save_after_startup(&mut self) {
        self.shared.notifier.notify("server/saving", None);
        self.log_level_saves();
        let now = self.shared.millis(Moment::now());
        self.shared.world.save_chunks(ChunkSave::Flush, now);
        self.close_entities();
        self.save_saved_data(true);
        self.shared.notifier.notify("server/saved", None);
        self.warn_on_low_disk_space();
    }

    fn log_level_saves(&self) {
        let world = &self.shared.world;
        for level in &world.levels {
            log::info(&format!("Saving chunks for level 'ServerLevel[{}]'/{}", world.data.level_name, level.name));
        }
    }

    pub(super) fn save_saved_data(&mut self, levels: bool) {
        let folder = self.shared.world.dir.join(SAVED_DATA_FOLDER);
        let now = self.shared.millis(Moment::now()) as i64;
        let scoreboard = self.scoreboard_file.save_if_dirty(&folder, &mut self.scoreboard);
        let boss_bars = self.boss_bars.save_if_dirty(&folder);
        let scheduled = self.scheduled.save_if_dirty(&folder);
        let trader = self.save_trader_data(&folder);
        if let Err(error) = self.save_level() {
            log::error(&format!("Failed to save level {}\n{error}", self.shared.world.dir.display()));
        }
        let world = &mut self.shared.world;
        let mut results = vec![
            ("scoreboard.dat", scoreboard),
            ("custom_boss_events.dat", boss_bars),
            ("scheduled_events.dat", scheduled),
            ("wandering_trader.dat", trader),
        ];
        results.extend(server_data(world, &folder));
        results.push(("stopwatches.dat", world.stopwatches.save_if_dirty(&folder, now)));
        for saved in world.loot.storage.lock().save_if_dirty() {
            results.push(("command_storage.dat", saved.map(|oversized| nbt_strings::report_from_io(&oversized))));
        }
        world.maps.lock().save_if_dirty();
        for level in world.levels.iter_mut().filter(|_| levels) {
            let folder = dimension_folder(&world.dir, &level.name).join(SAVED_DATA_FOLDER);
            results.push(("world_border.dat", level.border.save_if_dirty(&folder)));
            results.push(("raids.dat", level.raids.save_if_dirty(&folder)));
            if let Some(fight) = level.save_dragon_fight() {
                results.push(("ender_dragon_fight.dat", write_saved_data(&folder, SAVED_FIGHT, fight)));
            }
            if let Some(tickets) = level.chunk_map.saved_tickets() {
                results.push(("chunk_tickets.dat", write_saved_data(&folder, TICKETS_FILE, tickets)));
            }
        }
        report(results);
    }

    pub(super) fn save_chunks(&mut self, mode: ChunkSave, force: bool) {
        self.shared.notifier.notify("server/saving", None);
        if force || !self.no_save {
            let now = self.shared.millis(Moment::now());
            self.shared.world.save_chunks(mode, now);
        }
        self.shared.notifier.notify("server/saved", None);
    }

    fn save_level(&self) -> std::io::Result<()> {
        let played = (self.shared.settings.default_game_mode, self.shared.difficulty());
        let default_packs = self.shared.settings.demo && self.shared.world.created;
        let owner = self.shared.host.as_ref().map(|host| host.owner.id);
        let save = self.packs.level_save(Some(&self.shared.settings.brand), played, (default_packs, owner));
        self.shared.world.data.save(&self.shared.world.dir, &save)
    }

    pub(super) fn tick_autosave(&mut self) {
        self.ticks_until_autosave -= 1;
        if self.ticks_until_autosave <= 0 {
            self.autosave();
        }
    }

    pub(super) fn autosave(&mut self) {
        self.ticks_until_autosave = self.next_autosave_interval();
        self.profiler.push("save");
        self.save_everything(ChunkSave::Autosave, false, true);
        self.profiler.pop();
    }

    pub(super) fn save_everything(&mut self, mode: ChunkSave, force: bool, silent: bool) {
        self.save_all(mode == ChunkSave::Flush, force);
        if !silent {
            self.log_level_saves();
        }
        self.save_chunks(mode, force);
        self.warn_on_low_disk_space();
    }

    fn warn_on_low_disk_space(&mut self) {
        self.shared.world.reporter.warn_on_low_disk_space(log::SERVER_THREAD);
        self.send_low_disk_warnings();
    }

    pub(super) fn send_low_disk_warnings(&self) {
        if !self.shared.world.reporter.take_admin_warning() {
            return;
        }
        let packet = play::low_disk_space_warning();
        for (id, player) in self.in_game() {
            if self.shared.players.op_level(player.profile.id) >= ADMIN_LEVEL {
                send(&self.peers[&id].commands, packet.clone());
            }
        }
    }

    pub(super) fn stop(&mut self) {
        self.teardown_published_state();
        self.shared.notifier.notify("server/stopping", None);
        log::info("Stopping server");
        log::info("Saving players");
        self.no_save = false;
        self.add_all_worldgen_entities();
        self.save_all(true, true);
        self.disconnect_for_shutdown();
        log::info("Saving worlds");
        self.shared.world.save_protos();
        self.log_level_saves();
        self.save_chunks(ChunkSave::Closing, true);
        self.shared.world.close_chunk_writer();
    }

    fn disconnect_for_shutdown(&mut self) {
        let leaving: Vec<ConnectionId> = self.in_game().map(|(id, _)| id).collect();
        for id in leaving {
            self.disconnect(id, translatable("multiplayer.disconnect.server_shutdown"));
            self.finish_closing(id);
        }
    }

    pub(super) fn stop_after_worker_crash(&mut self, trace: &str) {
        self.shared.notifier.notify("server/stopping", None);
        log::info("Stopping server");
        log::info("Saving players");
        for (_, player) in self.in_game() {
            self.save_player(player);
        }
        self.disconnect_for_shutdown();
        log::info("Saving worlds");
        log::error(&format!("Exception stopping the server\n{trace}"));
    }
}
