// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Character creation wizard: the draft, step gating, point-buy rules, and
//! the views the wizard draws. Pure data, so every rule runs without `egui`.
//!
//! Steps: name, race, class, alignment, attributes (point buy), feat, confirm.

use acrux_domain::character::{CharacterSheet, Sex};
use acrux_domain::feats::{FeatPrerequisite, feat_slots};
use acrux_domain::items::types::Alignment;
use acrux_domain::point_buy::{PointBuyError, PointBuyRules, create_character};
use acrux_domain::rules::RulesContent;
use acrux_domain::stats::{Attribute, AttributePair, Stats};
use acrux_domain::types::ContentId;
use acrux_protocol::build::BuildCommand;

/// Longest character name the wizard accepts, in characters.
pub const MAX_NAME_CHARS: usize = 24;

/// Longest optional character description the wizard accepts, in characters.
pub const MAX_DESCRIPTION_CHARS: usize = 140;

/// The seven attributes in display order.
pub const ATTRIBUTES: [Attribute; 7] = [
    Attribute::Might,
    Attribute::Intellect,
    Attribute::Personality,
    Attribute::Endurance,
    Attribute::Speed,
    Attribute::Accuracy,
    Attribute::Luck,
];

/// One page of the wizard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CreationStep {
    /// Type a name.
    #[default]
    Name,
    /// Pick a race.
    Race,
    /// Pick a class.
    Class,
    /// Pick an alignment.
    Alignment,
    /// Spend the point-buy budget.
    Attributes,
    /// Optionally pick a first feat.
    Feat,
    /// Review and create.
    Confirm,
}

impl CreationStep {
    /// Every step in order.
    pub const ALL: [Self; 7] = [
        Self::Name,
        Self::Race,
        Self::Class,
        Self::Alignment,
        Self::Attributes,
        Self::Feat,
        Self::Confirm,
    ];

    /// Heading shown for the step.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::CreationStep;
    ///
    /// assert_eq!(CreationStep::Attributes.title(), "Attributes");
    /// ```
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Race => "Race",
            Self::Class => "Class",
            Self::Alignment => "Alignment",
            Self::Attributes => "Attributes",
            Self::Feat => "Feat",
            Self::Confirm => "Confirm",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
}

/// A change the player made to the draft.
#[derive(Debug, Clone, PartialEq)]
pub enum CreationEdit {
    /// Replace the name text.
    SetName(String),
    /// Choose a biological sex / gender presentation.
    SetSex(Sex),
    /// Replace the optional one-line description text.
    SetDescription(String),
    /// Choose (or clear with `None`) the portrait path.
    SetPortrait(Option<String>),
    /// Choose (or clear with `None`) the 3D model override.
    SetModel(Option<ContentId>),
    /// Choose a race.
    SetRace(ContentId),
    /// Choose a class.
    SetClass(ContentId),
    /// Choose an alignment.
    SetAlignment(Alignment),
    /// Raise (`true`) or lower (`false`) the attribute at this index.
    Adjust(usize, bool),
    /// Choose (or clear with `None`) the starting feat.
    SetFeat(Option<ContentId>),
    /// Go to the next step if the current one is complete.
    Next,
    /// Go to the previous step.
    Back,
    /// Throw the draft away.
    Reset,
}

/// Why the draft cannot be submitted.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CreationError {
    /// The name is empty or too long.
    #[error("Enter a name of 1 to {MAX_NAME_CHARS} characters")]
    Name,
    /// No race chosen.
    #[error("Choose a race")]
    Race,
    /// No class chosen.
    #[error("Choose a class")]
    Class,
    /// The point-buy allocation is not allowed.
    #[error("{0}")]
    PointBuy(PointBuyError),
}

/// The wizard's work in progress.
#[derive(Debug, Clone, PartialEq)]
pub struct CreationDraft {
    /// Current page.
    pub step: CreationStep,
    /// Name text.
    pub name: String,
    /// Chosen biological sex / gender presentation.
    pub sex: Sex,
    /// Optional one-line character description.
    pub description: String,
    /// Optional campaign-relative HUD portrait image path.
    pub portrait_path: Option<String>,
    /// Optional 3D model override in `models.ron`.
    pub model_id: Option<ContentId>,
    /// Chosen race.
    pub race: Option<ContentId>,
    /// Chosen class.
    pub class: Option<ContentId>,
    /// Chosen alignment.
    pub alignment: Alignment,
    /// Base scores in [`ATTRIBUTES`] order.
    pub scores: [u8; 7],
    /// Chosen starting feat.
    pub feat: Option<ContentId>,
    /// A create command is out; the feat follows when the character exists.
    pub awaiting: bool,
}

