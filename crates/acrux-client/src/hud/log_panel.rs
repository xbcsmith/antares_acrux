// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Scrollable game log bound to [`GameLog`], newest line at the bottom.

use super::{SCREEN_MARGIN_PX, TEXT_COLOR, label, panel, set_text};
use crate::session::GameLog;
use bevy::input::mouse::MouseScrollUnit;
use bevy::picking::events::PointerScroll;
use bevy::prelude::*;

const LOG_WIDTH_PX: f32 = 360.0;
const LOG_HEIGHT_PX: f32 = 140.0;
const LINE_SCROLL_PX: f32 = 20.0;

/// The clipped, scrolling region of the log.
#[derive(Component, Debug, Clone, Copy)]
#[require(ScrollPosition)]
pub struct LogViewport {
    /// `true` while the view follows the newest line.
    pub pinned: bool,
}

/// The text node holding every log line.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct LogText;

/// Applies a wheel movement to a scroll offset.
///
/// Positive `delta_px` (wheel up) reveals older lines. Returns the new offset
/// and whether the view is at the bottom, so auto-scrolling should resume.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::log_panel::scroll_after_wheel;
///
/// assert_eq!(scroll_after_wheel(100.0, 20.0, 100.0), (80.0, false));
/// assert_eq!(scroll_after_wheel(80.0, -50.0, 100.0), (100.0, true));
/// ```
#[must_use]
pub fn scroll_after_wheel(offset: f32, delta_px: f32, max_offset: f32) -> (f32, bool) {
    let max_offset = max_offset.max(0.0);
    let next = (offset.min(max_offset) - delta_px).clamp(0.0, max_offset);
    (next, next >= max_offset - 0.5)
}

/// Largest scroll offset in logical pixels, from the last layout.
fn max_offset(computed: &ComputedNode) -> f32 {
    ((computed.content_size().y - computed.size().y) * computed.inverse_scale_factor).max(0.0)
}

pub(super) fn spawn(root: &mut ChildSpawnerCommands) {
    root.spawn(panel(Node {
        right: Val::Px(SCREEN_MARGIN_PX),
        bottom: Val::Px(SCREEN_MARGIN_PX),
        width: Val::Px(LOG_WIDTH_PX),
        ..default()
    }))
    .with_children(|frame| {
        frame
            .spawn((
                LogViewport { pinned: true },
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(LOG_HEIGHT_PX),
                    flex_direction: FlexDirection::Column,
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
            ))
            .observe(on_log_scroll)
            .with_children(|viewport| {
                viewport.spawn((
                    LogText,
                    Node {
                        flex_shrink: 0.0,
                        ..default()
                    },
                    label("", 13.0, TEXT_COLOR),
                ));
            });
    });
}

fn on_log_scroll(
    mut scroll: On<PointerScroll>,
    mut viewports: Query<(&ComputedNode, &mut ScrollPosition, &mut LogViewport)>,
) {
    let Ok((computed, mut position, mut viewport)) = viewports.get_mut(scroll.entity) else {
        return;
    };
    let delta = match scroll.unit {
        MouseScrollUnit::Line => scroll.y * LINE_SCROLL_PX,
        MouseScrollUnit::Pixel => scroll.y,
    };
    let (next, pinned) = scroll_after_wheel(position.y, delta, max_offset(computed));
    position.y = next;
    viewport.pinned = pinned;
    scroll.propagate(false);
}

/// Copies new log lines into the panel and follows the newest while pinned.
pub(super) fn update_log_panel(
    log: Res<GameLog>,
    mut texts: Query<&mut Text, With<LogText>>,
    mut viewports: Query<(&ComputedNode, &mut ScrollPosition, &LogViewport)>,
) {
    for mut text in &mut texts {
        if log.is_changed() || text.is_added() {
            let joined = log.entries().collect::<Vec<_>>().join("\n");
            set_text(&mut text, &joined);
        }
    }
    // Layout runs after `Update`, so this trails new content by one frame.
    for (computed, mut position, viewport) in &mut viewports {
        let bottom = max_offset(computed);
        if viewport.pinned && position.y != bottom {
            position.y = bottom;
        }
    }
}
