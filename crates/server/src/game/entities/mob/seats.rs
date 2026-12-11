use calcite_data::EntityTypeDefinition;

use super::aquatic::{Aquatic, FishKind};
use super::equine::CAMEL_SITTING_POSE;
use super::fauna::Fauna;
use super::golem::Golem;
use super::nether::Nether;
use super::ageable::DEFAULT_BABY_SCALE;
use super::{MobKind, MobState};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;

const SLEEPING_HEIGHT: f32 = 0.2;
const ARMADILLO_BABY_SCALE: f32 = 0.6;
const HUMANOID_BABY_HEIGHT: f32 = 0.98;
const PIG_BABY_SEAT: f32 = 0.5;
const COW_BABY_SEAT: f32 = 0.75;
const SHEEP_BABY_SEAT: f32 = 0.5625;
const CHICKEN_BABY_SEAT: f32 = 0.375;
const RABBIT_BABY_HEIGHT: f32 = 0.4;
const GOAT_BABY_SEAT: f32 = 0.531_25;
const AXOLOTL_BABY_SEAT: f32 = 0.1875;
const NAUTILUS_BABY_SEAT: f32 = 0.5;
const SQUID_BABY_HEIGHT: f32 = 0.5;
const DOLPHIN_BABY_SEAT: f32 = 0.3125;
const WOLF_BABY_SEAT: f32 = 0.4375;
const TURTLE_BABY_SEAT_BACK: f32 = -0.25;
const TURTLE_BABY_SCALE: f32 = 0.3;
const FELINE_BABY_SEAT: f32 = 0.3125;
const FOX_BABY_SEAT: f32 = 0.375;
const POLAR_BEAR_BABY_SEAT: f32 = 0.625;
const PANDA_BABY_SEAT: f32 = 0.5625;
const STRIDER_BABY_SEAT: f32 = 0.656_25;
const HOGLIN_BABY_SEAT: f32 = 0.875;
const CAMEL_BABY_HEIGHT: f32 = 1.4;
const CAMEL_BABY_SITTING_HEIGHT: f32 = 0.425;
const CAMEL_SITTING_DROP: f32 = 1.43;
const SNIFFER_DIGGING_DROP: f32 = 0.4;
const WARDEN_HIDDEN_HEIGHT: f32 = 1.0;

pub struct Seats {
    points: Vec<[f64; 3]>,
    fixed: bool,
}

impl Seats {
    fn of_type(definition: &EntityTypeDefinition) -> Seats {
        Seats { points: definition.passengers.to_vec(), fixed: definition.fixed }
    }

    fn at(up: f32, back: f32) -> Seats {
        Seats { points: vec![[0.0, f64::from(up), f64::from(back)]], fixed: false }
    }

    fn top(height: f32) -> Seats {
        Seats::at(height, 0.0)
    }

    fn fixed(mut self) -> Seats {
        self.fixed = true;
        self
    }

    fn scaled(mut self, across: f32, up: f32) -> Seats {
        if self.fixed || (across == 1.0 && up == 1.0) {
            return self;
        }
        let factors = [f64::from(across), f64::from(up), f64::from(across)];
        for point in &mut self.points {
            *point = [0, 1, 2].map(|axis| point[axis] * factors[axis]);
        }
        self
    }

    fn grown(self, scale: f32) -> Seats {
        self.scaled(scale, scale)
    }

    fn point(&self, index: usize) -> [f64; 3] {
        self.points[index.min(self.points.len() - 1)]
    }

    pub fn average(&self) -> [f64; 3] {
        let share = f64::from(1.0 / self.points.len() as f32);
        let sum = self.points.iter().fold([0.0; 3], |sum, point| [0, 1, 2].map(|axis| sum[axis] + point[axis]));
        sum.map(|axis| axis * share)
    }
}

impl MobState {
    pub fn seats(&self, definition: &EntityTypeDefinition, data: &SynchedData) -> Seats {
        self.seats_grown(definition, data, self.sanitize_scale(self.living.applied_scale))
    }

    pub fn riding_seat(&self, definition: &EntityTypeDefinition, data: &SynchedData, index: usize) -> [f64; 3] {
        self.seats_grown(definition, data, self.scale()).point(index)
    }

    fn seats_grown(&self, definition: &EntityTypeDefinition, data: &SynchedData, scale: f32) -> Seats {
        if data.pose() == crate::game::entities::mob_sleep::SLEEPING {
            return Seats::top(SLEEPING_HEIGHT).fixed();
        }
        self.default_seats(definition, data).grown(scale)
    }

