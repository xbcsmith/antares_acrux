// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Structured campaign validation findings and their severities.

use acrux_domain::audio::AudioBus;
use acrux_domain::models::{AnimationAction, ColliderSpec};
use acrux_domain::types::ContentId;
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
    /// A model's `.ahmt` file does not exist on disk inside the campaign root.
    #[error("Model '{model_id}' references missing .ahmt file '{path}'")]
    MissingAhmtFile {
        /// Model identifier.
        model_id: ContentId,
        /// Missing campaign-relative `.ahmt` path.
        path: String,
    },
    /// An `.ahmt` file failed binary parsing or structural validation.
    #[error("Model '{model_id}' has invalid .ahmt file '{path}': {reason}")]
    InvalidAhmtFile {
        /// Model identifier.
        model_id: ContentId,
        /// Campaign-relative path to the invalid `.ahmt`.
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
    /// A procedural model specification is missing or failed validation.
    #[error("Model '{model_id}' has invalid procedural specification: {reason}")]
    InvalidProceduralModel {
        /// Model identifier.
        model_id: ContentId,
        /// Validation failure reason.
        reason: String,
    },
    /// A procedural model declares `.glb` animation clips or non-actor bone sockets.
    #[error("Procedural model '{model_id}' cannot declare animation clips or non-actor sockets")]
    ProceduralModelHasRigBindings {
        /// Model identifier.
        model_id: ContentId,
    },
    /// A procedural actor socket references a bone absent from its body plan skeleton.
    #[error(
        "Model '{model_id}' socket '{socket}' references missing procedural bone '{bone_name}'"
    )]
    MissingProceduralSocketBone {
        /// Model identifier.
        model_id: ContentId,
        /// Logical socket key (e.g. `hand_r`).
        socket: String,
        /// Expected procedural skeleton bone name.
        bone_name: String,
    },
    /// A procedural model has `ColliderSpec::None` despite having a non-empty recommendation.
    #[error("Procedural model '{model_id}' has no collider; recommended {recommended:?}")]
    MissingProceduralCollider {
        /// Model identifier.
        model_id: ContentId,
        /// Recommended collider derived from the procedural spec.
        recommended: ColliderSpec,
    },
    /// A procedural model's authored collider diverges significantly from its recommendation.
    #[error(
        "Procedural model '{model_id}' collider mismatch: {reason} (recommended {recommended:?})"
    )]
    ProceduralColliderMismatch {
        /// Model identifier.
        model_id: ContentId,
        /// Mismatch explanation.
        reason: String,
        /// Recommended collider derived from the procedural spec.
        recommended: ColliderSpec,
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
    /// A `camera`, `controls`, or `audio` value in `config.ron` is out of range.
    #[error("config.ron has invalid value '{field}': {reason}")]
    InvalidConfigValue {
        /// Dotted path of the offending field.
        field: String,
        /// Why the value was rejected.
        reason: String,
    },
    /// The campaign has no `data/characters.ron`, so there is nobody to control.
    #[error("Campaign has no data/characters.ron; no party can be spawned")]
    MissingPartyFile,
    /// The party size or member identifiers are invalid.
    #[error("data/characters.ron is invalid: {reason}")]
    InvalidParty {
        /// Validation failure explanation.
        reason: String,
    },
    /// A party member or its equipment references a model absent from `models.ron`.
    #[error("Party member '{member_id}' ({context}) references unknown model_id '{model_id}'")]
    UnknownPartyModel {
        /// Party member identifier.
        member_id: ContentId,
        /// Which field held the reference.
        context: String,
        /// Unknown model identifier.
        model_id: ContentId,
    },
    /// A party member equips a socket that its character model does not declare.
    #[error(
        "Party member '{member_id}' equips socket '{socket}', which model '{model_id}' does not declare"
    )]
    UnknownPartyEquipmentSocket {
        /// Party member identifier.
        member_id: ContentId,
        /// Undeclared logical socket key.
        socket: String,
        /// Character model identifier.
        model_id: ContentId,
    },
    /// A party member has an out-of-range value.
    #[error("Party member '{member_id}' is invalid: {reason}")]
    InvalidPartyMember {
        /// Party member identifier.
        member_id: ContentId,
        /// Validation failure explanation.
        reason: String,
    },
    /// A party member's `portrait_path` is unsafe, missing, or uses an unsupported image extension.
    #[error("Party member '{member_id}' has invalid portrait '{path}': {reason}")]
    InvalidCharacterPortrait {
        /// Party member identifier.
        member_id: ContentId,
        /// Configured campaign-relative portrait path.
        path: String,
        /// Validation failure explanation.
        reason: String,
    },
    /// A party member's `lore_file` is unsafe, missing, or fails RON parsing.
    #[error("Party member '{member_id}' has invalid lore file '{path}': {reason}")]
    InvalidCharacterLore {
        /// Party member identifier.
        member_id: ContentId,
        /// Configured campaign-relative lore path.
        path: String,
        /// Validation failure explanation.
        reason: String,
    },
    /// A party member's model maps no clip for a locomotion action.
    #[error(
        "Party member '{member_id}' model '{model_id}' has no '{action:?}' animation clip mapped"
    )]
    MissingPartyLocomotionClip {
        /// Party member identifier.
        member_id: ContentId,
        /// Character model identifier.
        model_id: ContentId,
        /// Unmapped action.
        action: AnimationAction,
    },
    /// Two actors or interactables in one area share an identifier.
    #[error("Area '{area_id}' uses id '{object_id}' for more than one actor or interactable")]
    DuplicateAreaObjectId {
        /// Area identifier.
        area_id: ContentId,
        /// Repeated identifier.
        object_id: ContentId,
    },
    /// An area references an audio ID absent from `data/audio.ron`.
    #[error("Area '{area_id}' {context} references unknown audio id '{audio_id}'")]
    UnknownAudioReference {
        /// Area identifier.
        area_id: ContentId,
        /// `music` or `ambience`.
        context: &'static str,
        /// Unknown audio identifier.
        audio_id: ContentId,
    },
    /// An area references a clip declared on the wrong mixer bus.
    #[error(
        "Area '{area_id}' {context} clip '{audio_id}' must be on bus {expected:?}, not {actual:?}"
    )]
    WrongAudioBus {
        /// Area identifier.
        area_id: ContentId,
        /// `music` or `ambience`.
        context: &'static str,
        /// Referenced audio identifier.
        audio_id: ContentId,
        /// Bus required by the reference.
        expected: AudioBus,
        /// Bus declared by the clip.
        actual: AudioBus,
    },
    /// An audio clip path failed campaign-relative path security checks.
    #[error("Audio clip '{clip_id}' has unsafe path '{path}': {reason}")]
    UnsafeAudioPath {
        /// Clip identifier.
        clip_id: ContentId,
        /// Offending path string.
        path: String,
        /// Path security failure reason.
        reason: String,
    },
    /// An audio clip file does not exist.
    #[error("Audio clip '{clip_id}' references missing file '{path}'")]
    MissingAudioFile {
        /// Clip identifier.
        clip_id: ContentId,
        /// Missing campaign-relative path.
        path: String,
    },
    /// An audio clip is neither `.wav` nor `.ogg`.
    #[error("Audio clip '{clip_id}' file '{path}' must be .wav or .ogg")]
    UnsupportedAudioFormat {
        /// Clip identifier.
        clip_id: ContentId,
        /// Offending campaign-relative path.
        path: String,
    },
    /// An audio clip volume lies outside `0..=1`.
    #[error("Audio clip '{clip_id}' volume {volume} must be within 0..=1")]
    InvalidAudioVolume {
        /// Clip identifier.
        clip_id: ContentId,
        /// Rejected volume.
        volume: f32,
    },
    /// An actor's AI profile, waypoint, or trigger reference is invalid.
    #[error("Area '{area_id}' actor '{actor_id}': {reason}")]
    InvalidAiProfile {
        /// Area identifier.
        area_id: ContentId,
        /// Actor identifier.
        actor_id: ContentId,
        /// Validation failure explanation.
        reason: String,
    },
    /// An interactable sets `locked` or `starts_open` to no effect.
    #[error("Area '{area_id}' interactable '{object_id}' {reason}")]
    IgnoredDoorFlags {
        /// Area identifier.
        area_id: ContentId,
        /// Interactable identifier.
        object_id: ContentId,
        /// Why the flags have no effect.
        reason: &'static str,
    },
    /// A marker that actors or quests walk to is not on the NavMesh.
    #[error("Area '{area_id}': {context} at {position:?} is off the NavMesh")]
    OffNavMesh {
        /// Area identifier.
        area_id: ContentId,
        /// Which marker.
        context: String,
        /// Checked position in meters.
        position: [f32; 3],
    },
    /// Two walkable markers have no route between them.
    #[error("Area '{area_id}': no NavMesh route for {context}")]
    NavMeshDisconnected {
        /// Area identifier.
        area_id: ContentId,
        /// Which route.
        context: String,
    },
    /// The area's NavMesh could not be built for validation.
    #[error("Area '{area_id}': NavMesh checks skipped: {reason}")]
    NavMeshCheckSkipped {
        /// Area identifier.
        area_id: ContentId,
        /// Why no NavMesh was built.
        reason: String,
    },
    /// A rules definition references content that does not exist.
    #[error(
        "{source_kind} '{source_id}' field '{field}' references unknown {target_kind} '{target_id}'"
    )]
    UnknownRulesReference {
        /// Kind of the referencing definition (`class`, `quest`, ...).
        source_kind: &'static str,
        /// Identifier of the referencing definition.
        source_id: String,
        /// Field holding the reference.
        field: &'static str,
        /// Kind of the missing target.
        target_kind: &'static str,
        /// Missing identifier.
        target_id: ContentId,
    },
    /// A tactical combat value (reach, range, action cost, area) is invalid.
    #[error("{source_kind} '{source_id}' has an invalid tactical value: {reason}")]
    InvalidTacticalValue {
        /// Kind of the definition (`item`, `spell`, `monster`).
        source_kind: &'static str,
        /// Identifier of the definition.
        source_id: String,
        /// What is wrong.
        reason: String,
    },
    /// An area actor names a monster or NPC definition that does not exist.
    #[error(
        "Area '{area_id}': actor '{actor_id}' uses unknown {kind} definition '{definition_id}'"
    )]
    UnknownActorDefinition {
        /// Area identifier.
        area_id: ContentId,
        /// Actor spawn identifier.
        actor_id: ContentId,
        /// `monster` or `npc`.
        kind: &'static str,
        /// Missing definition identifier.
        definition_id: ContentId,
    },
    /// A script failed to compile.
    #[error("Script '{script_id}' failed to compile: {message}")]
    ScriptCompileFailed {
        /// Script identifier (file stem under `scripts/`).
        script_id: ContentId,
        /// Compiler diagnostic.
        message: String,
    },
    /// A hook binding names a script that does not exist in `scripts/`.
    #[error("{owner} binds {hook} to unknown script '{script_id}'")]
    UnknownScriptReference {
        /// Description of the bound content (`area 'x'`, `npc 'y'`, ...).
        owner: String,
        /// Hook function name.
        hook: &'static str,
        /// Missing script identifier.
        script_id: ContentId,
    },
    /// A hook binding names a script that lacks the hook's entry function.
    #[error(
        "{owner} binds {hook} to script '{script_id}', which has no hook function \
         '{function}' taking {arity} parameters"
    )]
    MissingHookFunction {
        /// Description of the bound content.
        owner: String,
        /// Hook function name.
        hook: &'static str,
        /// Script identifier.
        script_id: ContentId,
        /// Required function name.
        function: &'static str,
        /// Required parameter count.
        arity: usize,
    },
    /// A dialogue script condition or action names a script that does not exist.
    #[error("Dialogue '{dialogue_id}' references unknown script '{script_id}'")]
    UnknownDialogueScript {
        /// Dialogue tree identifier.
        dialogue_id: ContentId,
        /// Missing script identifier.
        script_id: ContentId,
    },
    /// A `TriggerEvent` name that cannot name a script file, so nothing runs.
    #[error("Dialogue '{dialogue_id}' triggers '{name}', which is not a valid script name")]
    InvalidEventName {
        /// Dialogue tree identifier.
        dialogue_id: ContentId,
        /// Authored event name.
        name: String,
    },
    /// A dialogue script condition or action names a function the script lacks.
    #[error(
        "Dialogue '{dialogue_id}' calls '{function}' in script '{script_id}', \
         which does not define it with 1 parameter"
    )]
    MissingDialogueFunction {
        /// Dialogue tree identifier.
        dialogue_id: ContentId,
        /// Script identifier.
        script_id: ContentId,
        /// Missing function name.
        function: String,
    },
    /// A feat prerequisite value is outside a sane range.
    #[error("Feat '{feat_id}' has a suspicious value: {reason}")]
    InvalidFeatValue {
        /// Feat identifier.
        feat_id: ContentId,
        /// What is out of range.
        reason: String,
    },
    /// Two companions describe the same party member.
    #[error("Companions [{companion_ids}] all describe character '{character_id}'")]
    DuplicateCompanionCharacter {
        /// Shared `characters.ron` member identifier.
        character_id: ContentId,
        /// Comma-separated companion identifiers.
        companion_ids: String,
    },
    /// The stronghold hub area is a dungeon, so building pads cannot be applied.
    #[error(
        "Stronghold '{stronghold_id}' hub area '{area_id}' is not outdoor; \
         building pads cannot be applied"
    )]
    StrongholdHubNotOutdoor {
        /// Stronghold identifier.
        stronghold_id: ContentId,
        /// Dungeon area identifier.
        area_id: ContentId,
    },
    /// A stronghold building prerequisite can never be satisfied.
    #[error("Stronghold {owner} has an impossible prerequisite: {reason}")]
    InvalidStrongholdPrerequisite {
        /// Which entry holds the prerequisite.
        owner: String,
        /// Why it cannot be met.
        reason: String,
    },
    /// A stronghold cost uses a resource that nothing grants or produces.
    #[error("Stronghold resource '{resource_id}' is spent but never granted or produced")]
    UnobtainableStrongholdResource {
        /// Resource identifier.
        resource_id: ContentId,
    },
    /// Two building pads overlap.
    #[error("Stronghold building pads '{first}' and '{second}' overlap")]
    OverlappingBuildingPads {
        /// First slot.
        first: ContentId,
        /// Second slot.
        second: ContentId,
    },
    /// A script exists but nothing binds or calls it.
    #[error("Script '{script_id}' is not referenced by any content")]
    UnreferencedScript {
        /// Unused script identifier.
        script_id: ContentId,
    },
    /// A dialogue tree's `root` node ID does not exist in its `nodes` map.
    #[error("Dialogue '{dialogue_id}' root node {root} does not exist in nodes")]
    MissingDialogueRoot {
        /// Dialogue tree identifier.
        dialogue_id: ContentId,
        /// Missing root node identifier.
        root: u16,
    },
    /// A dialogue choice or skill check targets a node ID absent from `nodes`.
    #[error(
        "Dialogue '{dialogue_id}' node {from_node} ({slot}) references missing target node {target}"
    )]
    BrokenDialogueTarget {
        /// Dialogue tree identifier.
        dialogue_id: ContentId,
        /// Source node containing the broken reference.
        from_node: u16,
        /// Missing target node identifier.
        target: u16,
        /// Which field held the target (`choice`, `check.on_success`, or `check.on_failure`).
        slot: &'static str,
    },
    /// A dialogue node exists in `nodes` but is unreachable from `root`.
    #[error("Dialogue '{dialogue_id}' node {node_id} is unreachable from root")]
    UnreachableDialogueNode {
        /// Dialogue tree identifier.
        dialogue_id: ContentId,
        /// Unreachable node identifier.
        node_id: u16,
    },
    /// A service NPC's dialogue omits a reachable action for one or more enabled services.
    #[error(
        "NPC '{npc_id}' dialogue '{dialogue_id}' is missing reachable service action(s): {missing_services}"
    )]
    MissingNpcServiceAction {
        /// NPC definition identifier.
        npc_id: ContentId,
        /// Linked dialogue tree identifier.
        dialogue_id: ContentId,
        /// Comma-separated labels of missing service actions.
        missing_services: String,
    },
    /// An NPC's `combat_switch` or `suppress_flag` has an invalid configuration.
    #[error("NPC '{npc_id}' has invalid combat switch: {reason}")]
    InvalidNpcCombatSwitch {
        /// NPC definition identifier.
        npc_id: ContentId,
        /// Validation failure reason.
        reason: String,
    },
    /// An NPC has both `combat_switch` and `dialogue_id`, but no reachable
    /// dialogue action sets `trigger_flag` to `true`.
    #[error(
        "NPC '{npc_id}' dialogue '{dialogue_id}' does not set combat trigger_flag '{trigger_flag}' to true"
    )]
    UntriggeredNpcCombatSwitch {
        /// NPC definition identifier.
        npc_id: ContentId,
        /// Linked dialogue tree identifier.
        dialogue_id: ContentId,
        /// Expected trigger flag key.
        trigger_flag: String,
    },
}

