// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Dedicated SDK Dialogue Editor tab (`Table::Dialogues`): a three-column
//! editor with template creation, node graph diagnostics, target node
//! pickers, and an interactive conversation flow simulator.

use super::form::{self, Refs};
use crate::editor::EditorProject;
use crate::editor::dialogue_ops::{
    self, DialogueGraphReport, DialogueTemplateKind, analyze_dialogue_graph,
};
use crate::editor::document::{DocKey, Table, record_id};
use crate::editor::schema::story;
use acrux_domain::dialogue::{CheckKind, DialogueChoice, DialogueTree, NodeId};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// Width of the dialogues list column.
const LIST_WIDTH: f32 = 220.0;
/// Width of the tree & nodes column.
const NODES_WIDTH: f32 = 250.0;

/// Active mode in the right-hand node inspector / simulator column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorMode {
    /// Edit the selected node's text, conditions, actions, and choices.
    #[default]
    EditNode,
    /// Walk through the dialogue tree interactively.
    PreviewFlow,
}

/// Outcome of simulating a [`acrux_domain::dialogue::ChoiceCheck`] in
/// [`ConversationPreview`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckOutcome {
    /// Simulate passing the check (`on_success`).
    Success,
    /// Simulate failing the check (`on_failure`).
    Failure,
}

/// Pure, headless conversation simulator for a [`DialogueTree`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConversationPreview {
    /// Identifier of the dialogue tree this preview is tracking.
    pub dialogue_id: String,
    /// Current node ID, or `None` when the conversation has ended.
    pub current_node: Option<NodeId>,
    /// Ordered trail of visited node IDs from the start of the preview.
    pub visited: Vec<NodeId>,
    /// Most recent outcome or error message from stepping the preview.
    pub last_event: Option<String>,
}

impl ConversationPreview {
    /// Initializes a preview at `tree.root`.
    #[must_use]
    pub fn start(tree: &DialogueTree) -> Self {
        if tree.nodes.contains_key(&tree.root) {
            Self {
                dialogue_id: tree.id.as_str().to_string(),
                current_node: Some(tree.root),
                visited: vec![tree.root],
                last_event: None,
            }
        } else {
            Self {
                dialogue_id: tree.id.as_str().to_string(),
                current_node: None,
                visited: Vec::new(),
                last_event: Some(format!("Root node #{} is missing.", tree.root)),
            }
        }
    }

    /// Resets the preview back to `tree.root`.
    pub fn restart(&mut self, tree: &DialogueTree) {
        *self = Self::start(tree);
    }

    /// Advances the preview by selecting `choice_index` on the current node.
    ///
    /// For choices with a `check`, `outcome` selects `on_success` or
    /// `on_failure` (defaulting to [`CheckOutcome::Success`] if `None`).
    pub fn choose(
        &mut self,
        tree: &DialogueTree,
        choice_index: usize,
        outcome: Option<CheckOutcome>,
    ) {
        let Some(curr_id) = self.current_node else {
            return;
        };
        let Some(node) = tree.nodes.get(&curr_id) else {
            self.current_node = None;
            self.last_event = Some(format!("Current node #{curr_id} is missing."));
            return;
        };
        let Some(choice) = node.choices.get(choice_index) else {
            return;
        };

        let next_target = if let Some(check) = &choice.check {
            let resolved = outcome.unwrap_or(CheckOutcome::Success);
            match resolved {
                CheckOutcome::Success => {
                    self.last_event = Some(format!("Check succeeded (DC {})", check.dc));
                    check.on_success
                }
                CheckOutcome::Failure => {
                    self.last_event = Some(format!("Check failed (DC {})", check.dc));
                    check.on_failure
                }
            }
        } else {
            self.last_event = None;
            choice.target
        };

        match next_target {
            None => {
                self.current_node = None;
            }
            Some(next_id) => {
                if tree.nodes.contains_key(&next_id) {
                    self.current_node = Some(next_id);
                    self.visited.push(next_id);
                } else {
                    self.current_node = None;
                    self.last_event =
                        Some(format!("Broken target: node #{next_id} does not exist."));
                }
            }
        }
    }
}

/// Persistent UI state for the Dialogues tab.
#[derive(Default)]
pub struct DialoguesState {
    selected: Option<usize>,
    filter: String,
    selected_node: Option<NodeId>,
    mode: InspectorMode,
    preview: ConversationPreview,
}

impl DialoguesState {
    /// Selects the dialogue tree whose `id` equals `dialogue_id`.
    ///
    /// Returns `true` if a matching dialogue was found and selected.
    pub fn select_by_id(&mut self, project: &EditorProject, dialogue_id: &str) -> bool {
        let Some(index) = project
            .records(Table::Dialogues)
            .iter()
            .position(|record| record_id(record) == Some(dialogue_id))
        else {
            return false;
        };
        self.select_index(project, index);
        true
    }

    fn select_index(&mut self, project: &EditorProject, index: usize) {
        self.selected = Some(index);
        if let Some(record) = project.records(Table::Dialogues).get(index) {
            self.selected_node = initial_node_id(record);
            if let Ok(tree) = serde_json::from_value::<DialogueTree>(record.clone()) {
                self.preview = ConversationPreview::start(&tree);
            } else {
                self.preview = ConversationPreview::default();
            }
        } else {
            self.selected_node = None;
            self.preview = ConversationPreview::default();
        }
    }
}

