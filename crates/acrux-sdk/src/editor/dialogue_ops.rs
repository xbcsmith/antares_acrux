// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Headless dialogue graph operations, templates, reachability diagnostics,
//! and service-NPC dialogue auto-creation, repair, and cleanup.
//!
//! Kept outside the `gui` module so every transformation is exercised by
//! headless unit tests and usable from CLI tools without an `egui` context.

use super::EditorError;
use super::document::{DocKey, Table, record_id};
use super::project::EditorProject;
use acrux_domain::dialogue::{
    CheckKind, ChoiceCheck, DialogueAction, DialogueChoice, DialogueNode, DialogueTree, NodeId,
    SkillCheckScope,
};
use acrux_domain::npc::NpcDefinition;
use acrux_domain::types::ContentId;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Starter dialogue templates available when creating a new dialogue tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DialogueTemplateKind {
    /// A single-node greeting with a farewell choice.
    SimpleGreeting,
    /// A three-node dialogue demonstrating a skill check with success/failure outcomes.
    BranchingCheck,
    /// A multi-node quest-giver conversation with a `StartQuest` action.
    QuestGiver,
}

impl DialogueTemplateKind {
    /// All template kinds in display order.
    pub const ALL: &'static [Self] =
        &[Self::SimpleGreeting, Self::BranchingCheck, Self::QuestGiver];

    /// Human-readable label for UI selectors.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SimpleGreeting => "Simple Greeting",
            Self::BranchingCheck => "Branching Check",
            Self::QuestGiver => "Quest Giver",
        }
    }

    /// Lowercase ASCII slug for default record identifiers.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::SimpleGreeting => "simple_greeting",
            Self::BranchingCheck => "branching_check",
            Self::QuestGiver => "quest_giver",
        }
    }
}

fn farewell_choice() -> DialogueChoice {
    DialogueChoice {
        text: "Farewell.".to_string(),
        target: None,
        conditions: Vec::new(),
        actions: Vec::new(),
        check: None,
    }
}

fn plain_node(text: &str, choices: Vec<DialogueChoice>) -> DialogueNode {
    DialogueNode {
        text: text.to_string(),
        speaker: None,
        conditions: Vec::new(),
        actions: Vec::new(),
        choices,
    }
}

/// Builds a valid [`DialogueTree`] JSON [`Value`] from `kind`, `id_slug`, and
/// `speaker`, with `root: 1` and starter nodes.
///
/// # Errors
///
/// Returns an error string if `id_slug` is not a valid [`ContentId`] or
/// serialization fails.
///
/// # Examples
///
/// ```
/// use acrux_domain::dialogue::DialogueTree;
/// use acrux_sdk::editor::dialogue_ops::{DialogueTemplateKind, new_dialogue_from_template};
///
/// let val = new_dialogue_from_template(
///     DialogueTemplateKind::SimpleGreeting,
///     "elder_greeting",
///     "Village Elder",
/// )?;
/// let tree: DialogueTree = serde_json::from_value(val)?;
/// assert_eq!(tree.root, 1);
/// assert!(tree.validate().is_ok());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn new_dialogue_from_template(
    kind: DialogueTemplateKind,
    id_slug: &str,
    speaker: &str,
) -> Result<Value, String> {
    let id = ContentId::new(id_slug).map_err(|e| e.to_string())?;
    let speaker_name = if speaker.trim().is_empty() {
        "Speaker".to_string()
    } else {
        speaker.to_string()
    };

    let mut nodes = BTreeMap::new();
    match kind {
        DialogueTemplateKind::SimpleGreeting => {
            nodes.insert(
                1,
                plain_node(
                    "Greetings, traveler. What brings you here?",
                    vec![farewell_choice()],
                ),
            );
        }
        DialogueTemplateKind::BranchingCheck => {
            let persuasion = ContentId::new("persuasion").map_err(|e| e.to_string())?;
            nodes.insert(
                1,
                plain_node(
                    "Hold there! State your business before passing.",
                    vec![
                        DialogueChoice {
                            text: "[Persuasion] We mean no harm.".to_string(),
                            target: None,
                            conditions: Vec::new(),
                            actions: Vec::new(),
                            check: Some(ChoiceCheck {
                                kind: CheckKind::Skill {
                                    skill_id: persuasion,
                                },
                                dc: 12,
                                scope: SkillCheckScope::BestInParty,
                                on_success: Some(2),
                                on_failure: Some(3),
                                success_actions: Vec::new(),
                                failure_actions: Vec::new(),
                            }),
                        },
                        DialogueChoice {
                            text: "Leave.".to_string(),
                            target: None,
                            conditions: Vec::new(),
                            actions: Vec::new(),
                            check: None,
                        },
                    ],
                ),
            );
            nodes.insert(2, plain_node("Very well. You may pass.", Vec::new()));
            nodes.insert(
                3,
                plain_node("I do not believe you. Move along.", Vec::new()),
            );
        }
        DialogueTemplateKind::QuestGiver => {
            let quest_id = ContentId::new("new_quest").map_err(|e| e.to_string())?;
            nodes.insert(
                1,
                plain_node(
                    "Thank goodness you are here. I have an urgent task for you.",
                    vec![
                        DialogueChoice {
                            text: "Tell me more.".to_string(),
                            target: Some(2),
                            conditions: Vec::new(),
                            actions: Vec::new(),
                            check: None,
                        },
                        DialogueChoice {
                            text: "Not right now.".to_string(),
                            target: None,
                            conditions: Vec::new(),
                            actions: Vec::new(),
                            check: None,
                        },
                    ],
                ),
            );
            nodes.insert(
                2,
                plain_node(
                    "Trouble is brewing nearby. Will you help us?",
                    vec![
                        DialogueChoice {
                            text: "I will help.".to_string(),
                            target: Some(3),
                            conditions: Vec::new(),
                            actions: vec![DialogueAction::StartQuest(quest_id)],
                            check: None,
                        },
                        DialogueChoice {
                            text: "Perhaps later.".to_string(),
                            target: None,
                            conditions: Vec::new(),
                            actions: Vec::new(),
                            check: None,
                        },
                    ],
                ),
            );
            nodes.insert(3, plain_node("May fortune favor you.", Vec::new()));
        }
    }

    let tree = DialogueTree {
        id,
        speaker: speaker_name,
        root: 1,
        nodes,
    };
    serde_json::to_value(&tree).map_err(|e| e.to_string())
}

/// Returns `max_existing + 1` (starting at `1`) for a dialogue JSON record.
///
/// # Errors
///
/// Returns an error if `nodes` is malformed or `u16::MAX` is exhausted.
///
/// # Examples
///
/// ```
/// use acrux_sdk::editor::dialogue_ops::{
///     DialogueTemplateKind, allocate_next_node_id, new_dialogue_from_template,
/// };
///
/// let val = new_dialogue_from_template(
///     DialogueTemplateKind::SimpleGreeting,
///     "test_tree",
///     "Guide",
/// )?;
/// assert_eq!(allocate_next_node_id(&val)?, 2);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn allocate_next_node_id(record: &Value) -> Result<u16, String> {
    let nodes = match record.get("nodes") {
        None | Some(Value::Null) => return Ok(1),
        Some(Value::Object(map)) => map,
        Some(_) => return Err("dialogue record 'nodes' must be an object".to_string()),
    };
    let max_id = nodes.keys().filter_map(|k| k.parse::<u16>().ok()).max();
    match max_id {
        None => Ok(1),
        Some(id) => id
            .checked_add(1)
            .ok_or_else(|| "maximum node id (65535) exhausted".to_string()),
    }
}