impl CampaignValidationError {
    /// Returns the [`Severity`] associated with this validation finding.
    #[must_use]
    pub const fn severity(&self) -> Severity {
        match self {
            Self::MissingPartyFile
            | Self::MissingPartyLocomotionClip { .. }
            | Self::IgnoredDoorFlags { .. }
            | Self::OffNavMesh { .. }
            | Self::NavMeshDisconnected { .. }
            | Self::NavMeshCheckSkipped { .. }
            | Self::InvalidFeatValue { .. }
            | Self::StrongholdHubNotOutdoor { .. }
            | Self::UnobtainableStrongholdResource { .. }
            | Self::OverlappingBuildingPads { .. }
            | Self::MissingProceduralCollider { .. }
            | Self::ProceduralColliderMismatch { .. }
            | Self::UnreferencedScript { .. }
            | Self::UnreachableDialogueNode { .. }
            | Self::MissingNpcServiceAction { .. }
            | Self::UntriggeredNpcCombatSwitch { .. } => Severity::Warning,
            Self::MissingStartingArea { .. }
            | Self::UnsafeModelPath { .. }
            | Self::MissingGlbFile { .. }
            | Self::InvalidGlbFile { .. }
            | Self::MissingAhmtFile { .. }
            | Self::InvalidAhmtFile { .. }
            | Self::InvalidGlbSceneIndex { .. }
            | Self::MissingGlbSocketBone { .. }
            | Self::MissingGlbAnimationClip { .. }
            | Self::InvalidProceduralModel { .. }
            | Self::ProceduralModelHasRigBindings { .. }
            | Self::MissingProceduralSocketBone { .. }
            | Self::UnknownModelReference { .. }
            | Self::InvalidAreaParameter { .. }
            | Self::InvalidWfcPinnedCell { .. }
            | Self::UnsafeAreaTexturePath { .. }
            | Self::InvalidConfigValue { .. }
            | Self::InvalidParty { .. }
            | Self::UnknownPartyModel { .. }
            | Self::UnknownPartyEquipmentSocket { .. }
            | Self::InvalidPartyMember { .. }
            | Self::DuplicateAreaObjectId { .. }
            | Self::UnknownAudioReference { .. }
            | Self::WrongAudioBus { .. }
            | Self::UnsafeAudioPath { .. }
            | Self::MissingAudioFile { .. }
            | Self::UnsupportedAudioFormat { .. }
            | Self::InvalidAudioVolume { .. }
            | Self::InvalidAiProfile { .. }
            | Self::UnknownRulesReference { .. }
            | Self::InvalidTacticalValue { .. }
            | Self::UnknownActorDefinition { .. }
            | Self::ScriptCompileFailed { .. }
            | Self::UnknownScriptReference { .. }
            | Self::MissingHookFunction { .. }
            | Self::UnknownDialogueScript { .. }
            | Self::InvalidEventName { .. }
            | Self::MissingDialogueFunction { .. }
            | Self::DuplicateCompanionCharacter { .. }
            | Self::InvalidStrongholdPrerequisite { .. }
            | Self::MissingDialogueRoot { .. }
            | Self::BrokenDialogueTarget { .. }
            | Self::InvalidCharacterPortrait { .. }
            | Self::InvalidCharacterLore { .. }
            | Self::InvalidNpcCombatSwitch { .. } => Severity::Error,
        }
    }
}
