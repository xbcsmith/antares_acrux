// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! GLTF 2.0 (`.glb`) model manifest database (`models.ron`).
//!
//! Maps authored [`ContentId`] slugs to `.glb` scene paths, normalization
//! transforms, collider specifications, skeleton bone sockets, and named
//! skeletal animation clip mappings.

use crate::procedural::ProceduralModelSpec;
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

/// Logical skeletal animation actions driven by gameplay and avatars.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum AnimationAction {
    /// Standing idle animation.
    #[default]
    Idle,
    /// Normal walking locomotion.
    Walk,
    /// Fast running locomotion.
    Run,
    /// Interacting with a lever, chest, or NPC.
    Interact,
    /// Combat ready stance.
    CombatIdle,
    /// Melee weapon swing.
    AttackMelee,
    /// Ranged bow/crossbow shot.
    AttackRanged,
    /// Spellcasting gesture.
    Cast,
    /// Taking damage flinch.
    Hit,
    /// Defeat / death animation.
    Die,
}

impl AnimationAction {
    /// Returns the canonical lowercase name for this animation action.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Walk => "walk",
            Self::Run => "run",
            Self::Interact => "interact",
            Self::CombatIdle => "combat_idle",
            Self::AttackMelee => "attack_melee",
            Self::AttackRanged => "attack_ranged",
            Self::Cast => "cast",
            Self::Hit => "hit",
            Self::Die => "die",
        }
    }

    /// Returns all standard animation actions in canonical order.
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::Idle,
            Self::Walk,
            Self::Run,
            Self::Interact,
            Self::CombatIdle,
            Self::AttackMelee,
            Self::AttackRanged,
            Self::Cast,
            Self::Hit,
            Self::Die,
        ]
    }
}

/// Standard skeleton attachment sockets for equipment models.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EquipmentSocket {
    /// Right hand weapon/tool socket (`hand_r`).
    HandR,
    /// Left hand shield/off-hand socket (`hand_l`).
    HandL,
    /// Head/helmet socket (`head`).
    Head,
    /// Back/cloak/sheathed weapon socket (`back`).
    Back,
    /// Chest/cuirass socket (`chest`).
    Chest,
    /// Custom authored socket key.
    Custom(String),
}

impl EquipmentSocket {
    /// Parses a socket identifier string into an [`EquipmentSocket`].
    #[must_use]
    pub fn from_key(key: &str) -> Self {
        match key {
            "hand_r" => Self::HandR,
            "hand_l" => Self::HandL,
            "head" => Self::Head,
            "back" => Self::Back,
            "chest" => Self::Chest,
            other => Self::Custom(other.to_string()),
        }
    }

    /// Returns the logical socket key name.
    #[must_use]
    pub fn key(&self) -> &str {
        match self {
            Self::HandR => "hand_r",
            Self::HandL => "hand_l",
            Self::Head => "head",
            Self::Back => "back",
            Self::Chest => "chest",
            Self::Custom(name) => name.as_str(),
        }
    }
}

/// Physics collider specification for a `.glb` model asset (in meters).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum ColliderSpec {
    /// No physics collider (purely decorative).
    #[default]
    None,
    /// Upright capsule collider suited for characters and monsters.
    Capsule {
        /// Horizontal radius in meters.
        radius: f32,
        /// Cylinder shaft height in meters (excluding hemispheres).
        height: f32,
    },
    /// Axis-aligned cuboid specified by half-extents `(hx, hy, hz)` in meters.
    Cuboid {
        /// Half-extents along X, Y, Z in meters.
        half_extents: [f32; 3],
    },
    /// Upright cylinder collider (e.g., tree trunks, pillars).
    Cylinder {
        /// Radius in meters.
        radius: f32,
        /// Full height in meters.
        height: f32,
    },
    /// Spherical collider (e.g., boulders).
    Sphere {
        /// Sphere radius in meters.
        radius: f32,
    },
    /// Exact triangle mesh collider generated from the `.glb` geometry.
    Trimesh,
}

