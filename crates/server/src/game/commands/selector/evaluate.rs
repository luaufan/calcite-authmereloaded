use super::super::message::{CommandError, failure};
use super::super::source::{CommandSource, SELECTOR_LEVEL};
use super::super::target::{Target, View};
use super::{EntitySelector, Filter, Order};
use crate::game::Game;
use crate::game::entities::{Entity, Member};
use crate::messages::ConnectionId;
use crate::physics::Aabb;

pub(super) struct Anchor {
    position: [f64; 3],
    area: Option<Aabb>,
}

impl EntitySelector {
    fn check_permissions(&self, source: &CommandSource) -> Result<(), CommandError> {
        if self.uses_selector && source.permission < SELECTOR_LEVEL {
            return Err(failure("argument.entity.selector.not_allowed", Vec::new()));
        }
        Ok(())
    }

    fn origin(&self, source: &CommandSource) -> Anchor {
        let position = [0, 1, 2].map(|axis| self.position[axis].unwrap_or(source.position[axis]));
        Anchor {
            position,
            area: self.area.map(|area| area.moved(position)),
        }
    }

    fn result_limit(&self) -> usize {
        match self.order {
            Order::Arbitrary => self.max_results as usize,
            _ => usize::MAX,
        }
    }

    pub(in crate::game) fn is_current_only(&self) -> bool {
        self.current_entity && self.player_name.is_none() && self.entity_uuid.is_none()
    }

    fn indexed_tag(&self) -> Option<&str> {
        for filter in &self.filters {
            match filter {
                Filter::Tag { tag, inverted: false } if !tag.is_empty() => return Some(tag),
                Filter::Predicate { .. } => return None,
                _ => {}
            }
        }
        None
    }

    fn levels(&self, source: &CommandSource, count: usize) -> std::ops::Range<usize> {
        if self.world_limited { source.level..source.level + 1 } else { 0..count }
    }

    fn stops_at_first(&self) -> bool {
        self.includes_entities
            && !self.current_entity
            && self.player_name.is_none()
            && self.entity_uuid.is_none()
            && !self.filters.iter().any(|filter| matches!(filter, Filter::Predicate { .. }))
    }

    fn includes_type(&self, id: &str) -> bool {
        self.entity_type.as_deref().is_none_or(|limit| limit == id)
    }
}

impl Game {
    pub(in crate::game) fn find_entities(
        &self,
        selector: &EntitySelector,
        source: &CommandSource,
    ) -> Result<Vec<Target>, CommandError> {
        selector.check_permissions(source)?;
        if !selector.includes_entities {
            return Ok(self.find_players(selector, source)?.into_iter().map(Target::Player).collect());
        }
        Ok(self.search_entities(selector, source))
    }

    pub(in crate::game) fn suggested_entities(&self, selector: &EntitySelector, source: &CommandSource) -> Result<Vec<Target>, CommandError> {
        selector.check_permissions(source)?;
        let mut found = self.search_entities(selector, source);
        if !selector.includes_entities {
            found.retain(|target| matches!(target, Target::Player(_)));
        }
        Ok(found)
    }

    fn search_entities(&self, selector: &EntitySelector, source: &CommandSource) -> Vec<Target> {
        if let Some(name) = &selector.player_name {
            return self.player_by_name(name).map(Target::Player).into_iter().collect();
        }
        if let Some(uuid) = selector.entity_uuid {
            return self.target_by_uuid(uuid).filter(|target| !self.is_arriving(*target)).into_iter().collect();
        }
        let origin = selector.origin(source);
        if selector.current_entity {
            return self.current_target(selector, source.entity, &origin).into_iter().collect();
        }
        let limit = selector.result_limit();
        let mut result = Vec::new();
        for level in selector.levels(source, self.entities.len()) {
            if result.len() < limit {
                self.add_entities(selector, &origin, level, limit, &mut result);
            }
        }
        self.sort_and_limit(selector, &origin, result)
    }

    pub(in crate::game) fn any_entity(&self, selector: &EntitySelector, source: &CommandSource) -> Result<bool, CommandError> {
        if !selector.stops_at_first() {
            return Ok(!self.find_entities(selector, source)?.is_empty());
        }
        selector.check_permissions(source)?;
        let origin = selector.origin(source);
        let mut result = Vec::new();
        for level in selector.levels(source, self.entities.len()) {
            if result.is_empty() {
                self.add_entities(selector, &origin, level, 1, &mut result);
            }
        }
        Ok(!result.is_empty())
    }

