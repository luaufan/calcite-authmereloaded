use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const UNIQUIFIER_START: i64 = 8_682_522_807_148_012;
const UNIQUIFIER_MULTIPLIER: i64 = 1_181_783_497_276_652_981;

static UNIQUIFIER: AtomicI64 = AtomicI64::new(UNIQUIFIER_START);
static FIXED: OnceLock<bool> = OnceLock::new();
static SEEDED_ENTITIES: OnceLock<bool> = OnceLock::new();

pub fn unique_seed() -> i64 {
    let previous = UNIQUIFIER
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            Some(current.wrapping_mul(UNIQUIFIER_MULTIPLIER))
        })
        .expect("the update always succeeds");
    if *FIXED.get_or_init(|| std::env::var_os("CALCITE_FIXED_SEEDS").is_some()) {
        return previous.wrapping_mul(UNIQUIFIER_MULTIPLIER);
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos() as i64);
    previous.wrapping_mul(UNIQUIFIER_MULTIPLIER) ^ nanos
}

pub fn seeded_entities() -> bool {
    *SEEDED_ENTITIES.get_or_init(|| std::env::var_os("CALCITE_SEEDED_ENTITIES").is_some())
}

pub fn shuffle_seed() -> i64 {
    let seed = unique_seed();
    if seeded_entities() {
        return 0;
    }
    seed
}

pub fn seed_entity(random: &mut crate::LegacyRandom, id: i32) {
    if seeded_entities() {
        crate::RandomSource::set_seed(random, i64::from(id));
    }
}

pub fn seed_fixed(random: &mut crate::LegacyRandom, seed: i64) {
    if seeded_entities() {
        crate::RandomSource::set_seed(random, seed);
    }
}
