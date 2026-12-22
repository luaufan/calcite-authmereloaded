mod bounds;
mod attributes;
mod block_rules;
mod block_transformers;
mod blocks;
mod chat_types;
mod commands;
mod damage_types;
mod dimensions;
mod effects;
mod enchantment_effects;
mod enchantment_values;
mod entity_data;
mod entity_types;
mod environment;
mod environment_attributes;
mod fluid_properties;
mod fluids;
mod debug_names;
mod game_events;
mod game_rules;
pub mod identifier;
mod insides;
mod interactions;
mod items;
mod jukebox_songs;
mod instruments;
mod light;
mod loot_kinds;
mod maps;
mod memo;
mod name_hash;
mod network;
mod pack_files;
mod physics;
mod placing;
mod random_ticks;
mod recipes;
mod redstone;
mod registries;
mod respawn;
mod runtime_id;
mod slot_ranges;
mod snapshot;
mod sounds;
mod dispensing;
mod spawns;
mod sulfur_cube_archetypes;
mod tag_flags;
mod tags;
mod timelines;
mod translations;
mod variants;
mod villagers;

pub use name_hash::{NameHasher, NameMap};
pub use bounds::{DoubleBounds, IntBounds};
pub use attributes::{AttributeDefinition, attribute_id, attribute_supplier, attributes};
pub use block_rules::{BounceRule, Direction, FallRule, FellFromRule, ShapeRule, WallTest};
pub use block_transformers::{
    DropStrategy, TransformData, TransformParticle, block_transformer, install_block_transformers,
};
pub use blocks::{Block, BlockState, Property};
pub use chat_types::{ChatParameter, ChatTypeData, chat_types, install_chat_types};
pub use commands::{AUTH_COMMAND_TREE, COMMAND_NODES, CommandNodeData, CommandNodeKind, CommandSelection, SKIN_COMMAND_TREE, command_nodes, command_nodes_of, command_selection, command_tree, select_commands};
pub use damage_types::{
    DamageScaling, DamageTag, DamageTypeData, DeathMessageType, damage_tag_bit, damage_type_id, damage_types, install_damage_types,
};
pub use dimensions::{DimensionType, TimelineSet, install_dimension_types};
pub use effects::{EffectKind, EffectModifier, MobEffectDefinition, PotionEffect, SuspiciousEffect, mob_effect_id, mob_effects, potion_effects, potion_name, suspicious_effects};
pub use entity_data::{DataDefault, EntityDataSlot, entity_class, entity_data_layout, entity_is};
pub use villagers::{PoiTypeData, ProfessionData, poi_type_of_state, poi_types, professions, villager_type_of_biome};
pub use variants::{PaintingSize, SoundVariant, SpawnCondition, SpawnSelector, VariantSpawn, Variants, all_variant_spawns, install_variants, painting_size, variant_sound, variant_spawns};
pub use environment::{AttributeEntry, AttributeTrack, Easing, EnvValue, Operation, SpawnSettings, TriState, attribute_default, attributes_provided_by_biomes, install_attribute_defaults, biome_attributes, every_biome_attribute, install_biome_attributes};
pub use environment_attributes::{EnvironmentAttributeData, environment_attribute, environment_attributes, ids as env_ids};
pub use entity_types::{EntityTypeDefinition, RestRule, burns_in_daylight, entity_type_id, entity_types, freeze_immune, illager_friend, walks_on_powder_snow};
pub use fluid_properties::{FluidStateTest, ValueMatch};
pub use fluids::{Bucket, BucketKind, BucketPickup, FluidState, FluidType, LiquidContainer, PickupRule, bucket, empty_bucket};
pub use insides::{InsideRule, InsideShape, Plate, PlateKind, StepRule};
pub use interactions::{
    AfterBreakRule, AttackRule, CauldronCleaning, CauldronKind, CloneRule, DestroyRule, DestroyedRule, DropsRule, ExperienceRange, ExplosionRule, ExplosionTrigger, Fluid, ProjectileHitRule, ItemInteraction, ItemNameRule, ItemPlaceRule, ItemUseOnRule, ItemUseRule, OpenSounds, PlaceRule, PlacedByRule, ReplaceRule, UseDuration,
    PlayerDestroyRule, SignApplicator, Steering, UseItemRule, UseRule, WillDestroyRule, host_block, infested_block, is_plant_head, item_interaction, unwaxed_block, waxed_block,
};
pub use game_rules::{GameRuleDefinition, GameRuleKind, IntRule, game_rules};
pub use enchantment_values::{Checks, Draw, EntityMatch, Subject, ValueEffect, ValueFilter, ValueOp, ValueRequirement, ValueScene, draw_from, enchantment_value, modify_value, reads_loot, without_loot};
pub use enchantment_effects::{Disk, DiskTest, LocationCondition, LocationEffect, LocationPart, ParticleSpawn, PositionKind, PositionSource, VelocitySource};
pub use items::{
    AttributeEffect, BlastInteraction, Blasting, BlockParticle, BlockReplacement, ChargingSounds, ConditionalHit, EnchantmentAttributes, EntityEffect, HitRequirement, HitSubject, HitTarget, TargetedHit, EnchantmentRules, HolderSet, LevelValue, loot_requirements, note_loot_requirement, SoundHolder,
    enchantment_attributes, enchantment_rules, install_enchantments, item_components, item_count,
};
pub use jukebox_songs::{JukeboxSong, install_jukebox_songs, jukebox_song};
pub use instruments::{ItemInstrument, SoundEvent, install_instruments, item_instrument};
pub use debug_names::debug_entity_name;
pub use game_events::GameEvent;
pub use light::{LightProperties, light_faces_occlude};
pub use maps::{MapDecorationKind, NO_MAP_COLOR, banner_decoration, banner_dye, dye_by_name, dye_count, dye_name, map_decoration_kind, water_map_color};
pub use loot_kinds::{ContainerKind, FloatProvider};
pub use snapshot::Snapshot;
pub use network::{RegistryTags, SynchronizedRegistry, Tag};
pub use pack_files::{FeaturePack, GameFiles, GameJar, PackFile, Stored, feature_packs, install_game_files, vanilla_pack_files, vanilla_structure, vanilla_structure_names};
pub use random_ticks::{BonemealRule, PrecipitationRule, RandomTickRule, TreeGrower, tree_grower, tree_growers};
pub use recipes::{
    BrewingRecipe, CookingKind, CookingRecipe, CraftedStack, CraftingRule, Ingredient, RecipeData, RecipeDefinition, SmithingRecipe, SmithingResult, StackTest, StonecutterRecipe,
    banner_color, crafting_remainder, dye_diffuse_color, firework_color, install_recipes, recipes,
};
pub use redstone::{ButtonClicks, Instrument, PushReaction, RedstoneRule, instrument_named, note_pitch};
pub use registries::{Registry, entry_id, install_synchronized, particle_id, registry, registry_names, synchronized_entries, synchronized_installed, synchronized_registries, world_registry_entries};
pub use runtime_id::RuntimeId;
pub use respawn::{BedBehavior, BedRule, BedTime, RespawnRole};
pub use slot_ranges::{SlotRangeData, slot_range, slot_ranges};
pub use dispensing::{DispenseBehavior, DispenseSound, ShootProjectile, dispense_behaviors, install_dispense_behaviors};
pub use sounds::{BlockSoundSet, EMPTY_SOUND_SET, install_block_sound_sets, sound_set_keys};
pub use spawns::{
    MobCategory, MonsterSpawnLight, Placement, SpawnCost, SpawnCount, SpawnType, Spawner, ValidSpawn,
    fortress_enemies, mob_categories, mob_category, monster_spawn_light, spawn_type, valid_spawn,
};
pub use sulfur_cube_archetypes::{ArchetypeExplosion, ArchetypeModifier, ArchetypeSounds, ContactDamage, SulfurCubeArchetype, install_sulfur_cube_archetypes, sulfur_cube_archetypes};
pub use tags::{LiveTag, NamedTag, RegistryTagSet, TagSet, install_tags, restore_tags, tag_generation, tagged, tags};
pub use timelines::{TimeMarkerData, TimelineData, install_timelines, timelines};
pub use translations::translation;