impl Default for CreationDraft {
    fn default() -> Self {
        Self {
            step: CreationStep::Name,
            name: String::new(),
            sex: Sex::default(),
            description: String::new(),
            portrait_path: None,
            model_id: None,
            race: None,
            class: None,
            alignment: Alignment::Neutral,
            scores: [PointBuyRules::default().min_score; 7],
            feat: None,
            awaiting: false,
        }
    }
}

/// An identifier for a character called `name`: lowercase letters and digits,
/// other runs of characters collapsed to one underscore, never empty.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::slug_from_name;
///
/// assert_eq!(slug_from_name("Sir Ada-Lovelace!"), "sir_ada_lovelace");
/// assert_eq!(slug_from_name("???"), "hero");
/// ```
#[must_use]
pub fn slug_from_name(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('_') {
            slug.push('_');
        }
    }
    let slug = slug.trim_end_matches('_').to_string();
    if slug.is_empty() {
        "hero".to_string()
    } else {
        slug
    }
}

/// Makes `base` unique among `taken` by appending `_2`, `_3`, and so on.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::unique_slug;
///
/// let taken = ["ada".to_string(), "ada_2".to_string()];
/// assert_eq!(unique_slug("ada", |s| taken.iter().any(|t| t == s)), "ada_3");
/// assert_eq!(unique_slug("bo", |_| false), "bo");
/// ```
#[must_use]
pub fn unique_slug(base: &str, is_taken: impl Fn(&str) -> bool) -> String {
    if !is_taken(base) {
        return base.to_string();
    }
    (2u32..)
        .map(|n| format!("{base}_{n}"))
        .find(|candidate| !is_taken(candidate))
        .unwrap_or_else(|| base.to_string())
}

impl CreationDraft {
    /// The point-buy rules the simulation enforces.
    #[must_use]
    pub fn rules() -> PointBuyRules {
        PointBuyRules::default()
    }

    /// The allocation as [`Stats`] (race modifiers are applied by the sheet).
    #[must_use]
    pub fn stats(&self) -> Stats {
        let mut stats = Stats::default();
        for (attribute, score) in ATTRIBUTES.into_iter().zip(self.scores) {
            *stats.get_mut(attribute) = AttributePair::new(score);
        }
        stats
    }

    /// Points left to spend, or `0` when the allocation is invalid.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::CreationDraft;
    ///
    /// assert_eq!(CreationDraft::default().points_remaining(), 27);
    /// ```
    #[must_use]
    pub fn points_remaining(&self) -> u16 {
        Self::rules().remaining(&self.stats()).unwrap_or(0)
    }

    /// Whether the attribute at `index` can go up by one point: below the
    /// maximum and affordable.
    #[must_use]
    pub fn can_increase(&self, index: usize) -> bool {
        self.adjusted(index, true).is_some()
    }

    /// Whether the attribute at `index` can go down by one point.
    #[must_use]
    pub fn can_decrease(&self, index: usize) -> bool {
        self.adjusted(index, false).is_some()
    }

    /// The scores after moving `index` one point, if that stays legal.
    fn adjusted(&self, index: usize, up: bool) -> Option<[u8; 7]> {
        let rules = Self::rules();
        let score = *self.scores.get(index)?;
        let next = if up {
            score.checked_add(1)?
        } else {
            score.checked_sub(1)?
        };
        let mut scores = self.scores;
        *scores.get_mut(index)? = next;
        let mut stats = Stats::default();
        for (attribute, value) in ATTRIBUTES.into_iter().zip(scores) {
            *stats.get_mut(attribute) = AttributePair::new(value);
        }
        rules.validate_allocation(&stats).ok().map(|_| scores)
    }

    /// Why the current step is not complete, or `None` when it is.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::{CreationDraft, CreationStep};
    ///
    /// let mut draft = CreationDraft::default();
    /// assert!(draft.step_error().is_some());
    /// draft.name = "Ada".into();
    /// assert!(draft.step_error().is_none());
    /// assert_eq!(draft.step, CreationStep::Name);
    /// ```
    #[must_use]
    pub fn step_error(&self) -> Option<CreationError> {
        self.error_for(self.step)
    }

