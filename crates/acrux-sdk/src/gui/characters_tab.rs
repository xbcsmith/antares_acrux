// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Dedicated Characters tab (`Table::Party`): searchable character list,
//! schema form, and Character Inspector with HUD portrait preview/picker,
//! 3D game-model preview, and external Lore/Bio editor.

use super::form::{self, Refs, slugify};
use super::model_preview::{ModelPreviewCache, load_model_preview, render_model_viewport};
use super::portrait_picker::{PortraitPickerState, import_portrait_file};
use super::records::RecordsState;
use crate::editor::EditorProject;
use crate::editor::document::{DocKey, Table, record_id};
use crate::editor::project::write_atomic;
use crate::editor::view3d::OrbitCamera;
use crate::validation_session::PORTRAIT_EXTENSIONS;
use acrux_domain::character::CharacterLore;
use acrux_domain::models::AnimationAction;
use acrux_domain::path_security::validate_campaign_relative_path;
use egui::Color32;
use serde_json::Value;
use std::path::Path;

/// Width of the character list column.
const LIST_WIDTH: f32 = 240.0;
/// Width of the Character Inspector column.
const INSPECTOR_WIDTH: f32 = 380.0;
/// Edge length of the HUD portrait preview frame.
const HUD_PORTRAIT_SIZE: f32 = 96.0;
/// Height of the 3D full portrait viewport.
const MODEL_VIEWPORT_HEIGHT: f32 = 220.0;

#[derive(Debug, Clone)]
struct LoreBuffer {
    path: String,
    lore: CharacterLore,
    saved: CharacterLore,
    error: Option<String>,
}

/// Persistent UI state for the Characters tab.
pub struct CharactersState {
    filter: String,
    /// Modal portrait grid picker state and texture cache.
    pub portrait_picker: PortraitPickerState,
    model_cache: ModelPreviewCache,
    camera: OrbitCamera,
    lore_buffer: Option<LoreBuffer>,
}

impl Default for CharactersState {
    fn default() -> Self {
        Self {
            filter: String::new(),
            portrait_picker: PortraitPickerState::default(),
            model_cache: ModelPreviewCache::default(),
            camera: OrbitCamera {
                target: [0.0, 0.9, 0.0],
                pitch_deg: 18.0,
                distance: 4.5,
                ..OrbitCamera::default()
            },
            lore_buffer: None,
        }
    }
}

impl CharactersState {
    /// Returns whether the currently loaded external lore buffer has unsaved edits.
    #[must_use]
    pub fn is_lore_dirty(&self) -> bool {
        self.lore_buffer
            .as_ref()
            .is_some_and(|buf| buf.error.is_none() && buf.lore != buf.saved)
    }

    /// Writes any dirty external lore buffer back to disk.
    ///
    /// Returns `Ok(true)` if a file was written, or `Ok(false)` if nothing was dirty.
    ///
    /// # Errors
    ///
    /// Returns an error string if the path is unsafe or writing fails.
    pub fn flush_dirty_lore(&mut self, campaign_root: &Path) -> Result<bool, String> {
        let Some(buf) = &mut self.lore_buffer else {
            return Ok(false);
        };
        if buf.error.is_some() || buf.lore == buf.saved {
            return Ok(false);
        }
        save_lore_file(campaign_root, &buf.path, &buf.lore)?;
        buf.saved = buf.lore.clone();
        Ok(true)
    }

    fn ensure_lore_loaded(&mut self, campaign_root: &Path, rel_path: &str) {
        let already_loaded = self
            .lore_buffer
            .as_ref()
            .is_some_and(|buf| buf.path == rel_path);
        if already_loaded {
            return;
        }
        match load_lore_file(campaign_root, rel_path) {
            Ok(lore) => {
                self.lore_buffer = Some(LoreBuffer {
                    path: rel_path.to_string(),
                    saved: lore.clone(),
                    lore,
                    error: None,
                });
            }
            Err(err) => {
                self.lore_buffer = Some(LoreBuffer {
                    path: rel_path.to_string(),
                    lore: CharacterLore::default(),
                    saved: CharacterLore::default(),
                    error: Some(err),
                });
            }
        }
    }
}

