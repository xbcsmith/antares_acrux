// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Pure-Rust GLTF 2.0 binary (`.glb`) generator for static meshes and rigged avatars.
//!
//! Produces self-contained, spec-compliant `.glb` files readable by `gltf` and Bevy's
//! GLTF loader, including PBR materials, vertex normals/UVs, skeleton hierarchies,
//! inverse bind matrices, and named keyframe animation clips.

use crate::glb_bin::{
    BinBuilder, MeshBuffers, TARGET_ARRAY_BUFFER, TARGET_ELEMENT_ARRAY_BUFFER, pack_glb, quat_x,
    quat_y, translation_ibm,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

struct AnimClipSpec {
    name: &'static str,
    times: [f32; 3],
    hips: [[f32; 3]; 3],
    chest: [[f32; 4]; 3],
    hand_r: [[f32; 4]; 3],
}

struct StaticModelSpec {
    name: &'static str,
    half_extents: [f32; 3],
    color: [f32; 4],
    roughness: f32,
    metallic: f32,
}

/// Builds a valid GLTF 2.0 `.glb` containing a unit-UV PBR box mesh resting at `Y = 0`.
///
/// The generated box spans `[-hx, +hx]` on X, `[0.0, 2.0 * hy]` on Y, and `[-hz, +hz]`
/// on Z with 24 vertices (`POSITION`, `NORMAL`, `TEXCOORD_0`), 36 `u16` triangle indices,
/// one metallic-roughness PBR material, one node, and one default scene.
///
/// # Examples
///
/// ```
/// use acrux_sdk::glb_builder::build_static_mesh_glb;
///
/// let bytes = build_static_mesh_glb("crate", [0.5, 0.5, 0.5], [0.6, 0.4, 0.2, 1.0], 0.8, 0.0);
/// let parsed = gltf::Gltf::from_slice(&bytes);
/// assert!(parsed.is_ok());
/// ```
#[must_use]
pub fn build_static_mesh_glb(
    name: &str,
    half_extents: [f32; 3],
    base_color: [f32; 4],
    roughness: f32,
    metallic: f32,
) -> Vec<u8> {
    let mut mesh = MeshBuffers::default();
    mesh.append_box(
        0.0,
        half_extents[1] * 2.0,
        half_extents[0],
        half_extents[2],
        None,
    );

    let mut bin = BinBuilder::default();
    let pos_acc = bin.push_vec3(&mesh.positions, Some(TARGET_ARRAY_BUFFER), true);
    let norm_acc = bin.push_vec3(&mesh.normals, Some(TARGET_ARRAY_BUFFER), false);
    let uv_acc = bin.push_vec2(&mesh.uvs, Some(TARGET_ARRAY_BUFFER));
    let idx_acc = bin.push_scalar_u16(&mesh.indices, Some(TARGET_ELEMENT_ARRAY_BUFFER));

    let root = json!({
        "asset": { "version": "2.0", "generator": "acrux-sdk" },
        "scene": 0,
        "scenes": [{ "name": format!("{name}_scene"), "nodes": [0] }],
        "nodes": [{ "name": name, "mesh": 0 }],
        "materials": [{
            "name": format!("{name}_mat"),
            "pbrMetallicRoughness": {
                "baseColorFactor": base_color,
                "roughnessFactor": roughness.clamp(0.0, 1.0),
                "metallicFactor": metallic.clamp(0.0, 1.0),
            }
        }],
        "meshes": [{
            "name": name,
            "primitives": [{
                "attributes": {
                    "POSITION": pos_acc,
                    "NORMAL": norm_acc,
                    "TEXCOORD_0": uv_acc,
                },
                "indices": idx_acc,
                "material": 0,
                "mode": 4,
            }]
        }],
        "bufferViews": bin.buffer_views,
        "accessors": bin.accessors,
    });

    pack_glb(root, bin.bytes)
}

fn push_animation(bin: &mut BinBuilder, spec: &AnimClipSpec) -> Value {
    let time_acc = bin.push_scalar_f32(&spec.times, true);
    let hips_acc = bin.push_vec3(&spec.hips, None, false);
    let chest_acc = bin.push_vec4_f32(&spec.chest, None);
    let hand_acc = bin.push_vec4_f32(&spec.hand_r, None);

    json!({
        "name": spec.name,
        "samplers": [
            { "input": time_acc, "interpolation": "LINEAR", "output": hips_acc },
            { "input": time_acc, "interpolation": "LINEAR", "output": chest_acc },
            { "input": time_acc, "interpolation": "LINEAR", "output": hand_acc },
        ],
        "channels": [
            { "sampler": 0, "target": { "node": 1, "path": "translation" } },
            { "sampler": 1, "target": { "node": 2, "path": "rotation" } },
            { "sampler": 2, "target": { "node": 5, "path": "rotation" } },
        ],
    })
}

fn standard_avatar_clips() -> [AnimClipSpec; 10] {
    let id = [0.0, 0.0, 0.0, 1.0];
    let h0 = [0.0, 0.90, 0.0];
    [
        AnimClipSpec {
            name: "idle",
            times: [0.0, 0.8, 1.6],
            hips: [h0, [0.0, 0.92, 0.0], h0],
            chest: [id, quat_x(0.03), id],
            hand_r: [id, quat_x(-0.04), id],
        },
        AnimClipSpec {
            name: "walk",
            times: [0.0, 0.4, 0.8],
            hips: [h0, [0.0, 0.95, 0.0], h0],
            chest: [quat_y(-0.08), quat_y(0.08), quat_y(-0.08)],
            hand_r: [quat_x(-0.25), quat_x(0.25), quat_x(-0.25)],
        },
        AnimClipSpec {
            name: "run",
            times: [0.0, 0.25, 0.5],
            hips: [h0, [0.0, 0.98, 0.0], h0],
            chest: [quat_x(0.16), quat_x(0.22), quat_x(0.16)],
            hand_r: [quat_x(-0.55), quat_x(0.55), quat_x(-0.55)],
        },
        AnimClipSpec {
            name: "interact",
            times: [0.0, 0.35, 0.7],
            hips: [h0, [0.0, 0.88, 0.04], h0],
            chest: [id, quat_x(0.18), id],
            hand_r: [id, quat_x(-0.85), id],
        },
        AnimClipSpec {
            name: "combat_idle",
            times: [0.0, 0.6, 1.2],
            hips: [[0.0, 0.86, 0.0], [0.0, 0.88, 0.0], [0.0, 0.86, 0.0]],
            chest: [quat_y(0.12), quat_y(0.16), quat_y(0.12)],
            hand_r: [quat_x(-0.45), quat_x(-0.50), quat_x(-0.45)],
        },
        AnimClipSpec {
            name: "attack_melee",
            times: [0.0, 0.25, 0.6],
            hips: [h0, [0.0, 0.87, 0.08], h0],
            chest: [quat_y(-0.25), quat_y(0.35), id],
            hand_r: [quat_x(-1.1), quat_x(0.55), id],
        },
        AnimClipSpec {
            name: "attack_ranged",
            times: [0.0, 0.3, 0.7],
            hips: [h0, [0.0, 0.89, -0.04], h0],
            chest: [quat_y(0.30), quat_y(0.40), quat_y(0.20)],
            hand_r: [quat_x(-0.75), quat_x(-0.90), quat_x(-0.40)],
        },
        AnimClipSpec {
            name: "cast",
            times: [0.0, 0.45, 0.9],
            hips: [h0, [0.0, 0.94, 0.0], h0],
            chest: [id, quat_x(-0.15), id],
            hand_r: [quat_x(-0.4), quat_x(-1.35), id],
        },
        AnimClipSpec {
            name: "hit",
            times: [0.0, 0.15, 0.4],
            hips: [h0, [0.0, 0.85, -0.10], h0],
            chest: [id, quat_x(-0.32), id],
            hand_r: [id, quat_x(0.30), id],
        },
        AnimClipSpec {
            name: "die",
            times: [0.0, 0.4, 0.9],
            hips: [h0, [0.0, 0.55, -0.15], [0.0, 0.20, -0.35]],
            chest: [id, quat_x(0.65), quat_x(1.35)],
            hand_r: [id, quat_x(0.4), quat_x(0.8)],
        },
    ]
}

/// Builds a valid GLTF 2.0 `.glb` containing a skinned humanoid avatar with 5 equipment
/// socket bones and all 10 standard gameplay animation clips.
///
/// Skeleton hierarchy nodes: `"root"`, `"hips"`, `"chest"`, `"head"`, `"back"`, `"hand_r"`,
/// and `"hand_l"`. Animation clips included: `"idle"`, `"walk"`, `"run"`, `"interact"`,
/// `"combat_idle"`, `"attack_melee"`, `"attack_ranged"`, `"cast"`, `"hit"`, and `"die"`.
///
/// # Examples
///
/// ```
/// use acrux_sdk::glb_builder::build_rigged_avatar_glb;
///
/// let bytes = build_rigged_avatar_glb("hero_knight", [0.25, 0.35, 0.55, 1.0]);
/// let parsed = gltf::Gltf::from_slice(&bytes);
/// assert!(parsed.is_ok());
/// ```
#[must_use]
pub fn build_rigged_avatar_glb(name: &str, base_color: [f32; 4]) -> Vec<u8> {
    let mut mesh = MeshBuffers::default();
    mesh.append_box(0.0, 0.90, 0.22, 0.14, Some(1));
    mesh.append_box(0.90, 1.48, 0.28, 0.16, Some(2));
    mesh.append_box(1.48, 1.80, 0.14, 0.14, Some(3));

    let mut bin = BinBuilder::default();
    let pos_acc = bin.push_vec3(&mesh.positions, Some(TARGET_ARRAY_BUFFER), true);
    let norm_acc = bin.push_vec3(&mesh.normals, Some(TARGET_ARRAY_BUFFER), false);
    let uv_acc = bin.push_vec2(&mesh.uvs, Some(TARGET_ARRAY_BUFFER));
    let joints_acc = bin.push_vec4_u16(&mesh.joints, Some(TARGET_ARRAY_BUFFER));
    let weights_acc = bin.push_vec4_f32(&mesh.weights, Some(TARGET_ARRAY_BUFFER));
    let idx_acc = bin.push_scalar_u16(&mesh.indices, Some(TARGET_ELEMENT_ARRAY_BUFFER));

    let ibms = [
        translation_ibm(0.0, 0.0, 0.0),
        translation_ibm(0.0, 0.90, 0.0),
        translation_ibm(0.0, 1.25, 0.0),
        translation_ibm(0.0, 1.60, 0.0),
        translation_ibm(0.0, 1.30, -0.22),
        translation_ibm(0.42, 1.10, 0.12),
        translation_ibm(-0.42, 1.10, 0.12),
    ];
    let ibm_acc = bin.push_mat4(&ibms);

    let clips = standard_avatar_clips();
    let animations: Vec<Value> = clips.iter().map(|s| push_animation(&mut bin, s)).collect();

    let root = json!({
        "asset": { "version": "2.0", "generator": "acrux-sdk" },
        "scene": 0,
        "scenes": [{ "name": format!("{name}_scene"), "nodes": [0, 7] }],
        "nodes": [
            { "name": "root", "translation": [0.0, 0.0, 0.0], "children": [1] },
            { "name": "hips", "translation": [0.0, 0.90, 0.0], "children": [2] },
            { "name": "chest", "translation": [0.0, 0.35, 0.0], "children": [3, 4, 5, 6] },
            { "name": "head", "translation": [0.0, 0.35, 0.0] },
            { "name": "back", "translation": [0.0, 0.05, -0.22] },
            { "name": "hand_r", "translation": [0.42, -0.15, 0.12] },
            { "name": "hand_l", "translation": [-0.42, -0.15, 0.12] },
            { "name": format!("{name}_mesh"), "mesh": 0, "skin": 0 },
        ],
        "skins": [{
            "name": format!("{name}_skin"),
            "skeleton": 0,
            "joints": [0, 1, 2, 3, 4, 5, 6],
            "inverseBindMatrices": ibm_acc,
        }],
        "materials": [{
            "name": format!("{name}_mat"),
            "pbrMetallicRoughness": {
                "baseColorFactor": base_color,
                "roughnessFactor": 0.55,
                "metallicFactor": 0.25,
            }
        }],
        "meshes": [{
            "name": name,
            "primitives": [{
                "attributes": {
                    "POSITION": pos_acc,
                    "NORMAL": norm_acc,
                    "TEXCOORD_0": uv_acc,
                    "JOINTS_0": joints_acc,
                    "WEIGHTS_0": weights_acc,
                },
                "indices": idx_acc,
                "material": 0,
                "mode": 4,
            }]
        }],
        "animations": animations,
        "bufferViews": bin.buffer_views,
        "accessors": bin.accessors,
    });

    pack_glb(root, bin.bytes)
}

/// Rigged fixture models as `(name, base_color)`: party members, NPCs, monsters.
const TEST_RIGGED_MODELS: [(&str, [f32; 4]); 10] = [
    ("hero_knight", [0.24, 0.34, 0.54, 1.0]),
    ("hero_ranger", [0.20, 0.45, 0.22, 1.0]),
    ("hero_cleric", [0.86, 0.80, 0.55, 1.0]),
    ("hero_mage", [0.46, 0.24, 0.66, 1.0]),
    ("hero_rogue", [0.22, 0.20, 0.24, 1.0]),
    ("hero_warden", [0.66, 0.30, 0.16, 1.0]),
    ("npc_elder", [0.62, 0.52, 0.40, 1.0]),
    ("npc_crypt_keeper", [0.30, 0.50, 0.55, 1.0]),
    ("monster_goblin", [0.45, 0.62, 0.18, 1.0]),
    ("monster_wight", [0.62, 0.70, 0.72, 1.0]),
];

const TEST_STATIC_MODELS: [StaticModelSpec; 23] = [
    StaticModelSpec {
        name: "oak_door",
        half_extents: [1.00, 1.25, 0.15],
        color: [0.40, 0.26, 0.13, 1.0],
        roughness: 0.8,
        metallic: 0.05,
    },
    StaticModelSpec {
        name: "iron_chest",
        half_extents: [0.50, 0.35, 0.35],
        color: [0.50, 0.36, 0.16, 1.0],
        roughness: 0.55,
        metallic: 0.45,
    },
    StaticModelSpec {
        name: "iron_longsword",
        half_extents: [0.04, 0.55, 0.04],
        color: [0.72, 0.74, 0.78, 1.0],
        roughness: 0.3,
        metallic: 0.85,
    },
    StaticModelSpec {
        name: "kite_shield",
        half_extents: [0.25, 0.35, 0.05],
        color: [0.55, 0.58, 0.66, 1.0],
        roughness: 0.35,
        metallic: 0.75,
    },
    StaticModelSpec {
        name: "steel_helm",
        half_extents: [0.16, 0.16, 0.16],
        color: [0.68, 0.70, 0.75, 1.0],
        roughness: 0.25,
        metallic: 0.9,
    },
    StaticModelSpec {
        name: "oak_tree",
        half_extents: [0.70, 2.20, 0.70],
        color: [0.18, 0.42, 0.16, 1.0],
        roughness: 0.85,
        metallic: 0.0,
    },
    StaticModelSpec {
        name: "moss_boulder",
        half_extents: [0.80, 0.60, 0.75],
        color: [0.36, 0.42, 0.34, 1.0],
        roughness: 0.9,
        metallic: 0.0,
    },
    StaticModelSpec {
        name: "stone_ruin_pillar",
        half_extents: [0.55, 2.00, 0.55],
        color: [0.56, 0.54, 0.50, 1.0],
        roughness: 0.85,
        metallic: 0.0,
    },
    StaticModelSpec {
        name: "meadow_shrub",
        half_extents: [0.45, 0.40, 0.45],
        color: [0.22, 0.50, 0.20, 1.0],
        roughness: 0.85,
        metallic: 0.0,
    },
    StaticModelSpec {
        name: "crypt_floor",
        half_extents: [2.00, 0.15, 2.00],
        color: [0.28, 0.27, 0.30, 1.0],
        roughness: 0.85,
        metallic: 0.05,
    },
    StaticModelSpec {
        name: "crypt_wall",
        half_extents: [2.00, 2.00, 0.30],
        color: [0.34, 0.33, 0.36, 1.0],
        roughness: 0.85,
        metallic: 0.05,
    },
    StaticModelSpec {
        name: "crypt_corner",
        half_extents: [2.00, 2.00, 2.00],
        color: [0.32, 0.31, 0.35, 1.0],
        roughness: 0.85,
        metallic: 0.05,
    },
    StaticModelSpec {
        name: "crypt_pillar",
        half_extents: [0.45, 2.00, 0.45],
        color: [0.40, 0.39, 0.42, 1.0],
        roughness: 0.8,
        metallic: 0.05,
    },
    StaticModelSpec {
        name: "crypt_corridor",
        half_extents: [2.00, 2.00, 2.00],
        color: [0.30, 0.29, 0.33, 1.0],
        roughness: 0.85,
        metallic: 0.05,
    },
    StaticModelSpec {
        name: "keep_gate_ruined",
        half_extents: [1.60, 0.45, 0.60],
        color: [0.34, 0.30, 0.25, 1.00],
        roughness: 0.95,
        metallic: 0.0,
    },
    StaticModelSpec {
        name: "keep_gate_tier1",
        half_extents: [1.70, 1.40, 0.60],
        color: [0.48, 0.33, 0.18, 1.00],
        roughness: 0.85,
        metallic: 0.0,
    },
    StaticModelSpec {
        name: "keep_gate_tier2",
        half_extents: [1.80, 2.40, 0.70],
        color: [0.58, 0.56, 0.52, 1.00],
        roughness: 0.8,
        metallic: 0.05,
    },
    StaticModelSpec {
        name: "keep_barracks_ruined",
        half_extents: [1.70, 0.35, 1.40],
        color: [0.38, 0.28, 0.22, 1.00],
        roughness: 0.95,
        metallic: 0.0,
    },
    StaticModelSpec {
        name: "keep_barracks_tier1",
        half_extents: [1.70, 1.10, 1.40],
        color: [0.55, 0.38, 0.24, 1.00],
        roughness: 0.85,
        metallic: 0.0,
    },
    StaticModelSpec {
        name: "keep_barracks_tier2",
        half_extents: [1.80, 1.80, 1.50],
        color: [0.62, 0.34, 0.28, 1.00],
        roughness: 0.8,
        metallic: 0.05,
    },
    StaticModelSpec {
        name: "keep_library_ruined",
        half_extents: [1.30, 0.55, 1.30],
        color: [0.30, 0.30, 0.36, 1.00],
        roughness: 0.95,
        metallic: 0.0,
    },
    StaticModelSpec {
        name: "keep_library_tier1",
        half_extents: [1.30, 1.60, 1.30],
        color: [0.36, 0.42, 0.60, 1.00],
        roughness: 0.8,
        metallic: 0.05,
    },
    StaticModelSpec {
        name: "keep_library_tier2",
        half_extents: [1.40, 2.80, 1.40],
        color: [0.42, 0.52, 0.80, 1.00],
        roughness: 0.7,
        metallic: 0.1,
    },
];

/// Generates all 33 `.glb` model files required by the `data/test_campaign/` fixture suite.
///
/// Writes the rigged avatars followed by the static meshes (including the
/// stronghold's ruined, tier 1, and tier 2 building stages) into
/// `<campaign_dir>/assets/models/` and returns the written paths in deterministic
/// order.
///
/// # Errors
///
/// Returns [`std::io::Error`] if directory creation or writing any `.glb` file fails.
///
/// # Examples
///
/// ```
/// use acrux_sdk::glb_builder::write_test_campaign_glbs;
///
/// let dir = std::env::temp_dir().join("acrux_doctest_glbs");
/// let written = write_test_campaign_glbs(&dir)?;
/// assert!(written.iter().all(|path| path.is_file()));
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn write_test_campaign_glbs(campaign_dir: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let models_dir = campaign_dir.join("assets").join("models");
    std::fs::create_dir_all(&models_dir)?;

    let mut written = Vec::with_capacity(TEST_RIGGED_MODELS.len() + TEST_STATIC_MODELS.len());

    for (name, color) in TEST_RIGGED_MODELS {
        let path = models_dir.join(format!("{name}.glb"));
        std::fs::write(&path, build_rigged_avatar_glb(name, color))?;
        written.push(path);
    }

    for spec in &TEST_STATIC_MODELS {
        let path = models_dir.join(format!("{}.glb", spec.name));
        let bytes = build_static_mesh_glb(
            spec.name,
            spec.half_extents,
            spec.color,
            spec.roughness,
            spec.metallic,
        );
        std::fs::write(&path, bytes)?;
        written.push(path);
    }

    Ok(written)
}