impl ColliderSpec {
    /// Checks that all numeric dimensions are finite and strictly positive.
    #[must_use]
    pub fn has_valid_dimensions(&self) -> bool {
        match *self {
            Self::None | Self::Trimesh => true,
            Self::Capsule { radius, height } | Self::Cylinder { radius, height } => {
                radius.is_finite() && radius > 0.0 && height.is_finite() && height > 0.0
            }
            Self::Cuboid { half_extents } => half_extents.iter().all(|v| v.is_finite() && *v > 0.0),
            Self::Sphere { radius } => radius.is_finite() && radius > 0.0,
        }
    }
}

/// Mapping from logical equipment sockets to GLTF skeleton bone node names.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ModelSockets {
    /// Right hand bone node name.
    #[serde(default)]
    pub hand_r: Option<String>,
    /// Left hand bone node name.
    #[serde(default)]
    pub hand_l: Option<String>,
    /// Head bone node name.
    #[serde(default)]
    pub head: Option<String>,
    /// Back bone node name.
    #[serde(default)]
    pub back: Option<String>,
    /// Chest bone node name.
    #[serde(default)]
    pub chest: Option<String>,
    /// Additional custom socket key -> bone node name mappings.
    #[serde(default)]
    pub extra: BTreeMap<String, String>,
}

impl ModelSockets {
    /// Resolves the GLTF bone node name for the given socket.
    #[must_use]
    pub fn bone_name(&self, socket: &EquipmentSocket) -> Option<&str> {
        match socket {
            EquipmentSocket::HandR => self.hand_r.as_deref(),
            EquipmentSocket::HandL => self.hand_l.as_deref(),
            EquipmentSocket::Head => self.head.as_deref(),
            EquipmentSocket::Back => self.back.as_deref(),
            EquipmentSocket::Chest => self.chest.as_deref(),
            EquipmentSocket::Custom(key) => self.extra.get(key).map(String::as_str),
        }
    }

    /// Returns all configured `(logical_socket_key, gltf_bone_name)` pairs.
    #[must_use]
    pub fn all_entries(&self) -> Vec<(&str, &str)> {
        let mut out = Vec::new();
        if let Some(ref b) = self.hand_r {
            out.push(("hand_r", b.as_str()));
        }
        if let Some(ref b) = self.hand_l {
            out.push(("hand_l", b.as_str()));
        }
        if let Some(ref b) = self.head {
            out.push(("head", b.as_str()));
        }
        if let Some(ref b) = self.back {
            out.push(("back", b.as_str()));
        }
        if let Some(ref b) = self.chest {
            out.push(("chest", b.as_str()));
        }
        for (k, v) in &self.extra {
            out.push((k.as_str(), v.as_str()));
        }
        out
    }
}

/// Named skeletal animation clip mappings inside a `.glb` asset.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AnimationClips {
    /// Idle clip name in the `.glb`.
    #[serde(default)]
    pub idle: Option<String>,
    /// Walk clip name in the `.glb`.
    #[serde(default)]
    pub walk: Option<String>,
    /// Run clip name in the `.glb`.
    #[serde(default)]
    pub run: Option<String>,
    /// Interact clip name in the `.glb`.
    #[serde(default)]
    pub interact: Option<String>,
    /// Combat idle clip name in the `.glb`.
    #[serde(default)]
    pub combat_idle: Option<String>,
    /// Melee attack clip name in the `.glb`.
    #[serde(default)]
    pub attack_melee: Option<String>,
    /// Ranged attack clip name in the `.glb`.
    #[serde(default)]
    pub attack_ranged: Option<String>,
    /// Spellcast clip name in the `.glb`.
    #[serde(default)]
    pub cast: Option<String>,
    /// Hit reaction clip name in the `.glb`.
    #[serde(default)]
    pub hit: Option<String>,
    /// Death clip name in the `.glb`.
    #[serde(default)]
    pub die: Option<String>,
}

