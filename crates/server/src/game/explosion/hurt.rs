use calcite_data::attribute_ids::EXPLOSION_KNOCKBACK_RESISTANCE;
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_java::mth::floor;
use calcite_java::uuid::uuid_to_string;
use calcite_physics::{CollidingEntity, CollisionContext};

use super::Source;
use calcite_protocol::play;

use crate::game::play::PlayListener;
use crate::game::{Game, send};
use crate::game::entities::{Behavior, Member, mob};
use crate::game::entities::projectile::{NewOwner, redirectable, set_owner};
use crate::game::play::DamageSource;
use crate::messages::ConnectionId;
use crate::physics::Aabb;
use crate::world::explosion::Blast;

const MIN_RADIUS: f32 = 1.0e-5;
const NORMALIZE_EPSILON: f64 = 1.0e-5_f32 as f64;
const DAMAGE_SCALE: f64 = 7.0;

struct Target {
    member: Member,
    position: [f64; 3],
    area: Aabb,
    context: CollisionContext,
    origin: [f64; 3],
    knockback_resistance: f64,
    pushed: bool,
    controller: Option<ConnectionId>,
    flying: bool,
    team: Option<String>,
}

fn normalize(vector: [f64; 3]) -> [f64; 3] {
    let [x, y, z] = vector;
    let length = (x * x + y * y + z * z).sqrt();
    if length < NORMALIZE_EPSILON { [0.0; 3] } else { [x / length, y / length, z / length] }
}

fn distance(from: [f64; 3], to: [f64; 3]) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|axis| from[axis] - to[axis]);
    (x * x + y * y + z * z).sqrt()
}

fn damage_amount(blast: &Blast, position: [f64; 3], exposure: f32) -> f32 {
    let double_radius = blast.radius * 2.0;
    let power = (1.0 - distance(position, blast.center) / f64::from(double_radius)) * f64::from(exposure);
    ((power * power + power) / 2.0 * DAMAGE_SCALE * f64::from(double_radius) + 1.0) as f32
}

fn knockback_multiplier(wind: Option<f32>, flying: bool) -> f32 {
    match wind {
        Some(_) if flying => 0.0,
        Some(knockback) => knockback,
        None => 1.0,
    }
}

impl Game {
    fn explosion_targets(&self, level: usize, area: &Aabb, source: Option<&Source>) -> Vec<Target> {
        let source_id = source.map(|source| source.id);
        let mut targets = Vec::new();
        for member in self.entities[level].members_near(area) {
            match member {
                Member::Player(connection) => {
                    let Some(player) = self.player(connection) else {
                        continue;
                    };
                    let blasted = player.blasted(&self.shared);
                    if blasted.spectator || Some(player.entity_id()) == source_id || !blasted.area.intersects(area) {
                        continue;
                    }
                    let [x, _, z] = blasted.position;
                    targets.push(Target {
                        member,
                        position: blasted.position,
                        area: blasted.area,
                        context: player.collision_context(),
                        origin: [x, blasted.eye_y, z],
                        knockback_resistance: blasted.knockback_resistance,
                        pushed: blasted.pushed,
                        controller: Some(connection),
                        flying: blasted.flying,
                        team: self.scoreboard.team_of(player.profile_name()).map(|team| team.name.clone()),
                    });
                }
                Member::Entity(id) => {
                    let Some(entity) = self.entities[level].get(id) else {
                        continue;
                    };
                    let size = entity.size();
                    let entity_area = entity.bounding_box();
                    if Some(id) == source_id || !entity_area.intersects(area) {
                        continue;
                    }
                    let [x, y, z] = entity.body.position;
                    let (origin, knockback_resistance) = match &entity.behavior {
                        Behavior::Tnt(_) => (entity.body.position, 0.0),
                        Behavior::Mob(mob) => ([x, y + f64::from(size.eye_height), z], mob.living.attributes.value(EXPLOSION_KNOCKBACK_RESISTANCE)),
                        _ => ([x, y + f64::from(size.eye_height), z], 0.0),
                    };
                    let controller = self.controlling_connection(level, entity);
                    targets.push(Target {
                        member,
                        position: entity.body.position,
                        area: entity_area,
                        context: entity.collision_context(),
                        origin,
                        knockback_resistance,
                        pushed: entity.vehicle.is_none(),
                        controller,
                        flying: false,
                        team: self.entity_team(entity).map(|team| team.name.clone()),
                    });
                }
            }
        }
        for part in self.entities[level].parts_in(area, source_id) {
            targets.push(Target {
                member: Member::Entity(part.id),
                position: part.position,
                area: part.area,
                context: CollisionContext::of(CollidingEntity::new(), false, part.position[1], None),
                origin: part.eye(),
                knockback_resistance: 0.0,
                pushed: true,
                controller: None,
                flying: false,
                team: None,
            });
        }
        targets
    }

