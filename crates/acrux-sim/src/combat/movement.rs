// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Budgeted walking, path previews, and the Opportunity Attacks they provoke.

use super::Simulation;
use crate::movement::{MovementWorld, PathOutcome};
use acrux_domain::combat::movement::{lerp, path_cost_m, truncate_path};
use acrux_domain::combat::opportunity::{Threatener, opportunity_triggers};
use acrux_domain::tactics::ActionCost;
use acrux_domain::types::{EntityUid, WorldPos};
use acrux_protocol::combat::CombatEvent;

/// Spacing of points on an unguided straight walk.
const STRAIGHT_STEP_M: f32 = 1.0;

/// What a planned walk would cost and provoke, for drawing the path ribbon.
///
/// # Examples
///
/// ```
/// use acrux_sim::MovePreview;
///
/// let preview = MovePreview::default();
/// assert!(preview.path.is_empty() && !preview.needs_dash);
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MovePreview {
    /// Points to walk, starting at the mover, cut off where movement runs out
    /// (including a Dash if the Action is still unspent).
    pub path: Vec<WorldPos>,
    /// Movement the path costs in meters, slopes included.
    pub cost_m: f32,
    /// Movement left this turn before the walk, in meters.
    pub remaining_m: f32,
    /// Whether the walk goes past the normal budget and needs the Dash.
    pub needs_dash: bool,
    /// Whether the whole way to the target can be walked this turn.
    pub reaches_target: bool,
    /// Creatures that would take an Opportunity Attack along the path.
    pub opportunity_attackers: Vec<EntityUid>,
}

/// The part of `points` within `distance` meters of the start.
fn prefix_by_distance(points: &[WorldPos], distance: f32) -> Vec<WorldPos> {
    let mut out = Vec::new();
    let mut walked = 0.0;
    for pair in points.windows(2) {
        if out.is_empty() {
            out.push(pair[0]);
        }
        let length = pair[0].distance(pair[1]);
        if walked + length >= distance {
            let t = if length > f32::EPSILON {
                (distance - walked) / length
            } else {
                0.0
            };
            out.push(lerp(pair[0], pair[1], t));
            return out;
        }
        walked += length;
        out.push(pair[1]);
    }
    out
}

impl Simulation {
    /// Walkable points from `from` to `target`, starting with `from`.
    fn plan_path(
        &self,
        world: &dyn MovementWorld,
        from: WorldPos,
        target: WorldPos,
    ) -> Result<Vec<WorldPos>, String> {
        match world.find_path(from, target) {
            PathOutcome::Path(points) => {
                let mut path = vec![from];
                path.extend(points);
                Ok(path)
            }
            PathOutcome::Unreachable => Err("there is no way there".to_string()),
            PathOutcome::NoNavigation => {
                let mut path = vec![from];
                let mut here = from;
                while here.distance_xz(target) > 0.05 {
                    let length = here.distance_xz(target);
                    let scale = STRAIGHT_STEP_M.min(length) / length;
                    let (x, z) = (
                        here.x() + (target.x() - here.x()) * scale,
                        here.z() + (target.z() - here.z()) * scale,
                    );
                    match world.resolve_step(here, x, z) {
                        Some(next) => {
                            path.push(next);
                            here = next;
                        }
                        None => break,
                    }
                }
                if path.len() < 2 {
                    return Err("something blocks the way".to_string());
                }
                Ok(path)
            }
        }
    }

    /// Living creatures on the other side that could strike `mover` now.
    fn threateners_of(&self, mover: EntityUid) -> Vec<Threatener> {
        let Some(encounter) = &self.combat.encounter else {
            return Vec::new();
        };
        encounter
            .participants
            .iter()
            .filter(|(uid, p)| !p.fled && self.opposed(mover, **uid))
            .filter_map(|(uid, p)| {
                let view = self.combatant(*uid)?;
                Some(Threatener {
                    uid: *uid,
                    position: view.position,
                    reach_m: self.melee_reach_m(*uid) + view.radius_m,
                    can_react: p.turn.reaction && view.alive() && !view.mods.incapacitated,
                })
            })
            .collect()
    }