#[allow(clippy::all)]
mod generated {
    use crate::attributes::AttributeDefinition;
    use crate::block_rules::{BlockRules, BounceRule, FallRule, FellFromRule, ShapeRule, StateRules};
    use crate::blocks::{BlockDefinition, PropertyDefinition};
    use crate::effects::{EffectKind, EffectModifier, MobEffectDefinition, PotionEffect, SuspiciousEffect};
    use crate::entity_data::{DataDefault, EntityDataSlot};
    use crate::environment_attributes::EnvironmentAttributeData;
    use crate::entity_types::{EntityTypeDefinition, RestRule};
    use crate::fluids::{Bucket, BucketKind, BlockFluidRules, FluidRules, FluidType, LiquidContainer, PickupRule};
    use crate::game_rules::{GameRuleDefinition, GameRuleKind, IntRule};
    use crate::interactions::{
        AfterBreakRule, AttackRule, CauldronCleaning, CauldronKind, BlockInteraction, CloneRule, DestroyedRule, ExperienceRange, ExplosionRule, ExplosionTrigger, ItemInteraction, ItemNameRule, ItemPlaceRule, ItemUseOnRule, ItemUseRule, PlaceRule, PlacedByRule, ProjectileHitRule, ReplaceRule, SignApplicator, StateInteraction, UseDuration,
        DestroyRule, DropsRule, PlayerDestroyRule, Steering, UseItemRule, UseRule, WillDestroyRule,
    };
    use crate::maps::MapDecorationKind;
    use crate::network::{RegistryTags, SynchronizedRegistry, Tag};
    use crate::insides::{BlockInside, InsideRule, InsideShape, Plate, PlateKind, StepRule};
    use crate::random_ticks::{BonemealRule, PrecipitationRule, RandomTickBlock, RandomTickRule, TreeGrower};
    use crate::redstone::{Instrument, PushReaction, RedstoneBlock, RedstoneRule, RedstoneState};
    use crate::registries::Registry;
    use crate::runtime_id::RuntimeId;
    use crate::slot_ranges::SlotRangeData;
    use crate::spawns::{MobCategory, MonsterSpawnLight, Placement, SpawnCount, SpawnType, Spawner, ValidSpawn};
    use crate::villagers::{PoiTypeData, ProfessionData};

    include!(concat!(env!("OUT_DIR"), "/generated.rs"));
}

pub use generated::{
    BUILD_TIME, DATA_PACK_FORMAT, DATA_PACK_VERSION, MAX_CHUNK_COORDINATE, PREDICATES, PROTOCOL_VERSION, RESOURCE_PACK_VERSION, STABLE,
    TAGS, VERSION_ID, VERSION_NAME, VERSION_SERIES, WORLD_VERSION,
    attribute_ids, damage_tags, damage_type_ids, data_serializers, effect_ids, entity_data_ids, game_rule_ids, packets,
};