    fn blast_cause_facts(&self, level: usize, source: &Source) -> calcite_loot::EntityFacts {
        self.loot_facts(crate::game::commands::Target::Entity(level, source.id)).unwrap_or_else(|| calcite_loot::EntityFacts {
            kind: source.kind as u32,
            position: source.position,
            dimension: Some(self.shared.world.levels[level].name.clone()),
            ..calcite_loot::EntityFacts::default()
        })
    }

    fn claim_redirectable(&mut self, level: usize, id: i32, damage: &DamageSource) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        if matches!(entity.behavior, Behavior::Projectile(_)) && redirectable(entity.kind) {
            let causing = damage.causing.as_ref();
            set_owner(entity, NewOwner { uuid: causing.map(|culprit| culprit.uuid), id: causing.map(|culprit| culprit.entity_id) });
        }
    }

    fn source_holder(&self, level: usize, source: &Source) -> String {
        let member = self.entities[level].member(source.id);
        let view = member.and_then(|member| self.view(crate::game::commands::Target::of(level, member)));
        view.map_or_else(|| uuid_to_string(source.uuid), |view| view.scoreboard_name())
    }

    fn teams_allow_damage(&self, level: usize, source: Option<&Source>, target: &Target) -> bool {
        let Some(team) = source.and_then(|source| self.scoreboard.team_of(&self.source_holder(level, source))) else {
            return true;
        };
        let allied = target.team.as_ref() == Some(&team.name);
        !allied || team.friendly_fire
    }

    pub(super) fn hurt_by_explosion(
        &mut self,
        level: usize,
        blast: &Blast,
        source: Option<&Source>,
        (damage, (damages, wind)): (&DamageSource, (bool, Option<f32>)),
    ) {
        if blast.radius < MIN_RADIUS {
            return;
        }
        let reach = f64::from(blast.radius * 2.0);
        let area = Aabb::new(
            blast.center.map(|axis| f64::from(floor(axis - reach - 1.0))),
            blast.center.map(|axis| f64::from(floor(axis + reach + 1.0))),
        );
        let griefing = self.shared.world.rules.boolean(MOB_GRIEFING);
        let blocklike = blast.affects_blocklike_entities(griefing);
        let cause = source.map(|source| self.blast_cause_facts(level, source));
        for target in self.explosion_targets(level, &area, source) {
            let ignored = match target.member {
                Member::Entity(id) if self.entities[level].part_owner(id).is_some() => false,
                Member::Entity(id) => self.entities[level].get(id).is_none_or(|entity| match entity.behavior {
                    Behavior::Item(_) => !blocklike,
                    Behavior::Frame(_) | Behavior::Painting(_) | Behavior::Knot(_) | Behavior::Cushion(_) =>!blocklike || source.is_some_and(|source| source.in_water),
                    Behavior::Boat(_) | Behavior::Minecart(_) => blast.mob_caused && !griefing,
                    _ => mob::warden_hidden(entity) || mob::armor_stand(entity).is_some_and(|stand| !blocklike || stand.invisible()),
                }),
                Member::Player(_) => false,
            };
            let relative = distance(target.position, blast.center) / reach;
            if ignored || relative > 1.0 {
                continue;
            }
            let direction = normalize([0, 1, 2].map(|axis| target.origin[axis] - blast.center[axis]));
            let multiplier = knockback_multiplier(wind, target.flying);
            let exposure = if !damages && multiplier == 0.0 { 0.0 } else { self.shared.world.levels[level].seen_percent(blast.center, &target.area, &target.context) };
            if damages && self.teams_allow_damage(level, source, &target) {
                let amount = damage_amount(blast, target.position, exposure);
                self.hurt_member(level, target.member, damage, amount);
            }
            if target.pushed {
                let power = (1.0 - relative) * f64::from(exposure) * f64::from(multiplier) * (1.0 - target.knockback_resistance);
                let knockback = direction.map(|axis| axis * power);
                self.push_from_explosion(level, &target, knockback);
            }
            match target.member {
                Member::Player(connection) => {
                    if let Some(player) = self.player_mut(connection) {
                        player.hit_by_explosion(cause.clone(), blast.thrown_wind_charge);
                    }
                    self.flush_signals(connection);
                }
                Member::Entity(id) => self.claim_redirectable(level, id, damage),
            }
        }
    }

    fn push_from_explosion(&mut self, level: usize, target: &Target, knockback: [f64; 3]) {
        let Some(controller) = target.controller else {
            if let Member::Entity(id) = target.member {
                self.push_entity(level, id, knockback);
            }
            return;
        };
        let id = match target.member {
            Member::Player(connection) => self.player(connection).map(PlayListener::entity_id),
            Member::Entity(id) => Some(id),
        };
        if let Some(id) = id {
            send(&self.peers[&controller].commands, play::add_entity_motion(id, knockback));
        }
        if let Member::Player(connection) = target.member
            && let Some(player) = self.player_mut(connection)
        {
            player.push_from_explosion(knockback);
        }
    }
}
