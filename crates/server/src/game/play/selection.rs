use calcite_items::EquipmentSlot;
use calcite_java::format_fixed;

use super::PlayListener;
use super::combat::Attackers;
use super::attributes::Attributes;
use crate::game::Shared;
use crate::physics::{Aabb, Dimensions};

const GAME_TYPE_NAMES: [&str; 4] = ["SURVIVAL", "CREATIVE", "ADVENTURE", "SPECTATOR"];
const PERMISSION_NAMES: [&str; 5] = ["none", "moderator", "gamemaster", "admin", "owner"];
const INPUT_FORWARD: u8 = 1;
const INPUT_BACKWARD: u8 = 2;
const INPUT_LEFT: u8 = 4;
const INPUT_RIGHT: u8 = 8;

impl PlayListener {
    pub fn level_index(&self) -> usize {
        self.level
    }

    pub fn life(&self) -> u32 {
        self.life
    }

    pub fn uuid(&self) -> u128 {
        self.profile.id
    }

    pub fn profile_name(&self) -> &str {
        &self.profile.name
    }

    pub fn position(&self) -> [f64; 3] {
        self.movement.body.position
    }

    pub fn take_unplaced(&mut self) -> bool {
        self.movement.body.take_unplaced()
    }

    pub fn debug_info(&self, shared: &Shared) -> String {
        let [x, y, z] = self.position().map(|axis| format_fixed(axis, 2));
        let permission = PERMISSION_NAMES[usize::from(shared.players.op_level(self.profile.id).min(4))];
        format!(
            "ServerPlayer{{name={}, id={}, pos=[{x},{y},{z}], mode={}, permission={permission}, level=ServerLevel[{}], debug={}}}",
            self.profile.name,
            self.entity_id,
            GAME_TYPE_NAMES[usize::from(self.game_mode)],
            shared.world.data.level_name,
            self.debug.print()
        )
    }

    pub fn described(&self, shared: &Shared) -> String {
        let [x, y, z] = self.position().map(|axis| format_fixed(axis, 2));
        format!(
            "ServerPlayer['{}'/{}, l='ServerLevel[{}]', x={x}, y={y}, z={z}]",
            self.profile.name, self.entity_id, shared.world.data.level_name
        )
    }

    pub fn fall_distance(&self) -> f64 {
        self.movement.body.fall_distance
    }

    pub fn silent(&self) -> bool {
        self.entity_data.silent()
    }

    pub fn flying(&self) -> bool {
        self.entity_data.fall_flying() || self.abilities.flying()
    }

    pub fn last_attacker(&self) -> Option<u128> {
        self.combat.last_hurt_by_mob.map(|(uuid, _)| uuid)
    }

    pub fn last_player_attacker(&self) -> Option<u128> {
        self.combat.last_hurt_by_player.map(|(uuid, _)| uuid)
    }

    pub fn tracked_attackers(&self) -> Vec<u128> {
        self.combat.tracker.attacker_uuids()
    }

    pub fn set_attackers(&mut self, attackers: Attackers) {
        self.combat.tracker.refresh_attackers(&attackers.tracked);
        self.combat.attackers = attackers;
    }

    pub fn known_movement(&self) -> [f64; 3] {
        self.movement.known_movement()
    }

    pub fn rotation(&self) -> [f32; 2] {
        self.movement.body.rotation
    }

    pub fn head_yaw(&self) -> f32 {
        self.movement.body.head
    }

    pub fn head_rotation(&self) -> f32 {
        self.movement.body.head
    }

    pub fn attributes(&self) -> &Attributes {
        &self.attributes
    }

    pub fn attributes_mut(&mut self) -> &mut Attributes {
        &mut self.attributes
    }

    pub fn experience_level(&self) -> i32 {
        self.vitals.experience_level()
    }

    pub fn hand_items(&self) -> [u32; 2] {
        [EquipmentSlot::MainHand, EquipmentSlot::OffHand]
            .map(|slot| self.inventory.item_by_slot(slot).filter(|stack| stack.count > 0).map_or(0, |stack| stack.item))
    }

