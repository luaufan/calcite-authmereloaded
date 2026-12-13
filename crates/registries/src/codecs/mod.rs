macro_rules! int_provider {
    ($min:expr, $max:expr) => {
        crate::schema::Schema::Custom(&crate::codecs::int_providers::IntProvider::within($min, $max))
    };
}

macro_rules! float_provider {
    ($min:expr, $max:expr) => {
        crate::schema::Schema::Custom(&crate::codecs::float_providers::FloatProvider::within($min, $max))
    };
}

pub mod attribute_values;
pub mod attributes;
pub mod biome;
pub mod feature_domain;
pub mod block_predicates;
pub mod block_states;
pub mod block_sound_set;
pub mod block_transformer;
pub mod bounds;
pub mod carvers;
pub mod chat_type;
pub mod checked;
pub mod climate;
pub mod colors;
pub mod common;
pub mod component_predicates;
pub mod components;
pub mod context_numbers;
pub mod damage_type;
pub mod density_function;
pub mod dialog;
pub mod dimension_type;
pub mod enchantment;
pub mod dispense_behavior;
pub mod enchantment_effects;
pub mod enchantment_providers;
pub mod feature_configs;
pub mod feature_parts;
pub mod features;
pub mod float_providers;
pub mod game_tests;
pub mod height_providers;
pub mod int_providers;
pub mod keyed;
pub mod level_values;
pub mod loot_conditions;
pub mod loot_validation;
pub mod materials;
pub mod noise;
pub mod noise_settings;
pub mod particles;
pub mod placements;
pub mod positions;
pub mod pools;
pub mod processors;
pub mod rule_tests;
pub mod predicates;
pub mod presets;
pub mod promoted;
pub mod ranges;
pub mod simple;
pub mod state_providers;
pub mod structure_sets;
pub mod structures;
pub mod sulfur_cube;
pub mod timeline;
pub mod tree_parts;
pub mod trees;
pub mod trades;
pub mod trial_spawner;
pub mod value_effects;
pub mod variants;