/// Computes the default campaign-relative lore path for `character_id`.
#[must_use]
pub fn default_lore_path(character_id: &str) -> String {
    let raw = slugify(character_id);
    let trimmed = raw.trim_matches('_');
    let slug = if trimmed.is_empty() {
        "character"
    } else {
        trimmed
    };
    format!("data/lore/{slug}.ron")
}

/// Loads and parses a [`CharacterLore`] file from a validated campaign-relative path.
///
/// # Errors
///
/// Returns an error string if the path is invalid or the file cannot be parsed.
pub fn load_lore_file(campaign_root: &Path, rel_path: &str) -> Result<CharacterLore, String> {
    let resolved =
        validate_campaign_relative_path(campaign_root, rel_path).map_err(|e| e.to_string())?;
    CharacterLore::load_from_file(&resolved).map_err(|e| e.to_string())
}

/// Serializes and atomically writes a [`CharacterLore`] file to a validated
/// campaign-relative path.
///
/// # Errors
///
/// Returns an error string if the path is invalid, serialization fails, or writing fails.
pub fn save_lore_file(
    campaign_root: &Path,
    rel_path: &str,
    lore: &CharacterLore,
) -> Result<(), String> {
    let resolved =
        validate_campaign_relative_path(campaign_root, rel_path).map_err(|e| e.to_string())?;
    let text = ron::ser::to_string_pretty(lore, ron::ser::PrettyConfig::default())
        .map_err(|e| e.to_string())?;
    write_atomic(&resolved, &format!("{text}\n")).map_err(|e| e.to_string())
}

fn character_label(record: &Value) -> String {
    let id = record_id(record).unwrap_or("(no id)");
    let base = match record.get("name").and_then(Value::as_str) {
        Some(name) if !name.trim().is_empty() => format!("{id}  -  {name}"),
        _ => id.to_string(),
    };
    if record.get("in_party").and_then(Value::as_bool) == Some(true) {
        format!("{base}  (in party)")
    } else {
        base
    }
}

fn update_character_record(
    project: &mut EditorProject,
    index: usize,
    record: Value,
    coalesce: Option<&str>,
) {
    let mut records = project.records(Table::Party).to_vec();
    if let Some(slot) = records.get_mut(index) {
        *slot = record;
        project.set_records(Table::Party, records, coalesce);
    }
}

/// Draws the 3-column Characters tab and optional modal Portrait Picker.
pub fn show(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    records: &mut RecordsState,
    state: &mut CharactersState,
    coalesce: Option<&str>,
) -> Option<String> {
    ui.horizontal(|ui| {
        ui.heading(Table::Party.title());
        ui.weak(
            project
                .path(&DocKey::Table(Table::Party))
                .unwrap_or(Table::Party.file()),
        );
    });
    ui.separator();

    let available = ui.available_size();
    let height = available.y;
    let sep_total = (1.0 + 2.0 * ui.spacing().item_spacing.x) * 2.0;
    let center_w = (available.x - LIST_WIDTH - INSPECTOR_WIDTH - sep_total).max(240.0);

    let mut status = None;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(LIST_WIDTH, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                draw_list_column(ui, project, records, state);
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(center_w, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                draw_form_column(ui, project, records, coalesce);
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(INSPECTOR_WIDTH, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                status = draw_inspector_column(ui, project, records, state);
            },
        );
    });

    let selected = records.selected(Table::Party);
    let current_portrait = selected
        .and_then(|idx| project.records(Table::Party).get(idx))
        .and_then(|rec| rec.get("portrait_path"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string);

    if let Some(choice) =
        state
            .portrait_picker
            .show(ui.ctx(), project.root(), current_portrait.as_deref())
        && let Some(index) = selected
        && let Some(mut record) = project.records(Table::Party).get(index).cloned()
    {
        match choice {
            Some(path) => {
                record["portrait_path"] = Value::from(path.clone());
                status = Some(format!("Selected portrait {path}"));
            }
            None => {
                record["portrait_path"] = Value::Null;
                status = Some("Cleared portrait".to_string());
            }
        }
        update_character_record(project, index, record, None);
        ui.ctx().request_repaint();
    }

    status
}