    pub fn selected_hotbar_slot(&self) -> u8 {
        self.inventory.selected_slot() as u8
    }

    pub fn head_item(&self) -> u32 {
        self.inventory.item_by_slot(EquipmentSlot::Head).filter(|stack| stack.count > 0).map_or(0, |stack| stack.item)
    }

    pub fn shift_key_down(&self) -> bool {
        self.entity_data.shift_key_down()
    }

    pub fn veil(&self) -> Option<crate::game::entities::mob::Veil> {
        let worn: Vec<(EquipmentSlot, calcite_items::ItemStack)> =
            EquipmentSlot::VALUES.iter().filter_map(|&slot| self.inventory.item_by_slot(slot).filter(|stack| !stack.is_empty()).map(|stack| (slot, stack.clone()))).collect();
        if !worn.iter().any(|(_, stack)| stack.has_mob_visibility()) {
            return None;
        }
        let flags = (self.shift_key_down(), self.entity_data.invisible());
        Some(crate::game::entities::mob::Veil { id: self.entity_id(), flags, worn })
    }

    pub fn target_visibility(&self) -> f64 {
        let flags = (self.shift_key_down(), self.entity_data.invisible());
        crate::game::entities::mob::visibility(flags, |slot| self.inventory.item_by_slot(slot), None)
    }

    pub fn move_intent(&self) -> [f64; 3] {
        let pressed = |bit: u8| self.last_input & bit != 0;
        let axis = |positive: u8, negative: u8| if pressed(positive) == pressed(negative) { 0.0 } else if pressed(positive) { 1.0 } else { -1.0 };
        let input = [axis(INPUT_LEFT, INPUT_RIGHT), 0.0, axis(INPUT_FORWARD, INPUT_BACKWARD)];
        super::body::input_vector(input, 1.0, self.rotation()[0])
    }

    pub fn drives_forward(&self) -> bool {
        self.last_input & INPUT_FORWARD != 0 && self.last_input & INPUT_BACKWARD == 0
    }

    pub fn is_alive(&self) -> bool {
        self.entity_data.health() > 0.0
    }

    pub fn bounding_box(&self, shared: &Shared) -> Aabb {
        self.movement.body.area(self.dimensions(shared))
    }

    pub fn dimensions(&self, shared: &Shared) -> Dimensions {
        self.entity_data
            .pose()
            .dimensions(&shared.settings.play.poses, self.dimension_scale)
    }

    pub(super) fn set_pose(&mut self, pose: super::pose::Pose) {
        if self.entity_data.pose() != pose {
            self.entity_data.set_pose(pose);
            self.refresh_dimensions();
        }
    }

    pub(super) fn refresh_dimensions(&mut self) {
        self.dimension_scale = self.attributes.scale();
    }

    pub fn block_center_within(&self, point: [f64; 3], range: f64) -> bool {
        self.movement.body.block_center_within(point, range)
    }

    pub fn eye_height(&self, shared: &Shared) -> f64 {
        f64::from(self.dimensions(shared).eye_height)
    }

    pub fn entity_tags(&self) -> Vec<&str> {
        self.carried.entity_tags()
    }

    pub fn matches_tag(&self, tag: &str) -> bool {
        self.carried.matches_tag(tag)
    }

    pub fn add_tag(&mut self, tag: &str) -> bool {
        self.carried.add_tag(tag)
    }

    pub fn remove_tag(&mut self, tag: &str) -> bool {
        self.carried.remove_tag(tag)
    }

    pub fn advancement_done(&self, advancement: &str) -> Option<bool> {
        let id = self.advancements.id_of(advancement)?;
        Some(self.advancements.is_done(id))
    }

    pub fn criterion_done(&self, advancement: &str, criterion: &str) -> Option<bool> {
        let id = self.advancements.id_of(advancement)?;
        self.advancements.criterion_done(id, criterion)
    }
}