impl AnimationClips {
    /// Looks up the GLTF clip name corresponding to an [`AnimationAction`].
    #[must_use]
    pub fn clip_name(&self, action: AnimationAction) -> Option<&str> {
        match action {
            AnimationAction::Idle => self.idle.as_deref(),
            AnimationAction::Walk => self.walk.as_deref(),
            AnimationAction::Run => self.run.as_deref(),
            AnimationAction::Interact => self.interact.as_deref(),
            AnimationAction::CombatIdle => self.combat_idle.as_deref(),
            AnimationAction::AttackMelee => self.attack_melee.as_deref(),
            AnimationAction::AttackRanged => self.attack_ranged.as_deref(),
            AnimationAction::Cast => self.cast.as_deref(),
            AnimationAction::Hit => self.hit.as_deref(),
            AnimationAction::Die => self.die.as_deref(),
        }
    }

    /// Returns all configured `(AnimationAction, gltf_clip_name)` pairs.
    #[must_use]
    pub fn all_entries(&self) -> Vec<(AnimationAction, &str)> {
        AnimationAction::all()
            .iter()
            .filter_map(|&action| self.clip_name(action).map(|name| (action, name)))
            .collect()
    }
}

fn default_scale() -> f32 {
    1.0
}

fn default_axis_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

/// Resolved visual source for a [`ModelAssetDef`].
///
/// Precedence: non-empty [`ModelAssetDef::glb_path`] overrides
/// [`ModelAssetDef::ahmt_path`], which overrides [`ModelAssetDef::procedural`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ModelVisualSource<'a> {
    /// Load and spawn a `.glb` scene asset.
    Glb {
        /// Campaign-relative `.glb` path.
        path: &'a str,
        /// GLTF scene index to instantiate.
        scene_index: usize,
    },
    /// Load a campaign-relative baked `.ahmt` skinned gear or body template.
    Ahmt {
        /// Campaign-relative `.ahmt` path.
        path: &'a str,
    },
    /// Generate meshes and materials procedurally from a spec.
    Procedural(&'a ProceduralModelSpec),
}

/// Complete manifest entry for a single `.glb`, `.ahmt`, or procedural 3D asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelAssetDef {
    /// Unique content slug identifying this model.
    pub id: ContentId,
    /// Campaign-relative path to the `.glb` binary file (empty when using `.ahmt` or procedural).
    #[serde(default)]
    pub glb_path: String,
    /// Campaign-relative path to a baked `.ahmt` skinned gear/armor template (empty when unused).
    #[serde(default)]
    pub ahmt_path: String,
    /// Optional procedural generation specification (used when `glb_path` and `ahmt_path` are empty).
    #[serde(default)]
    pub procedural: Option<ProceduralModelSpec>,
    /// GLTF scene index to spawn (defaults to `0`).
    #[serde(default)]
    pub scene_index: usize,
    /// Uniform scale multiplier applied to the model (defaults to `1.0`).
    #[serde(default = "default_scale")]
    pub scale: f32,
    /// Per-axis scale correction `[sx, sy, sz]` (defaults to `[1.0, 1.0, 1.0]`).
    #[serde(default = "default_axis_scale")]
    pub axis_scale: [f32; 3],
    /// Vertical offset in meters applied so the model rests cleanly on `Y = 0`.
    #[serde(default)]
    pub y_offset: f32,
    /// Yaw rotation normalization in degrees around `+Y`.
    #[serde(default)]
    pub yaw_offset_deg: f32,
    /// Physics collider specification for this model.
    #[serde(default)]
    pub collider: ColliderSpec,
    /// Skeleton bone socket mappings for equipment attachments.
    #[serde(default)]
    pub sockets: ModelSockets,
    /// Named skeletal animation clip mappings.
    #[serde(default)]
    pub animations: AnimationClips,
}

impl ModelAssetDef {
    /// Computes the combined per-axis scale (`scale * axis_scale`).
    #[must_use]
    pub fn effective_scale(&self) -> [f32; 3] {
        [
            self.scale * self.axis_scale[0],
            self.scale * self.axis_scale[1],
            self.scale * self.axis_scale[2],
        ]
    }

