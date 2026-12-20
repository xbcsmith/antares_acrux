// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Builds the 3D preview of an area from the working copy, using the same
//! generators as the client, and its NavMesh walkability overlay.

use super::document::{DocKey, Table};
use super::gltf_info;
use super::project::EditorProject;
use crate::validation_nav_geometry::{Ground, area_geometry};
use acrux_domain::areas::{AreaDefinition, AreaGenerator, OutdoorGeneratorConfig};
use acrux_domain::models::{
    AnimationAction, ColliderSpec, ModelAssetDef, ModelDatabase, ModelVisualSource,
};
use acrux_domain::path_security::validate_campaign_relative_path;
use acrux_domain::procedural::{BodyPlan, ProceduralModelSpec};
use acrux_domain::stronghold::StrongholdDefinition;
use acrux_domain::types::ContentId;
use acrux_nav::{NavConfig, bake};
use acrux_terrain::{
    ChunkCoord, GeneratedActorRig, LodLevel, ProcLod, ProcObjectMesh, TerrainSampler,
    evaluate_actor_pose, generate_chunk_scatter, generate_procedural_object, generate_wfc_dungeon,
};
use std::collections::BTreeMap;

/// Scatter props drawn at most, nearest chunks first.
const MAX_SCATTER: usize = 400;

/// Indexed triangles with one color per vertex.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PreviewMesh {
    /// Vertex positions.
    pub positions: Vec<[f32; 3]>,
    /// RGB per vertex.
    pub colors: Vec<[f32; 3]>,
    /// Vertex indices.
    pub triangles: Vec<[u32; 3]>,
}

