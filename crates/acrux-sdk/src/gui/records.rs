// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The database tabs: a searchable record list beside a schema form, or a
//! single form for one-struct files. Audio adds playback.

use super::audio::AudioPreview;
use super::form::{self, Refs};
use crate::editor::EditorProject;
use crate::editor::document::{DocKey, Layout, Table, record_id};
use acrux_domain::path_security::validate_campaign_relative_path;
use serde_json::Value;
use std::collections::BTreeMap;

/// Width of the record list column.
const LIST_WIDTH: f32 = 240.0;

/// Per-table selection and search text.
#[derive(Default)]
pub struct RecordsState {
    selected: BTreeMap<Table, usize>,
    filter: BTreeMap<Table, String>,
}

impl RecordsState {
    /// Index of the record selected in `table`.
    #[must_use]
    pub fn selected(&self, table: Table) -> Option<usize> {
        self.selected.get(&table).copied()
    }

    /// Selects a record.
    pub fn select(&mut self, table: Table, index: usize) {
        self.selected.insert(table, index);
    }
}

/// A record's list label: its id, and its name when it has one.
fn title(record: &Value) -> String {
    let id = record_id(record).unwrap_or("(no id)");
    match record.get("name").and_then(Value::as_str) {
        Some(name) => format!("{id}  -  {name}"),
        None => id.to_string(),
    }
}

/// Draws the tab for `table`. Returns a message for the status bar, if any.
pub fn show(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut RecordsState,
    audio: &mut AudioPreview,
    table: Table,
    coalesce: Option<&str>,
) -> Option<String> {
    ui.horizontal(|ui| {
        ui.heading(table.title());
        ui.weak(project.path(&DocKey::Table(table)).unwrap_or(table.file()));
    });
    ui.separator();
    if table.layout() == Layout::Single {
        single(ui, project, table, coalesce);
        return None;
    }

    // Column geometry is computed before the horizontal layout.
    let available = ui.available_size();
    let height = available.y;
    let detail_width =
        (available.x - LIST_WIDTH - 1.0 - 2.0 * ui.spacing().item_spacing.x).max(240.0);
    let mut status = None;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(LIST_WIDTH, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| list(ui, project, state, table));
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(detail_width, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| status = detail(ui, project, state, audio, table, coalesce));
            },
        );
    });
    status
}

fn single(ui: &mut egui::Ui, project: &mut EditorProject, table: Table, coalesce: Option<&str>) {
    let key = DocKey::Table(table);
    let Some(mut value) = project.value(&key).cloned() else {
        ui.label("This campaign does not have this file yet.");
        if ui.button(format!("Create {}", table.file())).clicked() {
            project.create_table(table);
            ui.ctx().request_repaint();
        }
        return;
    };
    egui::ScrollArea::both()
        .id_salt(("single", table))
        .auto_shrink([true, false])
        .show(ui, |ui| {
            let changed = {
                let refs = Refs::new(project);
                ui.push_id(table, |ui| form::show(ui, &refs, table.shape(), &mut value))
                    .inner
            };
            if changed {
                project.set(key.clone(), value.clone(), coalesce);
                ui.ctx().request_repaint();
            }
        });
}

fn list(ui: &mut egui::Ui, project: &mut EditorProject, state: &mut RecordsState, table: Table) {
    let filter = state.filter.entry(table).or_default();
    ui.add(
        egui::TextEdit::singleline(filter)
            .hint_text("Search")
            .desired_width(LIST_WIDTH - 16.0),
    );
    let needle = filter.to_lowercase();
    let selected = state.selected.get(&table).copied();
    ui.horizontal(|ui| {
        if ui.button("Add").clicked()
            && let Ok(index) = project.add_record(table)
        {
            state.selected.insert(table, index);
            ui.ctx().request_repaint();
        }
        let has_selection = selected.is_some_and(|i| i < project.records(table).len());
        if ui
            .add_enabled(has_selection, egui::Button::new("Duplicate"))
            .clicked()
            && let Some(Ok(index)) = selected.map(|i| project.duplicate_record(table, i))
        {
            state.selected.insert(table, index);
            ui.ctx().request_repaint();
        }
        if ui
            .add_enabled(has_selection, egui::Button::new("Delete"))
            .clicked()
            && let Some(index) = selected
        {
            project.remove_record(table, index);
            ui.ctx().request_repaint();
        }
    });
    ui.weak(format!("{} record(s)", project.records(table).len()));
    egui::ScrollArea::vertical()
        .id_salt(("record_list", table))
        .auto_shrink([true, false])
        .show(ui, |ui| {
            for (index, record) in project.records(table).iter().enumerate() {
                let text = title(record);
                if !text.to_lowercase().contains(&needle) {
                    continue;
                }
                ui.push_id(index, |ui| {
                    let chosen = state.selected.get(&table) == Some(&index);
                    if ui.selectable_label(chosen, text).clicked() {
                        state.selected.insert(table, index);
                        ui.ctx().request_repaint();
                    }
                });
            }
        });
}

fn detail(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut RecordsState,
    audio: &mut AudioPreview,
    table: Table,
    coalesce: Option<&str>,
) -> Option<String> {
    let Some(&index) = state.selected.get(&table) else {
        ui.weak("Select a record, or add one.");
        return None;
    };
    let Some(mut record) = project.records(table).get(index).cloned() else {
        ui.weak("Select a record, or add one.");
        return None;
    };
    let status = (table == Table::Audio)
        .then(|| audio_controls(ui, project, audio, &record))
        .flatten();
    egui::ScrollArea::both()
        .id_salt(("record_detail", table))
        .auto_shrink([true, false])
        .show(ui, |ui| {
            let changed = {
                let refs = Refs::new(project);
                ui.push_id((table, index), |ui| {
                    form::show(ui, &refs, table.shape(), &mut record)
                })
                .inner
            };
            if changed {
                let mut records = project.records(table).to_vec();
                records[index] = record.clone();
                project.set_records(table, records, coalesce);
                ui.ctx().request_repaint();
            }
        });
    status
}

fn audio_controls(
    ui: &mut egui::Ui,
    project: &EditorProject,
    audio: &mut AudioPreview,
    record: &Value,
) -> Option<String> {
    let mut status = None;
    ui.horizontal(|ui| {
        if ui.button("Play").clicked() {
            let path = record
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let volume = record.get("volume").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            status = validate_campaign_relative_path(project.root(), path)
                .map_err(|e| e.to_string())
                .and_then(|full| audio.play(&full, volume))
                .err();
        }
        if ui.button("Stop").clicked() {
            audio.stop();
        }
    });
    status
}
