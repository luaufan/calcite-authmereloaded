use calcite_java::uuid::uuid_to_string;
use calcite_nbt::Tag;
use calcite_protocol::play::EntityValue;

use super::data::CUSTOM_NAME;
use super::entity::{Behavior, Entity};
use crate::game::component::{self, Argument, Component, Contents, Decoding, HoverEvent, Style};
use crate::game::scoreboard::Team;

pub struct Title {
    name: Component,
    kind: &'static str,
    uuid: u128,
}

pub struct Described {
    class: &'static str,
    title: Title,
    id: i32,
    position: [f64; 3],
}

impl Described {
    pub fn text(&self, level_name: &str) -> String {
        let name = calcite_protocol::plain_text(&component::encode(&self.title.display(None)));
        let [x, y, z] = self.position.map(|axis| calcite_java::format_fixed(axis, 2));
        format!("{}['{name}'/{}, l='ServerLevel[{level_name}]', x={x}, y={y}, z={z}]", self.class, self.id)
    }
}

impl Title {
    pub fn display(&self, team: Option<&Team>) -> Component {
        let style = Style {
            hover_event: Some(Box::new(HoverEvent::Entity {
                id: self.kind.to_owned(),
                uuid: self.uuid,
                name: Some(self.name.clone()),
            })),
            insertion: Some(uuid_to_string(self.uuid)),
            ..Style::default()
        };
        let name = match team {
            Some(team) => team.format_name(self.name.clone()),
            None => self.name.clone(),
        };
        name.with_style(&style)
    }
}

const FALLING_BLOCK_NAME: &str = "entity.minecraft.falling_block_type";
const ITEM_CUSTOM_NAME: &str = "minecraft:custom_name";
const ITEM_ENTITY_DATA: &str = "minecraft:entity_data";
const OP_ONLY_CUSTOM_DATA: [&str; 3] = ["minecraft:falling_block", "minecraft:command_block_minecart", "minecraft:spawner_minecart"];

impl Entity {
    pub fn name_from_stack(&mut self, stack: &calcite_items::ItemStack) -> bool {
        let Some(name) = stack.custom_name().and_then(|name| component::decode(&Decoding::new(), name).into_result().ok()) else {
            return false;
        };
        self.set_custom_name(Some(name));
        if matches!(self.behavior, Behavior::Mob(_)) {
            super::mob::illager_named(self);
        }
        true
    }

    pub fn set_custom_name(&mut self, name: Option<Component>) {
        self.data.set(CUSTOM_NAME, EntityValue::Name(name.as_ref().map(component::encode)));
        self.custom_name = name;
        self.name_settled = false;
    }

    pub fn apply_entity_data(&mut self, stack: &calcite_items::ItemStack, by_operator: bool) {
        let Some(calcite_items::Value::Record(fields)) = stack.component(ITEM_ENTITY_DATA) else {
            return;
        };
        let (Some(calcite_items::Value::Reference(kind)), Some(calcite_items::Value::Nbt(Tag::Compound(data)))) = (fields.first(), fields.get(1)) else {
            return;
        };
        if *kind as usize != self.kind || !by_operator && OP_ONLY_CUSTOM_DATA.contains(&self.definition().name) {
            return;
        }
        let Some(mut saved) = self.save_alone() else {
            return;
        };
        let uuid = self.uuid;
        saved.merge(data);
        self.load(&saved);
        self.uuid = uuid;
        self.refresh_uuid_key();
    }

    pub fn named_item(&self, item: &str) -> calcite_items::ItemStack {
        let mut stack = super::mob::stack_of(item);
        if let Some(name) = &self.custom_name {
            stack.set_component(ITEM_CUSTOM_NAME, calcite_items::Value::Nbt(component::encode(name)));
        }
        stack
    }

    pub fn described(&self, level_name: &str) -> String {
        self.described_as(calcite_data::entity_class(self.kind), level_name)
    }

    pub fn described_as(&self, class: &'static str, level_name: &str) -> String {
        Described { class, title: self.title(), id: self.id, position: self.body.position }.text(level_name)
    }

    pub fn described_later(&self) -> Described {
        Described { class: calcite_data::entity_class(self.kind), title: self.title(), id: self.id, position: self.body.position }
    }

    pub fn display_name(&self, team: Option<&Team>) -> Tag {
        component::encode(&self.display_component(team))
    }

    pub fn display_component(&self, team: Option<&Team>) -> Component {
        self.title().display(team)
    }

    pub fn type_description(&self) -> Component {
        translatable(self.definition().description, Vec::new())
    }

    pub fn title(&self) -> Title {
        Title { name: self.name(), kind: self.definition().name, uuid: self.uuid }
    }

    pub fn name(&self) -> Component {
        match (&self.behavior, &self.custom_name) {
            (Behavior::Item(item), None) => item.name(),
            (Behavior::Mob(mob), None) => match mob.type_name(&self.data) {
                Some(key) => translatable(&key, Vec::new()),
                None => self.type_description(),
            },
            (Behavior::Orb(_) | Behavior::Tnt(_) | Behavior::Projectile(_) | Behavior::Arrow(_) | Behavior::Cloud(_) | Behavior::Hook(_) | Behavior::Lightning(_) | Behavior::Knot(_) | Behavior::Crystal | Behavior::Frame(_) | Behavior::Painting(_) | Behavior::Boat(_) | Behavior::Minecart(_) | Behavior::Eye(_) | Behavior::Cushion(_) | Behavior::Marker | Behavior::Limb(_) | Behavior::Interaction(_) | Behavior::Display(_) | Behavior::Fangs(_) | Behavior::ItemSpawner(_), None) => {
                self.type_description()
            }
            (Behavior::Falling(falling), None) => {
                let block = falling.state.block().name().replacen(':', ".", 1);
                let name = translatable(&format!("block.{block}"), Vec::new());
                translatable(FALLING_BLOCK_NAME, vec![Argument::Component(Box::new(name))])
            }
            (Behavior::Item(_), Some(name)) => name.clone(),
            (_, Some(name)) => name.without_click(),
        }
    }
}

fn translatable(key: &str, args: Vec<Argument>) -> Component {
    Component::from(Contents::Translatable {
        key: key.to_owned(),
        fallback: None,
        args,
    })
}
