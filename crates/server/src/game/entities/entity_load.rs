use calcite_math::JavaFloat;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;

use super::data::{CUSTOM_NAME, CUSTOM_NAME_VISIBLE, GLOWING_FLAG, NO_GRAVITY, SILENT, TICKS_FROZEN};
use super::entity::{Behavior, Entity, pitch};
use super::load_codecs::{custom_data, rotation, tag_list, uuid, vector};
use super::untouched::{CUSTOM_DATA_KEY, CUSTOM_NAME_KEY, TAGS_KEY, Untouched};
use crate::game::component::{self, Decoding};
use crate::game::value_input::Input;
use crate::game::Problems;

const MAX_HORIZONTAL: f64 = 3.000_051_2e7;
const MAX_VERTICAL: f64 = 2.0e7;
const MAX_LOADED_MOTION: f64 = 10.0;
const FULL_TURN: f32 = 360.0;

impl Entity {
    pub fn load(&mut self, tag: &Compound) {
        self.load_reporting(tag, &mut Problems::default());
    }

    pub fn load_reporting(&mut self, tag: &Compound, problems: &mut Problems) {
        self.load_merged(tag, Untouched::NONE, None, problems);
    }

    pub fn load_merged(&mut self, tag: &Compound, untouched: Untouched, beside: Option<&str>, problems: &mut Problems) {
        let mut input = match beside {
            Some(written) => Input::beside(tag, problems, written),
            None => Input::new(tag, problems),
        };
        self.load_placement(&mut input);
        self.load_flags(&mut input, untouched);
        self.load_behavior(&mut input, untouched);
    }

    fn load_placement(&mut self, input: &mut Input) {
        let [x, y, z] = input.read_kept("Pos", vector, Some(self.body.position)).unwrap_or([0.0; 3]);
        let motion = input.read_kept("Motion", vector, Some(self.delta())).unwrap_or([0.0; 3]);
        let rotation = input.read_kept("Rotation", rotation, Some(self.body.rotation)).unwrap_or([0.0; 2]);
        self.body.delta = motion.map(|value| if value.abs() > MAX_LOADED_MOTION { 0.0 } else { value });
        self.body.needs_sync = true;
        self.body.position = [
            x.java_clamp(-MAX_HORIZONTAL, MAX_HORIZONTAL),
            y.java_clamp(-MAX_VERTICAL, MAX_VERTICAL),
            z.java_clamp(-MAX_HORIZONTAL, MAX_HORIZONTAL),
        ];
        self.body.rotation = [rotation[0], pitch(rotation[1])];
        self.body.fall_distance = input.double_kept("fall_distance", 0.0, self.body.fall_distance);
        self.fire_ticks = i32::from(input.short_kept("Fire", 0, self.fire_ticks as i16));
        let air = input.int_kept("Air", self.data.air(), Some(i32::from(self.data.air() as i16)));
        self.data.set_air(air);
        self.body.on_ground = input.boolean_kept("OnGround", false, self.body.on_ground);
        self.invulnerable = input.boolean_kept("Invulnerable", false, self.invulnerable);
        self.invulnerable_time = input.int_kept("invulnerable_time", 0, (self.invulnerable_time > 0).then_some(self.invulnerable_time));
        self.portal_cooldown = input.int_kept("PortalCooldown", 0, Some(self.portal_cooldown));
        if let Some(uuid) = input.read_kept("UUID", uuid, Some(self.uuid)) {
            self.uuid = uuid;
            self.refresh_uuid_key();
        }
        let [y_rot, x_rot] = self.body.rotation;
        self.body.rotation = [y_rot % FULL_TURN, pitch(x_rot % FULL_TURN)];
    }