fn ensure_nodes_object_mut(record: &mut Value) -> Result<&mut Map<String, Value>, String> {
    let obj = record
        .as_object_mut()
        .ok_or_else(|| "dialogue record must be a JSON object".to_string())?;
    let entry = obj
        .entry("nodes")
        .or_insert_with(|| Value::Object(Map::new()));
    if entry.is_null() {
        *entry = Value::Object(Map::new());
    }
    entry
        .as_object_mut()
        .ok_or_else(|| "dialogue record 'nodes' must be an object".to_string())
}

/// Inserts a new [`DialogueNode`] with `text` at the next free [`NodeId`] and
/// returns its ID.
///
/// # Errors
///
/// Returns an error if `record` is malformed, serialization fails, or node IDs
/// are exhausted.
pub fn add_node(record: &mut Value, text: &str) -> Result<u16, String> {
    let new_id = allocate_next_node_id(record)?;
    let node_val = serde_json::to_value(plain_node(text, Vec::new())).map_err(|e| e.to_string())?;
    let nodes = ensure_nodes_object_mut(record)?;
    nodes.insert(new_id.to_string(), node_val);
    Ok(new_id)
}

/// Clones `source_id` under a fresh [`NodeId`] and returns the new ID.
///
/// # Errors
///
/// Returns an error if `source_id` does not exist or node IDs are exhausted.
pub fn duplicate_node(record: &mut Value, source_id: u16) -> Result<u16, String> {
    let source_key = source_id.to_string();
    let cloned = record
        .get("nodes")
        .and_then(Value::as_object)
        .and_then(|nodes| nodes.get(&source_key))
        .cloned()
        .ok_or_else(|| format!("source node {source_id} not found"))?;
    let new_id = allocate_next_node_id(record)?;
    let nodes = ensure_nodes_object_mut(record)?;
    nodes.insert(new_id.to_string(), cloned);
    Ok(new_id)
}

/// Deletes `node_id` from `record` and clears any `choice.target`,
/// `check.on_success`, or `check.on_failure` references pointing to `node_id`.
///
/// Refuses to delete the `root` node (requiring `root` to be reassigned first)
/// or the sole remaining node in the tree.
///
/// # Errors
///
/// Returns an error if `node_id` is the root, is the only remaining node, or
/// does not exist.
pub fn delete_node(record: &mut Value, node_id: u16) -> Result<(), String> {
    if record.get("root").and_then(Value::as_u64) == Some(u64::from(node_id)) {
        return Err(format!(
            "cannot delete root node {node_id}; reassign root first"
        ));
    }

    let nodes = record
        .get_mut("nodes")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "dialogue record 'nodes' must be an object".to_string())?;

    let key = node_id.to_string();
    if !nodes.contains_key(&key) {
        return Err(format!("node {node_id} not found"));
    }
    if nodes.len() <= 1 {
        return Err("cannot delete the sole remaining node".to_string());
    }
    nodes.remove(&key);

    let target_num = u64::from(node_id);
    for node_val in nodes.values_mut() {
        let Some(choices) = node_val.get_mut("choices").and_then(Value::as_array_mut) else {
            continue;
        };
        for choice in choices {
            if choice.get("target").and_then(Value::as_u64) == Some(target_num) {
                choice["target"] = Value::Null;
            }
            if let Some(check) = choice.get_mut("check").and_then(Value::as_object_mut) {
                if check.get("on_success").and_then(Value::as_u64) == Some(target_num) {
                    check.insert("on_success".to_string(), Value::Null);
                }
                if check.get("on_failure").and_then(Value::as_u64) == Some(target_num) {
                    check.insert("on_failure".to_string(), Value::Null);
                }
            }
        }
    }

    Ok(())
}

/// Creates a new node and assigns `choices[choice_index].target = Some(new_id)`
/// on `from_node` in one step.
///
/// # Errors
///
/// Returns an error if `from_node` or `choice_index` does not exist, or if node
/// IDs are exhausted.
pub fn add_linked_target_node(
    record: &mut Value,
    from_node: u16,
    choice_index: usize,
) -> Result<u16, String> {
    let from_key = from_node.to_string();
    {
        let nodes = record
            .get("nodes")
            .and_then(Value::as_object)
            .ok_or_else(|| "dialogue record 'nodes' must be an object".to_string())?;
        let node = nodes
            .get(&from_key)
            .ok_or_else(|| format!("node {from_node} not found"))?;
        let choices = node
            .get("choices")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("node {from_node} has no choices array"))?;
        if choice_index >= choices.len() {
            return Err(format!(
                "choice index {choice_index} out of range for node {from_node}"
            ));
        }
    }

    let new_id = allocate_next_node_id(record)?;
    let node_val = serde_json::to_value(plain_node("", Vec::new())).map_err(|e| e.to_string())?;
    let nodes = ensure_nodes_object_mut(record)?;
    nodes.insert(new_id.to_string(), node_val);
    if let Some(choice) = nodes
        .get_mut(&from_key)
        .and_then(|n| n.get_mut("choices"))
        .and_then(Value::as_array_mut)
        .and_then(|c| c.get_mut(choice_index))
    {
        choice["target"] = Value::from(new_id);
    }
    Ok(new_id)
}

/// Which slot on a [`DialogueChoice`] points to a missing node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetSlot {
    /// `choice.target`.
    Choice,
    /// `choice.check.on_success`.
    CheckSuccess,
    /// `choice.check.on_failure`.
    CheckFailure,
}

/// A dangling node reference inside a [`DialogueTree`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenTarget {
    /// Node containing the choice.
    pub from_node: NodeId,
    /// Zero-based index into `node.choices`.
    pub choice_index: usize,
    /// Which target field holds the missing ID.
    pub slot: TargetSlot,
    /// Referenced node ID that does not exist in `tree.nodes`.
    pub missing_target: NodeId,
}

/// Reachability and link-integrity summary for a [`DialogueTree`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DialogueGraphReport {
    /// `true` when `tree.root` is not present in `tree.nodes`.
    pub missing_root: bool,
    /// All node IDs reachable from `tree.root` via BFS.
    pub reachable: BTreeSet<NodeId>,
    /// Existing node IDs in `tree.nodes` not reachable from `tree.root`, sorted.
    pub unreachable: Vec<NodeId>,
    /// Every reference to a non-existent node across all nodes in `tree.nodes`.
    pub broken_targets: Vec<BrokenTarget>,
    /// Shortest hop distance from `tree.root` for each reachable node.
    pub depths: BTreeMap<NodeId, usize>,
}

