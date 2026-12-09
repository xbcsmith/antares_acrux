// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Branching dialogue trees (`data/dialogues.ron`) and their runtime.
//!
//! The runtime never mutates game state. It reads it through
//! [`DialogueContext`] and returns [`DialogueAction`]s for the caller to apply.

use crate::items::types::Alignment;
use crate::stats::Attribute;
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Node identifier within one tree.
pub type NodeId = u16;

/// Errors from loading or stepping dialogue.
#[derive(Error, Debug)]
pub enum DialogueError {
    /// A node reference points nowhere.
    #[error("Dialogue '{tree}' references missing node {node}")]
    MissingNode {
        /// Tree.
        tree: ContentId,
        /// Missing node.
        node: NodeId,
    },
    /// Two trees share an identifier.
    #[error("Duplicate dialogue '{0}'")]
    Duplicate(ContentId),
    /// The choice index is not currently offered.
    #[error("Dialogue choice {0} is not available")]
    Unavailable(usize),
    /// A reply's check is malformed.
    #[error("Dialogue '{tree}' has an invalid check: {reason}")]
    InvalidCheck {
        /// Tree.
        tree: ContentId,
        /// What is wrong.
        reason: &'static str,
    },
    /// The reply carries a check, so the caller must roll it.
    #[error("Dialogue choice {0} requires a check roll")]
    CheckRequired(usize),
    /// The root node's conditions are unmet.
    #[error("Dialogue '{0}' is not available")]
    Locked(ContentId),
    /// The RON text did not parse.
    #[error("Failed to parse dialogues: {0}")]
    Parse(#[from] ron::error::SpannedError),
}

/// Which party members may satisfy a skill condition.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkillCheckScope {
    /// Only the Lead Character.
    ActiveLeader,
    /// The highest rank in the party.
    #[default]
    BestInParty,
    /// Any one member.
    AnyPartyMember,
    /// Every member.
    AllPartyMembers,
}

/// A requirement on a node or choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DialogueCondition {
    /// The quest is active.
    HasQuest(ContentId),
    /// The quest is completed.
    CompletedQuest(ContentId),
    /// The quest is active at a zero-based stage.
    QuestStage {
        /// Quest.
        quest_id: ContentId,
        /// Stage.
        stage: usize,
    },
    /// The party holds at least this many of an item.
    HasItem {
        /// Item.
        item_id: ContentId,
        /// Count.
        quantity: u32,
    },
    /// The party holds at least this much gold.
    HasGold(u64),
    /// The speaking character holds a level in this class.
    Class(ContentId),
    /// The speaking character is of this race.
    Race(ContentId),
    /// The speaking character has this alignment.
    Alignment(Alignment),
    /// The speaking character's attribute is at least a value.
    StatAtLeast {
        /// Attribute.
        attribute: Attribute,
        /// Minimum current value.
        value: u8,
    },
    /// A companion's approval is at least a threshold.
    CompanionApproval {
        /// Companion.
        companion_id: ContentId,
        /// Minimum approval.
        at_least: i16,
    },
    /// The Lead Character is at least this level.
    MinLevel(u32),
    /// A story flag has a value.
    Flag {
        /// Flag name.
        flag: String,
        /// Required value.
        value: bool,
    },
    /// Faction standing is at least a threshold.
    Reputation {
        /// Faction.
        faction: ContentId,
        /// Minimum.
        at_least: i16,
    },
    /// A skill rank is held within a party scope.
    SkillCheck {
        /// Skill.
        skill_id: ContentId,
        /// Minimum rank.
        minimum_rank: u8,
        /// Who may satisfy it.
        #[serde(default)]
        scope: SkillCheckScope,
    },
    /// A script function returns `true`. The function takes the script
    /// context and must return a boolean.
    Script {
        /// Script in `scripts/<script_id>.rhai`.
        script_id: ContentId,
        /// Function to call.
        function: String,
    },
    /// All must hold.
    All(Vec<DialogueCondition>),
    /// At least one must hold.
    Any(Vec<DialogueCondition>),
    /// Must not hold.
    Not(Box<DialogueCondition>),
}

