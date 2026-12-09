// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The `egui` conversation panel and d20 roll overlay.

use super::roll_overlay::{RollOverlay, RollPhase};
use super::systems::{members_info, npc_anchor};
use super::view::{DialogueView, speaker_strip};
use crate::session::{GameSession, SimCommand, UiPointerState};
use acrux_protocol::GameCommand;
use acrux_protocol::dialogue::DialogueCommand;
use acrux_sim::SPEAKER_SWITCH_RANGE_M;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

/// Draws the conversation panel and records the player's clicks as commands.
pub(crate) fn draw_dialogue(
    mut contexts: EguiContexts,
    view: Res<DialogueView>,
    session: Res<GameSession>,
    mut pointer: ResMut<UiPointerState>,
    mut commands_out: MessageWriter<SimCommand>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    if !view.active {
        return Ok(());
    }
    pointer.over_ui = true;
    let Some(party) = session.0.party() else {
        return Ok(());
    };
    let members = members_info(party);
    let anchor = npc_anchor(&session, view.npc_uid).unwrap_or(Vec3::ZERO);
    let strip = speaker_strip(&members, view.active_member, anchor, SPEAKER_SWITCH_RANGE_M);
    let mut out = Vec::new();

    egui::Window::new("dialogue")
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -24.0])
        .fixed_size([620.0, 0.0])
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Speaking:");
                for button in &strip {
                    let response = ui.add_enabled(
                        button.enabled,
                        egui::Button::new(&button.name).selected(button.active),
                    );
                    let response = if button.enabled {
                        response
                    } else {
                        response.on_disabled_hover_text("Too far from the conversation")
                    };
                    if response.clicked() && !button.active {
                        out.push(DialogueCommand::SwitchSpeaker { member: button.uid });
                    }
                }
            });
            ui.separator();
            ui.label(
                egui::RichText::new(&view.speaker)
                    .strong()
                    .color(egui::Color32::from_rgb(240, 200, 120)),
            );
            ui.label(&view.text);
            ui.separator();
            for choice in &view.choices {
                ui.horizontal_wrapped(|ui| {
                    for tag in &choice.tags {
                        ui.label(
                            egui::RichText::new(tag).color(egui::Color32::from_rgb(130, 190, 255)),
                        );
                    }
                    let label = format!("{}. {}", choice.number, choice.text);
                    if ui.button(label).clicked() {
                        out.push(DialogueCommand::Choose {
                            index: choice.index,
                        });
                    }
                });
                if let Some(preview) = &choice.preview {
                    ui.label(
                        egui::RichText::new(&preview.summary)
                            .small()
                            .color(egui::Color32::from_rgb(180, 180, 180)),
                    )
                    .on_hover_text(&preview.tooltip);
                }
            }
            ui.separator();
            if ui.button("Leave (Esc)").clicked() {
                out.push(DialogueCommand::End);
            }
        });

    for command in out {
        commands_out.write(SimCommand(GameCommand::Dialogue(command)));
    }
    Ok(())
}

/// Draws the d20 roll overlay.
pub(crate) fn draw_roll_overlay(mut contexts: EguiContexts, overlay: Res<RollOverlay>) -> Result {
    let ctx = contexts.ctx_mut()?;
    let (Some(roll), Some(face), Some(phase)) =
        (overlay.roll(), overlay.displayed_value(), overlay.phase())
    else {
        return Ok(());
    };
    // Truncation is intended: a 0..=255 channel from a 0..=1 opacity.
    let alpha = (overlay.alpha() * 255.0) as u8;
    let tint = |r, g, b| egui::Color32::from_rgba_unmultiplied(r, g, b, alpha);
    let outcome = if roll.success {
        tint(110, 230, 130)
    } else {
        tint(240, 100, 90)
    };
    egui::Area::new(egui::Id::new("acrux_roll_overlay"))
        .order(egui::Order::Foreground)
        .interactable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 90.0])
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgba_unmultiplied(
                    16,
                    16,
                    24,
                    alpha / 4 * 3,
                ))
                .corner_radius(10.0)
                .inner_margin(14.0)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new(&roll.label).color(tint(130, 190, 255)));
                        let color = if phase == RollPhase::Settled {
                            outcome
                        } else {
                            tint(230, 230, 230)
                        };
                        ui.label(
                            egui::RichText::new(format!("d20: {face}"))
                                .size(40.0)
                                .strong()
                                .color(color),
                        );
                        if phase == RollPhase::Settled {
                            ui.label(egui::RichText::new(roll.breakdown_line()).color(outcome));
                            ui.label(
                                egui::RichText::new(if roll.success {
                                    "Success"
                                } else {
                                    "Failure"
                                })
                                .strong()
                                .color(outcome),
                            );
                        }
                    });
                });
        });
    Ok(())
}