fn initial_node_id(record: &Value) -> Option<NodeId> {
    let root = record
        .get("root")
        .and_then(Value::as_u64)
        .and_then(|v| u16::try_from(v).ok());
    let ids = sorted_node_ids(record);
    if let Some(root_id) = root
        && ids.contains(&root_id)
    {
        return Some(root_id);
    }
    ids.into_iter().next()
}

fn sorted_node_ids(record: &Value) -> Vec<NodeId> {
    let mut ids: Vec<NodeId> = record
        .get("nodes")
        .and_then(Value::as_object)
        .map(|nodes| {
            nodes
                .keys()
                .filter_map(|k| k.parse::<NodeId>().ok())
                .collect()
        })
        .unwrap_or_default();
    ids.sort_unstable();
    ids
}

fn snippet(text: &str, max_chars: usize) -> String {
    let single_line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single_line.is_empty() {
        return "(empty)".to_string();
    }
    let count = single_line.chars().count();
    if count <= max_chars {
        single_line
    } else {
        let mut out: String = single_line
            .chars()
            .take(max_chars.saturating_sub(3))
            .collect();
        out.push_str("...");
        out
    }
}

/// Draws the Dialogues tab. Returns a message for the status bar, if any.
pub fn show(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut DialoguesState,
    coalesce: Option<&str>,
) -> Option<String> {
    ui.horizontal(|ui| {
        ui.heading(Table::Dialogues.title());
        ui.weak(
            project
                .path(&DocKey::Table(Table::Dialogues))
                .unwrap_or(Table::Dialogues.file()),
        );
    });
    ui.separator();

    // Clamp stale selection if records were deleted or undone.
    let total = project.records(Table::Dialogues).len();
    if let Some(idx) = state.selected
        && idx >= total
    {
        state.selected = total.checked_sub(1);
    }

    // Pre-compute column widths before entering ui.horizontal.
    let available = ui.available_size();
    let height = available.y;
    let sep_total = (1.0 + 2.0 * ui.spacing().item_spacing.x) * 2.0;
    let inspector_width = (available.x - LIST_WIDTH - NODES_WIDTH - sep_total).max(280.0);

    let mut status = None;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(LIST_WIDTH, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                status = show_dialogues_list(ui, project, state).or(status.take());
            },
        );
        ui.separator();

        let Some(sel_idx) = state.selected else {
            ui.allocate_ui_with_layout(
                egui::vec2(NODES_WIDTH, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.weak("Select a dialogue, or add one.");
                },
            );
            ui.separator();
            ui.allocate_ui_with_layout(
                egui::vec2(inspector_width, height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.weak("No dialogue selected.");
                },
            );
            return;
        };

        let Some(mut record) = project.records(Table::Dialogues).get(sel_idx).cloned() else {
            return;
        };

        // Ensure a valid node is selected if possible.
        let node_ids = sorted_node_ids(&record);
        if state.selected_node.is_none_or(|id| !node_ids.contains(&id)) {
            state.selected_node = initial_node_id(&record);
        }

        let mut changed = false;
        ui.allocate_ui_with_layout(
            egui::vec2(NODES_WIDTH, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                let (node_changed, node_status) = show_nodes_panel(ui, &mut record, state);
                changed |= node_changed;
                status = node_status.or(status.take());
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(inspector_width, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                let (insp_changed, insp_status) =
                    show_inspector_panel(ui, project, &mut record, state);
                changed |= insp_changed;
                status = insp_status.or(status.take());
            },
        );

        if changed {
            let mut records = project.records(Table::Dialogues).to_vec();
            if sel_idx < records.len() {
                records[sel_idx] = record;
                project.set_records(Table::Dialogues, records, coalesce);
                ui.ctx().request_repaint();
            }
        }
    });
    status
}