/// Analyzes reachability from `tree.root` via BFS and collects all broken
/// target references across `choice.target`, `check.on_success`, and
/// `check.on_failure`.
///
/// # Examples
///
/// ```
/// use acrux_domain::dialogue::DialogueTree;
/// use acrux_sdk::editor::dialogue_ops::{
///     DialogueTemplateKind, analyze_dialogue_graph, new_dialogue_from_template,
/// };
///
/// let val = new_dialogue_from_template(
///     DialogueTemplateKind::BranchingCheck,
///     "guard_check",
///     "Gate Guard",
/// )?;
/// let tree: DialogueTree = serde_json::from_value(val)?;
/// let report = analyze_dialogue_graph(&tree);
/// assert!(!report.missing_root);
/// assert!(report.unreachable.is_empty());
/// assert!(report.broken_targets.is_empty());
/// assert_eq!(report.depths.get(&1), Some(&0));
/// assert_eq!(report.depths.get(&2), Some(&1));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[must_use]
pub fn analyze_dialogue_graph(tree: &DialogueTree) -> DialogueGraphReport {
    let mut report = DialogueGraphReport {
        missing_root: !tree.nodes.contains_key(&tree.root),
        ..DialogueGraphReport::default()
    };

    if !report.missing_root {
        let mut queue = VecDeque::new();
        report.reachable.insert(tree.root);
        report.depths.insert(tree.root, 0);
        queue.push_back((tree.root, 0usize));

        while let Some((node_id, depth)) = queue.pop_front() {
            let Some(node) = tree.nodes.get(&node_id) else {
                continue;
            };
            for choice in &node.choices {
                let mut next_targets = Vec::with_capacity(3);
                if let Some(target) = choice.target {
                    next_targets.push(target);
                }
                if let Some(check) = &choice.check {
                    if let Some(ok) = check.on_success {
                        next_targets.push(ok);
                    }
                    if let Some(fail) = check.on_failure {
                        next_targets.push(fail);
                    }
                }
                for next_id in next_targets {
                    if tree.nodes.contains_key(&next_id) && report.reachable.insert(next_id) {
                        report.depths.insert(next_id, depth + 1);
                        queue.push_back((next_id, depth + 1));
                    }
                }
            }
        }
    }

    report.unreachable = tree
        .nodes
        .keys()
        .copied()
        .filter(|id| !report.reachable.contains(id))
        .collect();

    for (&from_node, node) in &tree.nodes {
        for (choice_index, choice) in node.choices.iter().enumerate() {
            if let Some(target) = choice.target
                && !tree.nodes.contains_key(&target)
            {
                report.broken_targets.push(BrokenTarget {
                    from_node,
                    choice_index,
                    slot: TargetSlot::Choice,
                    missing_target: target,
                });
            }
            if let Some(check) = &choice.check {
                if let Some(ok) = check.on_success
                    && !tree.nodes.contains_key(&ok)
                {
                    report.broken_targets.push(BrokenTarget {
                        from_node,
                        choice_index,
                        slot: TargetSlot::CheckSuccess,
                        missing_target: ok,
                    });
                }
                if let Some(fail) = check.on_failure
                    && !tree.nodes.contains_key(&fail)
                {
                    report.broken_targets.push(BrokenTarget {
                        from_node,
                        choice_index,
                        slot: TargetSlot::CheckFailure,
                        missing_target: fail,
                    });
                }
            }
        }
    }

    report
}

/// Interactive service roles an NPC can offer through dialogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NpcServiceKind {
    /// Buys and sells items (`OpenMerchant`).
    Merchant,
    /// Trains character levels (`OpenTraining`).
    Trainer,
    /// Teaches skills (`OpenSkillTraining`).
    SkillTrainer,
    /// Rents rooms and manages roster (`OpenInn`).
    Innkeeper,
    /// Offers temple healing and restoration (`OpenTemple`).
    Priest,
}

impl NpcServiceKind {
    /// All service kinds in canonical order.
    pub const ALL: &'static [Self] = &[
        Self::Merchant,
        Self::Trainer,
        Self::SkillTrainer,
        Self::Innkeeper,
        Self::Priest,
    ];

    /// Human-readable label for the service role.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Merchant => "Merchant",
            Self::Trainer => "Trainer",
            Self::SkillTrainer => "Skill Trainer",
            Self::Innkeeper => "Innkeeper",
            Self::Priest => "Priest",
        }
    }

    /// Default player choice text generated for this service role.
    #[must_use]
    pub const fn default_choice_text(self) -> &'static str {
        match self {
            Self::Merchant => "Show me your wares.",
            Self::Trainer => "I would like to train.",
            Self::SkillTrainer => "Teach me a skill.",
            Self::Innkeeper => "I'd like to rest at the inn.",
            Self::Priest => "I seek temple services.",
        }
    }
}

/// Returns the service roles enabled on `npc.features`.
#[must_use]
pub fn required_services(npc: &NpcDefinition) -> Vec<NpcServiceKind> {
    let mut services = Vec::new();
    if npc.features.is_merchant {
        services.push(NpcServiceKind::Merchant);
    }
    if npc.features.is_trainer {
        services.push(NpcServiceKind::Trainer);
    }
    if !npc.features.trainable_skill_ids.is_empty() {
        services.push(NpcServiceKind::SkillTrainer);
    }
    if npc.features.is_innkeeper {
        services.push(NpcServiceKind::Innkeeper);
    }
    if npc.features.is_priest {
        services.push(NpcServiceKind::Priest);
    }
    services
}

/// Maps `kind` and `npc_id` to the corresponding [`DialogueAction`].
#[must_use]
pub fn service_action_for(kind: NpcServiceKind, npc_id: &ContentId) -> DialogueAction {
    match kind {
        NpcServiceKind::Merchant => DialogueAction::OpenMerchant(npc_id.clone()),
        NpcServiceKind::Trainer => DialogueAction::OpenTraining(npc_id.clone()),
        NpcServiceKind::SkillTrainer => DialogueAction::OpenSkillTraining(npc_id.clone()),
        NpcServiceKind::Innkeeper => DialogueAction::OpenInn(npc_id.clone()),
        NpcServiceKind::Priest => DialogueAction::OpenTemple(npc_id.clone()),
    }
}

/// Contract status between a service NPC's features and its dialogue tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceDialogueStatus {
    /// The NPC offers no services.
    NotApplicable,
    /// The service NPC has `dialogue_id: None`.
    MissingDialogue,
    /// `npc.dialogue_id` does not match any tree in `dialogues.ron`.
    BrokenDialogueRef(ContentId),
    /// The dialogue exists but lacks one or more reachable service actions for `npc.id`.
    MissingActions(Vec<NpcServiceKind>),
    /// All required service actions are reachable from the dialogue's root node.
    Ok,
}

fn collect_reachable_actions(tree: &DialogueTree) -> Vec<DialogueAction> {
    let report = analyze_dialogue_graph(tree);
    let mut actions = Vec::new();
    for node_id in report.reachable {
        let Some(node) = tree.nodes.get(&node_id) else {
            continue;
        };
        actions.extend(node.actions.iter().cloned());
        for choice in &node.choices {
            actions.extend(choice.actions.iter().cloned());
            if let Some(check) = &choice.check {
                actions.extend(check.success_actions.iter().cloned());
                actions.extend(check.failure_actions.iter().cloned());
            }
        }
    }
    actions
}

/// Checks whether `npc`'s dialogue exists and contains reachable service
/// actions for every role enabled on `npc.features`.
///
/// Only nodes reachable from `tree.root` are inspected so orphaned nodes do not
/// mask missing actions.
#[must_use]
pub fn service_dialogue_status(
    npc: &NpcDefinition,
    dialogues: &[DialogueTree],
) -> ServiceDialogueStatus {
    let required = required_services(npc);
    if required.is_empty() {
        return ServiceDialogueStatus::NotApplicable;
    }
    let Some(dialogue_id) = &npc.dialogue_id else {
        return ServiceDialogueStatus::MissingDialogue;
    };
    let Some(tree) = dialogues.iter().find(|d| &d.id == dialogue_id) else {
        return ServiceDialogueStatus::BrokenDialogueRef(dialogue_id.clone());
    };

    let reachable_actions = collect_reachable_actions(tree);
    let missing: Vec<NpcServiceKind> = required
        .into_iter()
        .filter(|&kind| !reachable_actions.contains(&service_action_for(kind, &npc.id)))
        .collect();

    if missing.is_empty() {
        ServiceDialogueStatus::Ok
    } else {
        ServiceDialogueStatus::MissingActions(missing)
    }
}

