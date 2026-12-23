// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shared 3D model preview loading, caching, and viewport rendering for
//! `models_tab` and `characters_tab`.

use super::viewport::{self, Mark};
use crate::editor::gltf_info::{self, GlbInfo};
use crate::editor::preview::PreviewMesh;
use crate::editor::view3d::OrbitCamera;
use acrux_domain::models::AnimationAction;
use acrux_domain::path_security::validate_campaign_relative_path;
use acrux_domain::procedural::{BodyPlan, ProceduralModelSpec};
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
pub const REFERENCE_HEIGHT_M: f32 = 1.8;

type GlbCache = (String, Option<SystemTime>, Result<GlbInfo, String>);
type AhmtCache = (
    String,
    Option<SystemTime>,
    Result<(PreviewMesh, usize, usize), String>,
);
type ProcCache = (
    ProceduralModelSpec,
    u8,
    AnimationAction,
    u32,
    PreviewMesh,
    usize,
    usize,
);

/// Cached 3D preview meshes across GLB, AHMT, and procedural model sources.
#[derive(Default)]
pub struct ModelPreviewCache {
    glb: Option<GlbCache>,
    ahmt: Option<AhmtCache>,
    procedural: Option<ProcCache>,
}

impl ModelPreviewCache {
    /// Returns cached [`GlbInfo`] for `glb_path`, re-reading when the file or
    /// its modification timestamp changes.
    pub fn glb_info(&mut self, root: &Path, glb_path: &str) -> &Result<GlbInfo, String> {
        let full = validate_campaign_relative_path(root, glb_path).map_err(|e| e.to_string());
        let modified = full
            .as_ref()
            .ok()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.modified().ok());
        let fresh = matches!(&self.glb, Some((p, m, _)) if p == glb_path && *m == modified);
        if !fresh {
            let result = full.and_then(|p| gltf_info::inspect(&p).map_err(|e| e.to_string()));
            self.glb = Some((glb_path.to_string(), modified, result));
        }
        &self
            .glb
            .get_or_insert_with(|| (glb_path.to_string(), modified, Err(String::new())))
            .2
    }

    /// Returns cached AHMT mesh, triangle count, and bone count for `ahmt_path`.
    pub fn ahmt_preview(
        &mut self,
        root: &Path,
        ahmt_path: &str,
    ) -> &Result<(PreviewMesh, usize, usize), String> {
        let full = validate_campaign_relative_path(root, ahmt_path).map_err(|e| e.to_string());
        let modified = full
            .as_ref()
            .ok()
            .and_then(|p| std::fs::metadata(p).ok())
            .and_then(|m| m.modified().ok());
        let fresh = matches!(
            &self.ahmt,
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
            self.ahmt = Some((ahmt_path.to_string(), modified, loaded));
        }
        &self
            .ahmt
            .get_or_insert_with(|| (ahmt_path.to_string(), modified, Err(String::new())))
            .2
    }

    /// Generates and caches a procedural preview mesh, triangle count, and submesh count.
    pub fn procedural_preview(
        &mut self,
        campaign_root: &Path,
        preview_variant: u8,
        preview_action: AnimationAction,
        preview_phase: f32,
        spec: &ProceduralModelSpec,
    ) -> (&PreviewMesh, usize, usize) {
        let max_var = spec.variant_count().saturating_sub(1);
        let variant = preview_variant.min(max_var);
        let (action, phase_bits) = if matches!(spec, ProceduralModelSpec::Actor(_)) {
            (preview_action, preview_phase.to_bits())
        } else {
            (AnimationAction::Idle, 0)
        };
        let fresh = matches!(
            &self.procedural,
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
                            .and_then(|rel| {
                                validate_campaign_relative_path(campaign_root, rel).ok()
                            })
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
            self.procedural = Some((
                spec.clone(),
                variant,
                action,
                phase_bits,
                mesh,
                triangles,
                submeshes,
            ));
        }
        let (_, _, _, _, mesh, triangles, submeshes) = self.procedural.get_or_insert_with(|| {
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
}

/// Loads and caches a 3D preview mesh for any model record (`.glb`, `.ahmt`, or
/// procedural).
///
/// # Errors
///
/// Returns an error message when the model record has no valid visual source or
/// fails to load/validate.
pub fn load_model_preview<'a>(
    cache: &'a mut ModelPreviewCache,
    root: &Path,
    model_def: &Value,
    action: AnimationAction,
    phase: f32,
) -> Result<&'a PreviewMesh, String> {
    let glb_path = model_def["glb_path"].as_str().unwrap_or_default().trim();
    if !glb_path.is_empty() {
        let info = cache
            .glb_info(root, glb_path)
            .as_ref()
            .map_err(Clone::clone)?;
        return Ok(&info.mesh);
    }

    let ahmt_path = model_def["ahmt_path"].as_str().unwrap_or_default().trim();
    if !ahmt_path.is_empty() {
        let (mesh, _, _) = cache
            .ahmt_preview(root, ahmt_path)
            .as_ref()
            .map_err(Clone::clone)?;
        return Ok(mesh);
    }

    if model_def.get("procedural").is_some_and(|v| !v.is_null()) {
        let spec: ProceduralModelSpec = serde_json::from_value(model_def["procedural"].clone())
            .map_err(|err| format!("Invalid procedural specification: {err}"))?;
        spec.validate()?;
        let (mesh, _, _) = cache.procedural_preview(root, 0, action, phase, &spec);
        return Ok(mesh);
    }

    Err("Model has no .glb, .ahmt, or procedural visual source.".to_string())
}

/// Renders `mesh` with `record`'s normalization (`scale`, `axis_scale`,
/// `yaw_offset_deg`, `y_offset`) into an orbit-draggable 3D viewport.
pub fn render_model_viewport(
    ui: &mut egui::Ui,
    camera: &mut OrbitCamera,
    mesh: &PreviewMesh,
    record: &Value,
    viewport_height: f32,
    show_reference: bool,
) {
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
    let mut marks = vec![
        Mark::Line(viewport::circle([0.0; 3], 1.0), Color32::DARK_GRAY),
        Mark::Line(vec![[0.0; 3], [0.0, 0.0, 1.5]], Color32::LIGHT_BLUE),
    ];
    if show_reference {
        let reference =
            PreviewMesh::block([0.25, REFERENCE_HEIGHT_M / 2.0, 0.15], [0.5, 0.55, 0.65]);
        let beside = (high[0] + 0.8).max(1.0);
        shown.append(&reference, [beside, 0.0, 0.0], 0.0, [1.0; 3]);
        marks.push(Mark::Point(
            [beside, REFERENCE_HEIGHT_M, 0.0],
            Color32::GRAY,
            "1.8 m".into(),
        ));
    }

    let width = ui.available_width().max(200.0);
    let (rect, _) = viewport::allocate(ui, camera, egui::vec2(width, viewport_height));
    viewport::paint(ui, rect, camera, &[(&shown, 255)], &marks);
    ui.label(format!(
        "Size {:.2} x {:.2} x {:.2} m (blue line is +Z forward)",
        high[0] - low[0],
        high[1] - low[1],
        high[2] - low[2]
    ));
}