    pub(in crate::game) fn find_current(&self, selector: &EntitySelector, source: &CommandSource) -> Option<Result<Option<Target>, CommandError>> {
        if !selector.is_current_only() {
            return None;
        }
        if let Err(error) = selector.check_permissions(source) {
            return Some(Err(error));
        }
        let entity = source.entity.filter(|target| selector.includes_entities || matches!(target, Target::Player(_)));
        Some(Ok(self.current_target(selector, entity, &selector.origin(source))))
    }

    fn current_target(&self, selector: &EntitySelector, entity: Option<Target>, origin: &Anchor) -> Option<Target> {
        entity.filter(|&target| self.view(target).is_some_and(|view| self.selected(selector, (target, view), origin)))
    }

    fn add_entities(&self, selector: &EntitySelector, origin: &Anchor, level: usize, limit: usize, result: &mut Vec<Target>) {
        let store = &self.entities[level];
        let tagged = match origin.area {
            Some(_) => None,
            None => selector.indexed_tag().and_then(|tag| self.tagged(level, tag)),
        };
        match (&origin.area, tagged) {
            (Some(area), _) => self.scan(selector, origin, level, limit, result, store.members_near(area).into_iter().map(|member| (member, None))),
            (None, Some(tagged)) => {
                result.reserve(tagged.len().min(limit));
                self.scan(selector, origin, level, limit, result, tagged.into_iter().filter_map(|id| store.member_with_entity(id)))
            }
            (None, None) => self.scan(selector, origin, level, limit, result, store.members_with_entities()),
        }
    }

    fn scan<'a>(
        &'a self,
        selector: &EntitySelector,
        origin: &Anchor,
        level: usize,
        limit: usize,
        result: &mut Vec<Target>,
        members: impl Iterator<Item = (Member, Option<&'a Entity>)>,
    ) {
        let store = &self.entities[level];
        for (member, entity) in members {
            let target = Target::of(level, member);
            if self.is_arriving(target) {
                continue;
            }
            let Some(view) = entity.map(|entity| View::Entity(level, entity)).or_else(|| self.view(target)) else {
                continue;
            };
            if !selector.includes_type(view.type_name()) {
                continue;
            }
            if origin.area.is_some_and(|area| !view.bounding_box(&self.shared).intersects(&area)) {
                continue;
            }
            if self.selected(selector, (target, view), origin) {
                result.push(target);
                if result.len() >= limit {
                    return;
                }
            }
            if origin.area.is_none() {
                continue;
            }
            let Member::Entity(dragon) = member else {
                continue;
            };
            for limb in store.limbs_of(dragon) {
                if self.selected(selector, (Target::Entity(level, limb.id), View::Entity(level, limb)), origin) {
                    result.push(Target::Entity(level, limb.id));
                    if result.len() >= limit {
                        return;
                    }
                }
            }
        }
    }

    pub(in crate::game) fn get_players(
        &self,
        selector: &EntitySelector,
        source: &CommandSource,
    ) -> Result<Vec<ConnectionId>, CommandError> {
        let players = self.find_players(selector, source)?;
        if players.is_empty() {
            return Err(failure("argument.entity.notfound.player", Vec::new()));
        }
        Ok(players)
    }

    pub(in crate::game) fn get_entities(
        &self,
        selector: &EntitySelector,
        source: &CommandSource,
    ) -> Result<Vec<Target>, CommandError> {
        let entities = self.find_entities(selector, source)?;
        if entities.is_empty() {
            return Err(failure("argument.entity.notfound.entity", Vec::new()));
        }
        Ok(entities)
    }

    pub(in crate::game) fn get_entity(
        &self,
        selector: &EntitySelector,
        source: &CommandSource,
    ) -> Result<Target, CommandError> {
        match self.get_entities(selector, source)?[..] {
            [only] => Ok(only),
            _ => Err(failure("argument.entity.toomany", Vec::new())),
        }
    }

