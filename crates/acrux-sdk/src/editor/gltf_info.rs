// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Offline `.glb` inspection: skeleton bones, animation clips, and preview
//! geometry for the model tab and the 3D viewports.

use super::EditorError;
use super::preview::PreviewMesh;
use gltf::Gltf;
use serde_json::Value;
use std::path::Path;

/// Largest `.glb` the inspector reads.
const MAX_GLB_BYTES: u64 = 256 * 1024 * 1024;

/// Logical equipment sockets of a model, in form order.
pub const SOCKETS: [&str; 5] = ["hand_r", "hand_l", "head", "back", "chest"];

/// Logical animation clips of a model, in form order.
pub const ACTIONS: [&str; 10] = [
    "idle",
    "walk",
    "run",
    "interact",
    "combat_idle",
    "attack_melee",
    "attack_ranged",
    "cast",
    "hit",
    "die",
];

/// One embedded animation.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipInfo {
    /// Clip name.
    pub name: String,
    /// Length in seconds.
    pub duration_secs: f32,
}

/// What a `.glb` file contains.
#[derive(Debug, Clone, Default)]
pub struct GlbInfo {
    /// Named nodes, sorted.
    pub nodes: Vec<String>,
    /// Skin joint names, in skeleton order.
    pub bones: Vec<String>,
    /// Embedded animations.
    pub clips: Vec<ClipInfo>,
    /// Triangles in the rest pose, in model space.
    pub mesh: PreviewMesh,
}

type Matrix = [[f32; 4]; 4];

const IDENTITY: Matrix = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// Column-major product `a * b`.
fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|column| {
        std::array::from_fn(|row| (0..4).map(|k| a[k][row] * b[column][k]).sum())
    })
}

fn transform(m: &Matrix, [x, y, z]: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|row| m[0][row] * x + m[1][row] * y + m[2][row] * z + m[3][row])
}

fn add_node(node: &gltf::Node<'_>, parent: &Matrix, blob: Option<&[u8]>, mesh: &mut PreviewMesh) {
    let local = multiply(parent, &node.transform().matrix());
    if let Some(source) = node.mesh() {
        // Skinned vertices are already in model space in the bind pose.
        let place = if node.skin().is_some() {
            IDENTITY
        } else {
            local
        };
        for primitive in source.primitives() {
            if primitive.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = primitive.reader(|buffer| match buffer.source() {
                gltf::buffer::Source::Bin => blob,
                gltf::buffer::Source::Uri(_) => None,
            });
            let Some(positions) = reader.read_positions() else {
                continue;
            };
            let [r, g, b, _] = primitive
                .material()
                .pbr_metallic_roughness()
                .base_color_factor();
            let first = mesh.positions.len() as u32;
            let before = mesh.positions.len();
            mesh.positions
                .extend(positions.map(|p| transform(&place, p)));
            let count = (mesh.positions.len() - before) as u32;
            mesh.colors.extend((0..count).map(|_| [r, g, b]));
            let indices: Vec<u32> = reader
                .read_indices()
                .map_or_else(|| (0..count).collect(), |i| i.into_u32().collect());
            mesh.triangles.extend(
                indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .filter(|t| t.iter().all(|&i| i < count))
                    .map(|t| [first + t[0], first + t[1], first + t[2]]),
            );
        }
    }
    for child in node.children() {
        add_node(&child, &local, blob, mesh);
    }
}

/// Inspects `.glb` bytes. External buffers are not followed.
///
/// # Errors
///
/// Returns the glTF parser's message.
///
/// # Examples
///
/// ```
/// use acrux_sdk::build_rigged_avatar_glb;
/// use acrux_sdk::editor::gltf_info::inspect_bytes;
///
/// let info = inspect_bytes(&build_rigged_avatar_glb("hero", [1.0, 0.0, 0.0, 1.0]))?;
/// assert!(info.bones.iter().any(|b| b == "hand_r"));
/// assert!(info.clips.iter().any(|c| c.name == "walk"));
/// # Ok::<(), String>(())
/// ```
pub fn inspect_bytes(bytes: &[u8]) -> Result<GlbInfo, String> {
    let gltf = Gltf::from_slice(bytes).map_err(|e| e.to_string())?;
    let blob = gltf.blob.as_deref();
    let mut info = GlbInfo {
        nodes: gltf
            .nodes()
            .filter_map(|n| n.name().map(str::to_owned))
            .collect(),
        bones: gltf
            .skins()
            .flat_map(|skin| skin.joints())
            .filter_map(|n| n.name().map(str::to_owned))
            .collect(),
        ..GlbInfo::default()
    };
    info.nodes.sort();
    info.nodes.dedup();
    let mut seen = std::collections::BTreeSet::new();
    info.bones.retain(|b| seen.insert(b.clone()));
    for (index, animation) in gltf.animations().enumerate() {
        let duration_secs = animation
            .channels()
            .filter_map(|c| c.sampler().input().max())
            .filter_map(|max| max.get(0).and_then(Value::as_f64))
            .fold(0.0_f64, f64::max) as f32;
        info.clips.push(ClipInfo {
            name: animation
                .name()
                .map_or_else(|| format!("Animation{index}"), str::to_owned),
            duration_secs,
        });
    }
    if let Some(scene) = gltf.default_scene().or_else(|| gltf.scenes().next()) {
        for node in scene.nodes() {
            add_node(&node, &IDENTITY, blob, &mut info.mesh);
        }
    }
    Ok(info)
}