fn service_greeting_for(npc: &NpcDefinition, services: &[NpcServiceKind]) -> String {
    match services {
        [] => "Greetings, traveler.".to_string(),
        [NpcServiceKind::Merchant] => {
            format!("Welcome! Take a look at what {} has for sale.", npc.name)
        }
        [NpcServiceKind::Trainer] => {
            "Looking to hone your abilities? Let us begin your training.".to_string()
        }
        [NpcServiceKind::SkillTrainer] => {
            "Knowledge and discipline are yours to learn, for a price.".to_string()
        }
        [NpcServiceKind::Innkeeper] => {
            "Welcome to the inn. Need a warm bed for the night?".to_string()
        }
        [NpcServiceKind::Priest] => {
            "Blessings upon you, traveler. How may the temple aid you?".to_string()
        }
        _ => "Welcome, traveler. How may I be of service?".to_string(),
    }
}

fn service_choice(kind: NpcServiceKind, npc_id: &ContentId) -> DialogueChoice {
    DialogueChoice {
        text: kind.default_choice_text().to_string(),
        target: None,
        conditions: Vec::new(),
        actions: vec![service_action_for(kind, npc_id)],
        check: None,
    }
}

/// Generates a starter [`DialogueTree`] with root node `1`, speaker `npc.name`,
/// role-appropriate greeting prose, one choice per required service, and a
/// trailing `"Farewell."` choice.
#[must_use]
pub fn generate_service_dialogue(npc: &NpcDefinition, dialogue_id: ContentId) -> DialogueTree {
    let required = required_services(npc);
    let greeting = service_greeting_for(npc, &required);
    let mut choices: Vec<DialogueChoice> = required
        .iter()
        .map(|&kind| service_choice(kind, &npc.id))
        .collect();
    choices.push(farewell_choice());

    let mut nodes = BTreeMap::new();
    nodes.insert(1, plain_node(&greeting, choices));

    DialogueTree {
        id: dialogue_id,
        speaker: npc.name.clone(),
        root: 1,
        nodes,
    }
}

fn unique_dialogue_id(base: &str, taken: &[String]) -> Result<ContentId, EditorError> {
    let mut candidate = base.to_string();
    let mut n = 2usize;
    while taken.contains(&candidate) {
        candidate = format!("{base}_{n}");
        n += 1;
    }
    ContentId::new(&candidate).map_err(|e| EditorError::InvalidId(e.to_string()))
}

fn is_trailing_farewell(choice: &DialogueChoice) -> bool {
    choice.text.trim().eq_ignore_ascii_case("farewell.")
        && choice.target.is_none()
        && choice.actions.is_empty()
        && choice.check.is_none()
}

fn insert_service_choices_on_root(
    tree: &mut DialogueTree,
    npc: &NpcDefinition,
    missing: &[NpcServiceKind],
) {
    let root_node = tree.nodes.entry(tree.root).or_insert_with(|| {
        plain_node(&service_greeting_for(npc, missing), vec![farewell_choice()])
    });

    let insert_at = if root_node.choices.last().is_some_and(is_trailing_farewell) {
        root_node.choices.len() - 1
    } else {
        root_node.choices.len()
    };

    for (offset, &kind) in missing.iter().enumerate() {
        root_node
            .choices
            .insert(insert_at + offset, service_choice(kind, &npc.id));
    }
}

/// Creates or repairs the service dialogue for the NPC at `npc_index` in
/// `project`, committing both `Table::Dialogues` and `Table::Npcs` in a single
/// `project.apply(...)` undo step.
///
/// - If `npc.dialogue_id` is `None` or points to a missing tree, creates a new
///   unique `<npc_id>_dialogue` tree, sets `npc.dialogue_id`, and commits both
///   tables atomically.
/// - If the referenced tree exists but lacks one or more required service
///   actions, inserts only the missing service choices onto the root node
///   before any trailing `"Farewell."` choice while preserving all existing
///   nodes and text.
///
/// # Errors
///
/// Returns [`EditorError`] if `npc_index` is out of range or if the NPC or
/// dialogue record fails deserialization/serialization.
pub fn create_or_repair_service_dialogue(
    project: &mut EditorProject,
    npc_index: usize,
) -> Result<String, EditorError> {
    let mut npcs = project.records(Table::Npcs).to_vec();
    let npc_val = npcs
        .get(npc_index)
        .cloned()
        .ok_or_else(|| EditorError::Missing(format!("NPC record {npc_index}")))?;
    let mut npc: NpcDefinition =
        serde_json::from_value(npc_val).map_err(|e| EditorError::Invalid {
            file: Table::Npcs.file().to_string(),
            message: e.to_string(),
        })?;

    let required = required_services(&npc);
    if required.is_empty() {
        return Ok(format!(
            "NPC '{}' offers no services; nothing to create or repair.",
            npc.name
        ));
    }

    let mut dialogues = project.records(Table::Dialogues).to_vec();
    let existing_index = npc.dialogue_id.as_ref().and_then(|id| {
        dialogues
            .iter()
            .position(|rec| record_id(rec) == Some(id.as_str()))
    });

    if let Some(dlg_index) = existing_index {
        let mut tree: DialogueTree =
            serde_json::from_value(dialogues[dlg_index].clone()).map_err(|e| {
                EditorError::Invalid {
                    file: Table::Dialogues.file().to_string(),
                    message: e.to_string(),
                }
            })?;
        match service_dialogue_status(&npc, std::slice::from_ref(&tree)) {
            ServiceDialogueStatus::Ok | ServiceDialogueStatus::NotApplicable => {
                return Ok(format!(
                    "Service dialogue '{}' for '{}' is already up to date.",
                    tree.id, npc.name
                ));
            }
            ServiceDialogueStatus::MissingActions(missing) => {
                insert_service_choices_on_root(&mut tree, &npc, &missing);
                let tree_id = tree.id.clone();
                dialogues[dlg_index] =
                    serde_json::to_value(&tree).map_err(|e| EditorError::Invalid {
                        file: Table::Dialogues.file().to_string(),
                        message: e.to_string(),
                    })?;
                project.apply(
                    vec![(
                        DocKey::Table(Table::Dialogues),
                        Some(Value::Array(dialogues)),
                    )],
                    None,
                );
                return Ok(format!(
                    "Repaired service dialogue '{tree_id}' for '{}'.",
                    npc.name
                ));
            }
            ServiceDialogueStatus::MissingDialogue
            | ServiceDialogueStatus::BrokenDialogueRef(_) => {}
        }
    }

    let taken: Vec<String> = dialogues
        .iter()
        .filter_map(record_id)
        .map(str::to_owned)
        .collect();
    let base = format!("{}_dialogue", npc.id.as_str());
    let new_id = unique_dialogue_id(&base, &taken)?;
    let tree = generate_service_dialogue(&npc, new_id.clone());
    let tree_val = serde_json::to_value(&tree).map_err(|e| EditorError::Invalid {
        file: Table::Dialogues.file().to_string(),
        message: e.to_string(),
    })?;
    dialogues.push(tree_val);

    npc.dialogue_id = Some(new_id.clone());
    npcs[npc_index] = serde_json::to_value(&npc).map_err(|e| EditorError::Invalid {
        file: Table::Npcs.file().to_string(),
        message: e.to_string(),
    })?;

    project.apply(
        vec![
            (
                DocKey::Table(Table::Dialogues),
                Some(Value::Array(dialogues)),
            ),
            (DocKey::Table(Table::Npcs), Some(Value::Array(npcs))),
        ],
        None,
    );

    Ok(format!(
        "Created service dialogue '{new_id}' for '{}'.",
        npc.name
    ))
}

