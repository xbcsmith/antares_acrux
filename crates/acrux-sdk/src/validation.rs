// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Campaign cross-reference, path-security, and GLTF 2.0 (`.glb`) asset validator.

use crate::database::ContentDatabase;
use crate::validation_areas::validate_single_area;
use crate::validation_navmesh::validate_area_navmesh;
use crate::validation_session::{validate_audio_manifest, validate_config, validate_party};
use acrux_domain::models::ColliderSpec;
use acrux_domain::path_security::validate_campaign_relative_path;
use acrux_domain::procedural::{BodyPlan, ProceduralModelSpec};
use acrux_terrain::parse_humanoid_template;
use std::collections::BTreeSet;

pub use crate::validation_error::{CampaignValidationError, Severity};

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

    /// Runs every validation: [`Self::validate_without_navmesh`] followed by
    /// [`Self::validate_navmesh`].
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
        let mut findings = self.validate_without_navmesh();
        findings.extend(self.validate_navmesh());
        findings
    }

    /// Runs the campaign, config, model `.glb`, party, audio, area, rules,
    /// script, and stronghold checks, skipping the slower NavMesh bake. None of what it skips is an error.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::{ContentDatabase, Validator};
    ///
    /// let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    /// let db = ContentDatabase::load_campaign(&dir)?;
    /// assert!(Validator::new(&db).validate_without_navmesh().is_empty());
    /// # Ok::<(), acrux_sdk::DatabaseError>(())
    /// ```
    #[must_use]
    pub fn validate_without_navmesh(&self) -> Vec<CampaignValidationError> {
        let mut findings = Vec::new();
        if self.db.starting_area().is_none() {
            findings.push(CampaignValidationError::MissingStartingArea {
                area_id: self.db.metadata.starting_area.clone(),
            });
        }
        findings.extend(self.validate_config());
        findings.extend(self.validate_models());
        findings.extend(self.validate_party());
        findings.extend(self.validate_audio());
        findings.extend(self.validate_areas());
        findings.extend(self.validate_rules());
        findings.extend(self.validate_scripts());
        findings.extend(self.validate_stronghold());
        findings
    }

    /// Validates the `camera`, `controls`, and `audio` sections of `config.ron`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::{ContentDatabase, Validator};
    ///
    /// let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    /// let mut db = ContentDatabase::load_campaign(&dir)?;
    /// assert!(Validator::new(&db).validate_config().is_empty());
    /// db.config.audio.master_volume = 2.0;
    /// assert_eq!(Validator::new(&db).validate_config().len(), 1);
    /// # Ok::<(), acrux_sdk::DatabaseError>(())
    /// ```
    #[must_use]
    pub fn validate_config(&self) -> Vec<CampaignValidationError> {
        let mut findings = validate_config(&self.db.config);
        findings.extend(crate::validation_session::validate_system_rules(self.db));
        findings
    }

    /// Validates `data/characters.ron`: roster, model references, equipment sockets,
    /// hit points, portrait colors, and locomotion clips.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::{ContentDatabase, Severity, Validator};
    ///
    /// let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    /// let mut db = ContentDatabase::load_campaign(&dir)?;
    /// db.party = None;
    /// let findings = Validator::new(&db).validate_party();
    /// assert_eq!(findings[0].severity(), Severity::Warning);
    /// # Ok::<(), acrux_sdk::DatabaseError>(())
    /// ```
    #[must_use]
    pub fn validate_party(&self) -> Vec<CampaignValidationError> {
        validate_party(self.db)
    }

    /// Validates the rules databases: cross-references between classes, races,
    /// items, spells, monsters, NPCs, quests, dialogues, party members, and area
    /// actors, plus the reach, range, and area-of-effect values of weapons,
    /// spells, and monster attacks.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::{ContentDatabase, Validator};
    ///
    /// let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    /// let db = ContentDatabase::load_campaign(&dir)?;
    /// assert!(Validator::new(&db).validate_rules().is_empty());
    /// # Ok::<(), acrux_sdk::DatabaseError>(())
    /// ```
    #[must_use]
    pub fn validate_rules(&self) -> Vec<CampaignValidationError> {
        crate::validation_rules::validate_rules(self.db)
    }

    /// Validates Rhai scripts: compile failures, hook bindings on areas, triggers,
    /// interactables, NPCs, monsters, and items (script exists and defines the hook
    /// function with two parameters), dialogue script conditions and actions, and
    /// scripts that nothing references (a warning).
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::{ContentDatabase, Validator};
    ///
    /// let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    /// let mut db = ContentDatabase::load_campaign(&dir)?;
    /// assert!(Validator::new(&db).validate_scripts().is_empty());
    /// let id = acrux_domain::types::ContentId::new("orphan")?;
    /// db.scripts.compile(id, "fn helper() { 1 }")?;
    /// assert_eq!(Validator::new(&db).validate_scripts().len(), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn validate_scripts(&self) -> Vec<CampaignValidationError> {
        crate::validation_scripts::validate_scripts(self.db)
    }

    /// Validates the stronghold definition: its hub area, building models,
    /// items, siege monsters, quest and building prerequisites, resource
    /// sources, and building pad overlap. A campaign without a stronghold has
    /// nothing to report.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::{ContentDatabase, Validator};
    ///
    /// let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    /// let db = ContentDatabase::load_campaign(&dir)?;
    /// assert!(Validator::new(&db).validate_stronghold().is_empty());
    /// # Ok::<(), acrux_sdk::DatabaseError>(())
    /// ```
    #[must_use]
    pub fn validate_stronghold(&self) -> Vec<CampaignValidationError> {
        crate::validation_stronghold::validate_stronghold(self.db)
    }

    /// Validates every `data/audio.ron` clip: path safety, existence, format, volume.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::{ContentDatabase, Validator};
    ///
    /// let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    /// let db = ContentDatabase::load_campaign(&dir)?;
    /// assert!(Validator::new(&db).validate_audio().is_empty());
    /// # Ok::<(), acrux_sdk::DatabaseError>(())
    /// ```
    #[must_use]
    pub fn validate_audio(&self) -> Vec<CampaignValidationError> {
        validate_audio_manifest(self.db)
    }

    fn validate_ahmt_file(
        &self,
        model_id: &acrux_domain::types::ContentId,
        rel_path: &str,
        findings: &mut Vec<CampaignValidationError>,
    ) {
        let resolved = match validate_campaign_relative_path(&self.db.campaign_root, rel_path) {
            Ok(p) => p,
            Err(err) => {
                findings.push(CampaignValidationError::UnsafeModelPath {
                    model_id: model_id.clone(),
                    path: rel_path.to_string(),
                    reason: err.to_string(),
                });
                return;
            }
        };
        if !resolved.is_file() {
            findings.push(CampaignValidationError::MissingAhmtFile {
                model_id: model_id.clone(),
                path: rel_path.to_string(),
            });
            return;
        }
        match std::fs::read(&resolved) {
            Ok(bytes) => {
                if let Err(err) = parse_humanoid_template(&bytes) {
                    findings.push(CampaignValidationError::InvalidAhmtFile {
                        model_id: model_id.clone(),
                        path: rel_path.to_string(),
                        reason: err.to_string(),
                    });
                }
            }
            Err(err) => {
                findings.push(CampaignValidationError::InvalidAhmtFile {
                    model_id: model_id.clone(),
                    path: rel_path.to_string(),
                    reason: err.to_string(),
                });
            }
        }
    }

    /// Validates all entries in `models.ron`, verifying procedural specifications,
    /// campaign `.ahmt` templates, rig bindings, socket bones, collider recommendations,
    /// and (when `glb_path` is non-empty) `.glb` path safety, file existence, GLTF 2.0
    /// parsing, scene index bounds, socket bone nodes, and animation clips.
    #[must_use]
    pub fn validate_models(&self) -> Vec<CampaignValidationError> {
        let mut findings = Vec::new();
        for (model_id, def) in self.db.models.iter() {
            let has_glb = !def.glb_path.trim().is_empty();
            let has_ahmt = !def.ahmt_path.trim().is_empty();

            if has_ahmt {
                self.validate_ahmt_file(model_id, def.ahmt_path.trim(), &mut findings);
            }

            if let Some(ProceduralModelSpec::Actor(ref actor)) = def.procedural
                && let BodyPlan::Biped(ref biped) = actor.body_plan
                && let Some(ref tmpl_path) = biped.template_path
                && !tmpl_path.trim().is_empty()
            {
                self.validate_ahmt_file(model_id, tmpl_path.trim(), &mut findings);
            }

            if let Some(ProceduralModelSpec::Gear(ref gear)) = def.procedural
                && let Some(ref tmpl_path) = gear.template_path
                && !tmpl_path.trim().is_empty()
            {
                self.validate_ahmt_file(model_id, tmpl_path.trim(), &mut findings);
            }

            if !has_glb {
                if has_ahmt && def.procedural.is_none() {
                    continue;
                }
                let Some(ref spec) = def.procedural else {
                    findings.push(CampaignValidationError::InvalidProceduralModel {
                        model_id: model_id.clone(),
                        reason: "model must specify glb_path, ahmt_path, or procedural spec"
                            .to_string(),
                    });
                    continue;
                };

                if let Err(reason) = spec.validate() {
                    findings.push(CampaignValidationError::InvalidProceduralModel {
                        model_id: model_id.clone(),
                        reason,
                    });
                }

                let is_actor = matches!(spec, ProceduralModelSpec::Actor(_));
                if !def.animations.all_entries().is_empty()
                    || (!is_actor && !def.sockets.all_entries().is_empty())
                {
                    findings.push(CampaignValidationError::ProceduralModelHasRigBindings {
                        model_id: model_id.clone(),
                    });
                }

                if is_actor {
                    let expected_bones: BTreeSet<String> =
                        spec.expected_bone_names().into_iter().collect();
                    for (socket, bone_name) in def.sockets.all_entries() {
                        if !expected_bones.contains(bone_name) {
                            findings.push(CampaignValidationError::MissingProceduralSocketBone {
                                model_id: model_id.clone(),
                                socket: socket.to_string(),
                                bone_name: bone_name.to_string(),
                            });
                        }
                    }
                }

                if def.collider == ColliderSpec::None {
                    let rec = spec.recommended_collider();
                    if rec != ColliderSpec::None {
                        findings.push(CampaignValidationError::MissingProceduralCollider {
                            model_id: model_id.clone(),
                            recommended: rec,
                        });
                    }
                } else if let Some(reason) = spec.validate_collider(&def.collider) {
                    findings.push(CampaignValidationError::ProceduralColliderMismatch {
                        model_id: model_id.clone(),
                        reason,
                        recommended: spec.recommended_collider(),
                    });
                }
                continue;
            }

            if let Some(ref spec) = def.procedural
                && let Err(reason) = spec.validate()
            {
                findings.push(CampaignValidationError::InvalidProceduralModel {
                    model_id: model_id.clone(),
                    reason,
                });
            }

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
    /// model cross-references across scatter tables, WFC kits, structures, actors, and
    /// interactables, unique actor/interactable IDs, and music/ambience references.
    #[must_use]
    pub fn validate_areas(&self) -> Vec<CampaignValidationError> {
        let mut findings = Vec::new();
        for (area_id, area) in &self.db.areas {
            validate_single_area(self.db, area_id, area, &mut findings);
        }
        findings
    }

    /// Bakes each area's NavMesh headlessly and warns when patrol or schedule
    /// waypoints, wander homes, or quest objectives (waypoints tagged
    /// `quest_objective` or `quest_marker`) are off it or unreachable.
    ///
    /// Unlocked doors count as passable and locked doors as solid.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use acrux_sdk::{ContentDatabase, Validator};
    ///
    /// let db = ContentDatabase::load_campaign(std::path::Path::new("data/test_campaign"))?;
    /// assert!(Validator::new(&db).validate_navmesh().is_empty());
    /// # Ok::<(), acrux_sdk::DatabaseError>(())
    /// ```
    #[must_use]
    pub fn validate_navmesh(&self) -> Vec<CampaignValidationError> {
        let mut findings = Vec::new();
        for (area_id, area) in &self.db.areas {
            validate_area_navmesh(self.db, area_id, area, &mut findings);
        }
        findings
    }

    /// Returns `true` if any finding in `findings` has [`Severity::Error`].
    #[must_use]
    pub fn has_errors(findings: &[CampaignValidationError]) -> bool {
        findings.iter().any(|f| f.severity() == Severity::Error)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use acrux_domain::dialogue::DialogueAction;
    use acrux_domain::journal::JournalCategory;
    use acrux_domain::types::ContentId;

    #[test]
    fn test_validate_automap_config_and_journal_dialogue_actions() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
        let mut db = ContentDatabase::load_campaign(&dir).expect("load test_campaign");
        assert!(Validator::new(&db).validate_without_navmesh().is_empty());

        db.config.automap.outdoor_reveal_radius_m = 0.0;
        let cfg_findings = Validator::new(&db).validate_config();
        assert_eq!(cfg_findings.len(), 1);
        db.config.automap.outdoor_reveal_radius_m = 24.0;

        let tree_id = ContentId::new("elder_greeting").expect("id");
        let mut trees = db.rules.dialogues.iter().cloned().collect::<Vec<_>>();
        let tree = trees
            .iter_mut()
            .find(|t| t.id == tree_id)
            .expect("elder_greeting");
        let node = tree.nodes.get_mut(&1).expect("root node");
        node.actions.push(DialogueAction::AddJournalEntry {
            id: "   ".to_string(),
            category: JournalCategory::Lore,
            title: String::new(),
            body: "Body".to_string(),
        });
        node.actions.push(DialogueAction::RevealAreaMap {
            area_id: ContentId::new("no_such_area").expect("id"),
            center: [0.0, 0.0],
            floor_level: 0,
            radius_m: -5.0,
        });
        let ron_text = ron::to_string(&trees).expect("serialize dialogues");
        db.rules.dialogues =
            acrux_domain::dialogue::DialogueDatabase::from_ron_str(&ron_text).expect("parse");

        let rules_findings = Validator::new(&db).validate_rules();
        assert!(rules_findings.len() >= 4, "got {rules_findings:?}");
    }
}
