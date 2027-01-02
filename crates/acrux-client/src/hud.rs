// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Exploration HUD, minimap, and game log.
//!
//! The HUD is a native `bevy_ui` overlay: a status bar (top left), a north-up
//! minimap (top right), the party portrait strip (bottom left), a scrollable
//! game log (bottom right), and a hover tooltip. It only reads the simulation;
//! portrait presses are translated into [`crate::session::SimCommand`]s.
//!
//! Every system tolerates a missing renderer, window, fonts, and assets, so the
//! plugin runs under `MinimalPlugins`.

/// Scrollable game log panel.
pub mod log_panel;
/// North-up minimap panel.
pub mod minimap;
/// Pure minimap projection and rasterization math.
pub mod minimap_math;
/// Party portrait strip.
pub mod portraits;
/// Gold, time, area, and camera status bar.
pub mod status_bar;
/// Hover tooltip following the cursor.
pub mod tooltip;

#[cfg(test)]
mod tests;

use crate::session::{AcruxSet, ClientSettings, UiPointerState};
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui::{RelativeCursorPosition, UiSystems};

const PANEL_BACKGROUND: Color = Color::srgba(0.07, 0.07, 0.09, 0.86);
const PANEL_BORDER: Color = Color::srgb(0.30, 0.28, 0.24);
const TEXT_COLOR: Color = Color::srgb(0.92, 0.90, 0.84);
const MUTED_TEXT_COLOR: Color = Color::srgb(0.66, 0.64, 0.58);
const ACCENT_COLOR: Color = Color::srgb(0.98, 0.80, 0.28);
const SCREEN_MARGIN_PX: f32 = 8.0;

/// Marker on every HUD panel that blocks world clicks, zoom, and edge panning.
#[derive(Component, Debug, Clone, Copy, Default)]
#[require(RelativeCursorPosition, Pickable)]
pub struct HudPanel;

/// Marker on the full-screen, click-through HUD root node.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct HudRoot;

fn label(text: impl Into<String>, size: f32, color: Color) -> (Text, TextFont, TextColor) {
    (
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

/// Common look of a HUD panel positioned by `node`.
fn panel(mut node: Node) -> (HudPanel, Node, BackgroundColor, BorderColor) {
    node.position_type = PositionType::Absolute;
    node.padding = UiRect::all(Val::Px(6.0));
    node.border = UiRect::all(Val::Px(1.0));
    node.border_radius = BorderRadius::all(Val::Px(6.0));
    (
        HudPanel,
        node,
        BackgroundColor(PANEL_BACKGROUND),
        BorderColor::all(PANEL_BORDER),
    )
}

fn set_text(text: &mut Mut<Text>, value: &str) {
    if text.0 != value {
        value.clone_into(&mut text.0);
    }
}

fn spawn_hud(mut commands: Commands, settings: Res<ClientSettings>) {
    commands
        .spawn((
            HudRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            status_bar::spawn(root);
            minimap::spawn(root, settings.0.display_unit);
            portraits::spawn(root);
            log_panel::spawn(root);
        });
    tooltip::spawn(&mut commands);
}

/// Sets [`UiPointerState::over_ui`] while the cursor is over any [`HudPanel`].
fn update_ui_pointer(
    panels: Query<&RelativeCursorPosition, With<HudPanel>>,
    mut pointer: ResMut<UiPointerState>,
) {
    let over_ui = panels.iter().any(RelativeCursorPosition::cursor_over);
    if pointer.over_ui != over_ui {
        pointer.over_ui = over_ui;
    }
}

/// Exploration HUD, minimap, and game log.
pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        crate::session::ensure_session(app);
        app.add_message::<portraits::PortraitPressed>()
            .add_message::<minimap::MinimapPressed>()
            .init_resource::<portraits::PortraitRoster>()
            .init_resource::<minimap::MinimapState>()
            .add_systems(Startup, spawn_hud)
            // Runs right after UI focus so every `Update` system sees this frame's value.
            .add_systems(PreUpdate, update_ui_pointer.after(UiSystems::Focus))
            .add_systems(
                Update,
                (
                    portraits::handle_portrait_presses.in_set(AcruxSet::Input),
                    minimap::handle_minimap_click.in_set(AcruxSet::Input),
                    (
                        (portraits::rebuild_portraits, portraits::update_portraits).chain(),
                        status_bar::update_status_bar,
                        (
                            minimap::update_minimap_image,
                            minimap::update_minimap_markers,
                        )
                            .chain(),
                        log_panel::update_log_panel,
                        tooltip::update_tooltip,
                    )
                        .in_set(AcruxSet::Present),
                ),
            );
    }
}
