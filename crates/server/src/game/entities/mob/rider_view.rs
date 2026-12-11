use calcite_ai::brain::behaviors::RiderView;

use super::nether::{NetherCtx, piglin_seat};
use super::view::MobCtx;
use crate::game::entities::tick::Effect;
use crate::game::entities::{can_add_passenger, could_accept_passenger};

fn carried_by(ctx: &MobCtx<'_>, vehicle: i32) -> bool {
    let mut next = Some(vehicle);
    while let Some(id) = next {
        if id == ctx.id {
            return true;
        }
        next = ctx.store.get(id).and_then(|entity| entity.vehicle);
    }
    false
}

impl RiderView for MobCtx<'_> {
    fn vehicle(&self) -> Option<i32> {
        self.vehicle
    }

    fn start_riding(&mut self, vehicle: i32) {
        let baby_piglin = self.baby && matches!(self.nether, Some(NetherCtx::Piglin(_)));
        let vehicle = piglin_seat(self.store, baby_piglin, vehicle);
        let Some(carrier) = self.store.get(vehicle) else {
            return;
        };
        if self.vehicle == Some(vehicle) || !could_accept_passenger(carrier) || carried_by(self, vehicle) || self.boarding_cooldown > 0 || !can_add_passenger(carrier) {
            return;
        }
        if self.vehicle.is_some() {
            self.stop_riding();
        }
        self.vehicle = Some(vehicle);
        self.passenger = true;
        self.strike(Effect::Board(vehicle));
    }

    fn stop_riding(&mut self) {
        if self.vehicle.take().is_some() {
            self.passenger = false;
            self.strike(Effect::Alight);
        }
    }
}