fn draw_list_column(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    records: &mut RecordsState,
    state: &mut CharactersState,
) {
    ui.add(
        egui::TextEdit::singleline(&mut state.filter)
            .hint_text("Search")
            .desired_width(LIST_WIDTH - 16.0),
    );
    let needle = state.filter.trim().to_ascii_lowercase();
    let selected = records.selected(Table::Party);

    ui.horizontal(|ui| {
        if ui.button("Add").clicked()
            && let Ok(index) = project.add_record(Table::Party)
        {
            records.select(Table::Party, index);
            ui.ctx().request_repaint();
        }
        let has_selection = selected.is_some_and(|i| i < project.records(Table::Party).len());
        if ui
            .add_enabled(has_selection, egui::Button::new("Delete"))
            .clicked()
            && let Some(index) = selected
        {
            project.remove_record(Table::Party, index);
            ui.ctx().request_repaint();
        }
    });

    let all_records = project.records(Table::Party);
    ui.weak(format!("{} character(s)", all_records.len()));
    egui::ScrollArea::vertical()
        .id_salt("characters_list")
        .auto_shrink([true, false])
        .show(ui, |ui| {
            for (index, record) in all_records.iter().enumerate() {
                let text = character_label(record);
                if !needle.is_empty() && !text.to_ascii_lowercase().contains(&needle) {
                    continue;
                }
                ui.push_id(index, |ui| {
                    let chosen = selected == Some(index);
                    if ui.selectable_label(chosen, text).clicked() {
                        records.select(Table::Party, index);
                        ui.ctx().request_repaint();
                    }
                });
            }
        });
}

fn draw_form_column(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    records: &RecordsState,
    coalesce: Option<&str>,
) {
    let Some(index) = records.selected(Table::Party) else {
        ui.weak("Select a character, or add one.");
        return;
    };
    let Some(mut record) = project.records(Table::Party).get(index).cloned() else {
        ui.weak("Select a character, or add one.");
        return;
    };

    egui::ScrollArea::both()
        .id_salt("characters_form")
        .auto_shrink([true, false])
        .show(ui, |ui| {
            let changed = {
                let refs = Refs::new(project);
                ui.push_id((Table::Party, index), |ui| {
                    form::show(ui, &refs, Table::Party.shape(), &mut record)
                })
                .inner
            };
            if changed {
                update_character_record(project, index, record, coalesce);
                ui.ctx().request_repaint();
            }
        });
}

fn draw_inspector_column(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    records: &RecordsState,
    state: &mut CharactersState,
) -> Option<String> {
    let mut status = None;
    egui::ScrollArea::vertical()
        .id_salt("characters_inspector")
        .auto_shrink([true, false])
        .show(ui, |ui| {
            ui.heading("Character Inspector");
            ui.separator();

            let Some(index) = records.selected(Table::Party) else {
                ui.weak("Select a character to inspect its portrait, 3D model, and lore.");
                return;
            };
            let Some(mut record) = project.records(Table::Party).get(index).cloned() else {
                ui.weak("Select a character to inspect its portrait, 3D model, and lore.");
                return;
            };

            let before = record.clone();
            status = draw_hud_portrait_section(ui, project.root(), &mut record, state)
                .or_else(|| status.take());
            ui.separator();
            draw_model_preview_section(ui, project, &record, state);
            ui.separator();
            status =
                draw_lore_section(ui, project.root(), &mut record, state).or_else(|| status.take());

            if record != before {
                update_character_record(project, index, record, None);
                ui.ctx().request_repaint();
            }
        });
    status
}