fn show_dialogues_list(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut DialoguesState,
) -> Option<String> {
    let mut status = None;
    ui.add(
        egui::TextEdit::singleline(&mut state.filter)
            .hint_text("Search")
            .desired_width(LIST_WIDTH - 16.0),
    );
    let needle = state.filter.to_lowercase();
    let total = project.records(Table::Dialogues).len();
    let has_selection = state.selected.is_some_and(|i| i < total);

    ui.horizontal(|ui| {
        if ui.button("Add").clicked() {
            match project.add_record(Table::Dialogues) {
                Ok(index) => {
                    state.select_index(project, index);
                    ui.ctx().request_repaint();
                }
                Err(err) => status = Some(err.to_string()),
            }
        }
        if ui
            .add_enabled(has_selection, egui::Button::new("Duplicate"))
            .clicked()
            && let Some(idx) = state.selected
        {
            match project.duplicate_record(Table::Dialogues, idx) {
                Ok(index) => {
                    state.select_index(project, index);
                    ui.ctx().request_repaint();
                }
                Err(err) => status = Some(err.to_string()),
            }
        }
        if ui
            .add_enabled(has_selection, egui::Button::new("Delete"))
            .clicked()
            && let Some(idx) = state.selected
        {
            project.remove_record(Table::Dialogues, idx);
            let new_len = project.records(Table::Dialogues).len();
            if new_len == 0 {
                state.selected = None;
                state.selected_node = None;
            } else {
                state.select_index(project, idx.min(new_len - 1));
            }
            ui.ctx().request_repaint();
        }
    });

    ui.menu_button("New from Template...", |ui| {
        for &kind in DialogueTemplateKind::ALL {
            if ui.button(kind.label()).clicked() {
                match dialogue_ops::new_dialogue_from_template(kind, kind.slug(), "Speaker")
                    .and_then(|val| {
                        project
                            .add_record_value(Table::Dialogues, val)
                            .map_err(|e| e.to_string())
                    }) {
                    Ok(index) => {
                        state.select_index(project, index);
                        status = Some(format!("Created {} dialogue", kind.label()));
                        ui.ctx().request_repaint();
                    }
                    Err(err) => {
                        status = Some(format!("Failed to create template: {err}"));
                    }
                }
                ui.close();
            }
        }
    });

    ui.weak(format!("{total} dialogue(s)"));
    egui::ScrollArea::vertical()
        .id_salt("dialogues_list_scroll")
        .auto_shrink([true, false])
        .show(ui, |ui| {
            let mut clicked_index = None;
            for (index, record) in project.records(Table::Dialogues).iter().enumerate() {
                let id = record_id(record).unwrap_or("(no id)");
                let speaker = record
                    .get("speaker")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let label = if speaker.is_empty() {
                    id.to_string()
                } else {
                    format!("{id} - {speaker}")
                };
                if !label.to_lowercase().contains(&needle) {
                    continue;
                }

                let (errors, warnings, parse_err) = dialogue_badge_counts(record);
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        let chosen = state.selected == Some(index);
                        if ui.selectable_label(chosen, &label).clicked() {
                            clicked_index = Some(index);
                        }
                        if parse_err {
                            ui.colored_label(ui.visuals().error_fg_color, "[ERR]");
                        } else {
                            if errors > 0 {
                                ui.colored_label(
                                    ui.visuals().error_fg_color,
                                    format!("[{errors}E]"),
                                );
                            }
                            if warnings > 0 {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    format!("[{warnings}W]"),
                                );
                            }
                        }
                    });
                });
            }
            if let Some(index) = clicked_index {
                state.select_index(project, index);
                ui.ctx().request_repaint();
            }
        });

    status
}

fn dialogue_badge_counts(record: &Value) -> (usize, usize, bool) {
    let Ok(tree) = serde_json::from_value::<DialogueTree>(record.clone()) else {
        return (0, 0, true);
    };
    let report = analyze_dialogue_graph(&tree);
    let errors = usize::from(report.missing_root) + report.broken_targets.len();
    let warnings = report.unreachable.len();
    (errors, warnings, false)
}

fn show_nodes_panel(
    ui: &mut egui::Ui,
    record: &mut Value,
    state: &mut DialoguesState,
) -> (bool, Option<String>) {
    let mut changed = false;
    let mut status = None;
    let node_ids = sorted_node_ids(record);
    let node_set: BTreeSet<NodeId> = node_ids.iter().copied().collect();

    // Dialogue header editor: id (slugified), speaker, root ComboBox.
    let mut id_text = record
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    ui.horizontal(|ui| {
        ui.label("ID");
        if ui
            .add(egui::TextEdit::singleline(&mut id_text).desired_width(180.0))
            .changed()
        {
            record["id"] = Value::from(form::slugify(&id_text));
            changed = true;
        }
    });

    let mut speaker_text = record
        .get("speaker")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    ui.horizontal(|ui| {
        ui.label("Speaker");
        if ui
            .add(egui::TextEdit::singleline(&mut speaker_text).desired_width(160.0))
            .changed()
        {
            record["speaker"] = Value::from(speaker_text);
            changed = true;
        }
    });

    let current_root = record
        .get("root")
        .and_then(Value::as_u64)
        .and_then(|v| u16::try_from(v).ok())
        .unwrap_or(1);
    let root_missing = !node_set.contains(&current_root);
    let root_label = if root_missing {
        egui::RichText::new(format!("#{current_root} (missing)")).color(ui.visuals().error_fg_color)
    } else {
        egui::RichText::new(format!("#{current_root}"))
    };
    ui.horizontal(|ui| {
        ui.label("Root");
        egui::ComboBox::from_id_salt("dialogue_root_combo")
            .selected_text(root_label)
            .width(150.0)
            .show_ui(ui, |ui| {
                for &nid in &node_ids {
                    let text = node_snippet(record, nid);
                    let option_label = format!("#{nid}: {text}");
                    if ui
                        .selectable_label(current_root == nid, option_label)
                        .clicked()
                        && current_root != nid
                    {
                        record["root"] = Value::from(nid);
                        changed = true;
                    }
                }
            });
    });

    ui.separator();

    // Node toolbar: + Node, Duplicate, Delete.
    let selected_id = state.selected_node;
    let can_duplicate = selected_id.is_some_and(|id| node_set.contains(&id));
    let can_delete = selected_id
        .is_some_and(|id| node_set.contains(&id) && id != current_root && node_ids.len() > 1);
    ui.horizontal(|ui| {
        if ui.button("+ Node").clicked() {
            match dialogue_ops::add_node(record, "") {
                Ok(new_id) => {
                    state.selected_node = Some(new_id);
                    changed = true;
                }
                Err(err) => status = Some(err),
            }
        }
        if ui
            .add_enabled(can_duplicate, egui::Button::new("Duplicate"))
            .clicked()
            && let Some(src) = selected_id
        {
            match dialogue_ops::duplicate_node(record, src) {
                Ok(new_id) => {
                    state.selected_node = Some(new_id);
                    changed = true;
                }
                Err(err) => status = Some(err),
            }
        }
        if ui
            .add_enabled(can_delete, egui::Button::new("Delete"))
            .clicked()
            && let Some(nid) = selected_id
        {
            match dialogue_ops::delete_node(record, nid) {
                Ok(()) => {
                    state.selected_node = initial_node_id(record);
                    changed = true;
                }
                Err(err) => status = Some(err),
            }
        }
    });

    ui.weak(format!("{} node(s)", node_ids.len()));

    let report: Option<DialogueGraphReport> =
        serde_json::from_value::<DialogueTree>(record.clone())
            .ok()
            .map(|tree| analyze_dialogue_graph(&tree));

    // Scrollable node list ordered numerically by NodeId.
    egui::ScrollArea::vertical()
        .id_salt("dialogue_nodes_scroll")
        .auto_shrink([true, false])
        .show(ui, |ui| {
            for &nid in &node_ids {
                let is_selected = state.selected_node == Some(nid);
                let is_root = nid == current_root;
                let is_unreachable = report
                    .as_ref()
                    .is_some_and(|r| !r.missing_root && !r.reachable.contains(&nid));
                let node_text = node_snippet(record, nid);
                let transitions = node_transition_summary(record, nid, &node_set);

                ui.push_id(nid, |ui| {
                    let row = ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(is_selected, format!("#{nid}"))
                                .clicked()
                            {
                                state.selected_node = Some(nid);
                            }
                            if is_root {
                                ui.strong("[ROOT]");
                            }
                            if is_unreachable {
                                ui.colored_label(ui.visuals().warn_fg_color, "[UNREACHABLE]");
                            }
                        });
                        ui.weak(&node_text);
                        ui.horizontal_wrapped(|ui| {
                            for (text, is_broken) in transitions {
                                if is_broken {
                                    ui.colored_label(ui.visuals().error_fg_color, text);
                                } else {
                                    ui.weak(text);
                                }
                            }
                        });
                    });
                    if row.response.interact(egui::Sense::click()).clicked() {
                        state.selected_node = Some(nid);
                    }
                    ui.separator();
                });
            }
        });

    (changed, status)
}

