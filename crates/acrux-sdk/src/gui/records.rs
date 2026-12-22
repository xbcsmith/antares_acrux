// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The database tabs: a searchable record list beside a schema form, or a
//! single form for one-struct files. Audio adds playback.

use super::audio::AudioPreview;
use super::form::{self, Refs};
use crate::editor::EditorProject;
use crate::editor::document::{DocKey, Layout, Table, record_id};
use crate::editor::schema::Shape;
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
    /// Selected list item of a split tab: field name and index. `None` is the
    /// settings entry.
    split: BTreeMap<Table, (&'static str, usize)>,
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
    if table.settings().is_some() {
        split(ui, project, state, table, coalesce);
        return None;
    }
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
                ui.vertical(|ui| {
                    status = list(ui, project, state, table).or(status.take());
                });
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(detail_width, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    let detail_status = detail(ui, project, state, audio, table, coalesce);
                    status = detail_status.or(status.take());
                });
            },
        );
    });
    status
}

/// The record-list fields of a single-struct file, with their item shapes.
fn sections(table: Table) -> Vec<(&'static str, &'static Shape)> {
    match table.shape() {
        Shape::Struct(fields) => fields
            .iter()
            .filter_map(|(name, shape)| match shape {
                Shape::List(item) => Some((*name, *item)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Label of a list item; characters also show whether they start in the party.
fn item_title(record: &Value) -> String {
    let text = title(record);
    if record.get("in_party").and_then(Value::as_bool) == Some(true) {
        format!("{text}  (in party)")
    } else {
        text
    }
}

/// A single-struct file with record lists: the lists and a settings entry on
/// the left, the selected entry's form on the right.
fn split(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut RecordsState,
    table: Table,
    coalesce: Option<&str>,
) {
    let key = DocKey::Table(table);
    let Some(mut value) = project.value(&key).cloned() else {
        ui.label("This campaign does not have this file yet.");
        if ui.button(format!("Create {}", table.file())).clicked() {
            project.create_table(table);
            ui.ctx().request_repaint();
        }
        return;
    };
    let sections = sections(table);
    let selection = state.split.get(&table).copied();
    let mut next = selection;
    let mut changed = false;

    let available = ui.available_size();
    let height = available.y;
    let detail_width =
        (available.x - LIST_WIDTH - 1.0 - 2.0 * ui.spacing().item_spacing.x).max(240.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(LIST_WIDTH, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("split_list", table))
                        .auto_shrink([true, false])
                        .show(ui, |ui| {
                            if ui
                                .selectable_label(selection.is_none(), "Settings")
                                .clicked()
                            {
                                next = None;
                            }
                            for (field, item) in &sections {
                                changed |=
                                    section_list(ui, &mut value, field, item, selection, &mut next);
                            }
                        });
                });
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(detail_width, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    egui::ScrollArea::both()
                        .id_salt(("split_detail", table, selection))
                        .auto_shrink([true, false])
                        .show(ui, |ui| {
                            changed |=
                                split_detail(ui, project, table, &sections, selection, &mut value);
                        });
                });
            },
        );
    });
    match next {
        Some(chosen) => state.split.insert(table, chosen),
        None => state.split.remove(&table),
    };
    if changed {
        project.set(key, value, coalesce);
        ui.ctx().request_repaint();
    }
}