    fn error_for(&self, step: CreationStep) -> Option<CreationError> {
        let name = self.name.trim();
        match step {
            CreationStep::Name if name.is_empty() || name.chars().count() > MAX_NAME_CHARS => {
                Some(CreationError::Name)
            }
            CreationStep::Race if self.race.is_none() => Some(CreationError::Race),
            CreationStep::Class if self.class.is_none() => Some(CreationError::Class),
            CreationStep::Attributes => Self::rules()
                .validate_allocation(&self.stats())
                .err()
                .map(CreationError::PointBuy),
            CreationStep::Confirm => CreationStep::ALL[..CreationStep::ALL.len() - 1]
                .iter()
                .find_map(|s| self.error_for(*s)),
            _ => None,
        }
    }

    /// Applies one edit. Attribute moves that would break the rules are
    /// ignored, and `Next` only advances past a complete step.
    pub fn edit(&mut self, edit: CreationEdit) {
        match edit {
            CreationEdit::SetName(name) => self.name = name.chars().take(MAX_NAME_CHARS).collect(),
            CreationEdit::SetSex(sex) => self.sex = sex,
            CreationEdit::SetDescription(description) => {
                self.description = description.chars().take(MAX_DESCRIPTION_CHARS).collect();
            }
            CreationEdit::SetPortrait(portrait_path) => self.portrait_path = portrait_path,
            CreationEdit::SetModel(model_id) => self.model_id = model_id,
            CreationEdit::SetRace(id) => {
                self.race = Some(id);
                self.feat = None;
            }
            CreationEdit::SetClass(id) => {
                self.class = Some(id);
                self.feat = None;
            }
            CreationEdit::SetAlignment(alignment) => self.alignment = alignment,
            CreationEdit::Adjust(index, up) => {
                if let Some(scores) = self.adjusted(index, up) {
                    self.scores = scores;
                    self.feat = None;
                }
            }
            CreationEdit::SetFeat(feat) => self.feat = feat,
            CreationEdit::Next => {
                if self.step_error().is_none()
                    && let Some(next) = CreationStep::ALL.get(self.step.index() + 1)
                {
                    self.step = *next;
                }
            }
            CreationEdit::Back => {
                if let Some(prev) = self.step.index().checked_sub(1) {
                    self.step = CreationStep::ALL[prev];
                }
            }
            CreationEdit::Reset => *self = Self::default(),
        }
    }

    /// The create command for this draft; `taken` lists identifiers already
    /// used in the party so the new one is unique.
    ///
    /// # Errors
    ///
    /// Returns the first [`CreationError`] among the steps.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::CreationDraft;
    ///
    /// // An empty draft has no name, race, or class.
    /// assert!(CreationDraft::default().command(|_| false).is_err());
    /// ```
    pub fn command(&self, taken: impl Fn(&str) -> bool) -> Result<BuildCommand, CreationError> {
        if let Some(error) = self.error_for(CreationStep::Confirm) {
            return Err(error);
        }
        let (Some(race_id), Some(class_id)) = (self.race.clone(), self.class.clone()) else {
            return Err(CreationError::Race);
        };
        let name = self.name.trim().to_string();
        let slug = unique_slug(&slug_from_name(&name), taken);
        let id = ContentId::new(slug).map_err(|_| CreationError::Name)?;
        Ok(BuildCommand::CreateCharacter {
            id,
            name,
            class_id,
            race_id,
            allocation: self.stats(),
            alignment: self.alignment,
            sex: self.sex,
            description: self.description.trim().to_string(),
            portrait_path: self.portrait_path.clone(),
            model_id: self.model_id.clone(),
            join_party: true,
        })
    }
}

/// One attribute line of the point-buy page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributeRow {
    /// Attribute.
    pub attribute: Attribute,
    /// Base score bought.
    pub score: u8,
    /// Race modifier.
    pub race_modifier: i8,
    /// Score after the race modifier.
    pub final_score: i16,
    /// Cost of this score in points.
    pub cost: u16,
    /// The minus button is enabled.
    pub can_decrease: bool,
    /// The plus button is enabled.
    pub can_increase: bool,
}

/// The point-buy page: one row per attribute.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::{CreationDraft, attribute_rows};
///
/// let rows = attribute_rows(&CreationDraft::default(), None);
/// assert_eq!(rows.len(), 7);
/// assert!(!rows[0].can_decrease && rows[0].can_increase);
/// ```
#[must_use]
pub fn attribute_rows(
    draft: &CreationDraft,
    race: Option<&acrux_domain::races::RaceDefinition>,
) -> Vec<AttributeRow> {
    let rules = CreationDraft::rules();
    ATTRIBUTES
        .into_iter()
        .enumerate()
        .map(|(index, attribute)| {
            let score = draft.scores[index];
            let race_modifier = race
                .and_then(|r| r.stat_modifiers.get(&attribute).copied())
                .unwrap_or(0);
            AttributeRow {
                attribute,
                score,
                race_modifier,
                final_score: i16::from(score) + i16::from(race_modifier),
                cost: rules.point_cost(score).unwrap_or(0),
                can_decrease: draft.can_decrease(index),
                can_increase: draft.can_increase(index),
            }
        })
        .collect()
}

