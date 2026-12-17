// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Folds simulation combat events into the view, the log, floating numbers,
//! and the camera.

use super::hud::spawn_floating;
use super::log::log_lines;
use super::numbers::floating_numbers;
use super::{CombatPreview, CombatView, SavedCameraMode, Targeting};
use crate::session::{CameraState, GameLog, SimEvent};
use acrux_domain::config::CameraMode;
use acrux_protocol::GameEvent;
use acrux_protocol::combat::CombatEvent;
use bevy::prelude::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn ingest_events(
    mut commands: Commands,
    mut events: MessageReader<SimEvent>,
    mut view: ResMut<CombatView>,
    mut log: ResMut<GameLog>,
    mut camera: ResMut<CameraState>,
    mut saved: ResMut<SavedCameraMode>,
    mut targeting: ResMut<Targeting>,
    mut preview: ResMut<CombatPreview>,
) {
    let combat: Vec<CombatEvent> = events
        .read()
        .filter_map(|e| match &e.0 {
            GameEvent::Combat(event) => Some(event.clone()),
            _ => None,
        })
        .collect();
    for event in &combat {
        view.apply(event);
        for line in log_lines(event, &|uid| view.name(uid)) {
            log.push(line);
        }
        for number in floating_numbers(event) {
            spawn_floating(&mut commands, &number);
        }
        match event {
            CombatEvent::Started { .. } => {
                // Combat plays from above; remember where to return to.
                saved.0 = (camera.mode != CameraMode::Isometric).then_some(camera.mode);
                camera.mode = CameraMode::Isometric;
            }
            CombatEvent::Ended { .. } => {
                if let Some(mode) = saved.0.take() {
                    camera.mode = mode;
                }
                *targeting = Targeting::None;
                *preview = CombatPreview::default();
            }
            CombatEvent::TurnStarted { .. } => {
                *targeting = Targeting::None;
                *preview = CombatPreview::default();
            }
            _ => {}
        }
    }
}
