// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Deterministic procedural 3D mesh and articulated actor rig generation.
//!
//! Geometry primitives and mesh containers live in [`builder`]; concrete
//! generators for trees, shrubs, boulders, buildings, and actors dispatch from
//! [`generate_procedural_object`].

pub mod actor;
pub mod actor_pose;
pub mod boulder;
pub mod builder;
pub mod building;
pub mod gear;
pub mod humanoid_template;
pub mod shrub;
pub mod tree;

pub use actor::{
    build_actor_rig, build_actor_rig_with_template, flatten_actor_rig, pose_actor_rig,
};
pub use actor_pose::{BonePoseDelta, evaluate_actor_pose};
pub use boulder::generate_boulder;
pub use builder::*;
pub use building::generate_building;
pub use gear::{
    compute_back_weapon_transform, compute_hand_gear_transform, compute_head_gear_fit,
    generate_gear, generate_gear_with_template, load_builtin_gear_template,
};
pub use humanoid_template::{
    BodyCoverageMask, HumanoidTemplateData, HumanoidTemplateError, TemplateBone, TemplateLodMesh,
    TemplateVertex, build_masked_biped_body_mesh, build_second_skin_gear_mesh,
    build_skinned_gear_mesh, build_static_ahmt_mesh, load_builtin_template,
    parse_humanoid_template, uses_second_skin_generator,
};
pub use shrub::generate_shrub;
pub use tree::generate_tree;

use acrux_domain::procedural::ProceduralModelSpec;

/// Generates a deterministic multi-surface [`ProcObjectMesh`] for `spec`,
/// variant index `variant_index`, and detail tier `lod`.
///
/// Dispatches trees, shrubs, boulders, buildings, and articulated actors to
/// [`generate_tree`], [`generate_shrub`], [`generate_boulder`],
/// [`generate_building`], and [`build_actor_rig`] + [`flatten_actor_rig`].
#[must_use]
pub fn generate_procedural_object(
    spec: &ProceduralModelSpec,
    variant_index: u8,
    lod: ProcLod,
) -> ProcObjectMesh {
    match spec {
        ProceduralModelSpec::Tree(tree_spec) => generate_tree(tree_spec, variant_index, lod),
        ProceduralModelSpec::Shrub(shrub_spec) => generate_shrub(shrub_spec, variant_index, lod),
        ProceduralModelSpec::Boulder(boulder_spec) => {
            generate_boulder(boulder_spec, variant_index, lod)
        }
        ProceduralModelSpec::Building(building_spec) => {
            generate_building(building_spec, variant_index, lod)
        }
        ProceduralModelSpec::Actor(actor_spec) => {
            flatten_actor_rig(&build_actor_rig(actor_spec, variant_index, lod))
        }
        ProceduralModelSpec::Gear(gear_spec) => generate_gear(gear_spec, variant_index, lod),
    }
}
