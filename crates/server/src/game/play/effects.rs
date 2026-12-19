use calcite_data::{PotionEffect, mob_effects};
use calcite_items::Value;
use calcite_nbt::{Compound, Tag};

pub const INFINITE: i32 = -1;
const MAX_AMPLIFIER: i32 = 255;
const AMBIENT_FLAG: u8 = 1;
const VISIBLE_FLAG: u8 = 2;
const ICON_FLAG: u8 = 4;
const BLEND_FLAG: u8 = 8;
const AMPLIFIER_FIELD: usize = 0;
const DURATION_FIELD: usize = 1;
const AMBIENT_FIELD: usize = 2;
const VISIBLE_FIELD: usize = 3;
const ICON_FIELD: usize = 4;
const HIDDEN_FIELD: usize = 5;

#[derive(Clone, Debug)]
pub struct EffectInstance {
    pub effect: usize,
    pub duration: i32,
    pub amplifier: i32,
    pub ambient: bool,
    pub visible: bool,
    pub show_icon: bool,
    hidden: Option<Box<EffectInstance>>,
}

impl EffectInstance {
    pub fn new(effect: usize, duration: i32, amplifier: i32, ambient: bool, visible: bool) -> EffectInstance {
        EffectInstance {
            effect,
            duration,
            amplifier: amplifier.clamp(0, MAX_AMPLIFIER),
            ambient,
            visible,
            show_icon: visible,
            hidden: None,
        }
    }

    fn copy_details(&mut self, other: &EffectInstance) {
        self.duration = other.duration;
        self.amplifier = other.amplifier;
        self.ambient = other.ambient;
        self.visible = other.visible;
        self.show_icon = other.show_icon;
    }

    fn detached(&self) -> EffectInstance {
        EffectInstance {
            hidden: None,
            ..self.clone()
        }
    }

    pub fn is_infinite(&self) -> bool {
        self.duration == INFINITE
    }

    fn is_shorter_than(&self, other: &EffectInstance) -> bool {
        !self.is_infinite() && (self.duration < other.duration || other.is_infinite())
    }

    pub fn update(&mut self, take_over: &EffectInstance) -> bool {
        let mut changed = false;
        if take_over.amplifier > self.amplifier {
            if take_over.is_shorter_than(self) {
                let previous = self.hidden.take();
                let mut hidden = self.detached();
                hidden.hidden = previous;
                self.hidden = Some(Box::new(hidden));
            }
            self.amplifier = take_over.amplifier;
            self.duration = take_over.duration;
            changed = true;
        } else if self.is_shorter_than(take_over) {
            if take_over.amplifier == self.amplifier {
                self.duration = take_over.duration;
                changed = true;
            } else if let Some(hidden) = &mut self.hidden {
                hidden.update(take_over);
            } else {
                self.hidden = Some(Box::new(take_over.detached()));
            }
        }
        if !take_over.ambient && self.ambient || changed {
            self.ambient = take_over.ambient;
            changed = true;
        }
        if take_over.visible != self.visible {
            self.visible = take_over.visible;
            changed = true;
        }
        if take_over.show_icon != self.show_icon {
            self.show_icon = take_over.show_icon;
            changed = true;
        }
        changed
    }

    pub fn has_remaining_duration(&self) -> bool {
        self.is_infinite() || self.duration > 0
    }

    pub fn tick_down(&mut self) {
        if let Some(hidden) = &mut self.hidden {
            hidden.tick_down();
        }
        if !self.is_infinite() && self.duration != 0 {
            self.duration -= 1;
        }
    }

    pub fn downgrade(&mut self) -> bool {
        if self.duration != 0 {
            return false;
        }
        let Some(hidden) = self.hidden.take() else {
            return false;
        };
        self.copy_details(&hidden);
        self.hidden = hidden.hidden;
        true
    }

    pub fn flags(&self, blend: bool) -> u8 {
        let mut flags = 0;
        if self.ambient {
            flags |= AMBIENT_FLAG;
        }
        if self.visible {
            flags |= VISIBLE_FLAG;
        }
        if self.show_icon {
            flags |= ICON_FLAG;
        }
        if blend {
            flags |= BLEND_FLAG;
        }
        flags
    }

    fn details(&self) -> Compound {
        let mut details = Compound::new();
        if self.amplifier != 0 {
            details.insert("amplifier".to_owned(), Tag::Byte(self.amplifier as i8));
        }
        if self.duration != 0 {
            details.insert("duration".to_owned(), Tag::Int(self.duration));
        }
        if self.ambient {
            details.insert("ambient".to_owned(), Tag::Byte(1));
        }
        if !self.visible {
            details.insert("show_particles".to_owned(), Tag::Byte(0));
        }
        details.insert("show_icon".to_owned(), Tag::Byte(i8::from(self.show_icon)));
        if let Some(hidden) = &self.hidden {
            details.insert("hidden_effect".to_owned(), Tag::Compound(hidden.details()));
        }
        details
    }

    pub fn from_potion(effect: &PotionEffect) -> EffectInstance {
        EffectInstance {
            effect: effect.effect,
            duration: effect.duration,
            amplifier: effect.amplifier,
            ambient: effect.ambient,
            visible: effect.visible,
            show_icon: effect.show_icon,
            hidden: None,
        }
    }

    pub(in crate::game) fn without_hidden(mut self) -> EffectInstance {
        self.hidden = None;
        self
    }

    pub fn with_scaled_duration(mut self, scale: f32) -> EffectInstance {
        if !self.is_infinite() && self.duration != 0 {
            self.duration = ((self.duration as f32 * scale).floor() as i32).max(1);
        }
        self.without_hidden()
    }

