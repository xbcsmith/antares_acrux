// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Exploration party banter (`banter.ron`) and its scheduler.

use crate::companion::ApprovalTier;
use crate::rules_loader::{RulesError, parse_keyed, read};
use crate::types::{ContentId, GameTime, TimeOfDay};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// One spoken line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BanterLine {
    /// Companion definition id or party member id of the speaker.
    pub speaker: ContentId,
    /// What is said.
    pub text: String,
}

/// When a banter exchange may play. Every present condition must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BanterTrigger {
    /// Areas it may play in; empty means any.
    #[serde(default)]
    pub areas: Vec<ContentId>,
    /// Required time-of-day period.
    #[serde(default)]
    pub time_of_day: Option<TimeOfDay>,
    /// Members that must all be in the active party.
    #[serde(default)]
    pub requires_members: Vec<ContentId>,
    /// Members that must not be in the active party.
    #[serde(default)]
    pub excludes_members: Vec<ContentId>,
    /// A companion that must have reached a tier.
    #[serde(default)]
    pub min_tier: Option<(ContentId, ApprovalTier)>,
    /// A global flag that must be set.
    #[serde(default)]
    pub requires_flag: Option<String>,
}

/// One entry of `banter.ron`.
///
/// # Examples
///
/// ```
/// use acrux_domain::banter::BanterDatabase;
///
/// let db = BanterDatabase::from_ron(
///     r#"[(id: "night_talk", lines: [(speaker: "sera", text: "Quiet tonight.")],
///          trigger: (areas: ["meadow"], time_of_day: Some(Night)), cooldown_minutes: 120)]"#,
/// )
/// .expect("valid");
/// assert_eq!(db.len(), 1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BanterDefinition {
    /// Identifier.
    pub id: ContentId,
    /// The exchange.
    pub lines: Vec<BanterLine>,
    /// When it may play.
    #[serde(default)]
    pub trigger: BanterTrigger,
    /// Game minutes before it may play again.
    #[serde(default)]
    pub cooldown_minutes: u32,
    /// Whether it plays at most once per game.
    #[serde(default)]
    pub once: bool,
    /// Higher priority wins when several are eligible.
    #[serde(default)]
    pub priority: i32,
}

/// What the scheduler needs to know about the game.
pub trait BanterContext {
    /// The current area.
    fn area(&self) -> Option<&ContentId>;
    /// The current time-of-day period.
    fn time_of_day(&self) -> TimeOfDay;
    /// Whether `id` is in the active party.
    fn has_member(&self, id: &ContentId) -> bool;
    /// Tier of the companion `id`, if it is one.
    fn tier(&self, id: &ContentId) -> Option<ApprovalTier>;
    /// Value of a global flag.
    fn flag(&self, flag: &str) -> bool;
}

/// Total game minutes since the start of day 1.
///
/// # Examples
///
/// ```
/// use acrux_domain::banter::game_minutes;
/// use acrux_domain::types::GameTime;
///
/// assert_eq!(game_minutes(GameTime { day: 2, hour: 1, minute: 5, second: 0 }), 1440 + 65);
/// ```
#[must_use]
pub fn game_minutes(time: GameTime) -> u64 {
    u64::from(time.day.saturating_sub(1)) * 1440
        + u64::from(time.hour) * 60
        + u64::from(time.minute)
}

/// Which banter has played, and when.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BanterState {
    /// Game minute each banter last played.
    #[serde(default)]
    pub last_played: BTreeMap<ContentId, u64>,
    /// Banter that has played at least once.
    #[serde(default)]
    pub played_once: BTreeSet<ContentId>,
}

impl BanterState {
    /// Notes that `id` played at `now`.
    pub fn record(&mut self, id: &ContentId, now: GameTime) {
        self.last_played.insert(id.clone(), game_minutes(now));
        self.played_once.insert(id.clone());
    }
}