/// Read-only view of game state used to evaluate conditions.
pub trait DialogueContext {
    /// Whether the quest is active.
    fn quest_active(&self, quest: &ContentId) -> bool;
    /// Whether the quest is completed.
    fn quest_completed(&self, quest: &ContentId) -> bool;
    /// Zero-based stage of an active quest.
    fn quest_stage(&self, quest: &ContentId) -> Option<usize>;
    /// Number of an item the party holds.
    fn item_count(&self, item: &ContentId) -> u32;
    /// Shared gold.
    fn gold(&self) -> u64;
    /// Lead Character level.
    fn level(&self) -> u32;
    /// Story flag value.
    fn flag(&self, flag: &str) -> bool;
    /// Faction standing.
    fn reputation(&self, faction: &ContentId) -> i16;
    /// Whether the skill requirement is satisfied.
    fn skill_check(&self, skill: &ContentId, minimum_rank: u8, scope: SkillCheckScope) -> bool;
    /// Whether a script condition function returns `true`. Contexts without a
    /// script runtime treat every script condition as unmet.
    fn script_condition(&self, _script_id: &ContentId, _function: &str) -> bool {
        false
    }
    /// Whether the speaking character holds a level in `class`. Defaults to
    /// `false`.
    fn has_class(&self, _class: &ContentId) -> bool {
        false
    }
    /// Whether the speaking character is of `race`. Defaults to `false`.
    fn is_race(&self, _race: &ContentId) -> bool {
        false
    }
    /// Whether the speaking character has `alignment`. Defaults to `false`.
    fn is_alignment(&self, _alignment: Alignment) -> bool {
        false
    }
    /// The speaking character's current attribute value. Defaults to `0`.
    fn stat_value(&self, _attribute: Attribute) -> u8 {
        0
    }
    /// A companion's approval. Defaults to `i16::MIN` so that every approval
    /// condition fails closed.
    fn companion_approval(&self, _companion: &ContentId) -> i16 {
        i16::MIN
    }
}

impl DialogueCondition {
    /// Whether the condition holds in `context`.
    pub fn evaluate(&self, context: &dyn DialogueContext) -> bool {
        match self {
            Self::HasQuest(quest) => context.quest_active(quest),
            Self::CompletedQuest(quest) => context.quest_completed(quest),
            Self::QuestStage { quest_id, stage } => context.quest_stage(quest_id) == Some(*stage),
            Self::HasItem { item_id, quantity } => context.item_count(item_id) >= *quantity,
            Self::HasGold(amount) => context.gold() >= *amount,
            Self::Class(class) => context.has_class(class),
            Self::Race(race) => context.is_race(race),
            Self::Alignment(alignment) => context.is_alignment(*alignment),
            Self::StatAtLeast { attribute, value } => context.stat_value(*attribute) >= *value,
            Self::CompanionApproval {
                companion_id,
                at_least,
            } => context.companion_approval(companion_id) >= *at_least,
            Self::MinLevel(level) => context.level() >= *level,
            Self::Flag { flag, value } => context.flag(flag) == *value,
            Self::Reputation { faction, at_least } => context.reputation(faction) >= *at_least,
            Self::SkillCheck {
                skill_id,
                minimum_rank,
                scope,
            } => context.skill_check(skill_id, *minimum_rank, *scope),
            Self::Script {
                script_id,
                function,
            } => context.script_condition(script_id, function),
            Self::All(list) => list.iter().all(|c| c.evaluate(context)),
            Self::Any(list) => list.iter().any(|c| c.evaluate(context)),
            Self::Not(inner) => !inner.evaluate(context),
        }
    }
}

