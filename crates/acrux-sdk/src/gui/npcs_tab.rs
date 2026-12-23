// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Dedicated NPCs tab (`Table::Npcs`): renders the standard NPC record list and
//! schema form alongside a Service Dialogue Inspector for generating, syncing,
//! cleaning up, and jumping to merchant/trainer/inn/temple dialogues.

use super::audio::AudioPreview;
use super::records::{self, RecordsState};
use crate::editor::EditorProject;
use crate::editor::dialogue_ops::{
    self, NpcServiceKind, ServiceDialogueStatus, required_services, service_action_for,
    service_dialogue_status,
};
use crate::editor::document::Table;
use acrux_domain::dialogue::DialogueTree;
use acrux_domain::npc::NpcDefinition;
use acrux_domain::types::ContentId;
use egui::Color32;

/// Width of the Service Dialogue Inspector panel beside the NPC records.
const SERVICE_INSPECTOR_WIDTH: f32 = 340.0;

/// Persistent UI state for the NPCs tab.
#[derive(Default)]
pub struct NpcsState {
    /// When enabled, toggling service roles immediately syncs the NPC's dialogue.
    pub auto_sync: bool,
}

/// Outcome of rendering [`show`] for one frame.
#[derive(Default)]
pub struct NpcsOutcome {
    /// Optional status bar message.
    pub status: Option<String>,
    /// Optional dialogue ID requested to open in the Dialogue Editor tab.
    pub open_dialogue: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
struct ServiceRoleSnapshot {
    index: usize,
    npc_id: ContentId,
    required: Vec<NpcServiceKind>,
}

fn capture_role_snapshot(
    project: &EditorProject,
    state: &RecordsState,
) -> Option<ServiceRoleSnapshot> {
    let index = state.selected(Table::Npcs)?;
    let val = project.records(Table::Npcs).get(index)?;
    let npc: NpcDefinition = serde_json::from_value(val.clone()).ok()?;
    Some(ServiceRoleSnapshot {
        index,
        npc_id: npc.id.clone(),
        required: required_services(&npc),
    })
}

fn apply_auto_sync(
    project: &mut EditorProject,
    state: &RecordsState,
    before: Option<ServiceRoleSnapshot>,
) -> Option<String> {
    let before = before?;
    let after = capture_role_snapshot(project, state)?;
    if before.index != after.index || before.npc_id != after.npc_id {
        return None;
    }
    if before.required == after.required {
        return None;
    }

    let added = after
        .required
        .iter()
        .any(|kind| !before.required.contains(kind));
    let removed = before
        .required
        .iter()
        .any(|kind| !after.required.contains(kind));

    let mut messages = Vec::new();
    if added {
        match dialogue_ops::create_or_repair_service_dialogue(project, after.index) {
            Ok(msg) => messages.push(msg),
            Err(err) => return Some(err.to_string()),
        }
    }
    if removed {
        match dialogue_ops::remove_service_actions_for_npc(project, after.index) {
            Ok(msg) => messages.push(msg),
            Err(err) => return Some(err.to_string()),
        }
    }
    if messages.is_empty() {
        None
    } else {
        Some(messages.join(" "))
    }
}

fn has_disabled_service_actions(npc: &NpcDefinition, dialogues: &[DialogueTree]) -> bool {
    let Some(dialogue_id) = &npc.dialogue_id else {
        return false;
    };
    let Some(tree) = dialogues.iter().find(|d| &d.id == dialogue_id) else {
        return false;
    };
    let enabled = required_services(npc);
    let disabled_actions: Vec<_> = NpcServiceKind::ALL
        .iter()
        .copied()
        .filter(|kind| !enabled.contains(kind))
        .map(|kind| service_action_for(kind, &npc.id))
        .collect();
    if disabled_actions.is_empty() {
        return false;
    }

    tree.nodes.values().any(|node| {
        node.actions.iter().any(|a| disabled_actions.contains(a))
            || node.choices.iter().any(|choice| {
                choice.actions.iter().any(|a| disabled_actions.contains(a))
                    || choice.check.as_ref().is_some_and(|check| {
                        check
                            .success_actions
                            .iter()
                            .any(|a| disabled_actions.contains(a))
                            || check
                                .failure_actions
                                .iter()
                                .any(|a| disabled_actions.contains(a))
                    })
            })
    })
}

fn role_label(npc: &NpcDefinition, kind: NpcServiceKind) -> String {
    match kind {
        NpcServiceKind::SkillTrainer => {
            let count = npc.features.trainable_skill_ids.len();
            let noun = if count == 1 { "skill" } else { "skills" };
            format!("Skill Trainer ({count} {noun})")
        }
        _ => kind.label().to_string(),
    }
}

fn draw_inspector(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    records: &RecordsState,
    state: &mut NpcsState,
    outcome: &mut NpcsOutcome,
) {
    ui.heading("Service Dialogue");
    ui.separator();

    ui.checkbox(
        &mut state.auto_sync,
        "Auto-create/sync dialogue when toggling service roles",
    );
    ui.separator();

    let Some(npc_index) = records.selected(Table::Npcs) else {
        ui.weak("Select an NPC to inspect its service dialogue.");
        return;
    };
    let Some(npc_val) = project.records(Table::Npcs).get(npc_index) else {
        ui.weak("Select an NPC to inspect its service dialogue.");
        return;
    };
    let npc: NpcDefinition = match serde_json::from_value(npc_val.clone()) {
        Ok(npc) => npc,
        Err(err) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Invalid NPC record: {err}"),
            );
            return;
        }
    };

    let required = required_services(&npc);
    ui.strong("Detected Roles");
    if required.is_empty() {
        ui.weak("None (non-service NPC)");
    } else {
        for &kind in &required {
            ui.label(format!("- {}", role_label(&npc, kind)));
        }
    }

    ui.add_space(8.0);
    ui.strong("Dialogue Status");

    let dialogues: Vec<DialogueTree> = project
        .records(Table::Dialogues)
        .iter()
        .filter_map(|v| serde_json::from_value::<DialogueTree>(v.clone()).ok())
        .collect();
    let status = service_dialogue_status(&npc, &dialogues);

    match &status {
        ServiceDialogueStatus::Ok => {
            ui.colored_label(Color32::from_rgb(80, 200, 120), "Dialogue synced");
        }
        ServiceDialogueStatus::NotApplicable => {
            ui.weak("No service dialogue required");
        }
        ServiceDialogueStatus::MissingDialogue => {
            ui.colored_label(ui.visuals().warn_fg_color, "No dialogue assigned");
        }
        ServiceDialogueStatus::MissingActions(missing) => {
            let names: Vec<&str> = missing.iter().map(|k| k.label()).collect();
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("Missing actions: {}", names.join(", ")),
            );
        }
        ServiceDialogueStatus::BrokenDialogueRef(id) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Broken dialogue reference: '{id}'"),
            );
        }
    }

    ui.add_space(10.0);
    ui.strong("Actions");

    let needs_create = matches!(
        status,
        ServiceDialogueStatus::MissingDialogue | ServiceDialogueStatus::BrokenDialogueRef(_)
    );
    if needs_create && ui.button("Auto-Create Service Dialogue").clicked() {
        match dialogue_ops::create_or_repair_service_dialogue(project, npc_index) {
            Ok(msg) => outcome.status = Some(msg),
            Err(err) => outcome.status = Some(err.to_string()),
        }
        ui.ctx().request_repaint();
    }

    if matches!(status, ServiceDialogueStatus::MissingActions(_))
        && ui.button("Add Missing Service Choices").clicked()
    {
        match dialogue_ops::create_or_repair_service_dialogue(project, npc_index) {
            Ok(msg) => outcome.status = Some(msg),
            Err(err) => outcome.status = Some(err.to_string()),
        }
        ui.ctx().request_repaint();
    }

    if has_disabled_service_actions(&npc, &dialogues)
        && ui.button("Clean Up Disabled Service Choices").clicked()
    {
        match dialogue_ops::remove_service_actions_for_npc(project, npc_index) {
            Ok(msg) => outcome.status = Some(msg),
            Err(err) => outcome.status = Some(err.to_string()),
        }
        ui.ctx().request_repaint();
    }

    if let Some(dialogue_id) = &npc.dialogue_id
        && dialogues.iter().any(|d| &d.id == dialogue_id)
        && ui.button("Open in Dialogue Editor").clicked()
    {
        outcome.open_dialogue = Some(dialogue_id.as_str().to_string());
        ui.ctx().request_repaint();
    }
}

/// Draws the NPCs tab with the record editor on the left and the Service
/// Dialogue Inspector on the right.
pub fn show(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    records: &mut RecordsState,
    state: &mut NpcsState,
    audio: &mut AudioPreview,
    coalesce: Option<&str>,
) -> NpcsOutcome {
    let mut outcome = NpcsOutcome::default();
    let before = if state.auto_sync {
        capture_role_snapshot(project, records)
    } else {
        None
    };

    let available = ui.available_size();
    let height = available.y;
    let sep = 1.0 + 2.0 * ui.spacing().item_spacing.x;
    let left_width = (available.x - SERVICE_INSPECTOR_WIDTH - sep).max(480.0);

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(left_width, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    outcome.status =
                        records::show(ui, project, records, audio, Table::Npcs, coalesce);
                });
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(SERVICE_INSPECTOR_WIDTH, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("npc_service_inspector")
                    .auto_shrink([true, false])
                    .show(ui, |ui| {
                        draw_inspector(ui, project, records, state, &mut outcome);
                    });
            },
        );
    });

    if state.auto_sync
        && let Some(sync_status) = apply_auto_sync(project, records, before)
    {
        outcome.status = Some(sync_status);
        ui.ctx().request_repaint();
    }

    outcome
}