impl PreviewMesh {
    /// Axis-aligned minimum and maximum corners; zero when empty.
    #[must_use]
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let Some(&first) = self.positions.first() else {
            return ([0.0; 3], [0.0; 3]);
        };
        self.positions
            .iter()
            .fold((first, first), |(low, high), p| {
                (
                    std::array::from_fn(|i| low[i].min(p[i])),
                    std::array::from_fn(|i| high[i].max(p[i])),
                )
            })
    }

    /// Appends `other` scaled, turned about `+Y`, and moved.
    pub fn append(&mut self, other: &Self, position: [f32; 3], yaw_rad: f32, scale: [f32; 3]) {
        let first = self.positions.len() as u32;
        let (sin, cos) = yaw_rad.sin_cos();
        self.positions.extend(other.positions.iter().map(|p| {
            let (x, z) = (p[0] * scale[0], p[2] * scale[2]);
            [
                position[0] + x * cos + z * sin,
                position[1] + p[1] * scale[1],
                position[2] - x * sin + z * cos,
            ]
        }));
        self.colors.extend_from_slice(&other.colors);
        self.triangles
            .extend(other.triangles.iter().map(|t| t.map(|i| i + first)));
    }

    /// Converts a generated multi-surface [`ProcObjectMesh`] into a vertex-colored
    /// preview mesh by multiplying each vertex color with its submesh `base_color`.
    #[must_use]
    pub fn from_proc_object(mesh: &ProcObjectMesh) -> Self {
        let mut out = Self::default();
        for sub in &mesh.submeshes {
            let first = out.positions.len() as u32;
            let count = sub.positions.len() as u32;
            let [br, bg, bb, _] = sub.base_color;
            out.positions.extend_from_slice(&sub.positions);
            out.colors.extend((0..sub.positions.len()).map(|i| {
                let c = sub.colors.get(i).copied().unwrap_or([1.0, 1.0, 1.0, 1.0]);
                [
                    (c[0] * br).clamp(0.0, 1.0),
                    (c[1] * bg).clamp(0.0, 1.0),
                    (c[2] * bb).clamp(0.0, 1.0),
                ]
            }));
            out.triangles.extend(
                sub.indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .filter(|t| t.iter().all(|&i| i < count))
                    .map(|t| [first + t[0], first + t[1], first + t[2]]),
            );
        }
        out
    }

    /// Evaluates `action` at normalized `phase` on an articulated actor rig and
    /// merges every bone mesh transformed into root space.
    #[must_use]
    pub fn from_actor_rig(
        rig: &GeneratedActorRig,
        plan: &BodyPlan,
        action: AnimationAction,
        phase: f32,
    ) -> Self {
        let pose = evaluate_actor_pose(plan, action, phase, 1.0);
        let mut world: Vec<([f32; 3], [f32; 4], [f32; 3])> = Vec::with_capacity(rig.bones.len());
        let mut out = Self::default();

        for (i, bone) in rig.bones.iter().enumerate() {
            let delta = pose.get(&bone.name).copied().unwrap_or_default();
            let local_t = [
                bone.rest_translation.x + delta.translation_offset.x,
                bone.rest_translation.y + delta.translation_offset.y,
                bone.rest_translation.z + delta.translation_offset.z,
            ];
            let local_r = quat_normalize(quat_mul(
                bone.rest_rotation.to_array(),
                delta.rotation_offset.to_array(),
            ));
            let local_s = delta.scale_multiplier.to_array();

            let (wt, wr, ws) = if let Some(parent) = bone.parent
                && parent < i
                && let Some(&(pt, pr, ps)) = world.get(parent)
            {
                let rotated = quat_rotate(
                    pr,
                    [ps[0] * local_t[0], ps[1] * local_t[1], ps[2] * local_t[2]],
                );
                (
                    [pt[0] + rotated[0], pt[1] + rotated[1], pt[2] + rotated[2]],
                    quat_normalize(quat_mul(pr, local_r)),
                    [ps[0] * local_s[0], ps[1] * local_s[1], ps[2] * local_s[2]],
                )
            } else {
                (local_t, local_r, local_s)
            };
            world.push((wt, wr, ws));

            let part = Self::from_proc_object(&bone.mesh);
            if part.triangles.is_empty() {
                continue;
            }
            let first = out.positions.len() as u32;
            out.positions.extend(part.positions.iter().map(|p| {
                let rotated = quat_rotate(wr, [ws[0] * p[0], ws[1] * p[1], ws[2] * p[2]]);
                [wt[0] + rotated[0], wt[1] + rotated[1], wt[2] + rotated[2]]
            }));
            out.colors.extend_from_slice(&part.colors);
            out.triangles
                .extend(part.triangles.iter().map(|t| t.map(|idx| idx + first)));
        }

        out
    }

    /// A box standing on its base, for models without readable geometry.
    #[must_use]
    pub fn block([hx, hy, hz]: [f32; 3], color: [f32; 3]) -> Self {
        let positions: Vec<[f32; 3]> = (0..8)
            .map(|i| {
                [
                    if i & 1 == 0 { -hx } else { hx },
                    if i & 2 == 0 { 0.0 } else { hy * 2.0 },
                    if i & 4 == 0 { -hz } else { hz },
                ]
            })
            .collect();
        let quads = [
            [0, 1, 3, 2],
            [4, 6, 7, 5],
            [0, 2, 6, 4],
            [1, 5, 7, 3],
            [2, 3, 7, 6],
            [0, 4, 5, 1],
        ];
        Self {
            colors: vec![color; positions.len()],
            positions,
            triangles: quads
                .iter()
                .flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]])
                .collect(),
        }
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn quat_normalize(q: [f32; 4]) -> [f32; 4] {
    let len_sq = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if len_sq.is_finite() && len_sq > 1e-10 {
        let inv = len_sq.sqrt().recip();
        q.map(|c| c * inv)
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn quat_rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let u = [q[0], q[1], q[2]];
    let t = cross(u, v).map(|c| c * 2.0);
    let ut = cross(u, t);
    [
        v[0] + q[3] * t[0] + ut[0],
        v[1] + q[3] * t[1] + ut[1],
        v[2] + q[3] * t[2] + ut[2],
    ]
}

type CacheKey = (String, Option<ProceduralModelSpec>);

/// Model geometry loaded from the campaign, cached by model id.
#[derive(Debug, Default)]
pub struct MeshLibrary {
    meshes: BTreeMap<String, (CacheKey, PreviewMesh)>,
}

impl MeshLibrary {
    /// Forgets every cached mesh, e.g. after files change on disk.
    pub fn clear(&mut self) {
        self.meshes.clear();
    }

    fn mesh(&mut self, project: &EditorProject, model: &ModelAssetDef) -> &PreviewMesh {
        let id = model.id.to_string();
        let key = (model.glb_path.clone(), model.procedural.clone());
        let fresh = self
            .meshes
            .get(&id)
            .is_some_and(|(cached_key, _)| *cached_key == key);
        if !fresh {
            let mesh = match model.visual_source() {
                Some(ModelVisualSource::Procedural(spec)) => {
                    let preview = PreviewMesh::from_proc_object(&generate_procedural_object(
                        spec,
                        0,
                        ProcLod::Lod1,
                    ));
                    if preview.triangles.is_empty() {
                        fallback(&model.collider)
                    } else {
                        preview
                    }
                }
                Some(ModelVisualSource::Glb { path, .. }) => {
                    validate_campaign_relative_path(project.root(), path)
                        .ok()
                        .and_then(|path| gltf_info::inspect(&path).ok())
                        .map(|info| info.mesh)
                        .filter(|mesh| !mesh.triangles.is_empty())
                        .unwrap_or_else(|| fallback(&model.collider))
                }
                None => fallback(&model.collider),
            };
            self.meshes.insert(id.clone(), (key, mesh));
        }
        &self.meshes.entry(id).or_default().1
    }
}

fn fallback(collider: &ColliderSpec) -> PreviewMesh {
    let half = match *collider {
        ColliderSpec::Cuboid { half_extents } => half_extents,
        ColliderSpec::Capsule { radius, height } => [radius, height / 2.0 + radius, radius],
        ColliderSpec::Cylinder { radius, height } => [radius, height / 2.0, radius],
        ColliderSpec::Sphere { radius } => [radius; 3],
        ColliderSpec::None | ColliderSpec::Trimesh => [0.5; 3],
    };
    PreviewMesh::block(half, [0.8, 0.4, 0.8])
}

/// The generated environment of a previewed area.
#[derive(Debug)]
pub enum Surface {
    /// Heightmap terrain over `[min_x, min_z, max_x, max_z]`.
    Terrain(Box<TerrainSampler>, [f32; 4]),
    /// A dungeon with the given tile and level sizes and grid.
    Dungeon {
        /// Horizontal cell size.
        tile_m: f32,
        /// Floor-to-floor height.
        level_m: f32,
        /// Grid size in cells.
        grid: [u32; 3],
    },
}

impl Surface {
    /// Ground height under `(x, z)`; the first floor indoors.
    #[must_use]
    pub fn height(&self, x: f32, z: f32) -> f32 {
        match self {
            Self::Terrain(sampler, _) => sampler.sample_height(x, z),
            Self::Dungeon { .. } => 0.0,
        }
    }
}

/// Everything the viewport draws for an area.
#[derive(Debug)]
pub struct AreaPreview {
    /// Terrain, kit pieces, and placed models.
    pub mesh: PreviewMesh,
    /// Water surfaces, drawn translucent.
    pub water: PreviewMesh,
    /// Where cursor rays land.
    pub surface: Surface,
    /// A good initial camera target.
    pub focus: [f32; 3],
    /// Why parts are missing, if any are.
    pub notes: Vec<String>,
}

fn typed_area(project: &EditorProject, area_id: &str) -> Result<AreaDefinition, String> {
    let value = project
        .value(&DocKey::Area(area_id.to_string()))
        .ok_or_else(|| format!("no area '{area_id}'"))?;
    let mut area: AreaDefinition =
        serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    // Building pads flatten the hub terrain, exactly as the loader does it.
    if let Some(stronghold) = stronghold(project)
        && stronghold.hub_area == area.id
        && let AreaGenerator::Outdoor(config) = &mut area.generator
    {
        config.stamps.extend(
            stronghold
                .building_slots
                .iter()
                .map(|slot| slot.pad_stamp()),
        );
    }
    Ok(area)
}

fn stronghold(project: &EditorProject) -> Option<StrongholdDefinition> {
    let value = project.value(&DocKey::Table(Table::Stronghold))?;
    serde_json::from_value(value.clone()).ok()
}

/// The working copy's models; records that do not parse are skipped.
fn models(project: &EditorProject) -> ModelDatabase {
    let mut database = ModelDatabase::new();
    for record in project.records(Table::Models) {
        if let Ok(model) = serde_json::from_value::<ModelAssetDef>(record.clone())
            && database.insert(model).is_err()
        {
            tracing::debug!("skipping a duplicate or invalid model in the preview");
        }
    }
    database
}

struct Builder<'a> {
    project: &'a EditorProject,
    library: &'a mut MeshLibrary,
    models: ModelDatabase,
    mesh: PreviewMesh,
}