/// An effect the caller applies when a node is entered or a choice is taken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DialogueAction {
    /// Start a quest.
    StartQuest(ContentId),
    /// Finish a quest stage.
    CompleteQuestStage {
        /// Quest.
        quest_id: ContentId,
        /// Zero-based stage.
        stage: usize,
    },
    /// Give items to the party.
    GiveItem {
        /// Item.
        item_id: ContentId,
        /// Count.
        quantity: u32,
    },
    /// Take items from the party.
    TakeItem {
        /// Item.
        item_id: ContentId,
        /// Count.
        quantity: u32,
    },
    /// Add gold.
    GiveGold(u64),
    /// Remove gold.
    TakeGold(u64),
    /// Set a story flag.
    SetFlag {
        /// Flag name.
        flag: String,
        /// New value.
        value: bool,
    },
    /// Change faction standing.
    ChangeReputation {
        /// Faction.
        faction: ContentId,
        /// Signed change.
        change: i16,
    },
    /// Change a companion's approval.
    ModifyApproval {
        /// Companion.
        companion_id: ContentId,
        /// Signed change.
        delta: i16,
    },
    /// Grant experience.
    GrantExperience(u32),
    /// Teach a spell to the Lead Character.
    LearnSpell(ContentId),
    /// Recruit a character to the party.
    RecruitToParty(ContentId),
    /// Send a recruit to wait at an inn.
    RecruitToInn {
        /// Character.
        character_id: ContentId,
        /// Innkeeper.
        innkeeper_id: ContentId,
    },
    /// Open inn management.
    OpenInn(ContentId),
    /// Open a merchant screen.
    OpenMerchant(ContentId),
    /// Open a temple screen.
    OpenTemple(ContentId),
    /// Open level training.
    OpenTraining(ContentId),
    /// Open skill training.
    OpenSkillTraining(ContentId),
    /// Raise a named script event.
    TriggerEvent(String),
    /// Run a script function. The function takes the script context.
    Script {
        /// Script in `scripts/<script_id>.rhai`.
        script_id: ContentId,
        /// Function to call.
        function: String,
    },
}

/// A reply the player can pick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogueChoice {
    /// Reply text.
    pub text: String,
    /// Next node; `None` ends the conversation.
    #[serde(default)]
    pub target: Option<NodeId>,
    /// Requirements to offer the reply.
    #[serde(default)]
    pub conditions: Vec<DialogueCondition>,
    /// Effects of taking the reply.
    #[serde(default)]
    pub actions: Vec<DialogueAction>,
    /// A d20 check rolled when the reply is taken. When set, `target` must be
    /// `None` and the outcome nodes below decide where the conversation goes.
    #[serde(default)]
    pub check: Option<ChoiceCheck>,
}

/// What a [`ChoiceCheck`] adds to the d20.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckKind {
    /// An effective skill value.
    Skill {
        /// Skill in `skills.ron`.
        skill_id: ContentId,
    },
    /// An attribute modifier.
    Stat {
        /// Attribute.
        attribute: Attribute,
    },
}

/// A d20 + bonus versus difficulty class check attached to a reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceCheck {
    /// What is added to the roll.
    pub kind: CheckKind,
    /// Difficulty class (`1..=50`).
    pub dc: i32,
    /// Who may roll. `ActiveLeader` means the speaking character alone.
    #[serde(default)]
    pub scope: SkillCheckScope,
    /// Node after a success; `None` ends the conversation.
    #[serde(default)]
    pub on_success: Option<NodeId>,
    /// Node after a failure; `None` ends the conversation.
    #[serde(default)]
    pub on_failure: Option<NodeId>,
    /// Effects applied on success, after the reply's own actions.
    #[serde(default)]
    pub success_actions: Vec<DialogueAction>,
    /// Effects applied on failure, after the reply's own actions.
    #[serde(default)]
    pub failure_actions: Vec<DialogueAction>,
}

/// A visible tag on a reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChoiceTag {
    /// A skill check.
    Skill {
        /// Skill.
        skill_id: ContentId,
        /// Difficulty class.
        dc: i32,
    },
    /// An attribute check.
    Stat {
        /// Attribute.
        attribute: Attribute,
        /// Difficulty class.
        dc: i32,
    },
    /// Requires a class.
    Class(ContentId),
    /// Requires a race.
    Race(ContentId),
    /// Requires an alignment.
    Alignment(Alignment),
}