/// Removes choices/actions from the NPC's dialogue that open a service for
/// `npc.id` which is no longer enabled on `npc.features`.
///
/// # Errors
///
/// Returns [`EditorError`] if `npc_index` is out of range or if the NPC or
/// dialogue record fails deserialization/serialization.
pub fn remove_service_actions_for_npc(
    project: &mut EditorProject,
    npc_index: usize,
) -> Result<String, EditorError> {
    let npc_val = project
        .records(Table::Npcs)
        .get(npc_index)
        .cloned()
        .ok_or_else(|| EditorError::Missing(format!("NPC record {npc_index}")))?;
    let npc: NpcDefinition = serde_json::from_value(npc_val).map_err(|e| EditorError::Invalid {
        file: Table::Npcs.file().to_string(),
        message: e.to_string(),
    })?;

    let Some(dialogue_id) = &npc.dialogue_id else {
        return Ok(format!("NPC '{}' has no dialogue.", npc.name));
    };

    let mut dialogues = project.records(Table::Dialogues).to_vec();
    let Some(dlg_index) = dialogues
        .iter()
        .position(|rec| record_id(rec) == Some(dialogue_id.as_str()))
    else {
        return Ok(format!(
            "Dialogue '{dialogue_id}' for '{}' was not found.",
            npc.name
        ));
    };

    let mut tree: DialogueTree =
        serde_json::from_value(dialogues[dlg_index].clone()).map_err(|e| EditorError::Invalid {
            file: Table::Dialogues.file().to_string(),
            message: e.to_string(),
        })?;

    let enabled = required_services(&npc);
    let disabled_actions: Vec<DialogueAction> = NpcServiceKind::ALL
        .iter()
        .copied()
        .filter(|kind| !enabled.contains(kind))
        .map(|kind| service_action_for(kind, &npc.id))
        .collect();

    if disabled_actions.is_empty() {
        return Ok(format!(
            "No disabled service actions to remove for '{}'.",
            npc.name
        ));
    }

    let mut removed = 0usize;
    for node in tree.nodes.values_mut() {
        let before_node = node.actions.len();
        node.actions.retain(|a| !disabled_actions.contains(a));
        removed += before_node - node.actions.len();

        let mut kept_choices = Vec::with_capacity(node.choices.len());
        for mut choice in std::mem::take(&mut node.choices) {
            let had_disabled = choice.actions.iter().any(|a| disabled_actions.contains(a));
            choice.actions.retain(|a| !disabled_actions.contains(a));
            if let Some(check) = &mut choice.check {
                let before_ok = check.success_actions.len();
                check
                    .success_actions
                    .retain(|a| !disabled_actions.contains(a));
                removed += before_ok - check.success_actions.len();

                let before_fail = check.failure_actions.len();
                check
                    .failure_actions
                    .retain(|a| !disabled_actions.contains(a));
                removed += before_fail - check.failure_actions.len();
            }

            let drop_choice = had_disabled
                && choice.actions.is_empty()
                && choice.target.is_none()
                && choice.check.is_none();
            if drop_choice {
                removed += 1;
            } else {
                kept_choices.push(choice);
            }
        }
        node.choices = kept_choices;
    }

    if removed == 0 {
        return Ok(format!(
            "No disabled service actions found in '{dialogue_id}' for '{}'.",
            npc.name
        ));
    }

    dialogues[dlg_index] = serde_json::to_value(&tree).map_err(|e| EditorError::Invalid {
        file: Table::Dialogues.file().to_string(),
        message: e.to_string(),
    })?;
    project.apply(
        vec![(
            DocKey::Table(Table::Dialogues),
            Some(Value::Array(dialogues)),
        )],
        None,
    );

    Ok(format!(
        "Removed {removed} disabled service action(s) from '{dialogue_id}'."
    ))
}

/// Repairs every service NPC in `project` whose dialogue status is
/// [`ServiceDialogueStatus::BrokenDialogueRef`] or
/// [`ServiceDialogueStatus::MissingActions`], returning the number of NPCs
/// repaired.
///
/// # Errors
///
/// Returns [`EditorError`] if any NPC or dialogue record fails
/// deserialization or repair.
pub fn repair_all_service_dialogues(project: &mut EditorProject) -> Result<usize, EditorError> {
    let dialogues: Vec<DialogueTree> = project
        .records(Table::Dialogues)
        .iter()
        .filter_map(|v| serde_json::from_value::<DialogueTree>(v.clone()).ok())
        .collect();

    let mut indices_to_repair = Vec::new();
    for (idx, npc_val) in project.records(Table::Npcs).iter().enumerate() {
        let npc: NpcDefinition =
            serde_json::from_value(npc_val.clone()).map_err(|e| EditorError::Invalid {
                file: Table::Npcs.file().to_string(),
                message: e.to_string(),
            })?;
        match service_dialogue_status(&npc, &dialogues) {
            ServiceDialogueStatus::BrokenDialogueRef(_)
            | ServiceDialogueStatus::MissingActions(_) => {
                indices_to_repair.push(idx);
            }
            ServiceDialogueStatus::NotApplicable
            | ServiceDialogueStatus::MissingDialogue
            | ServiceDialogueStatus::Ok => {}
        }
    }

    let count = indices_to_repair.len();
    for idx in indices_to_repair {
        create_or_repair_service_dialogue(project, idx)?;
    }
    Ok(count)
}

/// Returns `true` when any reachable node, choice, or skill-check outcome in
/// `tree` executes `DialogueAction::SetFlag { flag, value: expected }`.
#[must_use]
pub fn dialogue_sets_flag(tree: &DialogueTree, flag: &str, expected: bool) -> bool {
    collect_reachable_actions(tree).into_iter().any(|action| {
        matches!(
            action,
            DialogueAction::SetFlag { flag: ref f, value } if f == flag && value == expected
        )
    })
}

/// Builds a starter [`acrux_domain::npc::NpcCombatSwitch`] JSON [`Value`] for
/// `npc_id` targeting `monster_id`.
#[must_use]
pub fn default_combat_switch_for_npc(npc_id: &str, monster_id: &str) -> Value {
    serde_json::json!({
        "trigger_flag": format!("{npc_id}_combat_triggered"),
        "monster_id": monster_id,
        "support_monsters": [],
        "defeat_flag": Some(format!("{npc_id}_defeated")),
        "combat_type": "Normal",
    })
}