/// Display name of an attribute.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::attribute_label;
/// use acrux_domain::stats::Attribute;
///
/// assert_eq!(attribute_label(Attribute::Might), "Might");
/// ```
#[must_use]
pub const fn attribute_label(attribute: Attribute) -> &'static str {
    match attribute {
        Attribute::Might => "Might",
        Attribute::Intellect => "Intellect",
        Attribute::Personality => "Personality",
        Attribute::Endurance => "Endurance",
        Attribute::Speed => "Speed",
        Attribute::Accuracy => "Accuracy",
        Attribute::Luck => "Luck",
    }
}

/// One feat on the feat page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatRow {
    /// Feat.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Rules text.
    pub description: String,
    /// Unmet prerequisites in words; empty when the feat can be taken.
    pub unmet: Vec<String>,
}

impl FeatRow {
    /// Whether the feat can be picked.
    #[must_use]
    pub fn selectable(&self) -> bool {
        self.unmet.is_empty()
    }
}

/// A prerequisite in words.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::describe_prerequisite;
/// use acrux_domain::feats::FeatPrerequisite;
/// use acrux_domain::rules::RulesContent;
///
/// let text = describe_prerequisite(&FeatPrerequisite::MinLevel(4), &RulesContent::default());
/// assert_eq!(text, "Level 4");
/// ```
#[must_use]
pub fn describe_prerequisite(prerequisite: &FeatPrerequisite, rules: &RulesContent) -> String {
    let name_of = |id: &ContentId, found: Option<&str>| found.unwrap_or(id.as_str()).to_string();
    match prerequisite {
        FeatPrerequisite::MinAttribute { attribute, value } => {
            format!("{} {value}", attribute_label(*attribute))
        }
        FeatPrerequisite::MinLevel(level) => format!("Level {level}"),
        FeatPrerequisite::Class(id) => format!(
            "Class {}",
            name_of(id, rules.classes.get(id).map(|c| c.name.as_str()))
        ),
        FeatPrerequisite::MinSkill { skill_id, rank } => format!(
            "{} {rank}",
            name_of(
                skill_id,
                rules.skills.get(skill_id).map(|s| s.name.as_str())
            )
        ),
        FeatPrerequisite::Feat(id) => format!(
            "Feat {}",
            name_of(id, rules.feats.get(id).map(|f| f.name.as_str()))
        ),
        FeatPrerequisite::Race(id) => format!(
            "Race {}",
            name_of(id, rules.races.get(id).map(|r| r.name.as_str()))
        ),
    }
}

/// The sheet the draft would create, for previewing feat prerequisites.
///
/// `None` until a race and class are chosen and the allocation is legal.
#[must_use]
pub fn preview_sheet(draft: &CreationDraft, rules: &RulesContent) -> Option<CharacterSheet> {
    let class = rules.classes.get(draft.class.as_ref()?)?;
    let race = rules.races.get(draft.race.as_ref()?)?;
    let id = ContentId::new(slug_from_name(&draft.name)).ok()?;
    create_character(
        id,
        draft.name.trim(),
        class,
        race,
        &draft.stats(),
        &CreationDraft::rules(),
        draft.alignment,
        draft.sex,
        &rules.levels,
    )
    .ok()
}