impl Builder<'_> {
    fn model(&mut self, id: &ContentId, position: [f32; 3], yaw_rad: f32, scale: [f32; 3]) {
        let Some(model) = self.models.get(id) else {
            let block = PreviewMesh::block([0.5; 3], [1.0, 0.0, 1.0]);
            self.mesh.append(&block, position, yaw_rad, scale);
            return;
        };
        let own = model.effective_scale();
        let at = [position[0], position[1] + model.y_offset, position[2]];
        let yaw = yaw_rad + model.yaw_offset_deg.to_radians();
        let source = self.library.mesh(self.project, model);
        self.mesh
            .append(source, at, yaw, std::array::from_fn(|i| own[i] * scale[i]));
    }

    fn terrain(
        &mut self,
        config: &OutdoorGeneratorConfig,
        sampler: &TerrainSampler,
        center: ChunkCoord,
        radius: i32,
    ) {
        let mut chunks: Vec<ChunkCoord> = (-radius..=radius)
            .flat_map(|dx| {
                (-radius..=radius).map(move |dz| ChunkCoord {
                    x: center.x + dx,
                    z: center.z + dz,
                })
            })
            .collect();
        chunks.sort_by_key(|c| (c.x - center.x).abs() + (c.z - center.z).abs());
        let mut scatter_left = MAX_SCATTER;
        for coord in chunks {
            let lod = if radius > 1 {
                LodLevel::Lod1
            } else {
                LodLevel::Lod0
            };
            let chunk = sampler.generate_chunk_mesh(coord, lod);
            let surface = (chunk.grid_size * chunk.grid_size) as usize;
            let origin = [
                coord.x as f32 * config.chunk_size_m,
                coord.z as f32 * config.chunk_size_m,
            ];
            let first = self.mesh.positions.len() as u32;
            for (p, weights) in chunk
                .positions
                .iter()
                .zip(&chunk.splat_weights)
                .take(surface)
            {
                self.mesh
                    .positions
                    .push([origin[0] + p[0], p[1], origin[1] + p[2]]);
                self.mesh.colors.push(splat_color(config, *weights));
            }
            // Skirt triangles reference vertices past the surface grid.
            self.mesh.triangles.extend(
                chunk
                    .indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .filter(|t| t.iter().all(|&i| (i as usize) < surface))
                    .map(|t| [first + t[0], first + t[1], first + t[2]]),
            );
            for prop in generate_chunk_scatter(sampler, coord)
                .into_iter()
                .take(scatter_left)
            {
                scatter_left -= 1;
                self.model(
                    &prop.model_id,
                    prop.position,
                    prop.rotation_y,
                    [prop.scale; 3],
                );
            }
        }
    }

    fn authored(&mut self, area: &AreaDefinition, surface: &Surface) {
        let snapped = |p: [f32; 3], snap: bool| match surface {
            Surface::Terrain(sampler, _) if snap => [p[0], sampler.sample_height(p[0], p[2]), p[2]],
            _ => p,
        };
        for s in &area.placed_structures {
            self.model(
                &s.model_id,
                snapped(s.position.0, s.snap_to_terrain),
                s.yaw_deg.to_radians(),
                s.scale,
            );
        }
        for actor in &area.actors {
            self.model(
                &actor.model_id,
                snapped(actor.position.0, actor.snap_to_terrain),
                actor.yaw_deg.to_radians(),
                [1.0; 3],
            );
        }
        for object in &area.interactables {
            self.model(
                &object.model_id,
                snapped(object.position.0, object.snap_to_terrain),
                object.yaw_deg.to_radians(),
                [1.0; 3],
            );
        }
        if let Some(stronghold) = stronghold(self.project)
            && stronghold.hub_area == area.id
        {
            for slot in &stronghold.building_slots {
                self.model(
                    &slot.ruined_model_id,
                    snapped(slot.position.0, true),
                    slot.yaw_deg.to_radians(),
                    [1.0; 3],
                );
            }
        }
    }
}

