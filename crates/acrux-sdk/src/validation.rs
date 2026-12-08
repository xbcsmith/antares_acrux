// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Campaign cross-reference, path-security, and GLTF 2.0 (`.glb`) asset validator.

use crate::database::ContentDatabase;
use crate::validation_areas::validate_single_area;
use acrux_domain::models::AnimationAction;
use acrux_domain::path_security::validate_campaign_relative_path;
use acrux_domain::types::ContentId;
use std::collections::BTreeSet;
use std::fmt;
use thiserror::Error;

/// Diagnostic severity level for campaign validation findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Informational diagnostic that does not block campaign loading.
    Info,
    /// Non-fatal issue that authors should review.
    Warning,
    /// Fatal structural, security, or asset integrity error.
    Error,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Info => f.write_str("INFO"),
            Self::Warning => f.write_str("WARN"),
            Self::Error => f.write_str("ERROR"),
        }
    }
}

/// Structured campaign validation error emitted by [`Validator`].
#[derive(Error, Debug, Clone, PartialEq)]
pub enum CampaignValidationError {
    /// The `starting_area` declared in `campaign.ron` was not found in `data/areas/`.
    #[error("Starting area '{area_id}' does not exist in data/areas/")]
    MissingStartingArea {
        /// Missing starting area identifier.
        area_id: ContentId,
    },
    /// A model's `glb_path` failed campaign-relative path security checks.
    #[error("Model '{model_id}' has unsafe glb_path '{path}': {reason}")]
    UnsafeModelPath {
        /// Model identifier.
        model_id: ContentId,
        /// Offending path string.
        path: String,
        /// Path security failure reason.
        reason: String,
    },
    /// A model's `.glb` file does not exist on disk inside the campaign root.
    #[error("Model '{model_id}' references missing .glb file '{path}'")]
    MissingGlbFile {
        /// Model identifier.
        model_id: ContentId,
        /// Missing campaign-relative path.
        path: String,
    },
    /// A `.glb` file failed GLTF 2.0 parsing or semantic validation.
    #[error("Model '{model_id}' has invalid .glb file '{path}': {reason}")]
    InvalidGlbFile {
        /// Model identifier.
        model_id: ContentId,
        /// Campaign-relative path to the invalid `.glb`.
        path: String,
        /// Parser error details.
        reason: String,
    },
    /// A model requested a `scene_index` outside the scenes present in its `.glb`.
    #[error(
        "Model '{model_id}' requests scene_index {scene_index}, but .glb has {available_scenes} scene(s)"
    )]
    InvalidGlbSceneIndex {
        /// Model identifier.
        model_id: ContentId,
        /// Requested scene index.
        scene_index: usize,
        /// Total scenes available in the `.glb`.
        available_scenes: usize,
    },
    /// A declared equipment socket bone node was not found in the `.glb` node list.
    #[error("Model '{model_id}' socket '{socket}' references missing GLTF node '{bone_name}'")]
    MissingGlbSocketBone {
        /// Model identifier.
        model_id: ContentId,
        /// Logical socket key (e.g. `hand_r`).
        socket: String,
        /// Expected GLTF node name.
        bone_name: String,
    },
    /// A declared skeletal animation clip was not found in the `.glb` animations list.
    #[error(
        "Model '{model_id}' action '{action:?}' references missing GLTF animation '{clip_name}'"
    )]
    MissingGlbAnimationClip {
        /// Model identifier.
        model_id: ContentId,
        /// Logical gameplay animation action.
        action: AnimationAction,
        /// Expected GLTF animation clip name.
        clip_name: String,
    },
    /// An area referenced a `model_id` that is not registered in `models.ron`.
    #[error("Area '{area_id}' ({context}) references unknown model_id '{model_id}'")]
    UnknownModelReference {
        /// Area identifier.
        area_id: ContentId,
        /// Location within the area definition.
        context: String,
        /// Unknown model identifier.
        model_id: ContentId,
    },
    /// An area contains invalid numeric or structural generator parameters.
    #[error("Area '{area_id}' has invalid parameter: {reason}")]
    InvalidAreaParameter {
        /// Area identifier.
        area_id: ContentId,
        /// Validation failure explanation.
        reason: String,
    },
    /// A WFC pinned room cell is out of grid bounds, uses an unknown piece, or invalid rotation.
    #[error("Area '{area_id}' WFC pinned room '{room}' is invalid: {reason}")]
    InvalidWfcPinnedCell {
        /// Area identifier.
        area_id: ContentId,
        /// Authored pinned room name.
        room: String,
        /// Validation failure explanation.
        reason: String,
    },
    /// An outdoor biome splat layer texture path failed campaign-relative security checks.
    #[error("Area '{area_id}' biome layer '{layer_id}' has unsafe texture path '{path}': {reason}")]
    UnsafeAreaTexturePath {
        /// Area identifier.
        area_id: ContentId,
        /// Biome splat layer identifier.
        layer_id: ContentId,
        /// Offending texture path.
        path: String,
        /// Path security failure reason.
        reason: String,
    },
}