/// One list of a split tab: heading, Add and Delete, and the items. Returns
/// whether `value` changed.
fn section_list(
    ui: &mut egui::Ui,
    value: &mut Value,
    field: &'static str,
    item: &'static Shape,
    selection: Option<(&'static str, usize)>,
    next: &mut Option<(&'static str, usize)>,
) -> bool {
    let mut changed = false;
    ui.add_space(6.0);
    let selected_here = selection.filter(|(f, _)| *f == field).map(|(_, i)| i);
    ui.horizontal(|ui| {
        ui.strong(form::label(field));
        let Some(items) = value.get_mut(field).and_then(Value::as_array_mut) else {
            return;
        };
        if ui.small_button("Add").clicked() {
            let mut record = item.default_value();
            unique_id(&mut record, items);
            items.push(record);
            *next = Some((field, items.len() - 1));
            changed = true;
        }
        let can_delete = selected_here.is_some_and(|i| i < items.len());
        if ui
            .add_enabled(can_delete, egui::Button::new("Delete").small())
            .clicked()
            && let Some(index) = selected_here
        {
            items.remove(index);
            *next = None;
            changed = true;
        }
    });
    if let Some(items) = value.get(field).and_then(Value::as_array) {
        for (index, record) in items.iter().enumerate() {
            ui.push_id((field, index), |ui| {
                let chosen = selected_here == Some(index);
                if ui.selectable_label(chosen, item_title(record)).clicked() {
                    *next = Some((field, index));
                }
            });
        }
    }
    changed
}

/// Gives a new record an id that no item of `items` uses.
fn unique_id(record: &mut Value, items: &[Value]) {
    let Some(base) = record_id(record).map(str::to_string) else {
        return;
    };
    let mut id = base.clone();
    let mut n = 2;
    while items.iter().any(|r| record_id(r) == Some(id.as_str())) {
        id = format!("{base}_{n}");
        n += 1;
    }
    record["id"] = Value::from(id);
}

/// The right column of a split tab. Returns whether `value` changed.
fn split_detail(
    ui: &mut egui::Ui,
    project: &EditorProject,
    table: Table,
    sections: &[(&'static str, &'static Shape)],
    selection: Option<(&'static str, usize)>,
    value: &mut Value,
) -> bool {
    let refs = Refs::new(project);
    let Some((field, index)) = selection else {
        let Some(shape) = table.settings() else {
            return false;
        };
        let Some(map) = value.as_object_mut() else {
            return false;
        };
        let Shape::Struct(fields) = shape else {
            return false;
        };
        let mut part: serde_json::Map<String, Value> = fields
            .iter()
            .filter_map(|(name, _)| map.get(*name).map(|v| ((*name).to_string(), v.clone())))
            .collect();
        let mut part_value = Value::Object(std::mem::take(&mut part));
        let changed = ui
            .push_id((table, "settings"), |ui| {
                form::show(ui, &refs, shape, &mut part_value)
            })
            .inner;
        if changed && let Value::Object(edited) = part_value {
            for (name, edited_value) in edited {
                map.insert(name, edited_value);
            }
        }
        return changed;
    };
    let Some(item) = sections.iter().find(|(f, _)| *f == field).map(|(_, s)| *s) else {
        return false;
    };
    let Some(record) = value
        .get_mut(field)
        .and_then(Value::as_array_mut)
        .and_then(|items| items.get_mut(index))
    else {
        ui.weak("Select an entry, or add one.");
        return false;
    };
    ui.push_id((table, field, index), |ui| {
        form::show(ui, &refs, item, record)
    })
    .inner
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

fn list(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut RecordsState,
    table: Table,
) -> Option<String> {
    let mut status = None;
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
    if table == Table::Models {
        status = super::models_tab::new_from_template_menu(ui, project, state);
    }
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
    status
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_sections_split_tabs_list_record_fields_only() {
        let cases = [
            (Table::Party, vec!["characters"]),
            (
                Table::Stronghold,
                vec![
                    "building_slots",
                    "specialists",
                    "missions",
                    "recipes",
                    "sieges",
                ],
            ),
        ];
        for (table, expected) in cases {
            let names: Vec<_> = sections(table).into_iter().map(|(n, _)| n).collect();
            assert_eq!(names, expected, "{table:?}");
        }
    }

    #[test]
    fn test_unique_id_avoids_existing_ids() {
        let items = vec![json!({"id": "new_id"}), json!({"id": "new_id_2"})];
        let mut record = json!({"id": "new_id"});
        unique_id(&mut record, &items);
        assert_eq!(record["id"], "new_id_3");
    }
}