    /// Resolves the authoritative visual source for this model.
    ///
    /// Precedence: non-empty `glb_path` > non-empty `ahmt_path` > `procedural`.
    #[must_use]
    pub fn visual_source(&self) -> Option<ModelVisualSource<'_>> {
        let glb = self.glb_path.trim();
        if !glb.is_empty() {
            return Some(ModelVisualSource::Glb {
                path: glb,
                scene_index: self.scene_index,
            });
        }
        let ahmt = self.ahmt_path.trim();
        if !ahmt.is_empty() {
            return Some(ModelVisualSource::Ahmt { path: ahmt });
        }
        self.procedural.as_ref().map(ModelVisualSource::Procedural)
    }

    /// Resolves effective equipment sockets for this model.
    ///
    /// When [`Self::visual_source`] is a procedural `Actor`, overlays any
    /// explicit `Some(...)` fields from `self.sockets` onto
    /// [`ProceduralModelSpec::default_sockets`]; otherwise returns a clone of
    /// `self.sockets`.
    #[must_use]
    pub fn resolved_sockets(&self) -> ModelSockets {
        if let Some(ModelVisualSource::Procedural(spec @ ProceduralModelSpec::Actor(_))) =
            self.visual_source()
        {
            let mut merged = spec.default_sockets();
            if let Some(ref b) = self.sockets.hand_r {
                merged.hand_r = Some(b.clone());
            }
            if let Some(ref b) = self.sockets.hand_l {
                merged.hand_l = Some(b.clone());
            }
            if let Some(ref b) = self.sockets.head {
                merged.head = Some(b.clone());
            }
            if let Some(ref b) = self.sockets.back {
                merged.back = Some(b.clone());
            }
            if let Some(ref b) = self.sockets.chest {
                merged.chest = Some(b.clone());
            }
            for (k, v) in &self.sockets.extra {
                merged.extra.insert(k.clone(), v.clone());
            }
            merged
        } else {
            self.sockets.clone()
        }
    }

    /// Returns `true` if a child normalization node is required to isolate
    /// yaw, scale, or vertical offset from root entity transforms.
    #[must_use]
    pub fn needs_normalization_node(&self) -> bool {
        let s = self.effective_scale();
        self.yaw_offset_deg.abs() > 1e-4
            || self.y_offset.abs() > 1e-4
            || (s[0] - 1.0).abs() > 1e-4
            || (s[1] - 1.0).abs() > 1e-4
            || (s[2] - 1.0).abs() > 1e-4
    }
}

/// Errors produced when loading or validating [`ModelDatabase`].
#[derive(Error, Debug)]
pub enum ModelDatabaseError {
    /// Failed to read `models.ron` from disk.
    #[error("Failed to read model database '{path}': {source}")]
    Io {
        /// File path that could not be read.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Failed to parse RON syntax.
    #[error("Failed to parse model database RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
    /// Two entries declared the same [`ContentId`].
    #[error("Duplicate model id '{0}' in models.ron")]
    DuplicateId(ContentId),
    /// A model entry failed structural validation.
    #[error("Invalid model definition '{id}': {reason}")]
    InvalidDefinition {
        /// Model identifier.
        id: ContentId,
        /// Human-readable validation reason.
        reason: String,
    },
}

/// Authoritative registry of GLTF 2.0 (`.glb`) models loaded from `models.ron`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelDatabase {
    models: BTreeMap<ContentId, ModelAssetDef>,
}

impl ModelDatabase {
    /// Creates an empty [`ModelDatabase`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts a validated [`ModelAssetDef`], rejecting duplicate IDs and invalid parameters.
    ///
    /// # Errors
    ///
    /// Returns [`ModelDatabaseError::DuplicateId`] or [`ModelDatabaseError::InvalidDefinition`].
    pub fn insert(&mut self, def: ModelAssetDef) -> Result<(), ModelDatabaseError> {
        Self::validate_definition(&def)?;
        if self.models.contains_key(&def.id) {
            return Err(ModelDatabaseError::DuplicateId(def.id));
        }
        self.models.insert(def.id.clone(), def);
        Ok(())
    }