    fn load_flags(&mut self, input: &mut Input, untouched: Untouched) {
        if !untouched.keeps(CUSTOM_NAME_KEY) {
            self.custom_name = input.read_kept(CUSTOM_NAME_KEY, |name| component::decode(&Decoding::new(), name), None);
            self.name_settled = false;
            let name = self.custom_name.as_ref().map(component::encode);
            self.data.set(CUSTOM_NAME, EntityValue::Name(name));
        }
        let visible = input.boolean_kept("CustomNameVisible", false, self.data.boolean(CUSTOM_NAME_VISIBLE));
        self.data.set(CUSTOM_NAME_VISIBLE, EntityValue::Bool(visible));
        let silent = input.boolean_kept("Silent", false, self.data.boolean(SILENT));
        self.data.set(SILENT, EntityValue::Bool(silent));
        let no_gravity = input.boolean_kept("NoGravity", false, self.data.boolean(NO_GRAVITY));
        self.data.set(NO_GRAVITY, EntityValue::Bool(no_gravity));
        self.glowing_tag = input.boolean_kept("Glowing", false, self.glowing_tag);
        self.data.set_flag(GLOWING_FLAG, self.glowing_tag);
        let frozen = self.data.int(TICKS_FROZEN);
        let frozen = input.int_kept("TicksFrozen", 0, (frozen > 0).then_some(frozen));
        self.data.set(TICKS_FROZEN, EntityValue::Int(frozen));
        self.has_visual_fire = input.boolean_kept("HasVisualFire", false, self.has_visual_fire);
        if untouched.keeps(CUSTOM_DATA_KEY) {
            if let Some(Tag::Compound(data)) = &mut self.custom_data {
                *data = std::mem::take(data).into_java_order();
            }
        } else {
            self.custom_data = input.read_kept(CUSTOM_DATA_KEY, custom_data, None).map(Tag::Compound);
        }
        if !untouched.keeps(TAGS_KEY) {
            let tags = input.read_kept(TAGS_KEY, tag_list, None).unwrap_or_default();
            if *self.tags != *tags {
                for old in self.tags.iter().filter(|old| !tags.contains(old)) {
                    super::tag_index::note_tag_loss(old);
                }
                super::tag_index::note_tags(self.id, tags.iter().filter(|tag| !self.tags.contains(tag)).map(String::as_str));
            }
            self.tags = super::tag_set::TagSet::new(tags);
        }
        self.pending_team = input.string("Team").map(Box::from);
    }

    fn load_behavior(&mut self, input: &mut Input, untouched: Untouched) {
        let tag = input.tag;
        match &mut self.behavior {
            Behavior::Item(item) => {
                if !item.load(input, &mut self.data) {
                    self.removed = true;
                }
            }
            Behavior::Orb(orb) => orb.load(input, &mut self.data),
            Behavior::Falling(falling) => falling.load(input),
            Behavior::Tnt(tnt) => tnt.load(input, &mut self.data),
            Behavior::Projectile(projectile) => projectile.load(input, self.kind, &mut self.data),
            Behavior::Cloud(cloud) => self.tick_count = cloud.load(tag, &mut self.data, input.problems),
            Behavior::Arrow(arrow) => arrow.load(input, &mut self.data),
            Behavior::Hook(_) | Behavior::Lightning(_) | Behavior::Marker | Behavior::Limb(_) => {}
            Behavior::Crystal => super::crystal::load(input, &mut self.data),
            Behavior::Fangs(fangs) => fangs.load(input),
            Behavior::ItemSpawner(spawner) => spawner.load(input, &mut self.data),
            Behavior::Eye(eye) => eye.load(input, &mut self.data),
            Behavior::Mob(mob) => {
                let y_rot = self.body.rotation[0];
                mob.set_head(&mut self.body, y_rot);
                mob.living.y_body_rot = self.body.rotation[0];
                super::mob_problems::report(self.kind, mob, input);
                mob.load((self.tick_count, self.body.block_position()), tag, &mut self.data, &mut self.random);
                match &mut mob.kind {
                    super::mob::MobKind::ArmorStand(stand) => return stand.load(tag, &mut self.data, &mut self.no_physics),
                    super::mob::MobKind::Mannequin(mannequin) => return mannequin.load(tag, &mut self.data),
                    _ => {}
                }
                self.leash = super::leash::Leash::load(tag);
                if let super::mob::MobKind::Rabbit(_) = mob.kind {
                    let variant = super::mob::rabbit_variant(&self.data);
                    super::mob::set_rabbit_variant(self, variant);
                }
                super::mob::zombie_villager::resume_conversion(self);
            }
            Behavior::Knot(_) => {}
            Behavior::Frame(_) => super::hanging::frame::load(self, input),
            Behavior::Painting(_) => super::hanging::painting::load(self, input),
            Behavior::Cushion(_) => super::cushion::load(self, input),
            Behavior::Interaction(_) => super::interaction::load(self, input),
            Behavior::Display(_) => super::display::load(self, input, untouched),
            Behavior::Boat(_) => super::boat::load(self, input),
            Behavior::Minecart(_) => super::minecart::load(self, input),
        }
    }
}