fn splat_color(config: &OutdoorGeneratorConfig, weights: [f32; 4]) -> [f32; 3] {
    if config.biome_splat_layers.is_empty() {
        return [0.32, 0.46, 0.22];
    }
    let mut color = [0.0; 3];
    for (layer, weight) in config.biome_splat_layers.iter().zip(weights) {
        for (channel, value) in color.iter_mut().zip(layer.albedo_color) {
            *channel += value * weight;
        }
    }
    color
}

fn water(config: &OutdoorGeneratorConfig, region: [f32; 4]) -> PreviewMesh {
    use acrux_domain::areas::TerrainStamp;
    let mut mesh = PreviewMesh::default();
    for stamp in &config.stamps {
        let TerrainStamp::WaterLevel { elevation, bounds } = stamp else {
            continue;
        };
        let [min_x, min_z, max_x, max_z] = bounds.unwrap_or(region);
        let first = mesh.positions.len() as u32;
        for (x, z) in [
            (min_x, min_z),
            (max_x, min_z),
            (max_x, max_z),
            (min_x, max_z),
        ] {
            mesh.positions.push([x, *elevation, z]);
            mesh.colors.push([0.2, 0.4, 0.75]);
        }
        mesh.triangles
            .extend([[first, first + 2, first + 1], [first, first + 3, first + 2]]);
    }
    mesh
}

