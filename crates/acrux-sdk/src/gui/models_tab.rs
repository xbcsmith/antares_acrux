// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The Model Inspector beside the model records: GLTF bones, clips, one-click
//! socket and clip mapping, procedural previews, and scale/yaw normalization.

use super::form::{combo, label, slugify};
use super::model_preview::{ModelPreviewCache, render_model_viewport};
use super::records::RecordsState;
use crate::editor::EditorProject;
use crate::editor::document::{Table, record_id};
use crate::editor::gltf_info::{self, ACTIONS, SOCKETS};
use crate::editor::model_templates;
use crate::editor::view3d::OrbitCamera;
use acrux_domain::models::AnimationAction;
use acrux_domain::procedural::{HumanoidTemplate, ProceduralModelSpec};
use serde_json::Value;
use std::path::Path;

/// Inspector cache and preview camera.
pub struct ModelsState {
    cache: ModelPreviewCache,
    preview_variant: u8,
    preview_action: AnimationAction,
    preview_phase: f32,
    camera: OrbitCamera,
}

impl Default for ModelsState {
    fn default() -> Self {
        Self {
            cache: ModelPreviewCache::default(),
            preview_variant: 0,
            preview_action: AnimationAction::Idle,
            preview_phase: 0.0,
            camera: OrbitCamera {
                target: [0.0, 0.9, 0.0],
                pitch_deg: 20.0,
                distance: 6.0,
                ..OrbitCamera::default()
            },
        }
    }
}

/// Copies a chosen `.glb` into `assets/models/` and returns its relative path.
fn import(root: &Path, source: &Path) -> Result<String, String> {
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("file name is not valid UTF-8")?;
    let relative = format!("assets/models/{name}");
    let target = root.join(&relative);
    if target.canonicalize().ok() == source.canonicalize().ok() && target.is_file() {
        return Ok(relative);
    }
    if target.exists() {
        return Err(format!("{relative} already exists"));
    }
    std::fs::create_dir_all(root.join("assets/models")).map_err(|e| e.to_string())?;
    std::fs::copy(source, &target).map_err(|e| e.to_string())?;
    Ok(relative)
}

fn update(project: &mut EditorProject, index: usize, record: Value, coalesce: Option<&str>) {
    let mut records = project.records(Table::Models).to_vec();
    if let Some(slot) = records.get_mut(index) {
        *slot = record;
        project.set_records(Table::Models, records, coalesce);
    }
}

/// Imports a file picked by the user, into the selected record or a new one.
fn import_dialog(project: &mut EditorProject, records: &mut RecordsState) -> Option<String> {
    let source = rfd::FileDialog::new()
        .add_filter("glTF binary", &["glb"])
        .pick_file()?;
    let relative = match import(project.root(), &source) {
        Ok(relative) => relative,
        Err(err) => return Some(format!("Import failed: {err}")),
    };
    let index = match records.selected(Table::Models) {
        Some(index) if index < project.records(Table::Models).len() => index,
        _ => match project.add_record(Table::Models) {
            Ok(index) => {
                let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned());
                let mut record = project.records(Table::Models)[index].clone();
                let id = slugify(stem.as_deref().unwrap_or("model"));
                if !project
                    .records(Table::Models)
                    .iter()
                    .any(|r| record_id(r) == Some(id.as_str()))
                {
                    record["id"] = Value::from(id);
                }
                update(project, index, record, None);
                index
            }
            Err(err) => return Some(err.to_string()),
        },
    };
    records.select(Table::Models, index);
    let mut record = project.records(Table::Models)[index].clone();
    record["glb_path"] = Value::from(relative.clone());
    update(project, index, record, None);
    Some(format!("Imported {relative}"))
}

/// Draws a menu button that creates a new `models.ron` record from any of the
/// eight baked-in humanoid templates or procedural model presets.
pub fn new_from_template_menu(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    records: &mut RecordsState,
) -> Option<String> {
    let mut status = None;
    ui.menu_button("New from Template...", |ui| {
        ui.strong("Baked-in Humanoids");
        for template in HumanoidTemplate::BAKED_IN {
            if ui.button(template.label()).clicked() {
                status = add_template_model(project, records, template);
                ui.ctx().request_repaint();
                ui.close();
            }
        }
        ui.separator();
        ui.strong("Procedural");
        if ui
            .button(HumanoidTemplate::ProceduralLoft.label())
            .clicked()
        {
            status = add_template_model(project, records, HumanoidTemplate::ProceduralLoft);
            ui.ctx().request_repaint();
            ui.close();
        }
        for kind in ["Tree", "Shrub", "Boulder", "Building"] {
            if ui.button(kind).clicked() {
                status = add_procedural_kind_model(project, records, kind);
                ui.ctx().request_repaint();
                ui.close();
            }
        }
    });
    status
}