fn portrait_tint_color(record: &Value) -> Color32 {
    let channel = |idx: usize, fallback: f32| {
        let v = record
            .get("portrait_color")
            .and_then(|c| c.get(idx))
            .and_then(Value::as_f64)
            .map_or(fallback, |x| x as f32);
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    Color32::from_rgb(channel(0, 0.45), channel(1, 0.50), channel(2, 0.60))
}

fn draw_hud_portrait_section(
    ui: &mut egui::Ui,
    campaign_root: &Path,
    record: &mut Value,
    state: &mut CharactersState,
) -> Option<String> {
    let mut status = None;
    ui.strong("HUD Portrait");

    let portrait_path = record
        .get("portrait_path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let tint = portrait_tint_color(record);

    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(HUD_PORTRAIT_SIZE, HUD_PORTRAIT_SIZE),
            egui::Sense::hover(),
        );
        ui.painter().rect_filled(rect, 4.0, tint);
        ui.painter().rect_stroke(
            rect,
            4.0,
            egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
            egui::StrokeKind::Inside,
        );

        if let Some(rel_path) = &portrait_path {
            if let Some(tex) = state
                .portrait_picker
                .texture_for(ui.ctx(), campaign_root, rel_path)
            {
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter()
                    .image(tex.id(), rect.shrink(2.0), uv, Color32::WHITE);
            } else {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Missing / Invalid",
                    egui::FontId::proportional(11.0),
                    Color32::WHITE,
                );
            }
        } else {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Color Tint",
                egui::FontId::proportional(11.0),
                Color32::WHITE,
            );
        }

        ui.vertical(|ui| {
            if ui.button("Select Portrait...").clicked() {
                state.portrait_picker.open_for(campaign_root);
            }
            if ui.button("Import...").clicked()
                && let Some(source) = rfd::FileDialog::new()
                    .add_filter("Portrait Images", &PORTRAIT_EXTENSIONS)
                    .pick_file()
            {
                match import_portrait_file(campaign_root, &source) {
                    Ok(rel) => {
                        record["portrait_path"] = Value::from(rel.clone());
                        state.portrait_picker.refresh(campaign_root);
                        status = Some(format!("Imported portrait {rel}"));
                    }
                    Err(err) => {
                        status = Some(format!("Import failed: {err}"));
                    }
                }
            }
            if ui
                .add_enabled(portrait_path.is_some(), egui::Button::new("Clear"))
                .clicked()
            {
                record["portrait_path"] = Value::Null;
                status = Some("Cleared portrait".to_string());
            }
        });
    });

    if let Some(path) = portrait_path {
        ui.weak(path);
    } else {
        ui.weak("No portrait image assigned (using tint fallback).");
    }

    status
}

fn draw_model_preview_section(
    ui: &mut egui::Ui,
    project: &EditorProject,
    record: &Value,
    state: &mut CharactersState,
) {
    ui.strong("3D Full Portrait (Game Model)");
    let model_id = record
        .get("model_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();

    if model_id.is_empty() {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "No model_id assigned to this character.",
        );
        return;
    }

    let Some(model_def) = project
        .records(Table::Models)
        .iter()
        .find(|m| record_id(m) == Some(model_id))
    else {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("Model '{model_id}' was not found in data/models.ron."),
        );
        return;
    };

    match load_model_preview(
        &mut state.model_cache,
        project.root(),
        model_def,
        AnimationAction::Idle,
        0.0,
    ) {
        Ok(mesh) => {
            render_model_viewport(
                ui,
                &mut state.camera,
                mesh,
                model_def,
                MODEL_VIEWPORT_HEIGHT,
                false,
            );
            ui.weak("Right-drag to orbit, scroll to zoom.");
        }
        Err(err) => {
            ui.colored_label(ui.visuals().warn_fg_color, err);
        }
    }
}