fn node_snippet(record: &Value, nid: NodeId) -> String {
    let text = record
        .get("nodes")
        .and_then(Value::as_object)
        .and_then(|nodes| nodes.get(&nid.to_string()))
        .and_then(|n| n.get("text"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    snippet(text, 36)
}

fn node_transition_summary(
    record: &Value,
    nid: NodeId,
    existing: &BTreeSet<NodeId>,
) -> Vec<(String, bool)> {
    let Some(choices) = record
        .get("nodes")
        .and_then(Value::as_object)
        .and_then(|nodes| nodes.get(&nid.to_string()))
        .and_then(|n| n.get("choices"))
        .and_then(Value::as_array)
    else {
        return vec![("[End]".to_string(), false)];
    };

    if choices.is_empty() {
        return vec![("[End]".to_string(), false)];
    }

    let mut parts = Vec::new();
    for choice in choices {
        if let Some(check) = choice.get("check").and_then(Value::as_object) {
            let ok = check
                .get("on_success")
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok());
            let fail = check
                .get("on_failure")
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok());
            let ok_str = ok.map_or_else(|| "End".to_string(), |id| format!("#{id}"));
            let fail_str = fail.map_or_else(|| "End".to_string(), |id| format!("#{id}"));
            let ok_broken = ok.is_some_and(|id| !existing.contains(&id));
            let fail_broken = fail.is_some_and(|id| !existing.contains(&id));
            if ok_broken || fail_broken {
                parts.push((format!("[Broken Check -> {ok_str} / {fail_str}]"), true));
            } else {
                parts.push((format!("[Check -> {ok_str} / {fail_str}]"), false));
            }
        } else {
            let target = choice
                .get("target")
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok());
            match target {
                None => parts.push(("[End]".to_string(), false)),
                Some(t) if existing.contains(&t) => parts.push((format!("-> #{t}"), false)),
                Some(t) => parts.push((format!("[Broken -> #{t}]"), true)),
            }
        }
    }
    parts
}

fn show_inspector_panel(
    ui: &mut egui::Ui,
    project: &EditorProject,
    record: &mut Value,
    state: &mut DialoguesState,
) -> (bool, Option<String>) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.mode, InspectorMode::EditNode, "Edit Node");
        ui.selectable_value(&mut state.mode, InspectorMode::PreviewFlow, "Preview Flow");
    });
    ui.separator();

    match state.mode {
        InspectorMode::EditNode => show_edit_node(ui, project, record, state),
        InspectorMode::PreviewFlow => {
            show_preview_flow(ui, record, state);
            (false, None)
        }
    }
}