impl BanterDefinition {
    fn eligible(&self, state: &BanterState, ctx: &dyn BanterContext, now: u64) -> bool {
        if self.once && state.played_once.contains(&self.id) {
            return false;
        }
        if let Some(last) = state.last_played.get(&self.id)
            && now < last.saturating_add(u64::from(self.cooldown_minutes))
        {
            return false;
        }
        let t = &self.trigger;
        (t.areas.is_empty() || ctx.area().is_some_and(|a| t.areas.contains(a)))
            && t.time_of_day.is_none_or(|tod| tod == ctx.time_of_day())
            && t.requires_members.iter().all(|m| ctx.has_member(m))
            && !t.excludes_members.iter().any(|m| ctx.has_member(m))
            && t.min_tier
                .as_ref()
                .is_none_or(|(id, min)| ctx.tier(id).is_some_and(|tier| tier >= *min))
            && t.requires_flag.as_deref().is_none_or(|f| ctx.flag(f))
    }
}

/// All banter definitions, keyed by identifier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BanterDatabase {
    entries: BTreeMap<ContentId, BanterDefinition>,
}

impl BanterDatabase {
    /// Parses a RON list of definitions and validates each one.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on parse failure, duplicates, or empty exchanges.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::banter::BanterDatabase;
    ///
    /// assert!(BanterDatabase::from_ron("[]").is_ok_and(|db| db.is_empty()));
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, RulesError> {
        let entries = parse_keyed(text, |entry: &BanterDefinition| &entry.id)?;
        for entry in entries.values() {
            if entry.lines.is_empty() {
                return Err(RulesError::Invalid {
                    id: entry.id.clone(),
                    reason: "banter has no lines".to_string(),
                });
            }
        }
        Ok(Self { entries })
    }

    /// Reads and parses a RON file.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on I/O, parse, or validation failure.
    pub fn load_from_file(path: &Path) -> Result<Self, RulesError> {
        Self::from_ron(&read(path)?)
    }

    /// Looks up one definition.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&BanterDefinition> {
        self.entries.get(id)
    }

    /// Iterates definitions in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &BanterDefinition> {
        self.entries.values()
    }

    /// Number of definitions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the database holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Picks the banter to play now: the highest priority among the eligible,
/// ties broken by the smallest id.
///
/// # Examples
///
/// ```
/// use acrux_domain::banter::{BanterContext, BanterDatabase, BanterState, next_banter};
/// use acrux_domain::companion::ApprovalTier;
/// use acrux_domain::types::{ContentId, GameTime, TimeOfDay};
///
/// struct Ctx;
/// impl BanterContext for Ctx {
///     fn area(&self) -> Option<&ContentId> { None }
///     fn time_of_day(&self) -> TimeOfDay { TimeOfDay::Night }
///     fn has_member(&self, _: &ContentId) -> bool { true }
///     fn tier(&self, _: &ContentId) -> Option<ApprovalTier> { None }
///     fn flag(&self, _: &str) -> bool { false }
/// }
///
/// let db = BanterDatabase::from_ron(r#"[(id: "a", lines: [(speaker: "x", text: "Hi")])]"#)
///     .expect("valid");
/// let picked = next_banter(&db, &BanterState::default(), &Ctx, GameTime::default());
/// assert_eq!(picked.map(|b| b.id.as_str()), Some("a"));
/// ```
#[must_use]
pub fn next_banter<'a>(
    db: &'a BanterDatabase,
    state: &BanterState,
    ctx: &dyn BanterContext,
    now: GameTime,
) -> Option<&'a BanterDefinition> {
    let minutes = game_minutes(now);
    let mut best: Option<&BanterDefinition> = None;
    // Iteration is in id order, so a strict comparison keeps the smallest id.
    for def in db.iter().filter(|d| d.eligible(state, ctx, minutes)) {
        if best.is_none_or(|b| def.priority > b.priority) {
            best = Some(def);
        }
    }
    best
}

#[cfg(test)]
#[allow(clippy::expect_used)] // Test setup failures should panic loudly.
mod tests {
    use super::*;

    struct Ctx {
        area: ContentId,
        tod: TimeOfDay,
        members: Vec<&'static str>,
        tier: ApprovalTier,
        flag: bool,
    }