fn title_case(slug: &str) -> String {
    slug.split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl ChoiceTag {
    /// The bracketed text shown before the reply, such as `[Persuasion DC 14]`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::dialogue::ChoiceTag;
    /// use acrux_domain::types::ContentId;
    ///
    /// let tag = ChoiceTag::Class(ContentId::new("knight").expect("valid slug"));
    /// assert_eq!(tag.label(), "[Class: Knight]");
    /// ```
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::Skill { skill_id, dc } => format!("[{} DC {dc}]", title_case(skill_id.as_str())),
            Self::Stat { attribute, dc } => format!("[{attribute:?} DC {dc}]"),
            Self::Class(id) => format!("[Class: {}]", title_case(id.as_str())),
            Self::Race(id) => format!("[Race: {}]", title_case(id.as_str())),
            Self::Alignment(a) => format!("[Alignment: {a:?}]"),
        }
    }
}

fn condition_tags(condition: &DialogueCondition, out: &mut Vec<ChoiceTag>) {
    match condition {
        DialogueCondition::Class(id) => out.push(ChoiceTag::Class(id.clone())),
        DialogueCondition::Race(id) => out.push(ChoiceTag::Race(id.clone())),
        DialogueCondition::Alignment(a) => out.push(ChoiceTag::Alignment(*a)),
        DialogueCondition::All(list) => list.iter().for_each(|c| condition_tags(c, out)),
        _ => {}
    }
}

impl DialogueChoice {
    /// Tags to show: the check first, then class, race, and alignment
    /// requirements (looking inside `All`).
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::dialogue::{ChoiceTag, DialogueChoice, DialogueCondition};
    /// use acrux_domain::types::ContentId;
    ///
    /// let race = ContentId::new("elf").expect("valid slug");
    /// let choice = DialogueChoice {
    ///     text: "Speak the old tongue".to_string(),
    ///     target: None,
    ///     conditions: vec![DialogueCondition::Race(race.clone())],
    ///     actions: Vec::new(),
    ///     check: None,
    /// };
    /// assert_eq!(choice.tags(), vec![ChoiceTag::Race(race)]);
    /// ```
    #[must_use]
    pub fn tags(&self) -> Vec<ChoiceTag> {
        let mut tags = Vec::new();
        if let Some(check) = &self.check {
            tags.push(match &check.kind {
                CheckKind::Skill { skill_id } => ChoiceTag::Skill {
                    skill_id: skill_id.clone(),
                    dc: check.dc,
                },
                CheckKind::Stat { attribute } => ChoiceTag::Stat {
                    attribute: *attribute,
                    dc: check.dc,
                },
            });
        }
        self.conditions
            .iter()
            .for_each(|c| condition_tags(c, &mut tags));
        tags
    }
}

/// One line of speech and its replies. A node without replies is terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogueNode {
    /// Spoken text.
    pub text: String,
    /// Speaker other than the tree's default.
    #[serde(default)]
    pub speaker: Option<String>,
    /// Requirements to enter the node.
    #[serde(default)]
    pub conditions: Vec<DialogueCondition>,
    /// Effects of entering the node.
    #[serde(default)]
    pub actions: Vec<DialogueAction>,
    /// Replies.
    #[serde(default)]
    pub choices: Vec<DialogueChoice>,
}

/// A whole conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogueTree {
    /// Identifier.
    pub id: ContentId,
    /// Default speaker name.
    pub speaker: String,
    /// Opening node.
    pub root: NodeId,
    /// Nodes keyed by identifier.
    pub nodes: BTreeMap<NodeId, DialogueNode>,
}

/// What a dialogue step produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogueStep {
    /// Node now shown, or `None` when the conversation ended.
    pub node: Option<NodeId>,
    /// Effects to apply, in order.
    pub actions: Vec<DialogueAction>,
}