fn show_edit_node(
    ui: &mut egui::Ui,
    project: &EditorProject,
    record: &mut Value,
    state: &mut DialoguesState,
) -> (bool, Option<String>) {
    let Some(nid) = state.selected_node else {
        ui.weak("Select a node to edit.");
        return (false, None);
    };

    let node_options: Vec<(NodeId, String)> = sorted_node_ids(record)
        .into_iter()
        .map(|id| (id, node_snippet(record, id)))
        .collect();
    let existing_set: BTreeSet<NodeId> = node_options.iter().map(|(id, _)| *id).collect();
    let node_key = nid.to_string();

    if record
        .get("nodes")
        .and_then(Value::as_object)
        .and_then(|n| n.get(&node_key))
        .is_none()
    {
        ui.weak("Select a node to edit.");
        return (false, None);
    }

    let refs = Refs::new(project);
    let mut changed = false;
    let mut status = None;
    let mut link_new_node_for_choice: Option<usize> = None;

    egui::ScrollArea::vertical()
        .id_salt(("dialogue_node_edit", nid))
        .auto_shrink([true, false])
        .show(ui, |ui| {
            let Some(node_obj) = record
                .get_mut("nodes")
                .and_then(Value::as_object_mut)
                .and_then(|nodes| nodes.get_mut(&node_key))
                .and_then(Value::as_object_mut)
            else {
                return;
            };

            ui.heading(format!("Node #{nid}"));

            // Node text multiline editor (4 rows).
            ui.label("Text");
            let mut text = node_obj
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if ui
                .add(
                    egui::TextEdit::multiline(&mut text)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                node_obj.insert("text".to_string(), Value::from(text));
                changed = true;
            }

            // Optional speaker override.
            let mut has_speaker = node_obj.get("speaker").is_some_and(|v| !v.is_null());
            ui.horizontal(|ui| {
                if ui.checkbox(&mut has_speaker, "Speaker override").changed() {
                    if has_speaker {
                        node_obj.insert("speaker".to_string(), Value::from(""));
                    } else {
                        node_obj.insert("speaker".to_string(), Value::Null);
                    }
                    changed = true;
                }
                if has_speaker {
                    let mut speaker = node_obj
                        .get("speaker")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    if ui
                        .add(egui::TextEdit::singleline(&mut speaker).desired_width(220.0))
                        .changed()
                    {
                        node_obj.insert("speaker".to_string(), Value::from(speaker));
                        changed = true;
                    }
                }
            });

            // Collapsible Node Conditions.
            let cond_val = node_obj
                .entry("conditions")
                .or_insert_with(|| Value::Array(Vec::new()));
            let cond_count = cond_val.as_array().map_or(0, Vec::len);
            egui::CollapsingHeader::new(format!("Node Conditions ({cond_count})"))
                .id_salt(("node_conditions", nid))
                .show(ui, |ui| {
                    changed |= form::show(ui, &refs, &story::CONDITIONS, cond_val);
                });

            // Collapsible Node Actions.
            let act_val = node_obj
                .entry("actions")
                .or_insert_with(|| Value::Array(Vec::new()));
            let act_count = act_val.as_array().map_or(0, Vec::len);
            egui::CollapsingHeader::new(format!("Node Actions ({act_count})"))
                .id_salt(("node_actions", nid))
                .show(ui, |ui| {
                    changed |= form::show(ui, &refs, &story::ACTIONS, act_val);
                });

            ui.separator();

            // Choices section.
            let choices_val = node_obj
                .entry("choices")
                .or_insert_with(|| Value::Array(Vec::new()));
            if !choices_val.is_array() {
                *choices_val = Value::Array(Vec::new());
            }
            let Some(choices) = choices_val.as_array_mut() else {
                return;
            };

            ui.horizontal(|ui| {
                ui.strong(format!("Choices ({})", choices.len()));
                if ui.button("+ Add Choice").clicked()
                    && let Ok(default_choice) = serde_json::to_value(DialogueChoice {
                        text: "Reply".to_string(),
                        target: None,
                        conditions: Vec::new(),
                        actions: Vec::new(),
                        check: None,
                    })
                {
                    choices.push(default_choice);
                    changed = true;
                }
            });

            let choice_count = choices.len();
            let mut remove_idx = None;
            let mut move_up = None;
            let mut move_down = None;

            for (idx, choice_val) in choices.iter_mut().enumerate() {
                if !choice_val.is_object() {
                    *choice_val = Value::Object(Map::new());
                }
                let Some(choice_obj) = choice_val.as_object_mut() else {
                    continue;
                };

                ui.push_id(("choice", nid, idx), |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong(format!("Choice {}", idx + 1));
                            if idx > 0 && ui.small_button("^").on_hover_text("Move up").clicked() {
                                move_up = Some(idx);
                            }
                            if idx + 1 < choice_count
                                && ui.small_button("v").on_hover_text("Move down").clicked()
                            {
                                move_down = Some(idx);
                            }
                            if ui
                                .small_button("x")
                                .on_hover_text("Delete choice")
                                .clicked()
                            {
                                remove_idx = Some(idx);
                            }
                        });

                        // Choice text.
                        let mut c_text = choice_obj
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        ui.horizontal(|ui| {
                            ui.label("Text");
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut c_text)
                                        .desired_width(f32::INFINITY),
                                )
                                .changed()
                            {
                                choice_obj.insert("text".to_string(), Value::from(c_text));
                                changed = true;
                            }
                        });

                        // Target Node Picker ComboBox + "+ New Node".
                        let mut target = choice_obj
                            .get("target")
                            .and_then(Value::as_u64)
                            .and_then(|v| u16::try_from(v).ok());
                        ui.horizontal(|ui| {
                            ui.label("Target");
                            if target_node_combo(
                                ui,
                                "choice_target",
                                &mut target,
                                &node_options,
                                &existing_set,
                            ) {
                                choice_obj.insert(
                                    "target".to_string(),
                                    target.map_or(Value::Null, Value::from),
                                );
                                changed = true;
                            }
                            if ui
                                .button("+ New Node")
                                .on_hover_text("Create a new node and link this choice to it")
                                .clicked()
                            {
                                link_new_node_for_choice = Some(idx);
                            }
                        });

                        // Choice Conditions.
                        let c_conds = choice_obj
                            .entry("conditions")
                            .or_insert_with(|| Value::Array(Vec::new()));
                        let c_cond_count = c_conds.as_array().map_or(0, Vec::len);
                        egui::CollapsingHeader::new(format!("Conditions ({c_cond_count})"))
                            .id_salt(("choice_conds", nid, idx))
                            .show(ui, |ui| {
                                changed |= form::show(ui, &refs, &story::CONDITIONS, c_conds);
                            });

                        // Choice Actions.
                        let c_acts = choice_obj
                            .entry("actions")
                            .or_insert_with(|| Value::Array(Vec::new()));
                        let c_act_count = c_acts.as_array().map_or(0, Vec::len);
                        egui::CollapsingHeader::new(format!("Actions ({c_act_count})"))
                            .id_salt(("choice_acts", nid, idx))
                            .show(ui, |ui| {
                                changed |= form::show(ui, &refs, &story::ACTIONS, c_acts);
                            });

                        // Skill / Stat Check.
                        let has_check = choice_obj.get("check").is_some_and(|v| !v.is_null());
                        let check_header = if has_check {
                            "Skill / Stat Check (enabled)"
                        } else {
                            "Skill / Stat Check (none)"
                        };
                        egui::CollapsingHeader::new(check_header)
                            .id_salt(("choice_check", nid, idx))
                            .show(ui, |ui| {
                                let mut enabled = has_check;
                                if ui
                                    .checkbox(&mut enabled, "Enable Skill / Stat Check")
                                    .changed()
                                {
                                    if enabled {
                                        choice_obj
                                            .insert("check".to_string(), default_check_value());
                                    } else {
                                        choice_obj.insert("check".to_string(), Value::Null);
                                    }
                                    changed = true;
                                }
                                if let Some(check_obj) =
                                    choice_obj.get_mut("check").and_then(Value::as_object_mut)
                                {
                                    changed |= show_check_editor(
                                        ui,
                                        &refs,
                                        check_obj,
                                        &node_options,
                                        &existing_set,
                                        nid,
                                        idx,
                                    );
                                }
                            });
                    });
                });
            }

            if let Some(idx) = remove_idx {
                choices.remove(idx);
                changed = true;
            } else if let Some(idx) = move_up {
                choices.swap(idx, idx - 1);
                changed = true;
            } else if let Some(idx) = move_down {
                choices.swap(idx, idx + 1);
                changed = true;
            }
        });

    if let Some(choice_idx) = link_new_node_for_choice {
        match dialogue_ops::add_linked_target_node(record, nid, choice_idx) {
            Ok(new_id) => {
                state.selected_node = Some(new_id);
                status = Some(format!("Created and linked node #{new_id}"));
                changed = true;
            }
            Err(err) => status = Some(err),
        }
    }

    (changed, status)
}

