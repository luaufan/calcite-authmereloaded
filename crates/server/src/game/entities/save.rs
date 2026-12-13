use calcite_java::JavaHashSet;
use calcite_nbt::{Compound, Tag};

use super::data::{CUSTOM_NAME_VISIBLE, NO_GRAVITY, SILENT, TICKS_FROZEN};
use super::Entities;
use super::entity::{Behavior, Entity};
use super::untouched::Untouched;
use crate::game::component;

const POS: &str = "Pos";
const PASSENGERS: &str = "Passengers";
const BASE_KEYS: &[&str] = &[
    "id",
    POS,
    "Motion",
    "Rotation",
    "fall_distance",
    "Fire",
    "Air",
    "OnGround",
    "Invulnerable",
    "PortalCooldown",
    "invulnerable_time",
    "UUID",
    "CustomName",
    "CustomNameVisible",
    "Silent",
    "NoGravity",
    "Glowing",
    "TicksFrozen",
    "HasVisualFire",
    "Tags",
    "data",
    PASSENGERS,
];

#[derive(Clone, Copy)]
pub enum Fields<'a> {
    All,
    Key(&'a str),
    KeysOf(&'a Compound),
    Merging(&'a str, Untouched),
}

impl Fields<'_> {
    pub(in crate::game) fn wants(self, key: &str) -> bool {
        match self {
            Fields::All => true,
            Fields::Key(wanted) => wanted == key,
            Fields::KeysOf(pattern) => pattern.contains_key(key),
            Fields::Merging(skipped, untouched) => skipped != key && !untouched.keeps(key),
        }
    }

    fn wants_beyond_base(self) -> bool {
        match self {
            Fields::All | Fields::Merging(..) => true,
            Fields::Key(wanted) => !BASE_KEYS.contains(&wanted),
            Fields::KeysOf(pattern) => pattern.keys().any(|key| !BASE_KEYS.contains(&key)),
        }
    }
}

fn doubles(values: [f64; 3]) -> Tag {
    Tag::List(values.iter().map(|&value| Tag::Double(value)).collect())
}

impl Entities {
    pub fn save_root(&self, id: i32) -> Option<Compound> {
        let entity = self.get(id)?;
        if entity.vehicle.is_some() { None } else { self.save_with_passengers(entity) }
    }

    pub fn save_without_id(&self, id: i32) -> Option<Compound> {
        let entity = self.get(id)?;
        self.save_passengers(entity, self.save_seated(entity, false, None)?)
    }

    pub fn save_last_forgotten(&self, id: i32) -> Option<Compound> {
        self.save_seated(self.last_forgotten(id)?, false, None)
    }

    pub fn data_to_match(&self, id: i32, fields: Fields) -> Option<Compound> {
        let entity = self.get(id)?;
        let tag = self.save_seated(entity, false, Some(fields))?;
        if fields.wants(PASSENGERS) { self.save_passengers(entity, tag) } else { Some(tag) }
    }

    pub fn untouched_beside(&self, id: i32, written: &str) -> Untouched {
        self.get(id).map_or(Untouched::NONE, |entity| Untouched::beside(entity, written))
    }

    pub fn reloads_beside(&self, id: i32, written: &str, untouched: Untouched) -> bool {
        self.get(id).is_some_and(|entity| untouched.reloads_beside(entity, written))
    }

    pub fn custom_data_to_match(&self, id: i32) -> Option<Option<&Compound>> {
        let entity = self.get(id)?;
        entity.saves().then(|| entity.custom_compound().filter(|data| !data.is_empty()))
    }

    pub fn take_custom_data(&mut self, id: i32) -> Option<Option<Tag>> {
        let entity = self.get_mut(id)?;
        entity.saves().then(|| entity.custom_data.take())
    }

    pub fn restore_custom_data(&mut self, id: i32, data: Option<Tag>) {
        if let Some(entity) = self.get_mut(id) {
            entity.custom_data = data;
        }
    }

    pub fn custom_tag_to_match(&self, id: i32) -> Option<Option<&Tag>> {
        let entity = self.get(id)?;
        entity.saves().then(|| entity.custom_data.as_ref().filter(|data| !matches!(data, Tag::Compound(data) if data.is_empty())))
    }

    fn save_seated(&self, entity: &Entity, with_id: bool, unordered: Option<Fields>) -> Option<Compound> {
        let mut tag = match unordered {
            Some(fields) => entity.unordered_fields(with_id, fields)?,
            None => entity.save_fields(with_id)?,
        };
        if let Some(vehicle) = entity.vehicle.filter(|_| unordered.is_none_or(|fields| fields.wants(POS))).and_then(|vehicle| self.member_or_limb(vehicle)) {
            let [x, _, z] = vehicle.body.position;
            tag.insert(POS.to_owned(), doubles([x, entity.body.position[1], z]));
        }
        Some(tag)
    }

    pub fn passengers_tag(&self, id: i32) -> Option<Tag> {
        self.get(id).and_then(|entity| self.save_passengers(entity, Compound::new())).and_then(|mut found| found.remove("Passengers"))
    }

    fn save_with_passengers(&self, entity: &Entity) -> Option<Compound> {
        self.save_passengers(entity, self.save_seated(entity, true, None)?)
    }

    fn save_passengers(&self, entity: &Entity, mut tag: Compound) -> Option<Compound> {
        if entity.passengers.is_empty() {
            return Some(tag);
        }
        let passengers: Vec<Tag> = entity
            .passengers
            .iter()
            .filter_map(|id| self.member_or_limb(*id))
            .filter_map(|passenger| self.save_with_passengers(passenger))
            .map(Tag::Compound)
            .collect();
        let none_saved = passengers.is_empty();
        tag.insert(PASSENGERS.to_owned(), Tag::List(passengers));
        if none_saved {
            tag.remove(PASSENGERS);
        }
        Some(tag)
    }
}

impl Entity {
    pub fn save_alone(&self) -> Option<Compound> {
        self.save_fields(true)
    }

    pub(in crate::game) fn save_fields(&self, with_id: bool) -> Option<Compound> {
        self.unordered_fields(with_id, Fields::All).map(Compound::into_java_order)
    }

    fn saves(&self) -> bool {
        !self.removed && self.definition().serialize
    }

    pub(in crate::game) fn unordered_fields(&self, with_id: bool, fields: Fields) -> Option<Compound> {
        if !self.saves() {
            return None;
        }
        let definition = self.definition();
        let mut tag = Compound::new();
        let mut put = |key: &str, value: Tag| {
            if fields.wants(key) {
                tag.insert(key.to_owned(), value);
            }
        };
        if with_id {
            put("id", Tag::String(definition.name.to_owned()));
        }
        if fields.wants(POS) {
            put(POS, doubles(self.body.position));
        }
        if fields.wants("Motion") {
            put("Motion", doubles(self.delta()));
        }
        if fields.wants("Rotation") {
            put("Rotation", Tag::List(self.body.rotation.iter().map(|&value| Tag::Float(value)).collect()));
        }
        put("fall_distance", Tag::Double(self.body.fall_distance));
        put("Fire", Tag::Short(self.fire_ticks as i16));
        put("Air", Tag::Short(self.data.air() as i16));
        put("OnGround", Tag::Byte(i8::from(self.body.on_ground)));
        put("Invulnerable", Tag::Byte(i8::from(self.invulnerable)));
        put("PortalCooldown", Tag::Int(self.portal_cooldown));
        if self.invulnerable_time > 0 {
            put("invulnerable_time", Tag::Int(self.invulnerable_time));
        }
        if fields.wants("UUID") {
            put("UUID", Tag::from_uuid(self.uuid));
        }
        if let Some(name) = self.custom_name.as_ref().filter(|_| fields.wants("CustomName")) {
            put("CustomName", component::encode(name));
        }
        let flags = [
            ("CustomNameVisible", self.data.boolean(CUSTOM_NAME_VISIBLE)),
            ("Silent", self.data.boolean(SILENT)),
            ("NoGravity", self.data.boolean(NO_GRAVITY)),
            ("Glowing", self.glowing_tag),
        ];
        for (key, on) in flags {
            if on {
                put(key, Tag::Byte(1));
            }
        }
        let frozen = self.data.int(TICKS_FROZEN);
        if frozen > 0 {
            put("TicksFrozen", Tag::Int(frozen));
        }
        if self.has_visual_fire {
            put("HasVisualFire", Tag::Byte(1));
        }
        if !self.tags.is_empty() && fields.wants("Tags") {
            let mut tags = JavaHashSet::default();
            for name in self.tags.iter() {
                tags.insert(name.clone());
            }
            put("Tags", Tag::List(tags.iter().map(|name| Tag::String(name.clone())).collect()));
        }
        if let Some(data) = self.custom_compound().filter(|data| !data.is_empty() && fields.wants("data")) {
            put("data", Tag::Compound(data.clone()));
        }
        if !fields.wants_beyond_base() {
            return Some(tag);
        }
        match &self.behavior {
            Behavior::Item(item) => {
                put("Health", Tag::Short(item.health as i16));
                put("Age", Tag::Short(item.age as i16));
                put("PickupDelay", Tag::Short(item.pickup_delay as i16));
                if let Some(thrower) = item.thrower {
                    put("Thrower", Tag::from_uuid(thrower));
                }
                if let Some(target) = item.target {
                    put("Owner", Tag::from_uuid(target));
                }
                if !item.stack.is_empty() {
                    put("Item", item.stack.encode());
                }
            }
            Behavior::Orb(orb) => {
                put("Health", Tag::Short(orb.health as i16));
                put("Age", Tag::Short(orb.age as i16));
                put("Value", Tag::Short(orb.value as i16));
                put("Count", Tag::Int(orb.count));
            }
            Behavior::Falling(falling) => falling.save(&mut put),
            Behavior::Tnt(tnt) => tnt.save(&self.data, &mut put),
            Behavior::Projectile(projectile) => projectile.save(&self.data, &mut put),
            Behavior::Cloud(cloud) => cloud.save(&self.data, self.tick_count, &mut put),
            Behavior::Arrow(arrow) => arrow.save(&self.data, &mut put),
            Behavior::Hook(_) | Behavior::Lightning(_) | Behavior::Marker | Behavior::Limb(_) => {}
            Behavior::Crystal => super::crystal::save(&self.data, &mut put),
            Behavior::Fangs(fangs) => fangs.save(&mut put),
            Behavior::ItemSpawner(spawner) => spawner.save(&mut put),
            Behavior::Eye(eye) => eye.save(&mut put),
            Behavior::Mob(mob) => mob.save(&self.data, self.tick_count, (self.eye_in_water(), self.freezing_in_powder_snow()), &mut put),
            Behavior::Knot(_) => {}
            Behavior::Frame(_) => super::hanging::frame::save(self, &mut put),
            Behavior::Painting(_) => super::hanging::painting::save(self, &mut put),
            Behavior::Cushion(_) => super::cushion::save(self, &mut put),
            Behavior::Interaction(_) => super::interaction::save(self, &mut put),
            Behavior::Display(_) => super::display::save(self, fields, &mut put),
            Behavior::Boat(_) => super::boat::save(self, &mut put),
            Behavior::Minecart(_) => super::minecart::save(self, &mut put),
        }
        if let Some(leash) = &self.leash {
            leash.save(&mut put);
        }
        Some(tag)
    }
}