fn add_template_model(
    project: &mut EditorProject,
    records: &mut RecordsState,
    template: HumanoidTemplate,
) -> Option<String> {
    match model_templates::new_from_humanoid_template(template).and_then(|record| {
        project
            .add_record_value(Table::Models, record)
            .map_err(|e| e.to_string())
    }) {
        Ok(index) => {
            records.select(Table::Models, index);
            Some(format!("Added {} template model", template.label()))
        }
        Err(err) => Some(format!("Failed to add template model: {err}")),
    }
}

fn add_procedural_kind_model(
    project: &mut EditorProject,
    records: &mut RecordsState,
    kind: &str,
) -> Option<String> {
    match model_templates::new_from_procedural_kind(kind).and_then(|record| {
        project
            .add_record_value(Table::Models, record)
            .map_err(|e| e.to_string())
    }) {
        Ok(index) => {
            records.select(Table::Models, index);
            Some(format!("Added procedural {kind} model"))
        }
        Err(err) => Some(format!("Failed to add procedural model: {err}")),
    }
}

/// Draws quick controls to switch an existing model's baked-in humanoid
/// template or procedural model kind (clearing `.glb`/`.ahmt` overrides).
fn model_source_controls(ui: &mut egui::Ui, record: &mut Value) -> Option<String> {
    let mut status = None;
    let active_template = model_templates::active_humanoid_template(record);
    let current_template_label =
        active_template.map_or("(choose template...)", HumanoidTemplate::label);
    ui.horizontal(|ui| {
        ui.label("Baked-in template");
        egui::ComboBox::from_id_salt("model_baked_in_template")
            .selected_text(current_template_label)
            .width(170.0)
            .show_ui(ui, |ui| {
                for template in HumanoidTemplate::BAKED_IN {
                    let selected = active_template == Some(template);
                    if ui.selectable_label(selected, template.label()).clicked() && !selected {
                        match model_templates::apply_humanoid_template(record, template) {
                            Ok(()) => {
                                status = Some(format!("Switched model to {}", template.label()));
                            }
                            Err(err) => status = Some(format!("Template switch failed: {err}")),
                        }
                    }
                }
                ui.separator();
                let loft = HumanoidTemplate::ProceduralLoft;
                let selected = active_template == Some(loft);
                if ui.selectable_label(selected, loft.label()).clicked() && !selected {
                    match model_templates::apply_humanoid_template(record, loft) {
                        Ok(()) => status = Some(format!("Switched model to {}", loft.label())),
                        Err(err) => status = Some(format!("Template switch failed: {err}")),
                    }
                }
            });
    });

    let active_kind = model_templates::active_procedural_kind(record);
    let current_kind_label = active_kind.unwrap_or("(external file / none)");
    ui.horizontal(|ui| {
        ui.label("Procedural model");
        egui::ComboBox::from_id_salt("model_procedural_kind")
            .selected_text(current_kind_label)
            .width(170.0)
            .show_ui(ui, |ui| {
                for kind in ProceduralModelSpec::KIND_NAMES {
                    let selected = active_kind == Some(kind);
                    if ui.selectable_label(selected, kind).clicked() && !selected {
                        match model_templates::apply_procedural_kind(record, kind) {
                            Ok(()) => status = Some(format!("Switched procedural model to {kind}")),
                            Err(err) => status = Some(format!("Procedural switch failed: {err}")),
                        }
                    }
                }
            });
    });

    status
}