    pub fn from_value(value: &Value) -> EffectInstance {
        let Value::Reference(effect) = value.field(0) else {
            unreachable!("an effect instance names its effect");
        };
        EffectInstance::from_detail_value(*effect as usize, value.field(1))
    }

    pub fn to_value(&self) -> Value {
        Value::Record(vec![Value::Reference(self.effect as u32), self.detail_value()])
    }

    fn detail_value(&self) -> Value {
        Value::Record(vec![
            Value::Int(self.amplifier),
            Value::Int(self.duration),
            Value::Bool(self.ambient),
            Value::Bool(self.visible),
            Value::Bool(self.show_icon),
            self.hidden.as_ref().map_or(Value::Absent, |hidden| hidden.detail_value()),
        ])
    }

    fn from_detail_value(effect: usize, details: &Value) -> EffectInstance {
        let int = |index: usize| match details.field(index) {
            Value::Int(value) => *value,
            _ => unreachable!("effect details hold ints here"),
        };
        let boolean = |index: usize| matches!(details.field(index), Value::Bool(true));
        EffectInstance {
            effect,
            duration: int(DURATION_FIELD),
            amplifier: int(AMPLIFIER_FIELD),
            ambient: boolean(AMBIENT_FIELD),
            visible: boolean(VISIBLE_FIELD),
            show_icon: boolean(ICON_FIELD),
            hidden: match details.field(HIDDEN_FIELD) {
                Value::Absent => None,
                hidden => Some(Box::new(EffectInstance::from_detail_value(effect, hidden))),
            },
        }
    }

    fn from_details(effect: usize, details: &Compound) -> EffectInstance {
        let visible = details.boolean("show_particles").unwrap_or(true);
        EffectInstance {
            effect,
            duration: details.int("duration").unwrap_or(0),
            amplifier: details.byte("amplifier").map_or(0, |amplifier| i32::from(amplifier as u8)),
            ambient: details.boolean("ambient").unwrap_or(false),
            visible,
            show_icon: details.boolean("show_icon").unwrap_or(visible),
            hidden: details
                .compound("hidden_effect")
                .map(|hidden| Box::new(EffectInstance::from_details(effect, hidden))),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Added {
    New,
    Updated(bool),
}

#[derive(Clone, Default)]
pub struct Effects {
    active: Vec<EffectInstance>,
}

impl Effects {
    pub fn load(saved: Option<&Tag>) -> Effects {
        let mut effects = Effects::default();
        let Some(Tag::List(entries)) = saved else {
            return effects;
        };
        for entry in entries {
            let Tag::Compound(entry) = entry else {
                continue;
            };
            let Some(effect) = entry.string("id").and_then(effect_id) else {
                continue;
            };
            effects.insert(EffectInstance::from_details(effect, entry));
        }
        effects
    }

    pub fn save(&self) -> Option<Tag> {
        if self.active.is_empty() {
            return None;
        }
        let entries = self
            .active
            .iter()
            .map(|instance| {
                let mut entry = Compound::new();
                entry.insert("id".to_owned(), Tag::String(mob_effects()[instance.effect].name.to_owned()));
                entry.merge(&instance.details());
                Tag::Compound(entry)
            })
            .collect();
        Some(Tag::List(entries))
    }

    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &EffectInstance> {
        self.active.iter()
    }

    pub fn loot_facts(&self) -> Vec<calcite_loot::EffectFacts> {
        self.active
            .iter()
            .map(|instance| calcite_loot::EffectFacts {
                effect: instance.effect as u32,
                amplifier: instance.amplifier,
                duration: instance.duration,
                ambient: instance.ambient,
                visible: instance.visible,
            })
            .collect()
    }

    pub fn get(&self, effect: usize) -> Option<&EffectInstance> {
        self.active.iter().find(|instance| instance.effect == effect)
    }

    pub fn get_mut(&mut self, effect: usize) -> Option<&mut EffectInstance> {
        self.active.iter_mut().find(|instance| instance.effect == effect)
    }

    pub fn has(&self, effect: usize) -> bool {
        self.get(effect).is_some()
    }

    pub fn amplifier(&self, effect: usize) -> Option<i32> {
        self.get(effect).map(|instance| instance.amplifier)
    }

    pub fn add(&mut self, instance: EffectInstance) -> Added {
        match self.get_mut(instance.effect) {
            Some(existing) => Added::Updated(existing.update(&instance)),
            None => {
                self.insert(instance);
                Added::New
            }
        }
    }

    pub fn insert(&mut self, instance: EffectInstance) -> Option<EffectInstance> {
        match self.active.binary_search_by_key(&instance.effect, |active| active.effect) {
            Ok(index) => Some(std::mem::replace(&mut self.active[index], instance)),
            Err(index) => {
                self.active.insert(index, instance);
                None
            }
        }
    }

    pub fn remove(&mut self, effect: usize) -> Option<EffectInstance> {
        let index = self.active.iter().position(|instance| instance.effect == effect)?;
        Some(self.active.remove(index))
    }

    pub fn take_copies(&mut self) -> Vec<EffectInstance> {
        self.take_all().into_iter().map(|instance| instance.detached()).collect()
    }

    pub fn take_all(&mut self) -> Vec<EffectInstance> {
        std::mem::take(&mut self.active)
    }

    pub fn ids(&self) -> Vec<usize> {
        self.active.iter().map(|instance| instance.effect).collect()
    }

    pub fn all_ambient(&self) -> bool {
        self.active.iter().all(|instance| !instance.visible || instance.ambient)
    }
}

pub fn effect_id(name: &str) -> Option<usize> {
    let full = if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    mob_effects().iter().position(|effect| effect.name == full)
}