    /// Validates a single [`ModelAssetDef`]'s self-contained invariants.
    ///
    /// # Errors
    ///
    /// Returns [`ModelDatabaseError::InvalidDefinition`] if `glb_path` does not
    /// end with `.glb`, or if scale, offset, or collider dimensions are invalid.
    pub fn validate_definition(def: &ModelAssetDef) -> Result<(), ModelDatabaseError> {
        let has_glb = !def.glb_path.trim().is_empty();
        let has_ahmt = !def.ahmt_path.trim().is_empty();
        if has_glb && !def.glb_path.trim().to_ascii_lowercase().ends_with(".glb") {
            return Err(ModelDatabaseError::InvalidDefinition {
                id: def.id.clone(),
                reason: format!("glb_path '{}' must use the .glb extension", def.glb_path),
            });
        }
        if has_ahmt && !def.ahmt_path.trim().to_ascii_lowercase().ends_with(".ahmt") {
            return Err(ModelDatabaseError::InvalidDefinition {
                id: def.id.clone(),
                reason: format!("ahmt_path '{}' must use the .ahmt extension", def.ahmt_path),
            });
        }
        if !has_glb && !has_ahmt && def.procedural.is_none() {
            return Err(ModelDatabaseError::InvalidDefinition {
                id: def.id.clone(),
                reason: "model must specify glb_path, ahmt_path, or procedural spec".to_string(),
            });
        }
        if let Some(ref spec) = def.procedural
            && let Err(reason) = spec.validate()
        {
            return Err(ModelDatabaseError::InvalidDefinition {
                id: def.id.clone(),
                reason,
            });
        }
        if !def.scale.is_finite() || def.scale <= 0.0 {
            return Err(ModelDatabaseError::InvalidDefinition {
                id: def.id.clone(),
                reason: format!("scale must be finite and > 0, got {}", def.scale),
            });
        }
        if !def.axis_scale.iter().all(|v| v.is_finite() && *v > 0.0) {
            return Err(ModelDatabaseError::InvalidDefinition {
                id: def.id.clone(),
                reason: format!(
                    "axis_scale components must be finite and > 0, got {:?}",
                    def.axis_scale
                ),
            });
        }
        if !def.y_offset.is_finite() || !def.yaw_offset_deg.is_finite() {
            return Err(ModelDatabaseError::InvalidDefinition {
                id: def.id.clone(),
                reason: "y_offset and yaw_offset_deg must be finite".to_string(),
            });
        }
        if !def.collider.has_valid_dimensions() {
            return Err(ModelDatabaseError::InvalidDefinition {
                id: def.id.clone(),
                reason: format!("invalid collider dimensions: {:?}", def.collider),
            });
        }
        Ok(())
    }

    /// Parses a [`ModelDatabase`] from a RON list of [`ModelAssetDef`] entries.
    ///
    /// # Errors
    ///
    /// Returns [`ModelDatabaseError`] on parse errors, duplicate IDs, or invalid definitions.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::models::ModelDatabase;
    /// use acrux_domain::types::ContentId;
    ///
    /// let ron_data = r#"[
    ///     (
    ///         id: "oak_tree",
    ///         glb_path: "assets/models/oak_tree.glb",
    ///         collider: Cylinder(radius: 0.4, height: 3.5),
    ///     ),
    /// ]"#;
    /// let db = ModelDatabase::load_from_str(ron_data).expect("valid models RON");
    /// let id = ContentId::new("oak_tree").expect("valid id");
    /// assert!(db.contains(&id));
    /// ```
    pub fn load_from_str(contents: &str) -> Result<Self, ModelDatabaseError> {
        let entries: Vec<ModelAssetDef> = ron::from_str(contents)?;
        let mut db = Self::new();
        for entry in entries {
            db.insert(entry)?;
        }
        Ok(db)
    }

    /// Loads a [`ModelDatabase`] from a RON file on disk.
    ///
    /// # Errors
    ///
    /// Returns [`ModelDatabaseError::Io`] or parse/validation errors.
    pub fn load_from_file(path: &Path) -> Result<Self, ModelDatabaseError> {
        let contents = std::fs::read_to_string(path).map_err(|source| ModelDatabaseError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::load_from_str(&contents)
    }

    /// Retrieves a model definition by [`ContentId`].
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&ModelAssetDef> {
        self.models.get(id)
    }

    /// Returns `true` if a model with the given [`ContentId`] exists.
    #[must_use]
    pub fn contains(&self, id: &ContentId) -> bool {
        self.models.contains_key(id)
    }

    /// Returns the number of registered models.
    #[must_use]
    pub fn len(&self) -> usize {
        self.models.len()
    }

    /// Returns `true` if the database has no models.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.models.is_empty()
    }

