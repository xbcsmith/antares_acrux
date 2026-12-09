// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Dialogue UI (Phase 6): the conversation panel with visible check tags and
//! DC previews, speaker switching, the d20 roll overlay, and the
//! shot / reverse-shot camera.
//!
//! The simulation owns the conversation. This module turns
//! [`acrux_protocol::dialogue::DialogueEvent`]s into a [`DialogueView`], draws
//! it, and turns clicks and keys into `DialogueCommand`s.
//!
//! Controls: `1`-`9` pick the numbered reply, `Escape` (the cancel binding)
//! leaves the conversation, and the speaker strip hands the conversation to a
//! party member within range of the NPC.

pub mod camera;
mod draw;
pub mod roll_overlay;
mod systems;
pub mod view;

pub use camera::{CameraPose, DialogueCamera, ShotDirector, ShotKind, shot_for};
pub use roll_overlay::{RollInfo, RollOverlay, RollPhase};
pub use view::{ChoiceRow, DialogueView, MemberInfo, PreviewRow, SpeakerButton, speaker_strip};

use crate::session::{AcruxSet, ensure_session};
use bevy::prelude::*;
use bevy_egui::EguiPrimaryContextPass;

/// Dialogue state, input, overlay clock, and camera without any drawing.
///
/// Runs under `MinimalPlugins`, which is how the headless tests drive it.
pub struct DialogueLogicPlugin;

impl Plugin for DialogueLogicPlugin {
    fn build(&self, app: &mut App) {
        ensure_session(app);
        app.init_resource::<DialogueView>()
            .init_resource::<RollOverlay>()
            .init_resource::<DialogueCamera>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(
                Update,
                (
                    systems::dialogue_keys.in_set(AcruxSet::Input),
                    (systems::ingest_events, systems::update_shot_positions)
                        .chain()
                        .in_set(AcruxSet::Sync),
                    (systems::tick_overlay, systems::drive_dialogue_camera)
                        .chain()
                        .in_set(AcruxSet::Present),
                ),
            );
    }
}

/// The dialogue UI with `egui` drawing. Add after
/// [`ScreensPlugin`](crate::screens::ScreensPlugin), which provides the
/// renderer; tests use [`DialogueLogicPlugin`].
pub struct DialoguePlugin;

impl Plugin for DialoguePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<DialogueLogicPlugin>() {
            app.add_plugins(DialogueLogicPlugin);
        }
        app.add_systems(
            EguiPrimaryContextPass,
            (draw::draw_dialogue, draw::draw_roll_overlay),
        );
    }
}