impl DialogueTree {
    /// Checks that the root and every choice target exist.
    ///
    /// # Errors
    ///
    /// Returns [`DialogueError::MissingNode`], or
    /// [`DialogueError::InvalidCheck`] when a check has a `target`, or a DC
    /// outside `1..=50`.
    pub fn validate(&self) -> Result<(), DialogueError> {
        let invalid = |reason| DialogueError::InvalidCheck {
            tree: self.id.clone(),
            reason,
        };
        let mut nodes = vec![self.root];
        for choice in self.nodes.values().flat_map(|n| n.choices.iter()) {
            nodes.extend(choice.target);
            if let Some(check) = &choice.check {
                if choice.target.is_some() {
                    return Err(invalid("a checked reply must not set `target`"));
                }
                if !(1..=50).contains(&check.dc) {
                    return Err(invalid("dc must be within 1..=50"));
                }
                nodes.extend(check.on_success);
                nodes.extend(check.on_failure);
            }
        }
        for node in nodes {
            self.node(node)?;
        }
        Ok(())
    }

    /// The node actions for entering `node`, or nothing when it is missing.
    #[must_use]
    pub fn entry_actions(&self, node: Option<NodeId>) -> Vec<DialogueAction> {
        node.and_then(|n| self.nodes.get(&n))
            .map_or_else(Vec::new, |n| n.actions.clone())
    }

    /// Looks up a node.
    ///
    /// # Errors
    ///
    /// Returns [`DialogueError::MissingNode`].
    pub fn node(&self, node: NodeId) -> Result<&DialogueNode, DialogueError> {
        self.nodes
            .get(&node)
            .ok_or_else(|| DialogueError::MissingNode {
                tree: self.id.clone(),
                node,
            })
    }

    fn open(&self, node: NodeId, context: &dyn DialogueContext) -> bool {
        self.nodes
            .get(&node)
            .is_some_and(|n| n.conditions.iter().all(|c| c.evaluate(context)))
    }

    /// Replies currently offered at `node`, as `(index, choice)`. A reply is
    /// hidden when its own or its target node's conditions are unmet.
    pub fn available_choices<'a>(
        &'a self,
        node: NodeId,
        context: &dyn DialogueContext,
    ) -> Vec<(usize, &'a DialogueChoice)> {
        let Some(current) = self.nodes.get(&node) else {
            return Vec::new();
        };
        current
            .choices
            .iter()
            .enumerate()
            .filter(|(_, choice)| {
                choice.conditions.iter().all(|c| c.evaluate(context))
                    && choice.target.is_none_or(|t| self.open(t, context))
            })
            .collect()
    }

    /// Begins the conversation at the root node.
    ///
    /// # Errors
    ///
    /// Returns [`DialogueError::Locked`] when the root conditions are unmet.
    pub fn start(&self, context: &dyn DialogueContext) -> Result<DialogueStep, DialogueError> {
        let root = self.node(self.root)?;
        if !self.open(self.root, context) {
            return Err(DialogueError::Locked(self.id.clone()));
        }
        Ok(DialogueStep {
            node: Some(self.root),
            actions: root.actions.clone(),
        })
    }

    /// Takes reply `index` at `node`.
    ///
    /// # Errors
    ///
    /// Returns [`DialogueError::Unavailable`] for a hidden or unknown reply.
    pub fn choose(
        &self,
        node: NodeId,
        index: usize,
        context: &dyn DialogueContext,
    ) -> Result<DialogueStep, DialogueError> {
        let (_, choice) = self
            .available_choices(node, context)
            .into_iter()
            .find(|(i, _)| *i == index)
            .ok_or(DialogueError::Unavailable(index))?;
        if choice.check.is_some() {
            return Err(DialogueError::CheckRequired(index));
        }
        let mut actions = choice.actions.clone();
        if let Some(target) = choice.target {
            actions.extend(self.node(target)?.actions.iter().cloned());
        }
        Ok(DialogueStep {
            node: choice.target,
            actions,
        })
    }
}

/// All dialogue trees of a campaign.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DialogueDatabase {
    trees: BTreeMap<ContentId, DialogueTree>,
}

