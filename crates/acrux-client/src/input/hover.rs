// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Hover tooltip text, cursor icon, and 3D outline.

use super::picking::{PARTY_AVATAR_HALF_EXTENTS, PointerProbe, PointerTarget};
use crate::combat::{CombatView, Targeting};
use crate::session::{
    ClientSettings, GameSession, HoverState, InteractableEntity, PartyAvatar, UiPointerState,
};
use acrux_domain::interaction::InteractableKind;
use acrux_domain::magic::SpellTarget;
use acrux_domain::tactics::STANDARD_REACH_M;
use acrux_domain::types::{DisplayUnit, WorldPos};
use bevy::prelude::*;
use bevy::window::{CursorIcon, PrimaryWindow, SystemCursorIcon};
use std::f32::consts::FRAC_PI_2;

const OUTLINE_PADDING: f32 = 1.05;
const RING_LIFT_M: f32 = 0.05;
const PARTY_OUTLINE_COLOR: Color = Color::srgb(0.3, 1.0, 0.45);

/// Builds the tooltip for a hovered object.
///
/// # Arguments
///
/// * `kind` - Category, which supplies the verb
/// * `name` - Display name
/// * `distance_m` - Distance from the Lead Character, if there is one
/// * `unit` - Unit the distance is shown in
///
/// # Examples
///
/// ```
/// use acrux_client::input::hover_label;
/// use acrux_domain::interaction::InteractableKind;
/// use acrux_domain::types::DisplayUnit;
///
/// let label = hover_label(
///     InteractableKind::Container,
///     "Iron Chest",
///     Some(4.2),
///     DisplayUnit::Meters,
/// );
/// assert_eq!(label, "Open Iron Chest (4.2 m)");
/// ```
#[must_use]
pub fn hover_label(
    kind: InteractableKind,
    name: &str,
    distance_m: Option<f32>,
    unit: DisplayUnit,
) -> String {
    let verb = kind.verb();
    distance_m.map_or_else(
        || format!("{verb} {name}"),
        |meters| format!("{verb} {name} ({})", unit.format_distance(meters)),
    )
}

const fn cursor_for(kind: InteractableKind) -> SystemCursorIcon {
    match kind {
        InteractableKind::Npc => SystemCursorIcon::Help,
        InteractableKind::Monster => SystemCursorIcon::Crosshair,
        InteractableKind::Door => SystemCursorIcon::Pointer,
        InteractableKind::Container => SystemCursorIcon::Grab,
        InteractableKind::GroundItem => SystemCursorIcon::Copy,
        InteractableKind::Body => SystemCursorIcon::Grab,
    }
}

const fn outline_color(kind: InteractableKind) -> Color {
    match kind {
        InteractableKind::Npc => Color::srgb(0.3, 1.0, 0.4),
        InteractableKind::Monster => Color::srgb(1.0, 0.2, 0.2),
        InteractableKind::Door => Color::srgb(0.3, 0.8, 1.0),
        InteractableKind::Container => Color::srgb(1.0, 0.8, 0.2),
        InteractableKind::GroundItem => Color::srgb(1.0, 1.0, 1.0),
        InteractableKind::Body => Color::srgb(0.7, 0.7, 0.7),
    }
}