    /// Plans a walk for `uid` without changing anything.
    ///
    /// # Errors
    ///
    /// Returns a message when there is no encounter, the creature is not in
    /// it, or no route exists.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::{EntityUid, WorldPos};
    /// use acrux_sim::{FlatGround, Simulation};
    ///
    /// let sim = Simulation::new(1);
    /// assert!(sim.preview_move(&FlatGround, EntityUid::new(), WorldPos::ZERO).is_err());
    /// ```
    pub fn preview_move(
        &self,
        world: &dyn MovementWorld,
        uid: EntityUid,
        target: WorldPos,
    ) -> Result<MovePreview, String> {
        let turn = self
            .turn_resources(uid)
            .ok_or("that creature is not in the encounter")?;
        let from = self.combatant(uid).ok_or("unknown creature")?.position;
        let full = self.plan_path(world, from, target)?;
        let remaining = turn.remaining_movement_m();
        let reach = if turn.action {
            remaining + turn.movement_budget_m
        } else {
            remaining
        };
        let shown = truncate_path(&full, reach, &self.combat.slope);
        let cost = path_cost_m(&shown.points, &self.combat.slope);
        let opportunity_attackers =
            opportunity_triggers(&shown.points, &self.threateners_of(uid), turn.disengaged)
                .into_iter()
                .map(|t| t.attacker)
                .collect();
        Ok(MovePreview {
            needs_dash: cost > remaining + 1e-3,
            reaches_target: shown.reached_end,
            path: shown.points,
            cost_m: cost,
            remaining_m: remaining,
            opportunity_attackers,
        })
    }

    /// Walks `uid` toward `target`, spending movement, stopping at the
    /// budget, and provoking Opportunity Attacks. Events from attacks that
    /// the walk provoked come before the [`CombatEvent::Moved`] they belong to.
    pub(crate) fn walk_to(
        &mut self,
        world: &dyn MovementWorld,
        uid: EntityUid,
        target: WorldPos,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        let view = self.combatant(uid).ok_or("unknown creature")?;
        if view.mods.incapacitated {
            return Err("you cannot move".to_string());
        }
        let turn = self.turn_resources(uid).ok_or("not in the encounter")?;
        let full = self.plan_path(world, view.position, target)?;
        let cut = truncate_path(&full, turn.remaining_movement_m(), &self.combat.slope);
        if cut.points.len() < 2 {
            return Err("no movement left".to_string());
        }
        let triggers =
            opportunity_triggers(&cut.points, &self.threateners_of(uid), turn.disengaged);
        let mut points = cut.points;
        for trigger in triggers {
            // The mover is where the attacker saw them leave reach.
            self.set_position(uid, trigger.at);
            self.opportunity_attack(world, trigger.attacker, uid, out);
            if self
                .combatant(uid)
                .is_none_or(|c| !c.alive() || c.mods.incapacitated)
            {
                points = prefix_by_distance(&points, trigger.distance_along_m);
                break;
            }
        }
        let spent = path_cost_m(&points, &self.combat.slope);
        let end = points.last().copied().unwrap_or(view.position);
        self.set_position(uid, end);
        // The budget was checked against the full cut, so this cannot fail.
        self.turn_mut(uid)?.movement_spent_m += spent;
        out.push(CombatEvent::Moved {
            uid,
            path: points.into_iter().skip(1).collect(),
            spent_m: spent,
            truncated: !cut.reached_end,
        });
        self.push_resources(uid, out);
        self.check_end(out);
        self.check_reinforcements(out);
        Ok(())
    }

    /// Spends the Action to attempt escape for the whole party.
    pub(crate) fn cmd_flee(
        &mut self,
        actor: EntityUid,
        out: &mut Vec<CombatEvent>,
    ) -> Result<(), String> {
        if !self.can_flee() {
            return Err("cannot flee from a boss encounter".to_string());
        }
        let view = self.combatant(actor).ok_or("unknown creature")?;
        self.turn_mut(actor)?
            .spend(ActionCost::Action)
            .map_err(|e| e.to_string())?;
        let foes = self.combat.encounter.as_ref().map_or(0, |e| {
            e.participants
                .iter()
                .filter(|(uid, p)| !p.is_party && self.combatant(**uid).is_some_and(|c| c.alive()))
                .count()
        });
        let difficulty = 10 + i32::try_from(foes).unwrap_or(0);
        let modifier = (i32::from(view.speed) - 10).div_euclid(2);
        let escaped = acrux_domain::combat::math::saving_throw(
            &mut super::combatant::SimDice(&mut self.rng),
            modifier,
            difficulty,
        );
        self.push_resources(actor, out);
        if escaped {
            self.finish(acrux_protocol::combat::CombatOutcome::Fled, out);
        }
        Ok(())
    }
}