impl DialogueDatabase {
    /// Parses a RON list of trees and validates node references.
    ///
    /// # Errors
    ///
    /// Returns [`DialogueError`] on parse, duplicate, or reference failure.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::dialogue::DialogueDatabase;
    ///
    /// assert!(DialogueDatabase::from_ron_str("[]").is_ok());
    /// ```
    pub fn from_ron_str(text: &str) -> Result<Self, DialogueError> {
        let list: Vec<DialogueTree> = ron::from_str(text)?;
        let mut trees = BTreeMap::new();
        for tree in list {
            tree.validate()?;
            let id = tree.id.clone();
            if trees.insert(id.clone(), tree).is_some() {
                return Err(DialogueError::Duplicate(id));
            }
        }
        Ok(Self { trees })
    }

    /// Looks up a tree.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&DialogueTree> {
        self.trees.get(id)
    }

    /// Trees in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &DialogueTree> {
        self.trees.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Gold(u64);

    impl DialogueContext for Gold {
        fn quest_active(&self, _: &ContentId) -> bool {
            false
        }
        fn quest_completed(&self, _: &ContentId) -> bool {
            false
        }
        fn quest_stage(&self, _: &ContentId) -> Option<usize> {
            None
        }
        fn item_count(&self, _: &ContentId) -> u32 {
            0
        }
        fn gold(&self) -> u64 {
            self.0
        }
        fn level(&self) -> u32 {
            1
        }
        fn flag(&self, _: &str) -> bool {
            false
        }
        fn reputation(&self, _: &ContentId) -> i16 {
            0
        }
        fn skill_check(&self, _: &ContentId, _: u8, _: SkillCheckScope) -> bool {
            false
        }
    }

    #[test]
    fn test_dialogue_fixture_choices_are_gated_and_return_actions() -> Result<(), DialogueError> {
        let db = DialogueDatabase::from_ron_str(include_str!(
            "../../../data/test_campaign/data/dialogues.ron"
        ))?;
        let Some(tree) = db.iter().next() else {
            return Err(DialogueError::Unavailable(0));
        };
        let offered = |gold| -> Vec<usize> {
            tree.available_choices(tree.root, &Gold(gold))
                .into_iter()
                .map(|(i, _)| i)
                .collect()
        };
        assert_eq!(offered(0), [0, 2]);
        assert_eq!(offered(100), [0, 1, 2]);
        assert!(tree.choose(tree.root, 1, &Gold(0)).is_err());

        let step = tree.choose(tree.root, 1, &Gold(100))?;
        assert_eq!(step.node, Some(2));
        assert_eq!(step.actions.len(), 2, "choice then node actions");
        assert_eq!(tree.choose(tree.root, 2, &Gold(0))?.node, None);
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // test slugs are literals
mod check_tests {
    use super::*;

    fn id(s: &str) -> ContentId {
        ContentId::new(s).expect("valid slug in test")
    }

    fn choice(check: Option<ChoiceCheck>, conditions: Vec<DialogueCondition>) -> DialogueChoice {
        DialogueChoice {
            text: "x".to_string(),
            target: None,
            conditions,
            actions: Vec::new(),
            check,
        }
    }

    fn check(kind: CheckKind, dc: i32) -> ChoiceCheck {
        ChoiceCheck {
            kind,
            dc,
            scope: SkillCheckScope::default(),
            on_success: Some(1),
            on_failure: None,
            success_actions: Vec::new(),
            failure_actions: Vec::new(),
        }
    }

    #[test]
    fn test_tags_label_with_checks_and_requirements_returns_expected() {
        let skill = CheckKind::Skill {
            skill_id: id("persuasion"),
        };
        let stat = CheckKind::Stat {
            attribute: Attribute::Might,
        };
        let cases = [
            (
                choice(Some(check(skill, 14)), vec![]),
                vec!["[Persuasion DC 14]"],
            ),
            (choice(Some(check(stat, 12)), vec![]), vec!["[Might DC 12]"]),
            (
                choice(
                    None,
                    vec![
                        DialogueCondition::Class(id("knight")),
                        DialogueCondition::All(vec![
                            DialogueCondition::Race(id("half_elf")),
                            DialogueCondition::Alignment(Alignment::Good),
                            DialogueCondition::HasGold(1),
                        ]),
                    ],
                ),
                vec!["[Class: Knight]", "[Race: Half Elf]", "[Alignment: Good]"],
            ),
            (choice(None, vec![DialogueCondition::HasGold(1)]), vec![]),
        ];
        for (c, expected) in cases {
            let labels: Vec<_> = c.tags().iter().map(ChoiceTag::label).collect();
            assert_eq!(labels, expected);
        }
    }

    struct Speaker;

    impl DialogueContext for Speaker {
        fn quest_active(&self, _: &ContentId) -> bool {
            false
        }
        fn quest_completed(&self, _: &ContentId) -> bool {
            false
        }
        fn quest_stage(&self, _: &ContentId) -> Option<usize> {
            None
        }
        fn item_count(&self, _: &ContentId) -> u32 {
            0
        }
        fn gold(&self) -> u64 {
            0
        }
        fn level(&self) -> u32 {
            1
        }
        fn flag(&self, _: &str) -> bool {
            false
        }
        fn reputation(&self, _: &ContentId) -> i16 {
            0
        }
        fn skill_check(&self, _: &ContentId, _: u8, _: SkillCheckScope) -> bool {
            false
        }
        fn has_class(&self, class: &ContentId) -> bool {
            class.as_str() == "knight"
        }
        fn is_race(&self, race: &ContentId) -> bool {
            race.as_str() == "elf"
        }
        fn is_alignment(&self, a: Alignment) -> bool {
            a == Alignment::Good
        }
        fn stat_value(&self, _: Attribute) -> u8 {
            14
        }
        fn companion_approval(&self, _: &ContentId) -> i16 {
            20
        }
    }

    #[test]
    fn test_evaluate_new_conditions_matches_speaker() {
        use DialogueCondition as C;
        let cases = [
            (C::Class(id("knight")), true),
            (C::Class(id("mage")), false),
            (C::Race(id("elf")), true),
            (C::Race(id("orc")), false),
            (C::Alignment(Alignment::Good), true),
            (C::Alignment(Alignment::Evil), false),
            (
                C::StatAtLeast {
                    attribute: Attribute::Might,
                    value: 14,
                },
                true,
            ),
            (
                C::StatAtLeast {
                    attribute: Attribute::Might,
                    value: 15,
                },
                false,
            ),
            (
                C::CompanionApproval {
                    companion_id: id("mira"),
                    at_least: 20,
                },
                true,
            ),
            (
                C::CompanionApproval {
                    companion_id: id("mira"),
                    at_least: 21,
                },
                false,
            ),
        ];
        for (condition, expected) in cases {
            assert_eq!(condition.evaluate(&Speaker), expected, "{condition:?}");
        }
    }

    #[test]
    fn test_validate_checked_choices_rejects_bad_checks() {
        let tree = |c: DialogueChoice| DialogueTree {
            id: id("t"),
            speaker: "Npc".to_string(),
            root: 0,
            nodes: BTreeMap::from([
                (
                    0,
                    DialogueNode {
                        text: String::new(),
                        speaker: None,
                        conditions: vec![],
                        actions: vec![],
                        choices: vec![c],
                    },
                ),
                (
                    1,
                    DialogueNode {
                        text: String::new(),
                        speaker: None,
                        conditions: vec![],
                        actions: vec![],
                        choices: vec![],
                    },
                ),
            ]),
        };
        let stat = || CheckKind::Stat {
            attribute: Attribute::Luck,
        };
        let mut with_target = choice(Some(check(stat(), 10)), vec![]);
        with_target.target = Some(1);
        let mut missing = check(stat(), 10);
        missing.on_failure = Some(9);
        let cases = [
            (choice(Some(check(stat(), 10)), vec![]), true),
            (with_target, false),
            (choice(Some(check(stat(), 0)), vec![]), false),
            (choice(Some(check(stat(), 51)), vec![]), false),
            (choice(Some(missing), vec![]), false),
        ];
        for (c, ok) in cases {
            assert_eq!(tree(c).validate().is_ok(), ok);
        }
    }
}
