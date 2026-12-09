// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Exploration banter shown as overhead speech bubbles.
//!
//! `CompanionEvent::Banter` lines queue in [`BanterQueue`] and play one at a
//! time above the speaking party member. Nothing plays while a dialogue is
//! open; the queue resumes when it ends. Each line is also written to the
//! game log when its bubble appears.

mod queue;

pub use queue::{
    BASE_SECS, BanterLine, BanterQueue, FADE_SECS, Playing, SECS_PER_CHAR, duration_for,
};

use crate::session::{AcruxSet, GameLog, GameSession, MainCamera, SimEvent, ensure_session};
use acrux_protocol::GameEvent;
use acrux_protocol::companion::CompanionEvent;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};

/// Height above a member's feet where the bubble is anchored, meters.
const BUBBLE_HEIGHT_M: f32 = 2.4;

/// Turns banter events into queued lines.
///
/// Lines whose speaker is unknown are still queued; they show over the lead.
#[must_use]
pub fn lines_from_event(event: &CompanionEvent) -> Vec<BanterLine> {
    let CompanionEvent::Banter {
        lines,
        speaker_uids,
        ..
    } = event
    else {
        return Vec::new();
    };
    lines
        .iter()
        .enumerate()
        .map(|(i, (speaker, text))| BanterLine {
            speaker: speaker.clone(),
            text: text.clone(),
            uid: speaker_uids.get(i).copied().flatten(),
        })
        .collect()
}

fn ingest_banter(mut events: MessageReader<SimEvent>, mut queue: ResMut<BanterQueue>) {
    for SimEvent(event) in events.read() {
        if let GameEvent::Companion(companion) = event {
            queue.push(lines_from_event(companion));
        }
    }
}

fn tick_banter(
    time: Res<Time>,
    session: Res<GameSession>,
    mut queue: ResMut<BanterQueue>,
    mut log: ResMut<GameLog>,
) {
    let hold = session.0.dialogue_active();
    for line in queue.advance(time.delta_secs(), hold) {
        log.push(format!("{}: \"{}\"", line.speaker, line.text));
    }
}

/// Banter queue and timing without any drawing; runs under `MinimalPlugins`.
pub struct BanterLogicPlugin;

impl Plugin for BanterLogicPlugin {
    fn build(&self, app: &mut App) {
        ensure_session(app);
        app.init_resource::<BanterQueue>().add_systems(
            Update,
            (ingest_banter, tick_banter)
                .chain()
                .in_set(AcruxSet::Present),
        );
    }
}

/// Banter with speech bubbles. Add after [`crate::screens::ScreensPlugin`],
/// which provides the `egui` renderer.
pub struct BanterPlugin;

impl Plugin for BanterPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<BanterLogicPlugin>() {
            app.add_plugins(BanterLogicPlugin);
        }
        app.add_systems(EguiPrimaryContextPass, draw_bubble);
    }
}

fn draw_bubble(
    mut contexts: EguiContexts,
    queue: Res<BanterQueue>,
    session: Res<GameSession>,
    cameras: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let (Some(playing), Some(party), Ok((camera, camera_transform))) =
        (queue.current(), session.0.party(), cameras.single())
    else {
        return Ok(());
    };
    let member = playing
        .line
        .uid
        .and_then(|uid| party.member(uid))
        .unwrap_or_else(|| party.lead());
    let head = Vec3::from_array(member.position.to_array()) + Vec3::Y * BUBBLE_HEIGHT_M;
    let Ok(point) = camera.world_to_viewport(camera_transform, head) else {
        return Ok(());
    };
    // Truncation is intended: a 0..=255 channel from a 0..=1 opacity.
    let channel = |alpha: f32| (alpha * 255.0) as u8;
    let alpha = playing.alpha();
    egui::Area::new(egui::Id::new("acrux_banter_bubble"))
        .order(egui::Order::Foreground)
        .interactable(false)
        .fixed_pos(egui::pos2(point.x, point.y))
        .pivot(egui::Align2::CENTER_BOTTOM)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_unmultiplied(
                    20,
                    20,
                    28,
                    channel(alpha * 0.85),
                ))
                .corner_radius(8.0)
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.set_max_width(260.0);
                    let tint =
                        |r, g, b| egui::Color32::from_rgba_unmultiplied(r, g, b, channel(alpha));
                    ui.label(
                        egui::RichText::new(&playing.line.speaker)
                            .strong()
                            .color(tint(240, 200, 120)),
                    );
                    ui.label(egui::RichText::new(&playing.line.text).color(tint(235, 235, 235)));
                });
        });
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used)] // Test fixtures: invalid literals should fail loudly.
mod tests {
    use super::*;
    use acrux_domain::types::{ContentId, EntityUid};

    #[test]
    fn test_lines_from_event_with_missing_speakers_maps_uids_in_order() {
        let uid = EntityUid::new();
        let event = CompanionEvent::Banter {
            banter_id: ContentId::new("chat").expect("slug"),
            lines: vec![("A".into(), "hi".into()), ("B".into(), "yo".into())],
            speaker_uids: vec![Some(uid)],
        };
        let lines = lines_from_event(&event);
        assert_eq!(
            lines.iter().map(|l| l.uid).collect::<Vec<_>>(),
            [Some(uid), None]
        );
        assert_eq!(lines[1].text, "yo");
    }
}