fn default_check_value() -> Value {
    let mut map = Map::new();
    map.insert("kind".to_string(), story::CHECK_KIND.default_value());
    map.insert("dc".to_string(), story::DC.default_value());
    map.insert("scope".to_string(), story::SCOPE.default_value());
    map.insert("on_success".to_string(), Value::Null);
    map.insert("on_failure".to_string(), Value::Null);
    map.insert("success_actions".to_string(), Value::Array(Vec::new()));
    map.insert("failure_actions".to_string(), Value::Array(Vec::new()));
    Value::Object(map)
}

fn show_check_editor(
    ui: &mut egui::Ui,
    refs: &Refs<'_>,
    check_obj: &mut Map<String, Value>,
    node_options: &[(NodeId, String)],
    existing: &BTreeSet<NodeId>,
    nid: NodeId,
    choice_idx: usize,
) -> bool {
    let mut changed = false;

    let kind_val = check_obj
        .entry("kind")
        .or_insert_with(|| story::CHECK_KIND.default_value());
    ui.horizontal(|ui| {
        ui.label("Kind");
        changed |= form::show(ui, refs, &story::CHECK_KIND, kind_val);
    });

    let mut dc = check_obj.get("dc").and_then(Value::as_i64).unwrap_or(12);
    ui.horizontal(|ui| {
        ui.label("DC");
        if ui
            .add(egui::DragValue::new(&mut dc).range(1..=50))
            .changed()
        {
            check_obj.insert("dc".to_string(), Value::from(dc));
            changed = true;
        }
    });

    let scope_val = check_obj
        .entry("scope")
        .or_insert_with(|| story::SCOPE.default_value());
    ui.horizontal(|ui| {
        ui.label("Scope");
        changed |= form::show(ui, refs, &story::SCOPE, scope_val);
    });

    let mut on_success = check_obj
        .get("on_success")
        .and_then(Value::as_u64)
        .and_then(|v| u16::try_from(v).ok());
    ui.horizontal(|ui| {
        ui.label("On success");
        if target_node_combo(ui, "on_success", &mut on_success, node_options, existing) {
            check_obj.insert(
                "on_success".to_string(),
                on_success.map_or(Value::Null, Value::from),
            );
            changed = true;
        }
    });

    let mut on_failure = check_obj
        .get("on_failure")
        .and_then(Value::as_u64)
        .and_then(|v| u16::try_from(v).ok());
    ui.horizontal(|ui| {
        ui.label("On failure");
        if target_node_combo(ui, "on_failure", &mut on_failure, node_options, existing) {
            check_obj.insert(
                "on_failure".to_string(),
                on_failure.map_or(Value::Null, Value::from),
            );
            changed = true;
        }
    });

    let succ_acts = check_obj
        .entry("success_actions")
        .or_insert_with(|| Value::Array(Vec::new()));
    let succ_count = succ_acts.as_array().map_or(0, Vec::len);
    egui::CollapsingHeader::new(format!("Success Actions ({succ_count})"))
        .id_salt(("check_succ_acts", nid, choice_idx))
        .show(ui, |ui| {
            changed |= form::show(ui, refs, &story::ACTIONS, succ_acts);
        });

    let fail_acts = check_obj
        .entry("failure_actions")
        .or_insert_with(|| Value::Array(Vec::new()));
    let fail_count = fail_acts.as_array().map_or(0, Vec::len);
    egui::CollapsingHeader::new(format!("Failure Actions ({fail_count})"))
        .id_salt(("check_fail_acts", nid, choice_idx))
        .show(ui, |ui| {
            changed |= form::show(ui, refs, &story::ACTIONS, fail_acts);
        });

    changed
}

