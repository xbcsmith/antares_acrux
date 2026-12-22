// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The Model Inspector beside the model records: GLTF bones, clips, one-click
//! socket and clip mapping, procedural previews, and scale/yaw normalization.

use super::form::{combo, label, slugify};
use super::records::RecordsState;
use super::viewport::{self, Mark};
use crate::editor::EditorProject;
use crate::editor::document::{Table, record_id};
use crate::editor::gltf_info::{self, ACTIONS, GlbInfo, SOCKETS};
use crate::editor::model_templates;
use crate::editor::preview::PreviewMesh;
use crate::editor::view3d::OrbitCamera;
use acrux_domain::models::AnimationAction;
use acrux_domain::path_security::validate_campaign_relative_path;
use acrux_domain::procedural::{BodyPlan, HumanoidTemplate, ProceduralModelSpec};
use acrux_terrain::{
    ProcLod, build_actor_rig_with_template, build_static_ahmt_mesh, generate_procedural_object,
    parse_humanoid_template,
};
use egui::Color32;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::SystemTime;

/// Height of the reference figure in meters.
const REFERENCE_HEIGHT_M: f32 = 1.8;

type Inspected = (String, Option<SystemTime>, Result<GlbInfo, String>);
type ProcCache = (
    ProceduralModelSpec,
    u8,
    AnimationAction,
    u32,
    PreviewMesh,
    usize,
    usize,
);

type AhmtCache = (
    String,
    Option<SystemTime>,
    Result<(PreviewMesh, usize, usize), String>,
);

/// Inspector cache and preview camera.
pub struct ModelsState {
    inspected: Option<Inspected>,
    proc_preview: Option<ProcCache>,
    ahmt_preview: Option<AhmtCache>,
    preview_variant: u8,
    preview_action: AnimationAction,
    preview_phase: f32,
    camera: OrbitCamera,
}

impl Default for ModelsState {
    fn default() -> Self {
        Self {
            inspected: None,
            proc_preview: None,
            ahmt_preview: None,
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

/// Generates and caches the procedural preview mesh, triangle count, and submesh count.
fn procedural_preview<'a>(
    cache: &'a mut Option<ProcCache>,
    campaign_root: &Path,
    preview_variant: u8,
    preview_action: AnimationAction,
    preview_phase: f32,
    spec: &ProceduralModelSpec,
) -> (&'a PreviewMesh, usize, usize) {
    let max_var = spec.variant_count().saturating_sub(1);
    let variant = preview_variant.min(max_var);
    let (action, phase_bits) = if matches!(spec, ProceduralModelSpec::Actor(_)) {
        (preview_action, preview_phase.to_bits())
    } else {
        (AnimationAction::Idle, 0)
    };
    let fresh = matches!(
        cache,
        Some((cached_spec, cached_var, cached_action, cached_phase, ..))
            if cached_spec == spec
                && *cached_var == variant
                && *cached_action == action
                && *cached_phase == phase_bits
    );
    if !fresh {
        let (mesh, triangles, submeshes) = match spec {
            ProceduralModelSpec::Actor(actor) => {
                let custom_tmpl = match &actor.body_plan {
                    BodyPlan::Biped(biped) => biped
                        .template_path
                        .as_deref()
                        .filter(|p| !p.trim().is_empty())
                        .and_then(|rel| validate_campaign_relative_path(campaign_root, rel).ok())
                        .and_then(|p| std::fs::read(p).ok())
                        .and_then(|bytes| parse_humanoid_template(&bytes).ok()),
                    _ => None,
                };
                let rig = build_actor_rig_with_template(
                    actor,
                    variant,
                    ProcLod::Lod0,
                    custom_tmpl.as_ref(),
                );
                let mesh =
                    PreviewMesh::from_actor_rig(&rig, &actor.body_plan, action, preview_phase);
                let triangles = mesh.triangles.len();
                let submeshes = rig
                    .bones
                    .iter()
                    .flat_map(|b| &b.mesh.submeshes)
                    .chain(rig.skinned_mesh.iter().flat_map(|m| &m.submeshes))
                    .filter(|s| !s.indices.is_empty())
                    .map(|s| s.surface)
                    .collect::<BTreeSet<_>>()
                    .len();
                (mesh, triangles, submeshes)
            }
            other => {
                let generated = generate_procedural_object(other, variant, ProcLod::Lod0);
                let triangles = generated.triangle_count();
                let submeshes = generated.submeshes.len();
                let mesh = PreviewMesh::from_proc_object(&generated);
                (mesh, triangles, submeshes)
            }
        };
        *cache = Some((
            spec.clone(),
            variant,
            action,
            phase_bits,
            mesh,
            triangles,
            submeshes,
        ));
    }
    let (_, _, _, _, mesh, triangles, submeshes) = cache.get_or_insert_with(|| {
        (
            spec.clone(),
            variant,
            action,
            phase_bits,
            PreviewMesh::default(),
            0,
            0,
        )
    });
    (mesh, *triangles, *submeshes)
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

    match state.info(project.root(), &path) {
        Ok(info) => {
            let info = info.clone();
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
    let full =
        validate_campaign_relative_path(project.root(), ahmt_path).map_err(|e| e.to_string());
    let modified = full
        .as_ref()
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    let fresh = matches!(
        &state.ahmt_preview,
        Some((p, m, _)) if p == ahmt_path && *m == modified
    );
    if !fresh {
        let loaded = full.and_then(|p| {
            let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
            let tmpl = parse_humanoid_template(&bytes).map_err(|e| e.to_string())?;
            let obj = build_static_ahmt_mesh(&tmpl, REFERENCE_HEIGHT_M, ProcLod::Lod0);
            let tris = obj.triangle_count();
            let bones = tmpl.bones.len();
            Ok((PreviewMesh::from_proc_object(&obj), tris, bones))
        });
        state.ahmt_preview = Some((ahmt_path.to_string(), modified, loaded));
    }
    if let Some((_, _, result)) = &state.ahmt_preview {
        match result {
            Ok((mesh, tris, bones)) => {
                preview(ui, &mut state.camera, mesh, record);
                ui.label(format!("{tris} triangles, {bones} bones"));
            }
            Err(err) => {
                ui.colored_label(ui.visuals().error_fg_color, err.as_str());
            }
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
                let (mesh, triangles, submeshes) = procedural_preview(
                    &mut state.proc_preview,
                    project.root(),
                    state.preview_variant,
                    state.preview_action,
                    state.preview_phase,
                    &spec,
                );
                preview(ui, &mut state.camera, mesh, &record);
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
