// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Gold, calendar, area, camera mode, reach, and party order status bar.

use super::{ACCENT_COLOR, MUTED_TEXT_COLOR, SCREEN_MARGIN_PX, TEXT_COLOR, label, panel, set_text};
use crate::area_loader::ActiveCampaign;
use crate::input::formation::{cycle_formation, toggle_group};
use crate::session::{CameraState, ClientSettings, GameSession, SimCommand};
use acrux_domain::config::CameraMode;
use acrux_domain::types::{Calendar, GameTime, TimeOfDay};
use bevy::picking::events::PointerPress;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;

/// Which value a status bar text shows.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusField {
    /// Name of the loaded area.
    Area,
    /// Shared party gold.
    Gold,
    /// Day, clock, and time-of-day name.
    Time,
    /// Active camera mode.
    Camera,
    /// Interaction reach in the campaign's display unit.
    Reach,
    /// Party formation; click to cycle.
    Formation,
    /// Follow mode; click to switch between following and walking alone.
    Follow,
}

/// Turns presses on the clickable fields into party orders.
fn on_status_press(
    mut press: On<PointerPress>,
    fields: Query<&StatusField>,
    session: Res<GameSession>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    if press.button != PointerButton::Primary {
        return;
    }
    let command = match fields.get(press.entity) {
        Ok(StatusField::Formation) => cycle_formation(&session.0),
        Ok(StatusField::Follow) => toggle_group(&session.0),
        _ => return,
    };
    commands_out.write(SimCommand(command));
    press.propagate(false);
}

/// Formats the calendar date and 24-hour clock.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::status_bar::format_clock;
/// use acrux_domain::types::{Calendar, GameTime};
///
/// let time = GameTime { day: 33, hour: 7, minute: 5, second: 0 };
/// assert_eq!(format_clock(time, &Calendar::default()), "Y1 M2 D3  07:05");
///
/// let named = Calendar { month_names: vec!["Frost".into(); 12], ..Calendar::default() };
/// assert_eq!(format_clock(time, &named), "Y1 Frost D3  07:05");
/// ```
#[must_use]
pub fn format_clock(time: GameTime, calendar: &Calendar) -> String {
    let date = time.date(calendar);
    format!(
        "Y{} {} D{}  {:02}:{:02}",
        date.year,
        calendar.month_name(date.month),
        date.day,
        time.hour,
        time.minute
    )
}

/// Display name of a time-of-day period.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::status_bar::time_of_day_name;
/// use acrux_domain::types::TimeOfDay;
///
/// assert_eq!(time_of_day_name(TimeOfDay::Dusk), "Dusk");
/// ```
#[must_use]
pub const fn time_of_day_name(period: TimeOfDay) -> &'static str {
    match period {
        TimeOfDay::Night => "Night",
        TimeOfDay::Dawn => "Dawn",
        TimeOfDay::Morning => "Morning",
        TimeOfDay::Afternoon => "Afternoon",
        TimeOfDay::Dusk => "Dusk",
        TimeOfDay::Evening => "Evening",
    }
}

/// Display name of a camera mode.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::status_bar::camera_mode_name;
/// use acrux_domain::config::CameraMode;
///
/// assert_eq!(camera_mode_name(CameraMode::Isometric), "Tactical");
/// ```
#[must_use]
pub const fn camera_mode_name(mode: CameraMode) -> &'static str {
    match mode {
        CameraMode::ThirdPerson => "Third Person",
        CameraMode::Isometric => "Tactical",
    }
}

pub(super) fn spawn(root: &mut ChildSpawnerCommands) {
    root.spawn(panel(Node {
        left: Val::Px(SCREEN_MARGIN_PX),
        top: Val::Px(SCREEN_MARGIN_PX),
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: Val::Px(18.0),
        ..default()
    }))
    .with_children(|bar| {
        for (field, size, color) in [
            (StatusField::Area, 16.0, TEXT_COLOR),
            (StatusField::Gold, 14.0, ACCENT_COLOR),
            (StatusField::Time, 14.0, TEXT_COLOR),
            (StatusField::Camera, 13.0, MUTED_TEXT_COLOR),
            (StatusField::Reach, 13.0, MUTED_TEXT_COLOR),
            (StatusField::Formation, 14.0, TEXT_COLOR),
            (StatusField::Follow, 14.0, TEXT_COLOR),
        ] {
            let mut entry = bar.spawn((field, label("", size, color)));
            if matches!(field, StatusField::Formation | StatusField::Follow) {
                entry.observe(on_status_press);
            }
        }
    });
}

/// Refreshes every [`StatusField`] text.
pub(super) fn update_status_bar(
    session: Res<GameSession>,
    settings: Res<ClientSettings>,
    camera: Res<CameraState>,
    campaign: Option<Res<ActiveCampaign>>,
    mut fields: Query<(&StatusField, &mut Text)>,
) {
    for (field, mut text) in &mut fields {
        let value = match field {
            StatusField::Area => campaign
                .as_ref()
                .and_then(|c| c.database.area(c.loaded_area_id.as_ref()?))
                .map_or_else(|| "Unknown area".to_string(), |a| a.name.clone()),
            StatusField::Gold => {
                format!("Gold {}", session.0.party().map_or(0, |p| p.gold))
            }
            StatusField::Time => {
                let time = session.0.time;
                format!(
                    "{}  {}",
                    format_clock(time, &session.0.rules().levels.system.time.calendar),
                    time_of_day_name(time.time_of_day())
                )
            }
            StatusField::Camera => format!("Camera: {}", camera_mode_name(camera.mode)),
            StatusField::Reach => format!(
                "Reach {}",
                settings
                    .0
                    .display_unit
                    .format_distance(settings.0.controls.interaction_radius_m)
            ),
            StatusField::Formation => format!("[{}]", session.0.formation().label()),
            StatusField::Follow => format!("[{}]", session.0.follow_mode().label()),
        };
        set_text(&mut text, &value);
    }
}