/// Every feat with the prerequisites the previewed character misses, or
/// nothing when no feat slot is free or the draft is incomplete.
#[must_use]
pub fn feat_rows(draft: &CreationDraft, rules: &RulesContent) -> Vec<FeatRow> {
    let Some(sheet) = preview_sheet(draft, rules) else {
        return Vec::new();
    };
    if u32::try_from(sheet.feats.len()).unwrap_or(u32::MAX) >= feat_slots(sheet.level) {
        return Vec::new();
    }
    rules
        .feats
        .iter()
        .map(|feat| FeatRow {
            id: feat.id.clone(),
            name: feat.name.clone(),
            description: feat.description.clone(),
            unmet: rules
                .feats
                .unmet_prerequisites(&feat.id, &sheet, rules)
                .iter()
                .map(|u| describe_prerequisite(&u.prerequisite, rules))
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(slug: &str) -> ContentId {
        ContentId::new(slug).unwrap_or_else(|_| panic!("valid id"))
    }

    #[test]
    fn test_slug_from_name_with_various_names_is_valid_content_id() {
        let cases = [
            ("Ada", "ada"),
            ("  Sir Ada-Lovelace!  ", "sir_ada_lovelace"),
            ("Zoe 2", "zoe_2"),
            ("!!!", "hero"),
            ("Bj\u{f6}rn", "bj_rn"),
        ];
        for (name, expected) in cases {
            let slug = slug_from_name(name);
            assert_eq!(slug, expected, "{name:?}");
            assert!(ContentId::new(slug).is_ok());
        }
    }

    #[test]
    fn test_edit_adjust_respects_budget_bounds_and_gates_next() {
        let mut draft = CreationDraft::default();
        // Cannot go below the minimum.
        draft.edit(CreationEdit::Adjust(0, false));
        assert_eq!(draft.scores[0], 8);
        assert!(!draft.can_decrease(0));
        // Spend the whole budget on the first three attributes (15 costs 9).
        for index in 0..3 {
            for _ in 0..7 {
                draft.edit(CreationEdit::Adjust(index, true));
            }
        }
        assert_eq!(&draft.scores[..4], &[15, 15, 15, 8]);
        assert_eq!(draft.points_remaining(), 0);
        assert!(!draft.can_increase(3));
        assert!(!draft.can_increase(0), "at the maximum");
        draft.edit(CreationEdit::Adjust(0, false));
        assert_eq!(draft.points_remaining(), 2);
        assert!(draft.can_increase(3));

        // Next is blocked until the step is complete.
        draft.edit(CreationEdit::Next);
        assert_eq!(draft.step, CreationStep::Name);
        draft.edit(CreationEdit::SetName("Ada".into()));
        draft.edit(CreationEdit::Next);
        assert_eq!(draft.step, CreationStep::Race);
        draft.edit(CreationEdit::Next);
        assert_eq!(draft.step, CreationStep::Race);
        draft.edit(CreationEdit::Back);
        assert_eq!(draft.step, CreationStep::Name);
    }

    #[test]
    fn test_command_with_complete_draft_builds_unique_create_command() {
        let mut draft = CreationDraft::default();
        assert_eq!(draft.command(|_| false), Err(CreationError::Name));
        draft.edit(CreationEdit::SetName(" Ada Lovelace ".into()));
        assert_eq!(draft.command(|_| false), Err(CreationError::Race));
        draft.edit(CreationEdit::SetRace(id("human")));
        assert_eq!(draft.command(|_| false), Err(CreationError::Class));
        draft.edit(CreationEdit::SetClass(id("knight")));
        draft.edit(CreationEdit::SetAlignment(Alignment::Good));
        let Ok(BuildCommand::CreateCharacter {
            id: new_id,
            name,
            alignment,
            join_party,
            ..
        }) = draft.command(|slug| slug == "ada_lovelace")
        else {
            panic!("expected a create command");
        };
        assert_eq!(new_id.as_str(), "ada_lovelace_2");
        assert_eq!(name, "Ada Lovelace");
        assert_eq!(alignment, Alignment::Good);
        assert!(join_party);
    }

    #[test]
    fn test_creation_draft_propagates_sex_alignment_and_description_to_command() {
        let mut draft = CreationDraft::default();
        draft.edit(CreationEdit::SetName("Seraphine".into()));
        draft.edit(CreationEdit::SetSex(Sex::Female));
        draft.edit(CreationEdit::SetDescription(
            "x".repeat(MAX_DESCRIPTION_CHARS + 25),
        ));
        assert_eq!(draft.description.chars().count(), MAX_DESCRIPTION_CHARS);

        draft.edit(CreationEdit::SetDescription(
            "  Healer of the dawn.  ".into(),
        ));
        draft.edit(CreationEdit::SetPortrait(Some(
            "assets/portraits/seraphine.png".into(),
        )));
        draft.edit(CreationEdit::SetModel(Some(id("hero_cleric"))));
        draft.edit(CreationEdit::SetRace(id("human")));
        draft.edit(CreationEdit::SetClass(id("cleric")));
        draft.edit(CreationEdit::SetAlignment(Alignment::Good));

        let Ok(BuildCommand::CreateCharacter {
            sex,
            alignment,
            description,
            portrait_path,
            model_id,
            ..
        }) = draft.command(|_| false)
        else {
            panic!("expected a create command");
        };
        assert_eq!(sex, Sex::Female);
        assert_eq!(alignment, Alignment::Good);
        assert_eq!(description, "Healer of the dawn.");
        assert_eq!(
            portrait_path.as_deref(),
            Some("assets/portraits/seraphine.png")
        );
        assert_eq!(model_id, Some(id("hero_cleric")));
    }
}