    fn default_seats(&self, definition: &EntityTypeDefinition, data: &SynchedData) -> Seats {
        let of_type = Seats::of_type(definition);
        let baby = self.baby();
        match &self.kind {
            MobKind::ArmorStand(stand) if stand.marker() => return Seats::top(0.0).fixed(),
            MobKind::Mannequin(_) => {
                let seats = Seats::top(super::mannequin::dimensions(data).height);
                return if super::mannequin::dying(data) { seats.fixed() } else { seats };
            }
            MobKind::Goat(_) => {
                let seats = if baby { Seats::top(GOAT_BABY_SEAT) } else { of_type };
                return if data.pose() == super::goat::LONG_JUMPING_POSE { seats.grown(super::goat::LONG_JUMPING_SCALE) } else { seats };
            }
            MobKind::Equine(horse) if horse.breed.camel() => {
                return match (data.pose() == CAMEL_SITTING_POSE, baby) {
                    (true, true) => Seats::top(CAMEL_BABY_SITTING_HEIGHT),
                    (true, false) => Seats::top(definition.height - CAMEL_SITTING_DROP),
                    (false, true) => Seats::top(CAMEL_BABY_HEIGHT),
                    (false, false) => of_type,
                };
            }
            MobKind::Sniffer(_) => {
                let age = if baby { DEFAULT_BABY_SCALE } else { 1.0 };
                let seats = if super::sniffer::digging(data) { Seats::top(definition.height - SNIFFER_DIGGING_DROP) } else { of_type };
                return seats.grown(age);
            }
            MobKind::Aquatic(Aquatic::Fish(fish)) => {
                return match fish.kind {
                    FishKind::Salmon => of_type.grown(super::aquatic::salmon_scale(data)),
                    FishKind::Pufferfish => of_type.grown(super::aquatic::pufferfish_scale(data)),
                    FishKind::Cod | FishKind::TropicalFish | FishKind::Tadpole(_) => of_type,
                };
            }
            MobKind::Hostile(hostile) if hostile.buried(data) => return Seats::top(WARDEN_HIDDEN_HEIGHT).fixed(),
            MobKind::Hostile(hostile) if let Some(scale) = hostile.grown_by(data) => return of_type.grown(scale),
            MobKind::Golem(Golem::Shulker(shulker)) => return of_type.scaled(1.0, shulker.height_factor(data)),
            _ => {}
        }
        if !baby {
            return of_type;
        }
        match &self.kind {
            MobKind::Pig(_) => Seats::top(PIG_BABY_SEAT),
            MobKind::Cow(_) | MobKind::Mooshroom(_) => Seats::top(COW_BABY_SEAT),
            MobKind::Sheep(_) => Seats::top(SHEEP_BABY_SEAT),
            MobKind::Chicken(_) => Seats::top(CHICKEN_BABY_SEAT),
            MobKind::Rabbit(_) => Seats::top(RABBIT_BABY_HEIGHT),
            MobKind::Armadillo(_) => of_type.grown(ARMADILLO_BABY_SCALE),
            MobKind::Axolotl(_) => Seats::top(AXOLOTL_BABY_SEAT),
            MobKind::Nautilus(_) => Seats::top(NAUTILUS_BABY_SEAT),
            MobKind::Zombie(_) | MobKind::Villager(_) | MobKind::Nether(Nether::Piglin(_)) => Seats::top(HUMANOID_BABY_HEIGHT),
            MobKind::Aquatic(Aquatic::Squid(_)) => Seats::top(SQUID_BABY_HEIGHT),
            MobKind::Aquatic(Aquatic::Dolphin(_)) => Seats::top(DOLPHIN_BABY_SEAT),
            MobKind::Fauna(Fauna::Wolf(_)) => Seats::top(WOLF_BABY_SEAT),
            MobKind::Fauna(Fauna::Turtle(_)) => Seats::at(definition.height, TURTLE_BABY_SEAT_BACK).grown(TURTLE_BABY_SCALE),
            MobKind::Fauna(Fauna::Cat(_) | Fauna::Ocelot(_)) => Seats::top(FELINE_BABY_SEAT),
            MobKind::Fauna(Fauna::Fox(_)) => Seats::top(FOX_BABY_SEAT),
            MobKind::Fauna(Fauna::PolarBear(_)) => Seats::top(POLAR_BEAR_BABY_SEAT),
            MobKind::Fauna(Fauna::Panda(_)) => Seats::top(PANDA_BABY_SEAT),
            MobKind::Equine(horse) => Seats { points: vec![horse.breed.baby_seat()], fixed: false },
            MobKind::Nether(Nether::Strider(_)) => Seats::top(STRIDER_BABY_SEAT),
            MobKind::Nether(Nether::Hoglin(_) | Nether::Zoglin(_)) => Seats::top(HOGLIN_BABY_SEAT),
            MobKind::HappyGhast(_) => of_type.grown(super::happy_ghast::BABY_SCALE),
            _ => of_type.grown(DEFAULT_BABY_SCALE),
        }
    }
}

pub fn drop_offset(entity: &Entity) -> [f64; 3] {
    let definition = entity.definition();
    let seats = match super::state(entity) {
        Some(mob) => mob.seats(definition, &entity.data),
        None => Seats::of_type(definition),
    };
    seats.average()
}