/// Appends a combat-triggering choice to the root node of the NPC's dialogue
/// (creating a starter dialogue and assigning `npc.dialogue_id` if missing) in
/// a single atomic undo step.
///
/// # Errors
///
/// Returns [`EditorError`] if `npc_index` is out of range, the NPC has no valid
/// `combat_switch.trigger_flag`, or any record fails serialization.
pub fn append_combat_trigger_branch(
    project: &mut EditorProject,
    npc_index: usize,
) -> Result<String, EditorError> {
    let mut npcs = project.records(Table::Npcs).to_vec();
    let npc_val = npcs
        .get(npc_index)
        .cloned()
        .ok_or_else(|| EditorError::Missing(format!("NPC record {npc_index}")))?;
    let mut npc: NpcDefinition =
        serde_json::from_value(npc_val).map_err(|e| EditorError::Invalid {
            file: Table::Npcs.file().to_string(),
            message: e.to_string(),
        })?;

    let Some(sw) = &npc.combat_switch else {
        return Err(EditorError::Invalid {
            file: Table::Npcs.file().to_string(),
            message: format!("NPC '{}' has no combat_switch configured", npc.id),
        });
    };
    if sw.trigger_flag.trim().is_empty() {
        return Err(EditorError::Invalid {
            file: Table::Npcs.file().to_string(),
            message: format!("NPC '{}' combat_switch has empty trigger_flag", npc.id),
        });
    }
    let trigger_flag = sw.trigger_flag.clone();
    let combat_choice = DialogueChoice {
        text: "Prepare to fight!".to_string(),
        target: None,
        conditions: Vec::new(),
        actions: vec![DialogueAction::SetFlag {
            flag: trigger_flag.clone(),
            value: true,
        }],
        check: None,
    };

    let mut dialogues = project.records(Table::Dialogues).to_vec();
    let existing_index = npc.dialogue_id.as_ref().and_then(|id| {
        dialogues
            .iter()
            .position(|rec| record_id(rec) == Some(id.as_str()))
    });

    if let Some(dlg_index) = existing_index {
        let mut tree: DialogueTree =
            serde_json::from_value(dialogues[dlg_index].clone()).map_err(|e| {
                EditorError::Invalid {
                    file: Table::Dialogues.file().to_string(),
                    message: e.to_string(),
                }
            })?;
        if dialogue_sets_flag(&tree, &trigger_flag, true) {
            return Ok(format!(
                "Dialogue '{}' for '{}' already triggers combat.",
                tree.id, npc.name
            ));
        }
        let root_id = tree.root;
        if let Some(root) = tree.nodes.get_mut(&root_id) {
            let insert_at = root
                .choices
                .iter()
                .rposition(|c| c.text == "Farewell." && c.target.is_none() && c.actions.is_empty())
                .unwrap_or(root.choices.len());
            root.choices.insert(insert_at, combat_choice);
        }
        let tree_id = tree.id.clone();
        dialogues[dlg_index] = serde_json::to_value(&tree).map_err(|e| EditorError::Invalid {
            file: Table::Dialogues.file().to_string(),
            message: e.to_string(),
        })?;
        project.apply(
            vec![(
                DocKey::Table(Table::Dialogues),
                Some(Value::Array(dialogues)),
            )],
            None,
        );
        return Ok(format!(
            "Added combat trigger branch to '{tree_id}' for '{}'.",
            npc.name
        ));
    }

    let taken: Vec<String> = dialogues
        .iter()
        .filter_map(record_id)
        .map(str::to_owned)
        .collect();
    let base = format!("{}_dialogue", npc.id.as_str());
    let new_id = unique_dialogue_id(&base, &taken)?;
    let mut nodes = BTreeMap::new();
    nodes.insert(
        1,
        plain_node(
            &format!("{} eyes you warily.", npc.name),
            vec![combat_choice, farewell_choice()],
        ),
    );
    let tree = DialogueTree {
        id: new_id.clone(),
        speaker: npc.name.clone(),
        root: 1,
        nodes,
    };
    let tree_val = serde_json::to_value(&tree).map_err(|e| EditorError::Invalid {
        file: Table::Dialogues.file().to_string(),
        message: e.to_string(),
    })?;
    dialogues.push(tree_val);

    npc.dialogue_id = Some(new_id.clone());
    npcs[npc_index] = serde_json::to_value(&npc).map_err(|e| EditorError::Invalid {
        file: Table::Npcs.file().to_string(),
        message: e.to_string(),
    })?;

    project.apply(
        vec![
            (
                DocKey::Table(Table::Dialogues),
                Some(Value::Array(dialogues)),
            ),
            (DocKey::Table(Table::Npcs), Some(Value::Array(npcs))),
        ],
        None,
    );

    Ok(format!(
        "Created combat dialogue '{new_id}' for '{}'.",
        npc.name
    ))
}