fn draw_lore_section(
    ui: &mut egui::Ui,
    campaign_root: &Path,
    record: &mut Value,
    state: &mut CharactersState,
) -> Option<String> {
    let mut status = None;
    ui.strong("Lore / Bio");

    let lore_path = record
        .get("lore_file")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let Some(path) = lore_path else {
        ui.weak("No external lore file assigned.");
        if ui.button("Create Lore File").clicked() {
            let char_id = record_id(record).unwrap_or("character");
            let new_path = default_lore_path(char_id);
            let default_lore = CharacterLore::default();
            match save_lore_file(campaign_root, &new_path, &default_lore) {
                Ok(()) => {
                    record["lore_file"] = Value::from(new_path.clone());
                    state.lore_buffer = Some(LoreBuffer {
                        path: new_path.clone(),
                        lore: default_lore.clone(),
                        saved: default_lore,
                        error: None,
                    });
                    status = Some(format!("Created {new_path}"));
                }
                Err(err) => {
                    status = Some(format!("Failed to create lore file: {err}"));
                }
            }
        }
        return status;
    };

    ui.weak(&path);
    state.ensure_lore_loaded(campaign_root, &path);

    let Some(buf) = &mut state.lore_buffer else {
        return status;
    };

    if let Some(err) = &buf.error {
        ui.colored_label(ui.visuals().error_fg_color, err);
        if ui.button("Reload Lore").clicked() {
            state.lore_buffer = None;
        }
        return status;
    }

    let field_width = (ui.available_width() - 12.0).max(160.0);
    ui.label("Title");
    ui.add(egui::TextEdit::singleline(&mut buf.lore.profile.title).desired_width(field_width));
    ui.label("Archetype");
    ui.add(egui::TextEdit::singleline(&mut buf.lore.profile.archetype).desired_width(field_width));
    ui.label("Core motivation");
    ui.add(
        egui::TextEdit::singleline(&mut buf.lore.profile.core_motivation)
            .desired_width(field_width),
    );
    ui.label("Combat style");
    ui.add(
        egui::TextEdit::singleline(&mut buf.lore.profile.combat_style).desired_width(field_width),
    );
    ui.label("Backstory");
    ui.add(
        egui::TextEdit::multiline(&mut buf.lore.backstory)
            .desired_rows(5)
            .desired_width(field_width),
    );

    let dirty = buf.lore != buf.saved;
    ui.horizontal(|ui| {
        if ui
            .add_enabled(dirty, egui::Button::new("Save Lore"))
            .clicked()
        {
            match save_lore_file(campaign_root, &buf.path, &buf.lore) {
                Ok(()) => {
                    buf.saved = buf.lore.clone();
                    status = Some(format!("Saved {}", buf.path));
                }
                Err(err) => {
                    status = Some(format!("Failed to save lore: {err}"));
                }
            }
        }
        if dirty {
            ui.colored_label(ui.visuals().warn_fg_color, "unsaved lore");
        }
    });

    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_lore_path_slugifies_character_id_safely() {
        let cases = [
            ("roland", "data/lore/roland.ron"),
            ("Sir Roland-II!", "data/lore/sir_roland_ii.ron"),
            ("...", "data/lore/character.ron"),
        ];
        for (input, expected) in cases {
            assert_eq!(default_lore_path(input), expected, "input: {input}");
        }
    }

    #[test]
    fn test_lore_file_load_edit_save_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let rel = "data/lore/roland.ron";

        let mut initial = CharacterLore::default();
        initial.profile.title = "Knight-Errant".to_string();
        initial.profile.archetype = "Guardian".to_string();
        initial.backstory = "Sworn to defend the borderlands.".to_string();

        save_lore_file(root, rel, &initial)?;
        let loaded = load_lore_file(root, rel)?;
        assert_eq!(loaded, initial);

        let mut state = CharactersState::default();
        state.ensure_lore_loaded(root, rel);
        assert!(!state.is_lore_dirty());

        if let Some(buf) = &mut state.lore_buffer {
            buf.lore.profile.combat_style = "Sword and shield".to_string();
        }
        assert!(state.is_lore_dirty());
        assert!(state.flush_dirty_lore(root)?);
        assert!(!state.is_lore_dirty());

        let reloaded = load_lore_file(root, rel)?;
        assert_eq!(reloaded.profile.combat_style, "Sword and shield");
        Ok(())
    }
}