    /// Iterates over all `(ContentId, ModelAssetDef)` entries in deterministic order.
    pub fn iter(&self) -> impl Iterator<Item = (&ContentId, &ModelAssetDef)> {
        self.models.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_model_database_parses_full_definition() {
        let ron_src = r#"[
            (
                id: "hero_knight",
                glb_path: "assets/models/hero_knight.glb",
                scene_index: 0,
                scale: 1.0,
                axis_scale: (1.0, 1.0, 1.0),
                y_offset: 0.0,
                yaw_offset_deg: 180.0,
                collider: Capsule(radius: 0.35, height: 1.1),
                sockets: (
                    hand_r: Some("hand_r"),
                    hand_l: Some("hand_l"),
                    head: Some("head"),
                    back: Some("back"),
                    chest: Some("chest"),
                ),
                animations: (
                    idle: Some("idle"),
                    walk: Some("walk"),
                    run: Some("run"),
                    interact: Some("interact"),
                    combat_idle: Some("combat_idle"),
                    attack_melee: Some("attack_melee"),
                    attack_ranged: Some("attack_ranged"),
                    cast: Some("cast"),
                    hit: Some("hit"),
                    die: Some("die"),
                ),
            ),
        ]"#;
        let db = ModelDatabase::load_from_str(ron_src);
        assert!(db.is_ok());
        if let Ok(db) = db {
            let id = ContentId::new("hero_knight");
            assert!(id.is_ok());
            if let Ok(id) = id {
                let def = db.get(&id);
                assert!(def.is_some());
                if let Some(def) = def {
                    assert!(def.needs_normalization_node());
                    assert_eq!(
                        def.sockets.bone_name(&EquipmentSocket::HandR),
                        Some("hand_r")
                    );
                    assert_eq!(
                        def.animations.clip_name(AnimationAction::Cast),
                        Some("cast")
                    );
                }
            }
        }
    }

    #[test]
    fn test_model_database_rejects_non_glb_and_bad_scale() {
        let bad_ext = r#"[
            (id: "bad_mesh", glb_path: "assets/models/mesh.obj")
        ]"#;
        assert!(matches!(
            ModelDatabase::load_from_str(bad_ext),
            Err(ModelDatabaseError::InvalidDefinition { .. })
        ));

