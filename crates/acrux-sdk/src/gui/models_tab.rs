// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The GLTF Model Inspector beside the model records: bones, clips, one-click
//! socket and clip mapping, and a scale/yaw preview.

use super::form::{combo, label, slugify};
use super::records::RecordsState;
use super::viewport::{self, Mark};
use crate::editor::EditorProject;
use crate::editor::document::{Table, record_id};
use crate::editor::gltf_info::{self, ACTIONS, GlbInfo, SOCKETS};
use crate::editor::preview::PreviewMesh;
use crate::editor::view3d::OrbitCamera;
use acrux_domain::path_security::validate_campaign_relative_path;
use egui::Color32;
use serde_json::Value;
use std::path::Path;
use std::time::SystemTime;

/// Height of the reference figure in meters.
const REFERENCE_HEIGHT_M: f32 = 1.8;

type Inspected = (String, Option<SystemTime>, Result<GlbInfo, String>);

/// Inspector cache and preview camera.
pub struct ModelsState {
    inspected: Option<Inspected>,
    camera: OrbitCamera,
}

impl Default for ModelsState {
    fn default() -> Self {
        Self {
            inspected: None,
            camera: OrbitCamera {
                target: [0.0, 0.9, 0.0],
                pitch_deg: 20.0,
                distance: 6.0,
                ..OrbitCamera::default()
            },
        }
    }
}

impl ModelsState {
    /// The parsed file, re-read when its path or modification time changes.
    fn info(&mut self, root: &Path, glb_path: &str) -> &Result<GlbInfo, String> {
        let full = validate_campaign_relative_path(root, glb_path).map_err(|e| e.to_string());
        let modified = full
            .as_ref()
            .ok()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.modified().ok());
        let fresh = matches!(&self.inspected, Some((p, m, _)) if p == glb_path && *m == modified);
        if !fresh {
            let result = full.and_then(|p| gltf_info::inspect(&p).map_err(|e| e.to_string()));
            self.inspected = Some((glb_path.to_string(), modified, result));
        }
        &self
            .inspected
            .get_or_insert_with(|| (glb_path.to_string(), modified, Err(String::new())))
            .2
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

/// Draws the inspector column for the selected model.
pub fn inspector(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    records: &mut RecordsState,
    state: &mut ModelsState,
) -> Option<String> {
    ui.heading("GLTF Inspector");
    let mut status = None;
    if ui.button("Import .glb...").clicked() {
        status = import_dialog(project, records);
        ui.ctx().request_repaint();
    }
    let selected = records.selected(Table::Models);
    let record = selected.and_then(|i| project.records(Table::Models).get(i).cloned());
    let (Some(index), Some(mut record)) = (selected, record) else {
        ui.weak("Select a model to inspect its .glb.");
        return status;
    };
    let path = record["glb_path"].as_str().unwrap_or_default().to_string();
    let info = match state.info(project.root(), &path) {
        Ok(info) => info.clone(),
        Err(err) => {
            ui.colored_label(ui.visuals().error_fg_color, err.as_str());
            return status;
        }
    };

    let before = record.clone();
    egui::ScrollArea::vertical()
        .id_salt("model_inspector")
        .auto_shrink([true, false])
        .show(ui, |ui| {
            preview(ui, &mut state.camera, &info.mesh, &record);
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
                            ui.label(format!("{}  ({:.2} s)", clip.name, clip.duration_secs));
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
    if record != before {
        update(project, index, record, None);
        ui.ctx().request_repaint();
    }
    status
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

/// The mesh with the record's normalization beside a 1.8 m reference.
fn preview(ui: &mut egui::Ui, camera: &mut OrbitCamera, mesh: &PreviewMesh, record: &Value) {
    let number = |v: &Value, or: f32| v.as_f64().map_or(or, |v| v as f32);
    let uniform = number(&record["scale"], 1.0);
    let scale: [f32; 3] = std::array::from_fn(|i| uniform * number(&record["axis_scale"][i], 1.0));
    let yaw = number(&record["yaw_offset_deg"], 0.0).to_radians();
    let mut shown = PreviewMesh::default();
    shown.append(
        mesh,
        [0.0, number(&record["y_offset"], 0.0), 0.0],
        yaw,
        scale,
    );
    let (low, high) = shown.bounds();
    let reference = PreviewMesh::block([0.25, REFERENCE_HEIGHT_M / 2.0, 0.15], [0.5, 0.55, 0.65]);
    let beside = (high[0] + 0.8).max(1.0);
    shown.append(&reference, [beside, 0.0, 0.0], 0.0, [1.0; 3]);

    let width = ui.available_width().max(200.0);
    let (rect, _) = viewport::allocate(ui, camera, egui::vec2(width, 260.0));
    let marks = [
        Mark::Line(viewport::circle([0.0; 3], 1.0), Color32::DARK_GRAY),
        Mark::Line(vec![[0.0; 3], [0.0, 0.0, 1.5]], Color32::LIGHT_BLUE),
        Mark::Point(
            [beside, REFERENCE_HEIGHT_M, 0.0],
            Color32::GRAY,
            "1.8 m".into(),
        ),
    ];
    viewport::paint(ui, rect, camera, &[(&shown, 255)], &marks);
    ui.label(format!(
        "Size {:.2} x {:.2} x {:.2} m (blue line is +Z forward)",
        high[0] - low[0],
        high[1] - low[1],
        high[2] - low[2]
    ));
}