/// Inspects a `.glb` file.
///
/// # Errors
///
/// Returns [`EditorError`] if the file is unreadable, oversized, or not glTF.
pub fn inspect(path: &Path) -> Result<GlbInfo, EditorError> {
    let io = |source| EditorError::Io {
        path: path.display().to_string(),
        source,
    };
    let parse = |message| EditorError::Parse {
        file: path.display().to_string(),
        message,
    };
    if std::fs::metadata(path).map_err(io)?.len() > MAX_GLB_BYTES {
        return Err(parse("file is too large to inspect".to_string()));
    }
    inspect_bytes(&std::fs::read(path).map_err(io)?).map_err(parse)
}

/// Words of a bone or clip name: `mixamorig:RightHand` is `right`, `hand`.
fn words(name: &str) -> Vec<String> {
    let name = name.rsplit([':', '|']).next().unwrap_or(name);
    let mut words = vec![String::new()];
    let mut was_lower = false;
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() || (c.is_ascii_uppercase() && was_lower) {
            words.push(String::new());
        }
        if c.is_ascii_alphanumeric()
            && let Some(word) = words.last_mut()
        {
            word.push(c.to_ascii_lowercase());
        }
        was_lower = c.is_ascii_lowercase();
    }
    words.retain(|w| !w.is_empty());
    words
}

fn socket_matches(socket: &str, bone: &[String]) -> bool {
    let has = |wanted: &[&str]| bone.iter().any(|w| wanted.contains(&w.as_str()));
    match socket {
        "hand_r" => has(&["hand"]) && has(&["r", "right"]),
        "hand_l" => has(&["hand"]) && has(&["l", "left"]),
        "back" => has(&["back", "spine"]),
        "chest" => has(&["chest", "torso"]),
        other => has(&[other]),
    }
}

/// The best bone for each socket: an exact name, else the shortest name whose
/// words match.
///
/// # Examples
///
/// ```
/// use acrux_sdk::editor::gltf_info::suggest_sockets;
///
/// let bones = ["mixamorig:RightHand".to_string()];
/// assert_eq!(suggest_sockets(&bones), [("hand_r", "mixamorig:RightHand".to_string())]);
/// ```
#[must_use]
pub fn suggest_sockets(bones: &[String]) -> Vec<(&'static str, String)> {
    SOCKETS
        .iter()
        .filter_map(|&socket| {
            bones
                .iter()
                .find(|b| b.as_str() == socket)
                .or_else(|| {
                    bones
                        .iter()
                        .filter(|b| socket_matches(socket, &words(b)))
                        .min_by_key(|b| b.len())
                })
                .map(|bone| (socket, bone.clone()))
        })
        .collect()
}

/// The best clip for each action: an exact name, else the shortest name
/// containing every word of the action.
#[must_use]
pub fn suggest_clips(clips: &[ClipInfo]) -> Vec<(&'static str, String)> {
    ACTIONS
        .iter()
        .filter_map(|&action| {
            let wanted: Vec<&str> = action.split('_').collect();
            clips
                .iter()
                .find(|c| words(&c.name).join("_") == action)
                .or_else(|| {
                    clips
                        .iter()
                        .filter(|c| {
                            let have = words(&c.name);
                            wanted.iter().all(|w| have.iter().any(|h| h == w))
                        })
                        .min_by_key(|c| c.name.len())
                })
                .map(|clip| (action, clip.name.clone()))
        })
        .collect()
}

/// Writes every suggestion into a model record's `sockets` and `animations`.
pub fn apply_suggestions(model: &mut Value, info: &GlbInfo) {
    let bones = if info.bones.is_empty() {
        &info.nodes
    } else {
        &info.bones
    };
    for (socket, bone) in suggest_sockets(bones) {
        model["sockets"][socket] = Value::from(bone);
    }
    for (action, clip) in suggest_clips(&info.clips) {
        model["animations"][action] = Value::from(clip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_inspect_fixture_hero_extracts_bones_clips_and_suggests_mapping()
    -> Result<(), Box<dyn std::error::Error>> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/test_campaign/assets/models/hero_knight.glb");
        let info = inspect(&path)?;
        assert_eq!((info.bones.len(), info.clips.len()), (7, 10));
        assert!(info.bones.iter().any(|b| b == "hand_r"));
        assert!(info.clips.iter().all(|c| c.duration_secs > 0.0));

        let mut record = json!({"sockets": {}, "animations": {}});
        apply_suggestions(&mut record, &info);
        assert_eq!(record["sockets"]["hand_r"], "hand_r");
        assert_eq!(record["animations"]["walk"], "walk");

        assert!(inspect_bytes(b"not a glb").is_err());
        Ok(())
    }
}