impl CampaignValidationError {
    /// Returns the [`Severity`] associated with this validation finding.
    #[must_use]
    pub const fn severity(&self) -> Severity {
        match self {
            Self::MissingStartingArea { .. }
            | Self::UnsafeModelPath { .. }
            | Self::MissingGlbFile { .. }
            | Self::InvalidGlbFile { .. }
            | Self::InvalidGlbSceneIndex { .. }
            | Self::MissingGlbSocketBone { .. }
            | Self::MissingGlbAnimationClip { .. }
            | Self::UnknownModelReference { .. }
            | Self::InvalidAreaParameter { .. }
            | Self::InvalidWfcPinnedCell { .. }
            | Self::UnsafeAreaTexturePath { .. } => Severity::Error,
        }
    }
}

/// Validates a loaded [`ContentDatabase`] for asset integrity and cross-references.
pub struct Validator<'a> {
    db: &'a ContentDatabase,
}

impl<'a> Validator<'a> {
    /// Creates a new [`Validator`] bound to `db`.
    #[must_use]
    pub const fn new(db: &'a ContentDatabase) -> Self {
        Self { db }
    }

    /// Runs all campaign, model `.glb`, and area cross-reference validations.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use std::path::Path;
    /// use acrux_sdk::{ContentDatabase, Validator};
    ///
    /// fn main() -> Result<(), Box<dyn std::error::Error>> {
    ///     let db = ContentDatabase::load_campaign(Path::new("data/test_campaign"))?;
    ///     let findings = Validator::new(&db).validate_all();
    ///     assert!(!Validator::has_errors(&findings));
    ///     Ok(())
    /// }
    /// ```
    #[must_use]
    pub fn validate_all(&self) -> Vec<CampaignValidationError> {
        let mut findings = Vec::new();
        if self.db.starting_area().is_none() {
            findings.push(CampaignValidationError::MissingStartingArea {
                area_id: self.db.metadata.starting_area.clone(),
            });
        }
        findings.extend(self.validate_models());
        findings.extend(self.validate_areas());
        findings
    }

    /// Validates all entries in `models.ron`, verifying path safety, file existence,
    /// GLTF 2.0 parsing, scene index bounds, socket bone nodes, and animation clips.
    #[must_use]
    pub fn validate_models(&self) -> Vec<CampaignValidationError> {
        let mut findings = Vec::new();
        for (model_id, def) in self.db.models.iter() {
            let resolved =
                match validate_campaign_relative_path(&self.db.campaign_root, &def.glb_path) {
                    Ok(p) => p,
                    Err(err) => {
                        findings.push(CampaignValidationError::UnsafeModelPath {
                            model_id: model_id.clone(),
                            path: def.glb_path.clone(),
                            reason: err.to_string(),
                        });
                        continue;
                    }
                };

            if !resolved.is_file() {
                findings.push(CampaignValidationError::MissingGlbFile {
                    model_id: model_id.clone(),
                    path: def.glb_path.clone(),
                });
                continue;
            }

            let gltf_doc = match gltf::Gltf::open(&resolved) {
                Ok(doc) => doc,
                Err(err) => {
                    findings.push(CampaignValidationError::InvalidGlbFile {
                        model_id: model_id.clone(),
                        path: def.glb_path.clone(),
                        reason: err.to_string(),
                    });
                    continue;
                }
            };

            let available_scenes = gltf_doc.scenes().count();
            if def.scene_index >= available_scenes {
                findings.push(CampaignValidationError::InvalidGlbSceneIndex {
                    model_id: model_id.clone(),
                    scene_index: def.scene_index,
                    available_scenes,
                });
            }

            let node_names: BTreeSet<&str> =
                gltf_doc.nodes().filter_map(|node| node.name()).collect();
            for (socket, bone_name) in def.sockets.all_entries() {
                if !node_names.contains(bone_name) {
                    findings.push(CampaignValidationError::MissingGlbSocketBone {
                        model_id: model_id.clone(),
                        socket: socket.to_string(),
                        bone_name: bone_name.to_string(),
                    });
                }
            }

            let anim_names: BTreeSet<&str> = gltf_doc
                .animations()
                .filter_map(|anim| anim.name())
                .collect();
            for (action, clip_name) in def.animations.all_entries() {
                if !anim_names.contains(clip_name) {
                    findings.push(CampaignValidationError::MissingGlbAnimationClip {
                        model_id: model_id.clone(),
                        action,
                        clip_name: clip_name.to_string(),
                    });
                }
            }
        }
        findings
    }

    /// Validates every loaded area's parameters, texture path security, WFC pinned cells,
    /// and model cross-references across scatter tables, WFC kits, structures, and actors.
    #[must_use]
    pub fn validate_areas(&self) -> Vec<CampaignValidationError> {
        let mut findings = Vec::new();
        for (area_id, area) in &self.db.areas {
            validate_single_area(self.db, area_id, area, &mut findings);
        }
        findings
    }

    /// Returns `true` if any finding in `findings` has [`Severity::Error`].
    #[must_use]
    pub fn has_errors(findings: &[CampaignValidationError]) -> bool {
        findings.iter().any(|f| f.severity() == Severity::Error)
    }
}
