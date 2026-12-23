mod advancement_file;
mod attribute_tracks;
mod attribute_values;
mod chunk;
mod chunk_edit;
mod chunk_save;
mod clocks;
mod command_storage;
mod difficulty;
mod container;
mod game_rules;
mod height_packing;
mod level_data;
mod level_file;
pub mod load_problems;
mod nbt_file;
mod player_data;
mod player_file;
mod poi;
pub mod pos_hash;
mod random_sequences;
mod saved_data;
mod saved_maps;
mod stats_file;
mod stopwatches;
mod storage;
mod ticking_ids;
mod conductors;
mod timeline;
mod easing;
mod trader_data;
mod upgrade_data;
mod weather;
mod world_border;

use std::path::{Path, PathBuf};

pub use advancement_file::{
    AdvancementFile, AdvancementFileError, ProgressSnapshot, SavedProgress, advancements_path,
    load_advancements, save_advancements,
};
pub use chunk::{Chunk, HeightmapKind, Kept, Loaded, PlannedTick, PlannedTicks, Recoverable, STATUS, Section, biome_registry, parse, parse_partial};
pub use chunk_edit::SetBlock;
pub use height_packing::HeightPacking;
pub use chunk_save::{SavedParts, block_state, serialize};
pub use upgrade_data::{NeighborTick, Side, UpgradeData};
pub use clocks::{ClockState, ClockTicks, Clocks, WORLD_CLOCKS_FILE};
pub use command_storage::{COMMAND_STORAGE_FILE, CommandStorage};
pub use difficulty::{
    effective_difficulty, effective_difficulty_at, moon_brightness, overworld_clock_time, special_multiplier,
};
pub use attribute_tracks::{keyframe_lerp, sample_attribute_track, state_change_lerp};
pub use attribute_values::{apply as apply_modifier, sanitize as sanitize_attribute};
pub use easing::cubic_bezier;
pub use ticking_ids::cell_of;
pub use timeline::{lerp, sample_eased_track, sample_track, step};
pub use container::{Container, Kind as ContainerKind, Palette, ceil_log2};
pub use game_rules::{GAME_RULES_FILE, GameRules, RuleValue};
pub use level_data::{DATA_VERSION, DataPackLists, LevelData, LevelError, Spawn};
pub use level_file::{LevelSave, version_tag};
pub use nbt_file::{FileError, read_nbt_file};
pub use player_data::{
    KEPT_KEYS, MAX_ENTITY_TAGS, SavedAbilities, SavedAttribute, SavedModifier, SavedPlayer, SavedRecipeBook,
    SavedWardenTracker,
};
pub use player_file::{PlayerSnapshot, SnapshotAbilities, SnapshotRecipeBook, attribute_tag, save_player};
pub use poi::{Occupancy, PoiManager, PoiRecord};
pub use random_sequences::{RANDOM_SEQUENCES_FILE, RandomSequences, SequenceRandom};
pub use stopwatches::{STOPWATCHES_FILE, Stopwatches};
pub use trader_data::{TraderData, WANDERING_TRADER_FILE};
pub use saved_maps::{Parsed, decode_entries, decode_map, identifier_key, map_entry, map_result};
pub use saved_data::{
    Dimension, SavedDataError, SavedFile,
    WorldGenSettings, read_saved_file, write_named_saved_data, write_saved_data,
};
pub use stats_file::{
    StatKey, StatsFile, StatsFileError, load_stats, locate_stats, save_stats, stat_types,
    stat_value_registry, stat_values,
};
pub use storage::{ChunkStorage, ReadFailure, configure_region_compression, configure_sync_writes};
pub use weather::{WEATHER_FILE, Weather};
pub use world_border::{ABSOLUTE_MAX_SIZE, MAX_SIZE, WORLD_BORDER_FILE, WorldBorder};

pub fn dimension_folder(world: &Path, dimension: &str) -> PathBuf {
    let (namespace, path) = dimension
        .split_once(':')
        .unwrap_or(("minecraft", dimension));
    world.join("dimensions").join(namespace).join(path)
}