    pub(in crate::game) fn find_players(
        &self,
        selector: &EntitySelector,
        source: &CommandSource,
    ) -> Result<Vec<ConnectionId>, CommandError> {
        selector.check_permissions(source)?;
        if let Some(name) = &selector.player_name {
            return Ok(self.player_by_name(name).into_iter().collect());
        }
        if let Some(uuid) = selector.entity_uuid {
            return Ok(self.player_by_uuid(uuid).into_iter().collect());
        }
        let origin = selector.origin(source);
        if selector.current_entity {
            let current = source.entity.and_then(Target::player).filter(|&id| {
                self.player(id)
                    .is_some_and(|player| self.selected(selector, (Target::Player(id), View::Player(player)), &origin))
            });
            return Ok(current.into_iter().collect());
        }
        let limit = selector.result_limit();
        let mut result = Vec::new();
        let candidates: Vec<ConnectionId> = if selector.world_limited {
            self.entities.get(source.level).map(|store| store.players_in_order()).unwrap_or_default()
        } else {
            self.in_game().map(|(id, _)| id).collect()
        };
        for id in candidates {
            let Some(player) = self.player(id) else {
                continue;
            };
            if self.selected(selector, (Target::Player(id), View::Player(player)), &origin) {
                result.push(id);
                if result.len() >= limit {
                    if selector.world_limited {
                        break;
                    }
                    return Ok(result);
                }
            }
        }
        Ok(self.sort_and_limit(selector, &origin, result))
    }

    pub(in crate::game) fn player_by_name(&self, name: &str) -> Option<ConnectionId> {
        self.in_game()
            .find(|(_, player)| calcite_java::character::equals_ignore_case(&player.profile.name, name))
            .map(|(id, _)| id)
    }

    pub(in crate::game) fn player_by_uuid(&self, uuid: u128) -> Option<ConnectionId> {
        self.in_game()
            .find(|(_, player)| player.profile.id == uuid)
            .map(|(id, _)| id)
    }

    fn tagged(&self, level: usize, tag: &str) -> Option<Vec<i32>> {
        let journal = crate::game::entities::tag_index::drain_journal();
        for store in &self.entities {
            store.apply_tag_journal(&journal);
        }
        let player_tags = |connection| self.player(connection).map(|player| player.entity_tags().into_iter().map(str::to_owned).collect()).unwrap_or_default();
        self.entities[level].tagged(tag, &player_tags)
    }

    pub(in crate::game) fn target_by_uuid(&self, uuid: u128) -> Option<Target> {
        (0..self.entities.len()).find_map(|level| {
            let player = self
                .in_game()
                .find(|(_, player)| player.profile.id == uuid && self.in_level(level, player.entity_id()));
            match player {
                Some((id, _)) => Some(Target::Player(id)),
                None => self.entities[level].entity_with_uuid(uuid).map(|id| Target::Entity(level, id)),
            }
        })
    }

    fn in_level(&self, level: usize, entity: i32) -> bool {
        self.entities.get(level).is_some_and(|store| store.has_player(entity))
    }

    fn sort_and_limit<T: Copy + Into<Target>>(&self, selector: &EntitySelector, origin: &Anchor, mut result: Vec<T>) -> Vec<T> {
        if result.len() > 1 {
            let distance = |target: &T| {
                self.view((*target).into())
                    .map_or(0.0, |view| distance_squared(view.position(), origin.position))
            };
            match selector.order {
                Order::Arbitrary => {}
                Order::Nearest => result.sort_by(|left, right| distance(left).total_cmp(&distance(right))),
                Order::Furthest => result.sort_by(|left, right| distance(right).total_cmp(&distance(left))),
                Order::Random => shuffle(&mut result),
            }
        }
        result.truncate(selector.max_results as usize);
        result
    }

    fn selected(&self, selector: &EntitySelector, (target, view): (Target, View), origin: &Anchor) -> bool {
        selector.filters.iter().all(|filter| self.matches(filter, (target, view)))
            && origin
                .area
                .is_none_or(|area| area.intersects(&view.bounding_box(&self.shared)))
            && selector
                .range
                .is_none_or(|range| range.matches_squared(distance_squared(view.position(), origin.position)))
    }
}

impl From<ConnectionId> for Target {
    fn from(id: ConnectionId) -> Target {
        Target::Player(id)
    }
}

fn distance_squared(position: [f64; 3], origin: [f64; 3]) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|axis| position[axis] - origin[axis]);
    x * x + y * y + z * z
}

fn shuffle<T>(items: &mut [T]) {
    for index in (1..items.len()).rev() {
        let mut bytes = [0; 8];
        if getrandom::fill(&mut bytes).is_err() {
            return;
        }
        let other = (u64::from_le_bytes(bytes) % (index as u64 + 1)) as usize;
        items.swap(index, other);
    }
}