/// Repairs every NPC with a valid `combat_switch` whose dialogue is missing or
/// does not set `trigger_flag` to `true`, returning the number of repaired NPCs.
///
/// # Errors
///
/// Returns [`EditorError`] if any NPC or dialogue record fails
/// deserialization or repair.
pub fn repair_all_combat_triggers(project: &mut EditorProject) -> Result<usize, EditorError> {
    let dialogues: Vec<DialogueTree> = project
        .records(Table::Dialogues)
        .iter()
        .filter_map(|v| serde_json::from_value::<DialogueTree>(v.clone()).ok())
        .collect();

    let mut indices_to_repair = Vec::new();
    for (idx, npc_val) in project.records(Table::Npcs).iter().enumerate() {
        let npc: NpcDefinition =
            serde_json::from_value(npc_val.clone()).map_err(|e| EditorError::Invalid {
                file: Table::Npcs.file().to_string(),
                message: e.to_string(),
            })?;
        let Some(sw) = &npc.combat_switch else {
            continue;
        };
        if sw.trigger_flag.trim().is_empty() {
            continue;
        }
        let has_trigger = npc.dialogue_id.as_ref().is_some_and(|dlg_id| {
            dialogues
                .iter()
                .find(|d| &d.id == dlg_id)
                .is_some_and(|tree| dialogue_sets_flag(tree, &sw.trigger_flag, true))
        });
        if !has_trigger {
            indices_to_repair.push(idx);
        }
    }

    let count = indices_to_repair.len();
    for idx in indices_to_repair {
        append_combat_trigger_branch(project, idx)?;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::npc::NpcFeatures;
    use std::path::PathBuf;

    fn test_campaign_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign")
    }

    fn make_npc(
        id: &str,
        name: &str,
        features: NpcFeatures,
    ) -> Result<NpcDefinition, acrux_domain::types::ContentIdError> {
        Ok(NpcDefinition {
            id: ContentId::new(id)?,
            name: name.to_string(),
            description: String::new(),
            model_id: None,
            dialogue_id: None,
            quest_ids: Vec::new(),
            faction: None,
            features,
            stock_template: None,
            service_catalog: Default::default(),
            economy: Default::default(),
            training_fee_base: 0,
            scripts: Default::default(),
            combat_switch: None,
            suppress_flag: None,
        })
    }

    #[test]
    fn test_analyze_dialogue_graph_detects_missing_root_broken_targets_and_unreachable()
    -> Result<(), Box<dyn std::error::Error>> {
        let skill_id = ContentId::new("persuasion")?;
        let tree_id = ContentId::new("test_tree")?;

        let valid_tree = DialogueTree {
            id: tree_id.clone(),
            speaker: "Speaker".to_string(),
            root: 1,
            nodes: BTreeMap::from([
                (
                    1,
                    plain_node(
                        "Hello",
                        vec![DialogueChoice {
                            text: "Go".to_string(),
                            target: Some(2),
                            conditions: Vec::new(),
                            actions: Vec::new(),
                            check: None,
                        }],
                    ),
                ),
                (2, plain_node("Bye", Vec::new())),
            ]),
        };

        let missing_root_tree = DialogueTree {
            id: tree_id.clone(),
            speaker: "Speaker".to_string(),
            root: 99,
            nodes: BTreeMap::from([(1, plain_node("Orphan", Vec::new()))]),
        };

        let broken_choice_tree = DialogueTree {
            id: tree_id.clone(),
            speaker: "Speaker".to_string(),
            root: 1,
            nodes: BTreeMap::from([(
                1,
                plain_node(
                    "Hello",
                    vec![DialogueChoice {
                        text: "Broken".to_string(),
                        target: Some(42),
                        conditions: Vec::new(),
                        actions: Vec::new(),
                        check: None,
                    }],
                ),
            )]),
        };

        let broken_check_tree = DialogueTree {
            id: tree_id.clone(),
            speaker: "Speaker".to_string(),
            root: 1,
            nodes: BTreeMap::from([
                (
                    1,
                    plain_node(
                        "Check",
                        vec![DialogueChoice {
                            text: "Roll".to_string(),
                            target: None,
                            conditions: Vec::new(),
                            actions: Vec::new(),
                            check: Some(ChoiceCheck {
                                kind: CheckKind::Skill { skill_id },
                                dc: 12,
                                scope: SkillCheckScope::BestInParty,
                                on_success: Some(7),
                                on_failure: Some(8),
                                success_actions: Vec::new(),
                                failure_actions: Vec::new(),
                            }),
                        }],
                    ),
                ),
                (2, plain_node("Island", Vec::new())),
            ]),
        };

        let cases = [
            ("valid", valid_tree, false, vec![], vec![]),
            ("missing_root", missing_root_tree, true, vec![1], vec![]),
            (
                "broken_choice",
                broken_choice_tree,
                false,
                vec![],
                vec![BrokenTarget {
                    from_node: 1,
                    choice_index: 0,
                    slot: TargetSlot::Choice,
                    missing_target: 42,
                }],
            ),
            (
                "broken_check_and_unreachable",
                broken_check_tree,
                false,
                vec![2],
                vec![
                    BrokenTarget {
                        from_node: 1,
                        choice_index: 0,
                        slot: TargetSlot::CheckSuccess,
                        missing_target: 7,
                    },
                    BrokenTarget {
                        from_node: 1,
                        choice_index: 0,
                        slot: TargetSlot::CheckFailure,
                        missing_target: 8,
                    },
                ],
            ),
        ];

        for (name, tree, expect_missing_root, expect_unreachable, expect_broken) in cases {
            let report = analyze_dialogue_graph(&tree);
            assert_eq!(report.missing_root, expect_missing_root, "case: {name}");
            assert_eq!(report.unreachable, expect_unreachable, "case: {name}");
            assert_eq!(report.broken_targets, expect_broken, "case: {name}");
        }
        Ok(())
    }

    #[test]
    fn test_delete_node_cleans_dangling_references_and_protects_root()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut record = new_dialogue_from_template(
            DialogueTemplateKind::BranchingCheck,
            "branch_test",
            "Guard",
        )?;
        // Root (1) cannot be deleted.
        assert!(delete_node(&mut record, 1).is_err());

        // Delete node 2 (referenced by check.on_success) and add a direct choice target to 3.
        let n4 = add_linked_target_node(&mut record, 1, 1)?;
        assert_eq!(n4, 4);
        assert_eq!(record["nodes"]["1"]["choices"][1]["target"], Value::from(4));

        delete_node(&mut record, 2)?;
        assert!(record["nodes"]["2"].is_null());
        assert!(record["nodes"]["1"]["choices"][0]["check"]["on_success"].is_null());
        assert_eq!(
            record["nodes"]["1"]["choices"][0]["check"]["on_failure"],
            Value::from(3)
        );

        delete_node(&mut record, 4)?;
        assert!(record["nodes"]["1"]["choices"][1]["target"].is_null());

        // Deleting a single remaining node is refused.
        let mut single = new_dialogue_from_template(
            DialogueTemplateKind::SimpleGreeting,
            "single_test",
            "Host",
        )?;
        single["root"] = Value::from(99);
        assert!(delete_node(&mut single, 1).is_err());

        Ok(())
    }

    #[test]
    fn test_service_dialogue_status_and_create_or_repair_covers_all_npc_roles()
    -> Result<(), Box<dyn std::error::Error>> {
        let skill_id = ContentId::new("perception")?;
        let cases = [
            (
                "merchant",
                NpcFeatures {
                    is_merchant: true,
                    ..NpcFeatures::default()
                },
                vec![NpcServiceKind::Merchant],
            ),
            (
                "trainer",
                NpcFeatures {
                    is_trainer: true,
                    ..NpcFeatures::default()
                },
                vec![NpcServiceKind::Trainer],
            ),
            (
                "skill_trainer",
                NpcFeatures {
                    trainable_skill_ids: vec![skill_id.clone()],
                    ..NpcFeatures::default()
                },
                vec![NpcServiceKind::SkillTrainer],
            ),
            (
                "innkeeper",
                NpcFeatures {
                    is_innkeeper: true,
                    ..NpcFeatures::default()
                },
                vec![NpcServiceKind::Innkeeper],
            ),
            (
                "priest",
                NpcFeatures {
                    is_priest: true,
                    ..NpcFeatures::default()
                },
                vec![NpcServiceKind::Priest],
            ),
            (
                "merchant_and_trainer",
                NpcFeatures {
                    is_merchant: true,
                    is_trainer: true,
                    ..NpcFeatures::default()
                },
                vec![NpcServiceKind::Merchant, NpcServiceKind::Trainer],
            ),
        ];

        for (slug, features, expected_roles) in cases {
            let mut project = EditorProject::open(&test_campaign_dir())?;
            let npc = make_npc(slug, slug, features)?;
            let npc_val = serde_json::to_value(&npc)?;
            let npc_index = project.add_record_value(Table::Npcs, npc_val)?;
            let dlg_count_before = project.records(Table::Dialogues).len();

            project.seal_history();
            create_or_repair_service_dialogue(&mut project, npc_index)?;

            let dialogues: Vec<DialogueTree> = project
                .records(Table::Dialogues)
                .iter()
                .map(|v| serde_json::from_value(v.clone()))
                .collect::<Result<_, _>>()?;
            let updated_npc: NpcDefinition =
                serde_json::from_value(project.records(Table::Npcs)[npc_index].clone())?;

            assert_eq!(
                service_dialogue_status(&updated_npc, &dialogues),
                ServiceDialogueStatus::Ok,
                "case: {slug}"
            );
            assert_eq!(
                required_services(&updated_npc),
                expected_roles,
                "case: {slug}"
            );

            // Single undo step reverses both npcs.ron and dialogues.ron.
            assert!(project.undo(), "case: {slug}");
            let reverted_npc: NpcDefinition =
                serde_json::from_value(project.records(Table::Npcs)[npc_index].clone())?;
            assert_eq!(reverted_npc.dialogue_id, None, "case: {slug}");
            assert_eq!(
                project.records(Table::Dialogues).len(),
                dlg_count_before,
                "case: {slug}"
            );
        }

        // Verify existing author-written prose is preserved on repair.
        let mut project = EditorProject::open(&test_campaign_dir())?;
        let mut npc = make_npc(
            "custom_merchant",
            "Custom Merchant",
            NpcFeatures {
                is_merchant: true,
                is_trainer: true,
                ..NpcFeatures::default()
            },
        )?;
        let dlg_id = ContentId::new("custom_merchant_dlg")?;
        npc.dialogue_id = Some(dlg_id.clone());
        let tree = DialogueTree {
            id: dlg_id,
            speaker: "Custom Merchant".to_string(),
            root: 1,
            nodes: BTreeMap::from([(
                1,
                plain_node(
                    "Handcrafted greeting.",
                    vec![
                        service_choice(NpcServiceKind::Merchant, &npc.id),
                        farewell_choice(),
                    ],
                ),
            )]),
        };
        let dlg_idx = project.add_record_value(Table::Dialogues, serde_json::to_value(&tree)?)?;
        let npc_idx = project.add_record_value(Table::Npcs, serde_json::to_value(&npc)?)?;

        create_or_repair_service_dialogue(&mut project, npc_idx)?;
        let repaired: DialogueTree =
            serde_json::from_value(project.records(Table::Dialogues)[dlg_idx].clone())?;
        let root = &repaired.nodes[&1];
        assert_eq!(root.text, "Handcrafted greeting.");
        assert_eq!(root.choices.len(), 3);
        assert_eq!(root.choices[2].text, "Farewell.");
        assert_eq!(
            root.choices[1].actions,
            vec![DialogueAction::OpenTraining(npc.id)]
        );

        Ok(())
    }

    #[test]
    fn test_remove_service_actions_strips_disabled_roles_only()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = EditorProject::open(&test_campaign_dir())?;
        let npc = make_npc(
            "dual_npc",
            "Dual NPC",
            NpcFeatures {
                is_merchant: true,
                is_trainer: true,
                ..NpcFeatures::default()
            },
        )?;
        let npc_idx = project.add_record_value(Table::Npcs, serde_json::to_value(&npc)?)?;
        create_or_repair_service_dialogue(&mut project, npc_idx)?;

        // Disable trainer role while keeping merchant role active.
        let mut npcs = project.records(Table::Npcs).to_vec();
        npcs[npc_idx]["features"]["is_trainer"] = Value::from(false);
        project.set_records(Table::Npcs, npcs, None);

        remove_service_actions_for_npc(&mut project, npc_idx)?;

        let updated_npc: NpcDefinition =
            serde_json::from_value(project.records(Table::Npcs)[npc_idx].clone())?;
        let dlg_id = updated_npc
            .dialogue_id
            .as_ref()
            .ok_or("missing dialogue_id")?;
        let dlg_val = project
            .records(Table::Dialogues)
            .iter()
            .find(|r| record_id(r) == Some(dlg_id.as_str()))
            .ok_or("missing dialogue")?;
        let tree: DialogueTree = serde_json::from_value(dlg_val.clone())?;
        let actions = collect_reachable_actions(&tree);

        assert!(actions.contains(&DialogueAction::OpenMerchant(updated_npc.id.clone())));
        assert!(!actions.contains(&DialogueAction::OpenTraining(updated_npc.id)));
        assert!(tree.nodes[&1].choices.iter().any(|c| c.text == "Farewell."));

        Ok(())
    }

    #[test]
    fn test_dialogue_sets_flag_checks_reachable_nodes_choices_and_check_actions()
    -> Result<(), Box<dyn std::error::Error>> {
        let cases = [
            (
                "node_action",
                r#"(id: "t", speaker: "S", root: 1, nodes: {
                    1: (text: "Hi", actions: [SetFlag(flag: "go", value: true)], choices: [])
                })"#,
                true,
            ),
            (
                "choice_action",
                r#"(id: "t", speaker: "S", root: 1, nodes: {
                    1: (text: "Hi", choices: [(text: "Fight", actions: [SetFlag(flag: "go", value: true)])])
                })"#,
                true,
            ),
            (
                "check_failure_action",
                r#"(id: "t", speaker: "S", root: 1, nodes: {
                    1: (text: "Hi", choices: [(
                        text: "Bluff",
                        check: Some((
                            kind: Stat(attribute: Personality),
                            dc: 12,
                            scope: ActiveLeader,
                            failure_actions: [SetFlag(flag: "go", value: true)],
                        ))
                    )])
                })"#,
                true,
            ),
            (
                "unreachable_node_ignored",
                r#"(id: "t", speaker: "S", root: 1, nodes: {
                    1: (text: "Hi", choices: []),
                    2: (text: "Orphan", actions: [SetFlag(flag: "go", value: true)], choices: [])
                })"#,
                false,
            ),
            (
                "false_value_ignored",
                r#"(id: "t", speaker: "S", root: 1, nodes: {
                    1: (text: "Hi", actions: [SetFlag(flag: "go", value: false)], choices: [])
                })"#,
                false,
            ),
        ];

        for (label, ron_str, expected) in cases {
            let tree: DialogueTree = ron::from_str(ron_str)?;
            assert_eq!(dialogue_sets_flag(&tree, "go", true), expected, "{label}");
        }
        Ok(())
    }

    #[test]
    fn test_append_combat_trigger_branch_creates_or_updates_dialogue_atomically()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = EditorProject::open(&test_campaign_dir())?;

        let mut npc = make_npc("bridge_guard", "Bridge Guard", NpcFeatures::default())?;
        npc.combat_switch = Some(acrux_domain::npc::NpcCombatSwitch {
            trigger_flag: "bridge_guard_combat_triggered".to_string(),
            monster_id: ContentId::new("goblin")?,
            support_monsters: Vec::new(),
            defeat_flag: Some("bridge_guard_defeated".to_string()),
            combat_type: acrux_domain::npc::CombatEventType::Boss,
        });
        let npc_idx = project.add_record_value(Table::Npcs, serde_json::to_value(&npc)?)?;
        let initial_dlg_count = project.records(Table::Dialogues).len();

        append_combat_trigger_branch(&mut project, npc_idx)?;

        assert_eq!(
            project.records(Table::Dialogues).len(),
            initial_dlg_count + 1
        );
        let updated_npc: NpcDefinition =
            serde_json::from_value(project.records(Table::Npcs)[npc_idx].clone())?;
        let dlg_id = updated_npc
            .dialogue_id
            .as_ref()
            .ok_or("missing dialogue_id")?;
        let dlg_val = project
            .records(Table::Dialogues)
            .iter()
            .find(|r| record_id(r) == Some(dlg_id.as_str()))
            .ok_or("missing dialogue")?;
        let tree: DialogueTree = serde_json::from_value(dlg_val.clone())?;
        assert!(dialogue_sets_flag(
            &tree,
            "bridge_guard_combat_triggered",
            true
        ));

        // Single undo reverses both npcs.ron and dialogues.ron.
        assert!(project.undo());
        assert_eq!(project.records(Table::Dialogues).len(), initial_dlg_count);
        let undone_npc: NpcDefinition =
            serde_json::from_value(project.records(Table::Npcs)[npc_idx].clone())?;
        assert!(undone_npc.dialogue_id.is_none());
        Ok(())
    }

    #[test]
    fn test_repair_all_combat_triggers_fixes_untriggered_npcs_and_clears_warnings()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = EditorProject::open(&test_campaign_dir())?;

        // Add a plain dialogue without SetFlag and an NPC pointing to it.
        let dlg_val = new_dialogue_from_template(
            DialogueTemplateKind::SimpleGreeting,
            "untriggered_dlg",
            "Rogue",
        )?;
        project.add_record_value(Table::Dialogues, dlg_val)?;
        let mut npc = make_npc("rogue_npc", "Rogue", NpcFeatures::default())?;
        npc.dialogue_id = Some(ContentId::new("untriggered_dlg")?);
        npc.combat_switch = Some(acrux_domain::npc::NpcCombatSwitch {
            trigger_flag: "rogue_combat_triggered".to_string(),
            monster_id: ContentId::new("goblin")?,
            support_monsters: Vec::new(),
            defeat_flag: None,
            combat_type: acrux_domain::npc::CombatEventType::Normal,
        });
        project.add_record_value(Table::Npcs, serde_json::to_value(&npc)?)?;

        let before = super::super::validate::validate_project(&project)?;
        assert!(
            before.iter().any(|f| f.is_untriggered_npc_combat_switch),
            "expected untriggered combat switch warning before repair"
        );

        let repaired = repair_all_combat_triggers(&mut project)?;
        assert_eq!(repaired, 1);

        let after = super::super::validate::validate_project(&project)?;
        assert!(
            !after.iter().any(|f| f.is_untriggered_npc_combat_switch),
            "expected untriggered warning to clear after repair"
        );
        Ok(())
    }
}