fn target_node_combo(
    ui: &mut egui::Ui,
    salt: &str,
    target: &mut Option<NodeId>,
    node_options: &[(NodeId, String)],
    existing: &BTreeSet<NodeId>,
) -> bool {
    let mut changed = false;
    let selected_text = match *target {
        None => egui::RichText::new("(End conversation)"),
        Some(id) if existing.contains(&id) => {
            let text = node_options
                .iter()
                .find(|(nid, _)| *nid == id)
                .map_or("(empty)", |(_, s)| s.as_str());
            egui::RichText::new(format!("#{id}: {text}"))
        }
        Some(id) => {
            egui::RichText::new(format!("#{id} (missing)")).color(ui.visuals().error_fg_color)
        }
    };

    egui::ComboBox::from_id_salt(ui.scope_id().with(salt))
        .selected_text(selected_text)
        .width(210.0)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(target.is_none(), "(End conversation)")
                .clicked()
                && target.is_some()
            {
                *target = None;
                changed = true;
            }
            for (nid, text) in node_options {
                let label = format!("#{nid}: {text}");
                if ui.selectable_label(*target == Some(*nid), label).clicked()
                    && *target != Some(*nid)
                {
                    *target = Some(*nid);
                    changed = true;
                }
            }
        });
    changed
}

fn show_preview_flow(ui: &mut egui::Ui, record: &Value, state: &mut DialoguesState) {
    let tree: DialogueTree = match serde_json::from_value(record.clone()) {
        Ok(tree) => tree,
        Err(err) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Cannot preview invalid dialogue tree: {err}"),
            );
            return;
        }
    };

    if state.preview.dialogue_id != tree.id.as_str() {
        state.preview = ConversationPreview::start(&tree);
    }

    ui.horizontal(|ui| {
        if ui.button("Restart").clicked() {
            state.preview.restart(&tree);
        }
        let trail = if state.preview.visited.is_empty() {
            "(none)".to_string()
        } else {
            state
                .preview
                .visited
                .iter()
                .map(|id| format!("#{id}"))
                .collect::<Vec<_>>()
                .join(" -> ")
        };
        ui.weak(format!("Visited: {trail}"));
    });

    if let Some(event) = &state.preview.last_event {
        ui.colored_label(ui.visuals().warn_fg_color, event);
    }
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("dialogue_preview_scroll")
        .auto_shrink([true, false])
        .show(ui, |ui| {
            let Some(curr_id) = state.preview.current_node else {
                ui.weak("Conversation ended.");
                return;
            };
            let Some(node) = tree.nodes.get(&curr_id) else {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!("Node #{curr_id} is missing."),
                );
                return;
            };

            let speaker = node.speaker.as_deref().unwrap_or(&tree.speaker);
            ui.horizontal(|ui| {
                ui.strong(speaker);
                ui.weak(format!("(Node #{curr_id})"));
            });

            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(if node.text.is_empty() {
                    "(empty)"
                } else {
                    node.text.as_str()
                });
            });

            if !node.conditions.is_empty() || !node.actions.is_empty() {
                ui.weak(format!(
                    "Node has {} condition(s), {} action(s).",
                    node.conditions.len(),
                    node.actions.len()
                ));
            }

            ui.add_space(6.0);
            if node.choices.is_empty() {
                ui.weak("(End of conversation - no choices)");
                return;
            }

            let mut next_step: Option<(usize, Option<CheckOutcome>)> = None;
            for (idx, choice) in node.choices.iter().enumerate() {
                ui.push_id(("preview_choice", curr_id, idx), |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        let summary = preview_choice_summary(choice);
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(format!("{}. {}", idx + 1, choice.text));
                            if !summary.is_empty() {
                                ui.weak(summary);
                            }
                        });
                        ui.horizontal(|ui| {
                            if let Some(check) = &choice.check {
                                let label_kind = match &check.kind {
                                    CheckKind::Skill { skill_id } => {
                                        format!("Skill: {}", skill_id.as_str())
                                    }
                                    CheckKind::Stat { attribute } => {
                                        format!("Stat: {attribute:?}")
                                    }
                                };
                                ui.weak(format!("[{label_kind} DC {}]", check.dc));
                                if ui.button("Simulate Success").clicked() {
                                    next_step = Some((idx, Some(CheckOutcome::Success)));
                                }
                                if ui.button("Simulate Failure").clicked() {
                                    next_step = Some((idx, Some(CheckOutcome::Failure)));
                                }
                            } else if ui.button("Select").clicked() {
                                next_step = Some((idx, None));
                            }
                        });
                    });
                });
            }

            if let Some((idx, outcome)) = next_step {
                state.preview.choose(&tree, idx, outcome);
            }
        });
}

