use calcite_data::InsideRule;

use crate::game::Game;
use crate::game::entities::mob::dragon::is_dragon;
use crate::game::entities::slot_items::entity_slots;
use crate::game::entities::{Behavior, Entities, Entity, minecart, vehicle, vibration_source};
use crate::world::game_events::Source;
use crate::world::plates::{CartCargo, CartOccupant, Occupant, Occupants};
use crate::world::redstone::{container_signal, plate_signal};
use crate::world::interaction::is_true;

const POWERED: &str = "powered";

impl Game {
    pub(in crate::game) fn prepare_occupants(&mut self, level: usize) {
        self.apply_cargo_unpacks(level);
        let mut occupants = std::mem::take(&mut self.shared.world.levels[level].occupants);
        occupants.count_carts(|carts| self.count_carts(level, carts));
        self.shared.world.levels[level].occupants = occupants;
    }

    pub(in crate::game) fn count_level_occupants(&mut self, level: usize) {
        let mut occupants = std::mem::take(&mut self.shared.world.levels[level].occupants);
        occupants.count_all(|filled| self.count_occupants(level, filled));
        self.shared.world.levels[level].occupants = occupants;
    }

    pub(in crate::game) fn prepare_tick_occupants(&mut self, level: usize) {
        if self.shared.world.block_ticks_may_run(level) {
            self.prepare_occupants(level);
            return;
        }
        self.apply_cargo_unpacks(level);
        self.shared.world.levels[level].occupants.clear();
    }

    pub(in crate::game) fn settle_cart_reads(&mut self, level: usize) {
        if self.apply_cargo_unpacks(level) {
            self.prepare_occupants(level);
        }
    }

    pub(super) fn press(&mut self, level: usize, pos: [i32; 3], state: calcite_data::BlockState, source: Source) {
        let current = self.shared.world.levels[level].block(pos);
        match state.block().inside_rule() {
            InsideRule::PressurePlate if current == state && plate_signal(state) == 0 => {
                let occupants = self.occupants(level);
                let source = self.online_source(source);
                self.shared.world.levels[level].step_on_plate(pos, state, &occupants, source);
            }
            InsideRule::Button if current == state && state.block().button_clicks().is_some_and(|clicks| clicks.arrows) && !is_true(state, POWERED) => {
                let occupants = self.occupants(level);
                self.shared.world.levels[level].check_button(state, pos, &occupants);
            }
            InsideRule::Tripwire => self.shared.world.levels[level].step_on_wire(pos, state),
            InsideRule::DetectorRail => {
                self.prepare_occupants(level);
                self.shared.world.levels[level].step_on_detector(pos, state);
                self.settle_cart_reads(level);
            }
            _ => {}
        }
    }

    fn occupants(&self, level: usize) -> Occupants {
        let mut occupants = Occupants::default();
        occupants.count_all(|filled| self.count_occupants(level, filled));
        occupants
    }

    fn count_carts(&self, level: usize, carts: &mut Vec<Occupant>) {
        let store = &self.entities[level];
        carts.extend(store.of_kinds(minecart::is_minecart).filter(|entity| !entity.removed && !entity.ignores_block_triggers()).map(|entity| self.occupant(store, entity)));
    }

    fn occupant(&self, store: &Entities, entity: &Entity) -> Occupant {
        Occupant {
            area: entity.body.area(entity.size()),
            position: entity.body.position,
            living: matches!(entity.behavior, Behavior::Mob(_)),
            parts: if is_dragon(entity) { store.limbs_of(entity.id).count() } else { 0 },
            part: false,
            arrow: matches!(entity.behavior, Behavior::Arrow(_)).then(|| self.online_source(vibration_source(entity))),
            cart: minecart::state(entity).map(|cart| CartOccupant { command_successes: cart.command.as_ref().map(|command| command.success_count), cargo: cart_cargo(entity) }),
        }
    }

    fn count_occupants(&self, level: usize, filled: &mut Vec<Occupant>) {
        let store = &self.entities[level];
        let entities = store.all().filter(|entity| !entity.removed && !entity.ignores_block_triggers()).map(|entity| self.occupant(store, entity));
        let players = self
            .in_game()
            .filter(|(_, player)| player.level_index() == level && !player.is_spectator() && !player.is_removed())
            .map(|(_, player)| Occupant { area: player.bounding_box(&self.shared), position: player.position(), living: true, parts: 0, part: false, arrow: None, cart: None });
        let limbs = store.limbs().map(|limb| Occupant { area: limb.body.area(limb.size()), position: limb.body.position, living: false, parts: 0, part: true, arrow: None, cart: None });
        filled.extend(entities);
        filled.extend(players);
        filled.extend(limbs);
    }
}

fn cart_cargo(entity: &Entity) -> Option<CartCargo> {
    let cargo = vehicle::cargo(entity)?;
    Some(match cargo.loot {
        Some(_) => CartCargo::Packed(entity_slots(entity)),
        None => CartCargo::Signal(container_signal(&[&cargo.items])),
    })
}