/// Draws the inspector column for the selected model.
pub fn inspector(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    records: &mut RecordsState,
    state: &mut ModelsState,
) -> Option<String> {
    let selected = records.selected(Table::Models);
    let record = selected.and_then(|i| project.records(Table::Models).get(i).cloned());
    let (Some(index), Some(mut record)) = (selected, record) else {
        ui.heading("Model Inspector");
        let mut status = None;
        ui.horizontal(|ui| {
            status = new_from_template_menu(ui, project, records).or_else(|| status.take());
            status =
                import_button(ui, "Import .glb...", project, records).or_else(|| status.take());
        });
        ui.weak("Select a model, create one from a baked-in template, or import a .glb.");
        return status;
    };

    let before = record.clone();
    let mut top_status = None;
    ui.heading("Model Inspector");
    ui.horizontal(|ui| {
        top_status = new_from_template_menu(ui, project, records).or_else(|| top_status.take());
        top_status =
            import_button(ui, "Import .glb...", project, records).or_else(|| top_status.take());
    });
    top_status = model_source_controls(ui, &mut record).or(top_status);
    if record != before {
        update(project, index, record.clone(), None);
        ui.ctx().request_repaint();
    }
    ui.separator();

    let path = record["glb_path"].as_str().unwrap_or_default().to_string();
    let ahmt_path = record["ahmt_path"].as_str().unwrap_or_default().to_string();
    let has_procedural = record.get("procedural").is_some_and(|v| !v.is_null());

    if path.trim().is_empty() && !ahmt_path.trim().is_empty() {
        return ahmt_inspector(ui, project, state, &ahmt_path, &record).or(top_status);
    }

    if path.trim().is_empty() && has_procedural {
        return procedural_inspector(ui, project, state, index, record).or(top_status);
    }

    let before_glb = record.clone();

    if !path.trim().is_empty() && has_procedural {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "This .glb overrides the fallback procedural specification.",
        );
        if ui.button("Clear .glb Override").clicked() {
            record["glb_path"] = Value::from("");
        }
    }

    if path.trim().is_empty() {
        ui.colored_label(
            ui.visuals().error_fg_color,
            "Select a baked-in template, procedural model, or import a .glb.",
        );
        return top_status;
    }

    match state.cache.glb_info(project.root(), &path) {
        Ok(info) => {
            let info = info.clone();
            egui::ScrollArea::vertical()
                .id_salt("model_inspector")
                .auto_shrink([true, false])
                .show(ui, |ui| {
                    render_model_viewport(ui, &mut state.camera, &info.mesh, &record, 260.0, true);
                    if ui
                        .button("Map sockets and clips automatically")
                        .on_hover_text("Match bone and clip names")
                        .clicked()
                    {
                        gltf_info::apply_suggestions(&mut record, &info);
                    }
                    let bones = if info.bones.is_empty() {
                        &info.nodes
                    } else {
                        &info.bones
                    };
                    ui.label(format!("{} bones, {} clips", bones.len(), info.clips.len()));
                    mapping(ui, &mut record, "sockets", &SOCKETS, bones);
                    let clips: Vec<String> = info.clips.iter().map(|c| c.name.clone()).collect();
                    mapping(ui, &mut record, "animations", &ACTIONS, &clips);
                    egui::CollapsingHeader::new("Clips")
                        .id_salt("clip_list")
                        .show(ui, |ui| {
                            for (i, clip) in info.clips.iter().enumerate() {
                                ui.push_id(i, |ui| {
                                    ui.label(format!(
                                        "{}  ({:.2} s)",
                                        clip.name, clip.duration_secs
                                    ));
                                });
                            }
                        });
                    egui::CollapsingHeader::new("Bones and nodes")
                        .id_salt("bone_list")
                        .show(ui, |ui| {
                            for (i, node) in info.nodes.iter().enumerate() {
                                ui.push_id(i, |ui| ui.label(node));
                            }
                        });
                });
        }
        Err(err) => {
            ui.colored_label(ui.visuals().error_fg_color, err.as_str());
        }
    }

    if record != before_glb {
        update(project, index, record, None);
        ui.ctx().request_repaint();
    }
    top_status
}

fn import_button(
    ui: &mut egui::Ui,
    text: &str,
    project: &mut EditorProject,
    records: &mut RecordsState,
) -> Option<String> {
    if ui.button(text).clicked() {
        let status = import_dialog(project, records);
        ui.ctx().request_repaint();
        status
    } else {
        None
    }
}