/// Builds the preview of `area_id` with outdoor chunks within `radius_chunks`
/// of the chunk containing `center`.
///
/// # Errors
///
/// Returns a message when the area does not fit its schema or its terrain
/// configuration is invalid. A dungeon that cannot be solved is reported in
/// [`AreaPreview::notes`] and shows only the authored objects.
pub fn build(
    project: &EditorProject,
    area_id: &str,
    center: [f32; 2],
    radius_chunks: u32,
    library: &mut MeshLibrary,
) -> Result<AreaPreview, String> {
    let area = typed_area(project, area_id)?;
    let mut builder = Builder {
        project,
        library,
        models: models(project),
        mesh: PreviewMesh::default(),
    };
    let mut notes = Vec::new();
    let mut water_mesh = PreviewMesh::default();
    let (surface, focus) = match &area.generator {
        AreaGenerator::Outdoor(config) => {
            let sampler = TerrainSampler::new(config.clone()).map_err(|e| e.to_string())?;
            let radius = radius_chunks.min(super::workspace::MAX_PREVIEW_RADIUS) as i32;
            let chunk = sampler.chunk_coord_for_world(center[0], center[1]);
            let size = config.chunk_size_m;
            let region = [
                (chunk.x - radius) as f32 * size,
                (chunk.z - radius) as f32 * size,
                (chunk.x + radius + 1) as f32 * size,
                (chunk.z + radius + 1) as f32 * size,
            ];
            builder.terrain(config, &sampler, chunk, radius);
            water_mesh = water(config, region);
            let focus = [
                center[0],
                sampler.sample_height(center[0], center[1]),
                center[1],
            ];
            (Surface::Terrain(Box::new(sampler), region), focus)
        }
        AreaGenerator::DungeonWfc(config) => {
            match generate_wfc_dungeon(config) {
                Ok(layout) => {
                    for piece in &layout.pieces {
                        builder.model(
                            &piece.model_id,
                            piece.world_pos,
                            piece.rotation_y_rad,
                            [1.0; 3],
                        );
                    }
                }
                Err(err) => notes.push(format!("dungeon generation failed: {err}")),
            }
            let [gx, _, gz] = config.grid_bounds;
            let focus = [
                gx.saturating_sub(1) as f32 * config.tile_size_m / 2.0,
                0.0,
                gz.saturating_sub(1) as f32 * config.tile_size_m / 2.0,
            ];
            let surface = Surface::Dungeon {
                tile_m: config.tile_size_m,
                level_m: config.level_height_m,
                grid: config.grid_bounds,
            };
            (surface, focus)
        }
    };
    builder.authored(&area, &surface);
    Ok(AreaPreview {
        mesh: builder.mesh,
        water: water_mesh,
        surface,
        focus,
        notes,
    })
}