fn preview_choice_summary(choice: &DialogueChoice) -> String {
    let mut parts = Vec::new();
    if !choice.conditions.is_empty() {
        parts.push(format!("Conds: {}", choice.conditions.len()));
    }
    if !choice.actions.is_empty() {
        parts.push(format!("Actions: {}", choice.actions.len()));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("[{}]", parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::dialogue::{DialogueNode, SkillCheckScope};
    use acrux_domain::types::ContentId;
    use std::collections::BTreeMap;

    #[test]
    fn test_conversation_preview_walks_targets_checks_and_restart()
    -> Result<(), Box<dyn std::error::Error>> {
        let persuasion = ContentId::new("persuasion")?;
        let tree_val = dialogue_ops::new_dialogue_from_template(
            DialogueTemplateKind::BranchingCheck,
            "guard_gate",
            "Gate Guard",
        )?;
        let mut tree: DialogueTree = serde_json::from_value(tree_val)?;
        // Add a normal target link and a broken target node for comprehensive table coverage.
        tree.nodes.insert(
            4,
            DialogueNode {
                text: "Lead-in".to_string(),
                speaker: None,
                conditions: Vec::new(),
                actions: Vec::new(),
                choices: vec![
                    DialogueChoice {
                        text: "Go to guard".to_string(),
                        target: Some(1),
                        conditions: Vec::new(),
                        actions: Vec::new(),
                        check: None,
                    },
                    DialogueChoice {
                        text: "Broken".to_string(),
                        target: Some(99),
                        conditions: Vec::new(),
                        actions: Vec::new(),
                        check: None,
                    },
                ],
            },
        );
        // Also ensure check node #1 has deterministic SkillCheckScope.
        assert_eq!(
            tree.nodes[&1].choices[0]
                .check
                .as_ref()
                .map(|c| (&c.kind, c.scope)),
            Some((
                &CheckKind::Skill {
                    skill_id: persuasion
                },
                SkillCheckScope::BestInParty
            ))
        );

        let cases = [
            // (start_root, steps: (choice_idx, outcome), expected_current, expected_visited, restart_checks)
            (
                1,
                vec![(0, Some(CheckOutcome::Success))],
                Some(2),
                vec![1, 2],
                true,
            ),
            (
                1,
                vec![(0, Some(CheckOutcome::Failure))],
                Some(3),
                vec![1, 3],
                true,
            ),
            (1, vec![(1, None)], None, vec![1], true),
            (
                4,
                vec![(0, None), (0, Some(CheckOutcome::Success))],
                Some(2),
                vec![4, 1, 2],
                true,
            ),
            (4, vec![(1, None)], None, vec![4], false),
        ];

        for (root, steps, expected_current, expected_visited, do_restart) in cases {
            let mut case_tree = tree.clone();
            case_tree.root = root;
            let mut preview = ConversationPreview::start(&case_tree);
            for (choice_idx, outcome) in steps {
                preview.choose(&case_tree, choice_idx, outcome);
            }
            assert_eq!(preview.current_node, expected_current);
            assert_eq!(preview.visited, expected_visited);
            if do_restart {
                preview.restart(&case_tree);
                assert_eq!(preview.current_node, Some(root));
                assert_eq!(preview.visited, vec![root]);
                assert_eq!(preview.last_event, None);
            }
        }

        // Missing root produces empty visited and None current_node.
        let missing_root_tree = DialogueTree {
            id: ContentId::new("empty_tree")?,
            speaker: "Nobody".to_string(),
            root: 42,
            nodes: BTreeMap::new(),
        };
        let preview = ConversationPreview::start(&missing_root_tree);
        assert_eq!(preview.current_node, None);
        assert!(preview.visited.is_empty());
        assert!(preview.last_event.is_some());
        Ok(())
    }
}