fn ahmt_inspector(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut ModelsState,
    ahmt_path: &str,
    record: &Value,
) -> Option<String> {
    ui.strong("AHMT Template");
    match state.cache.ahmt_preview(project.root(), ahmt_path) {
        Ok((mesh, tris, bones)) => {
            render_model_viewport(ui, &mut state.camera, mesh, record, 260.0, true);
            ui.label(format!("{tris} triangles, {bones} bones"));
        }
        Err(err) => {
            ui.colored_label(ui.visuals().error_fg_color, err.as_str());
        }
    }
    None
}

fn procedural_inspector(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut ModelsState,
    index: usize,
    mut record: Value,
) -> Option<String> {
    let spec: ProceduralModelSpec = match serde_json::from_value(record["procedural"].clone()) {
        Ok(spec) => spec,
        Err(err) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Invalid procedural specification: {err}"),
            );
            return None;
        }
    };

    let before = record.clone();
    egui::ScrollArea::vertical()
        .id_salt("procedural_inspector")
        .auto_shrink([true, false])
        .show(ui, |ui| {
            if let Err(reason) = spec.validate() {
                ui.colored_label(ui.visuals().error_fg_color, reason);
            } else {
                let (mesh, triangles, submeshes) = state.cache.procedural_preview(
                    project.root(),
                    state.preview_variant,
                    state.preview_action,
                    state.preview_phase,
                    &spec,
                );
                render_model_viewport(ui, &mut state.camera, mesh, &record, 260.0, true);
                if spec.variant_count() > 1 {
                    let max_var = spec.variant_count().saturating_sub(1);
                    let mut variant = state.preview_variant.min(max_var);
                    if ui
                        .add(egui::Slider::new(&mut variant, 0..=max_var).text("Variant"))
                        .changed()
                    {
                        state.preview_variant = variant;
                    }
                }
                ui.label(format!("{triangles} triangles, {submeshes} submeshes"));
                if matches!(spec, ProceduralModelSpec::Actor(_)) {
                    let action_options: Vec<&str> =
                        AnimationAction::all().iter().map(|a| a.as_str()).collect();
                    let mut current_action = state.preview_action.as_str().to_string();
                    ui.horizontal(|ui| {
                        ui.label("Action");
                        if combo(ui, "proc_action", &mut current_action, &action_options)
                            && let Some(&selected_action) = AnimationAction::all()
                                .iter()
                                .find(|a| a.as_str() == current_action)
                        {
                            state.preview_action = selected_action;
                        }
                    });
                    ui.add(egui::Slider::new(&mut state.preview_phase, 0.0..=1.0).text("Phase"));
                    egui::CollapsingHeader::new("Bones and sockets")
                        .id_salt("proc_bone_list")
                        .show(ui, |ui| {
                            ui.strong("Sockets");
                            for (socket, bone) in spec.default_sockets().all_entries() {
                                ui.push_id(socket, |ui| {
                                    ui.label(format!("{socket} -> {bone}"));
                                });
                            }
                            ui.separator();
                            ui.strong("Bones");
                            for (i, bone) in spec.expected_bone_names().iter().enumerate() {
                                ui.push_id(i, |ui| {
                                    ui.label(bone);
                                });
                            }
                        });
                }
            }

            let recommended = spec.recommended_collider();
            if ui
                .button("Apply Recommended Collider")
                .on_hover_text(format!("{recommended:?}"))
                .clicked()
                && let Ok(value) = serde_json::to_value(&recommended)
            {
                record["collider"] = value;
            }
        });

    if record != before {
        update(project, index, record, None);
        ui.ctx().request_repaint();
    }
    None
}

/// One drop-down per socket or action, filled from the file's names.
fn mapping(ui: &mut egui::Ui, record: &mut Value, field: &str, slots: &[&str], names: &[String]) {
    const NONE: &str = "(none)";
    let mut options = vec![NONE.to_string()];
    options.extend_from_slice(names);
    egui::CollapsingHeader::new(label(field))
        .id_salt(field)
        .default_open(true)
        .show(ui, |ui| {
            for slot in slots {
                ui.push_id(slot, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_sized([100.0, 18.0], egui::Label::new(label(slot)));
                        let mut current = record[field][slot].as_str().unwrap_or(NONE).to_string();
                        if combo(ui, slot, &mut current, &options) {
                            record[field][slot] = if current == NONE {
                                Value::Null
                            } else {
                                Value::from(current)
                            };
                        }
                    });
                });
            }
        });
}