        let bad_scale = r#"[
            (id: "bad_scale", glb_path: "assets/models/mesh.glb", scale: 0.0)
        ]"#;
        assert!(matches!(
            ModelDatabase::load_from_str(bad_scale),
            Err(ModelDatabaseError::InvalidDefinition { .. })
        ));

        let bad_collider = r#"[
            (
                id: "bad_col",
                glb_path: "assets/models/mesh.glb",
                collider: Capsule(radius: -0.5, height: 1.0),
            )
        ]"#;
        assert!(matches!(
            ModelDatabase::load_from_str(bad_collider),
            Err(ModelDatabaseError::InvalidDefinition { .. })
        ));
    }

    #[test]
    fn test_model_database_rejects_duplicate_ids() {
        let dup = r#"[
            (id: "rock", glb_path: "assets/models/rock.glb"),
            (id: "rock", glb_path: "assets/models/rock2.glb"),
        ]"#;
        assert!(matches!(
            ModelDatabase::load_from_str(dup),
            Err(ModelDatabaseError::DuplicateId(_))
        ));
    }

    #[test]
    fn test_model_database_validate_definition_modes_returns_expected() {
        use crate::procedural::{BipedSpec, BodyPlan, ProceduralActorSpec, ProceduralTreeSpec};

        let make_def =
            |glb_path: &str, ahmt_path: &str, procedural: Option<ProceduralModelSpec>| {
                ModelAssetDef {
                    id: ContentId::new("m").unwrap_or_else(|_| unreachable!("valid slug")),
                    glb_path: glb_path.to_string(),
                    ahmt_path: ahmt_path.to_string(),
                    procedural,
                    scene_index: 0,
                    scale: 1.0,
                    axis_scale: [1.0, 1.0, 1.0],
                    y_offset: 0.0,
                    yaw_offset_deg: 0.0,
                    collider: ColliderSpec::None,
                    sockets: ModelSockets::default(),
                    animations: AnimationClips::default(),
                }
            };

        let bad_tree = ProceduralTreeSpec {
            height_m: 0.0,
            ..ProceduralTreeSpec::default()
        };
        let custom_body_ok = ProceduralActorSpec {
            body_plan: BodyPlan::Biped(BipedSpec {
                template_path: Some("assets/models/custom_hero.ahmt".to_string()),
                ..BipedSpec::default()
            }),
            ..ProceduralActorSpec::default()
        };
        let custom_body_bad = ProceduralActorSpec {
            body_plan: BodyPlan::Biped(BipedSpec {
                template_path: Some("assets/models/custom_hero.glb".to_string()),
                ..BipedSpec::default()
            }),
            ..ProceduralActorSpec::default()
        };

        let cases = [
            ("glb_only", make_def("a.glb", "", None), true, Some("glb")),
            (
                "ahmt_only",
                make_def("", "assets/models/armor.ahmt", None),
                true,
                Some("ahmt"),
            ),
            (
                "proc_only",
                make_def(
                    "",
                    "",
                    Some(ProceduralModelSpec::Tree(ProceduralTreeSpec::default())),
                ),
                true,
                Some("proc"),
            ),
            (
                "glb_overrides_ahmt",
                make_def("override.glb", "assets/models/armor.ahmt", None),
                true,
                Some("glb"),
            ),
            (
                "ahmt_overrides_proc",
                make_def(
                    "",
                    "assets/models/armor.ahmt",
                    Some(ProceduralModelSpec::Actor(ProceduralActorSpec::default())),
                ),
                true,
                Some("ahmt"),
            ),
            (
                "glb_overrides_proc",
                make_def(
                    "override.glb",
                    "",
                    Some(ProceduralModelSpec::Actor(ProceduralActorSpec::default())),
                ),
                true,
                Some("glb"),
            ),
            (
                "biped_template_path_valid",
                make_def("", "", Some(ProceduralModelSpec::Actor(custom_body_ok))),
                true,
                Some("proc"),
            ),
            (
                "biped_template_path_bad_ext",
                make_def("", "", Some(ProceduralModelSpec::Actor(custom_body_bad))),
                false,
                None,
            ),
            ("neither", make_def("", "", None), false, None),
            ("bad_ext", make_def("a.obj", "", None), false, None),
            ("bad_ahmt_ext", make_def("", "a.glb", None), false, None),
            (
                "invalid_proc_even_with_glb",
                make_def(
                    "override.glb",
                    "",
                    Some(ProceduralModelSpec::Tree(bad_tree)),
                ),
                false,
                None,
            ),
        ];

        for (label, def, expect_ok, expect_kind) in cases {
            assert_eq!(
                ModelDatabase::validate_definition(&def).is_ok(),
                expect_ok,
                "case {label}"
            );
            if let Some(kind) = expect_kind {
                let actual = match def.visual_source() {
                    Some(ModelVisualSource::Glb { .. }) => "glb",
                    Some(ModelVisualSource::Ahmt { .. }) => "ahmt",
                    Some(ModelVisualSource::Procedural(_)) => "proc",
                    None => "none",
                };
                assert_eq!(actual, kind, "visual source mismatch for {label}");
            }
        }

        let mut actor_def = make_def(
            "",
            "",
            Some(ProceduralModelSpec::Actor(ProceduralActorSpec::default())),
        );
        actor_def.sockets.hand_r = Some("custom_r".to_string());
        let sockets = actor_def.resolved_sockets();
        assert_eq!(sockets.hand_r.as_deref(), Some("custom_r"));
        assert_eq!(sockets.hand_l.as_deref(), Some("hand_l"));
    }
}