/// Publishes [`HoverState`] for the object under the cursor.
#[allow(clippy::too_many_arguments)]
pub(super) fn update_hover(
    probe: Res<PointerProbe>,
    ui: Res<UiPointerState>,
    settings: Res<ClientSettings>,
    session: Res<GameSession>,
    targeting: Option<Res<Targeting>>,
    combat: Option<Res<CombatView>>,
    targets: Query<(&InteractableEntity, &GlobalTransform)>,
    avatars: Query<(&PartyAvatar, &GlobalTransform)>,
    mut hover: ResMut<HoverState>,
) {
    let aiming_ally = targeting.as_deref().is_some_and(Targeting::targets_ally);
    let (entity, label) = match probe.0 {
        PointerTarget::PartyMember { entity, uid } if !ui.over_ui => {
            if let Some(member) = session.0.party().and_then(|p| p.member(uid))
                && let Ok((_, transform)) = avatars.get(entity)
            {
                let at = transform.translation();
                let target_pos = WorldPos::from_xyz(at.x, at.y, at.z);
                let origin = combat
                    .as_deref()
                    .and_then(|c| c.current)
                    .and_then(|id| session.0.combatant_position(id))
                    .or_else(|| session.0.party().map(|p| p.lead().position));
                let distance = origin.map(|from| from.distance(target_pos));
                let unit = settings.0.display_unit;
                let text = match targeting.as_deref() {
                    Some(Targeting::Spell {
                        spell_id,
                        target,
                        range_m,
                        ..
                    }) => {
                        let spell_name = session
                            .0
                            .rules()
                            .spells
                            .get(spell_id)
                            .map_or_else(|| spell_id.to_string(), |s| s.name.clone());
                        let reach = if *range_m > 0.0 {
                            *range_m
                        } else {
                            STANDARD_REACH_M
                        };
                        let out_of_range = *target == SpellTarget::Ally
                            && distance.is_some_and(|d| d > reach + 0.5);
                        match (distance, out_of_range) {
                            (Some(d), true) => format!(
                                "{spell_name}: {} ({}, out of range)",
                                member.name,
                                unit.format_distance(d)
                            ),
                            (Some(d), false) => format!(
                                "{spell_name}: {} ({})",
                                member.name,
                                unit.format_distance(d)
                            ),
                            (None, _) => format!("{spell_name}: {}", member.name),
                        }
                    }
                    _ => member.name.clone(),
                };
                (Some(entity), Some(text))
            } else {
                (None, None)
            }
        }
        PointerTarget::Interactable { entity, .. } if !ui.over_ui => {
            let hovered = targets.get(entity).ok().filter(|(interactable, _)| {
                !(aiming_ally && interactable.kind == InteractableKind::Monster)
            });
            let entity = hovered.map(|_| entity);
            let label = hovered.map(|(interactable, transform)| {
                let at = transform.translation();
                let distance = session.0.party().map(|party| {
                    party
                        .lead()
                        .position
                        .distance_xz(WorldPos::from_xyz(at.x, at.y, at.z))
                });
                hover_label(
                    interactable.kind,
                    &interactable.name,
                    distance,
                    settings.0.display_unit,
                )
            });
            (entity, label)
        }
        _ => (None, None),
    };
    if hover.entity != entity || hover.label != label {
        hover.entity = entity;
        hover.label = label;
    }
}

/// Sets the window cursor to match the hovered kind.
pub(super) fn update_cursor_icon(
    mut commands: Commands,
    hover: Res<HoverState>,
    targets: Query<&InteractableEntity>,
    avatars: Query<(), With<PartyAvatar>>,
    windows: Query<Entity, With<PrimaryWindow>>,
    mut applied: Local<Option<SystemCursorIcon>>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let desired = hover.entity.and_then(|entity| {
        if let Ok(target) = targets.get(entity) {
            Some(cursor_for(target.kind))
        } else if avatars.contains(entity) {
            Some(SystemCursorIcon::Pointer)
        } else {
            None
        }
    });
    // Only touch the cursor on changes so the interface can set its own.
    if desired != *applied {
        *applied = desired;
        commands.entity(window).insert(CursorIcon::System(
            desired.unwrap_or(SystemCursorIcon::Default),
        ));
    }
}

/// Draws a box around the hovered object and a ring at its feet.
pub(super) fn draw_hover_outline(
    hover: Res<HoverState>,
    targets: Query<(&InteractableEntity, &GlobalTransform)>,
    avatars: Query<&GlobalTransform, With<PartyAvatar>>,
    mut gizmos: Gizmos,
) {
    let Some(entity) = hover.entity else {
        return;
    };
    let (half, transform, color) = if let Ok((target, transform)) = targets.get(entity) {
        (target.half_extents, transform, outline_color(target.kind))
    } else if let Ok(transform) = avatars.get(entity) {
        (PARTY_AVATAR_HALF_EXTENTS, transform, PARTY_OUTLINE_COLOR)
    } else {
        return;
    };
    gizmos.cube(
        transform.mul_transform(
            Transform::from_xyz(0.0, half.y, 0.0).with_scale(half * 2.0 * OUTLINE_PADDING),
        ),
        color,
    );
    gizmos.circle(
        Isometry3d::new(
            transform.translation() + Vec3::Y * RING_LIFT_M,
            Quat::from_rotation_x(FRAC_PI_2),
        ),
        half.xz().length() * OUTLINE_PADDING,
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [InteractableKind; 5] = [
        InteractableKind::Npc,
        InteractableKind::Monster,
        InteractableKind::Door,
        InteractableKind::Container,
        InteractableKind::GroundItem,
    ];

    #[test]
    fn test_hover_label_feet_and_missing_party() {
        assert_eq!(
            hover_label(InteractableKind::Npc, "Mira", Some(1.5), DisplayUnit::Feet),
            "Talk to Mira (5 ft)"
        );
        assert_eq!(
            hover_label(
                InteractableKind::GroundItem,
                "Coin",
                None,
                DisplayUnit::Meters
            ),
            "Pick up Coin"
        );
    }

    #[test]
    fn test_cursor_and_color_are_distinct_per_kind() {
        for (index, a) in KINDS.iter().enumerate() {
            for b in &KINDS[index + 1..] {
                assert_ne!(cursor_for(*a), cursor_for(*b));
                assert_ne!(outline_color(*a), outline_color(*b));
            }
        }
    }
}
