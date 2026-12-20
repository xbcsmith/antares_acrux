// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Tests for the pure-Rust GLTF 2.0 `.glb` builder in `acrux-sdk`.

use acrux_domain::models::AnimationAction;
use acrux_sdk::glb_builder::{
    build_rigged_avatar_glb, build_static_mesh_glb, write_test_campaign_glbs,
};
use std::collections::BTreeSet;
use tempfile::TempDir;

#[test]
fn test_build_static_mesh_glb_parses_with_expected_geometry() {
    let bytes = build_static_mesh_glb("crate", [0.5, 1.25, 0.75], [0.5, 0.4, 0.3, 1.0], 0.8, 0.1);
    let Ok(doc) = gltf::Gltf::from_slice(&bytes) else {
        panic!("generated static mesh .glb failed to parse");
    };

    assert_eq!(doc.scenes().count(), 1);
    assert_eq!(doc.nodes().count(), 1);
    assert_eq!(doc.materials().count(), 1);
    assert_eq!(doc.meshes().count(), 1);

    let Some(mesh) = doc.meshes().next() else {
        panic!("expected one mesh");
    };
    let Some(prim) = mesh.primitives().next() else {
        panic!("expected one primitive");
    };

    let Some(pos_acc) = prim.get(&gltf::Semantic::Positions) else {
        panic!("missing POSITION attribute");
    };
    assert_eq!(pos_acc.count(), 24);
    assert!(prim.get(&gltf::Semantic::Normals).is_some());
    assert!(prim.get(&gltf::Semantic::TexCoords(0)).is_some());

    let Some(idx_acc) = prim.indices() else {
        panic!("missing indices accessor");
    };
    assert_eq!(idx_acc.count(), 36);

    assert_eq!(pos_acc.min(), Some(serde_json::json!([-0.5, 0.0, -0.75])));
    assert_eq!(pos_acc.max(), Some(serde_json::json!([0.5, 2.5, 0.75])));
}

#[test]
fn test_build_rigged_avatar_glb_has_skeleton_sockets_and_all_animations() {
    let bytes = build_rigged_avatar_glb("hero_knight", [0.25, 0.35, 0.55, 1.0]);
    let Ok(doc) = gltf::Gltf::from_slice(&bytes) else {
        panic!("generated rigged avatar .glb failed to parse");
    };

    assert_eq!(doc.scenes().count(), 1);
    assert_eq!(doc.skins().count(), 1);

    let Some(skin) = doc.skins().next() else {
        panic!("expected skin");
    };
    assert_eq!(skin.joints().count(), 7);
    assert!(skin.inverse_bind_matrices().is_some());

    let node_names: BTreeSet<&str> = doc.nodes().filter_map(|n| n.name()).collect();
    for expected in ["root", "hips", "chest", "head", "back", "hand_r", "hand_l"] {
        assert!(
            node_names.contains(expected),
            "missing required skeleton node '{expected}'"
        );
    }

    let anim_names: BTreeSet<&str> = doc.animations().filter_map(|a| a.name()).collect();
    for action in AnimationAction::all() {
        let clip = action.as_str();
        assert!(
            anim_names.contains(clip),
            "missing required animation clip '{clip}'"
        );
    }

    let Some(mesh) = doc.meshes().next() else {
        panic!("expected avatar mesh");
    };
    let Some(prim) = mesh.primitives().next() else {
        panic!("expected avatar primitive");
    };
    assert!(prim.get(&gltf::Semantic::Joints(0)).is_some());
    assert!(prim.get(&gltf::Semantic::Weights(0)).is_some());
}

#[test]
fn test_write_test_campaign_glbs_writes_11_valid_files() {
    let Ok(tmp) = TempDir::new() else {
        panic!("failed to create temp dir");
    };

    let Ok(paths) = write_test_campaign_glbs(tmp.path()) else {
        panic!("write_test_campaign_glbs failed");
    };
    assert_eq!(paths.len(), 11);
    let rigged = paths
        .iter()
        .filter(|path| gltf::Gltf::open(path).is_ok_and(|doc| doc.skins().count() == 1))
        .count();
    assert_eq!(rigged, 1, "only hero_knight retains a rigged .glb override");

    for path in paths {
        assert!(path.is_file(), "expected file at {}", path.display());
        let parsed = gltf::Gltf::open(&path);
        assert!(
            parsed.is_ok(),
            "failed to parse {}: {:?}",
            path.display(),
            parsed.err()
        );
    }
}