/// Walkable NavMesh polygons over the previewed region, baked from the same
/// collision geometry the validator and client use.
///
/// # Errors
///
/// Returns a message when the area is invalid or the bake fails.
pub fn nav_overlay(
    project: &EditorProject,
    area_id: &str,
    surface: &Surface,
) -> Result<Vec<Vec<[f32; 3]>>, String> {
    let area = typed_area(project, area_id)?;
    let ground = match (&area.generator, surface) {
        (AreaGenerator::Outdoor(config), Surface::Terrain(_, region)) => Ground::Terrain(
            Box::new(TerrainSampler::new(config.clone()).map_err(|e| e.to_string())?),
            *region,
        ),
        (AreaGenerator::DungeonWfc(config), _) => {
            Ground::Dungeon(generate_wfc_dungeon(config).map_err(|e| e.to_string())?)
        }
        (AreaGenerator::Outdoor(_), Surface::Dungeon { .. }) => {
            return Err("rebuild the preview first".to_string());
        }
    };
    let geometry = area_geometry(&models(project), &area, &ground);
    let world = bake(&geometry, NavConfig::default()).map_err(|e| e.to_string())?;
    Ok(world.polygons().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CampaignSpec, init_campaign};
    use acrux_domain::models::{AnimationClips, ModelSockets};
    use acrux_domain::procedural::{ProceduralActorSpec, ProceduralTreeSpec};
    use acrux_terrain::build_actor_rig;

    #[test]
    fn test_mesh_library_invalidates_procedural_preview_on_trait_edit()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("proc_cache");
        init_campaign(
            &root,
            &CampaignSpec {
                id: "proc_cache".to_string(),
                name: "Proc Cache".to_string(),
                author: "Tester".to_string(),
            },
        )?;
        let project = EditorProject::open(&root)?;
        let mut library = MeshLibrary::default();

        let make_tree = |height_m: f32| ModelAssetDef {
            id: ContentId::new("test_tree").unwrap_or_else(|_| unreachable!("valid id")),
            glb_path: String::new(),
            procedural: Some(ProceduralModelSpec::Tree(ProceduralTreeSpec {
                height_m,
                ..ProceduralTreeSpec::default()
            })),
            scene_index: 0,
            scale: 1.0,
            axis_scale: [1.0, 1.0, 1.0],
            y_offset: 0.0,
            yaw_offset_deg: 0.0,
            collider: ColliderSpec::None,
            sockets: ModelSockets::default(),
            animations: AnimationClips::default(),
        };

        let short_model = make_tree(3.0);
        let short_max_y = library.mesh(&project, &short_model).bounds().1[1];
        let tall_model = make_tree(12.0);
        let tall_max_y = library.mesh(&project, &tall_model).bounds().1[1];

        assert!(
            tall_max_y > short_max_y + 4.0,
            "expected tall tree ({tall_max_y}) to exceed short tree ({short_max_y}) after cache invalidation"
        );
        Ok(())
    }

    #[test]
    fn test_preview_mesh_from_actor_rig_applies_pose_deltas() {
        let spec = ProceduralActorSpec::default();
        let rig = build_actor_rig(&spec, 0, ProcLod::Lod1);
        let idle = PreviewMesh::from_actor_rig(&rig, &spec.body_plan, AnimationAction::Idle, 0.0);
        let walk_a =
            PreviewMesh::from_actor_rig(&rig, &spec.body_plan, AnimationAction::Walk, 0.25);
        let walk_b =
            PreviewMesh::from_actor_rig(&rig, &spec.body_plan, AnimationAction::Walk, 0.75);

        assert!(!walk_a.triangles.is_empty());
        assert_eq!(idle.triangles.len(), walk_a.triangles.len());
        assert_eq!(walk_a.triangles.len(), walk_b.triangles.len());
        assert_ne!(
            walk_a.positions, idle.positions,
            "walk at phase 0.25 must differ from idle"
        );
        assert_ne!(
            walk_a.positions, walk_b.positions,
            "walk at phase 0.25 must differ from phase 0.75"
        );
    }
}
