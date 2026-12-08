// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Hover tooltip showing [`HoverState::label`] next to the cursor.

use super::{ACCENT_COLOR, PANEL_BACKGROUND, TEXT_COLOR, label, set_text};
use crate::session::{HoverState, UiPointerState};
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

const CURSOR_OFFSET: Vec2 = Vec2::new(16.0, 18.0);

/// The tooltip node. It never blocks picking.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Tooltip;

/// Places a tooltip below and right of the cursor, flipping to the other side
/// when it would leave the window.
///
/// All values are logical pixels.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::tooltip::tooltip_position;
/// use bevy::math::Vec2;
///
/// let window = Vec2::new(800.0, 600.0);
/// let size = Vec2::new(100.0, 20.0);
/// assert_eq!(
///     tooltip_position(Vec2::new(10.0, 10.0), size, window),
///     Vec2::new(26.0, 28.0)
/// );
/// assert!(tooltip_position(Vec2::new(790.0, 590.0), size, window).x < 690.0);
/// ```
#[must_use]
pub fn tooltip_position(cursor: Vec2, size: Vec2, window: Vec2) -> Vec2 {
    let after = cursor + CURSOR_OFFSET;
    let before = cursor - CURSOR_OFFSET - size;
    Vec2::new(
        if after.x + size.x > window.x {
            before.x
        } else {
            after.x
        },
        if after.y + size.y > window.y {
            before.y
        } else {
            after.y
        },
    )
    .max(Vec2::ZERO)
}

pub(super) fn spawn(commands: &mut Commands) {
    commands.spawn((
        Tooltip,
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        },
        BackgroundColor(PANEL_BACKGROUND),
        BorderColor::all(ACCENT_COLOR),
        GlobalZIndex(100),
        Pickable::IGNORE,
        label("", 13.0, TEXT_COLOR),
    ));
}

/// Shows, hides, and moves the tooltip.
pub(super) fn update_tooltip(
    hover: Res<HoverState>,
    pointer: Res<UiPointerState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut tooltips: Query<(&mut Node, &mut Text, Option<&ComputedNode>), With<Tooltip>>,
) {
    for (mut node, mut text, computed) in &mut tooltips {
        let shown = hover.label.as_deref().filter(|_| !pointer.over_ui);
        let display = if shown.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        let Some(value) = shown else {
            continue;
        };
        set_text(&mut text, value);
        let Ok(window) = windows.single() else {
            continue;
        };
        let Some(cursor) = window.cursor_position() else {
            continue;
        };
        let size = computed.map_or(Vec2::ZERO, |c| c.size() * c.inverse_scale_factor);
        let at = tooltip_position(cursor, size, Vec2::new(window.width(), window.height()));
        node.left = Val::Px(at.x);
        node.top = Val::Px(at.y);
    }
}