    impl BanterContext for Ctx {
        fn area(&self) -> Option<&ContentId> {
            Some(&self.area)
        }
        fn time_of_day(&self) -> TimeOfDay {
            self.tod
        }
        fn has_member(&self, id: &ContentId) -> bool {
            self.members.contains(&id.as_str())
        }
        fn tier(&self, _: &ContentId) -> Option<ApprovalTier> {
            Some(self.tier)
        }
        fn flag(&self, _: &str) -> bool {
            self.flag
        }
    }

    fn ctx() -> Ctx {
        Ctx {
            area: ContentId::new("meadow").expect("slug"),
            tod: TimeOfDay::Night,
            members: vec!["roland", "sera"],
            tier: ApprovalTier::Warm,
            flag: false,
        }
    }

    fn pick(ron: &str, state: &BanterState, ctx: &Ctx, now: GameTime) -> Option<String> {
        let db = BanterDatabase::from_ron(ron).expect("valid banter");
        next_banter(&db, state, ctx, now).map(|b| b.id.as_str().to_string())
    }

    #[test]
    fn test_next_banter_trigger_conditions_gate_eligibility() {
        let line = r#"lines: [(speaker: "sera", text: "x")]"#;
        let cases = [
            ("areas: [\"meadow\"]", true),
            ("areas: [\"cave\"]", false),
            ("time_of_day: Some(Night)", true),
            ("time_of_day: Some(Dawn)", false),
            ("requires_members: [\"roland\", \"sera\"]", true),
            ("requires_members: [\"roland\", \"bram\"]", false),
            ("excludes_members: [\"bram\"]", true),
            ("excludes_members: [\"sera\"]", false),
            ("min_tier: Some((\"sera\", Warm))", true),
            ("min_tier: Some((\"sera\", Devoted))", false),
            ("requires_flag: Some(\"met\")", false),
        ];
        for (trigger, expect) in cases {
            let ron = format!(r#"[(id: "b", {line}, trigger: ({trigger}))]"#);
            let got = pick(&ron, &BanterState::default(), &ctx(), GameTime::default());
            assert_eq!(got.is_some(), expect, "{trigger}");
        }
        let mut with_flag = ctx();
        with_flag.flag = true;
        let ron = format!(r#"[(id: "b", {line}, trigger: (requires_flag: Some("met")))]"#);
        assert!(
            pick(
                &ron,
                &BanterState::default(),
                &with_flag,
                GameTime::default()
            )
            .is_some()
        );
    }

    #[test]
    fn test_next_banter_cooldown_and_once_follow_game_minutes() {
        let at = |hour| GameTime {
            day: 1,
            hour,
            minute: 0,
            second: 0,
        };
        let ron = r#"[(id: "b", lines: [(speaker: "sera", text: "x")], cooldown_minutes: 60)]"#;
        let mut state = BanterState::default();
        state.record(&ContentId::new("b").expect("slug"), at(9));
        assert_eq!(pick(ron, &state, &ctx(), at(9)), None);
        assert_eq!(
            pick(
                ron,
                &state,
                &ctx(),
                GameTime {
                    day: 1,
                    hour: 9,
                    minute: 59,
                    second: 0
                }
            ),
            None
        );
        assert_eq!(pick(ron, &state, &ctx(), at(10)).as_deref(), Some("b"));

        let once = r#"[(id: "b", lines: [(speaker: "sera", text: "x")], once: true)]"#;
        assert_eq!(pick(once, &state, &ctx(), at(20)), None);
    }

    #[test]
    fn test_next_banter_priority_then_id_picks_deterministically() {
        let ron = r#"[
            (id: "c", lines: [(speaker: "s", text: "x")], priority: 5),
            (id: "a", lines: [(speaker: "s", text: "x")], priority: 5),
            (id: "z", lines: [(speaker: "s", text: "x")], priority: 1),
        ]"#;
        let state = BanterState::default();
        assert_eq!(
            pick(ron, &state, &ctx(), GameTime::default()).as_deref(),
            Some("a")
        );
    }
}
