// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The script-visible `ctx` object, world snapshot trait, and queued commands.
//!
//! Scripts never mutate game state. Every write is appended to a command
//! queue, and reads observe an overlay of the run's own queued writes on top of
//! the [`ScriptWorld`] snapshot.
//!
//! World reads are resolved lazily. A read that has not been fetched yet
//! aborts the run with an uncatchable terminate signal; the host answers it
//! from the [`ScriptWorld`] and replays the run from the start. Runs are
//! deterministic and side-effect free, so replay is transparent to scripts.

use acrux_domain::journal::JournalCategory;
use acrux_domain::types::ContentId;
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use rhai::{Array, Dynamic, Engine, EvalAltResult, ImmutableString, Map, Position};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Maximum number of commands one script run may queue.
pub const MAX_QUEUED_COMMANDS: usize = 256;

type RhaiError = Box<EvalAltResult>;

/// Read-only snapshot of game state supplied by the simulation.
pub trait ScriptWorld {
    /// Value of a boolean flag (`false` when unset).
    fn flag(&self, flag: &str) -> bool;
    /// Zero-based stage of an active quest, `None` when not active.
    fn quest_stage(&self, quest: &ContentId) -> Option<usize>;
    /// Number of `item` held by the party.
    fn item_count(&self, item: &ContentId) -> u32;
    /// Gold held by the party.
    fn gold(&self) -> u64;
    /// Best party member's value for `skill`.
    fn skill_value(&self, skill: &ContentId) -> i32;
    /// Tier of the stronghold building in `slot`, or the highest tier of any
    /// building when `slot` is `None`. `0` without a stronghold.
    fn stronghold_tier(&self, slot: Option<&ContentId>) -> u32;
}

/// A value carried in a [`ScriptEvent`].
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptValue {
    /// String value.
    Str(String),
    /// Integer value.
    Int(i64),
    /// Floating point value.
    Float(f64),
    /// Boolean value.
    Bool(bool),
}

/// Event data handed to a hook as a Rhai object map (`#{ key: value }`).
///
/// # Examples
///
/// ```
/// use acrux_script::{ScriptEvent, ScriptValue};
///
/// let event = ScriptEvent::new().with_str("who", "hero").with_int("damage", 4);
/// assert_eq!(event.get("damage"), Some(&ScriptValue::Int(4)));
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScriptEvent {
    values: BTreeMap<String, ScriptValue>,
}

impl ScriptEvent {
    /// Creates an empty event.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a string entry.
    #[must_use]
    pub fn with_str(mut self, key: &str, v: impl Into<String>) -> Self {
        self.values.insert(key.into(), ScriptValue::Str(v.into()));
        self
    }

    /// Adds an integer entry.
    #[must_use]
    pub fn with_int(mut self, key: &str, v: i64) -> Self {
        self.values.insert(key.into(), ScriptValue::Int(v));
        self
    }

    /// Adds a float entry.
    #[must_use]
    pub fn with_float(mut self, key: &str, v: f64) -> Self {
        self.values.insert(key.into(), ScriptValue::Float(v));
        self
    }

    /// Adds a boolean entry.
    #[must_use]
    pub fn with_bool(mut self, key: &str, v: bool) -> Self {
        self.values.insert(key.into(), ScriptValue::Bool(v));
        self
    }

    /// Looks up an entry.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&ScriptValue> {
        self.values.get(key)
    }

    pub(crate) fn to_map(&self) -> Map {
        self.values
            .iter()
            .map(|(k, v)| {
                let value = match v {
                    ScriptValue::Str(s) => Dynamic::from(s.clone()),
                    ScriptValue::Int(i) => Dynamic::from(*i),
                    ScriptValue::Float(f) => Dynamic::from(*f),
                    ScriptValue::Bool(b) => Dynamic::from(*b),
                };
                (k.as_str().into(), value)
            })
            .collect()
    }
}

/// A mutation requested by a script, applied later by the simulation.
///
/// Entity references (`target`, `door`, `waypoint`, `companion`, `speaker`,
/// hostiles) are opaque strings resolved by the simulation.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptCommand {
    /// Set a boolean flag.
    SetFlag {
        /// Flag name.
        flag: String,
        /// New value.
        value: bool,
    },
    /// Start a quest.
    StartQuest {
        /// Quest identifier.
        quest_id: ContentId,
    },
    /// Complete the quest's current stage.
    AdvanceQuest {
        /// Quest identifier.
        quest_id: ContentId,
    },
    /// Give items to the party.
    GiveItem {
        /// Item identifier.
        item_id: ContentId,
        /// Quantity.
        quantity: u32,
    },
    /// Take items from the party.
    TakeItem {
        /// Item identifier.
        item_id: ContentId,
        /// Quantity.
        quantity: u32,
    },
    /// Give gold to the party.
    GiveGold {
        /// Amount of gold.
        amount: u64,
    },
    /// Spawn an actor.
    SpawnActor {
        /// Actor definition identifier.
        definition_id: ContentId,
        /// Spawn waypoint.
        waypoint: String,
        /// Optional tag for later reference.
        tag: Option<String>,
    },
    /// Remove an actor.
    DespawnActor {
        /// Actor reference.
        target: String,
    },
    /// Walk an actor to a waypoint.
    MoveToWaypoint {
        /// Actor reference.
        target: String,
        /// Destination waypoint.
        waypoint: String,
    },
    /// Show a bark line.
    Bark {
        /// Speaker reference.
        speaker: String,
        /// Line text.
        text: String,
    },
    /// Lock or unlock a door.
    SetDoorLocked {
        /// Door reference.
        door: String,
        /// Whether the door is locked.
        locked: bool,
    },
    /// Apply a condition to an actor.
    ApplyCondition {
        /// Actor reference.
        target: String,
        /// Condition identifier.
        condition_id: ContentId,
    },
    /// Change a companion's approval.
    ModifyCompanionApproval {
        /// Companion reference.
        companion: String,
        /// Approval change.
        delta: i32,
    },
    /// Start combat against the listed hostiles (empty means nearby hostiles).
    StartCombat {
        /// Hostile references.
        hostiles: Vec<String>,
    },
    /// Move the party to another area.
    TransitionArea {
        /// Destination area.
        area_id: ContentId,
        /// Optional arrival waypoint.
        waypoint: Option<String>,
    },
    /// Announce a stronghold siege (`ctx.trigger_siege()`).
    TriggerSiege {
        /// Siege identifier; `None` picks the first one defined.
        siege_id: Option<ContentId>,
    },
    /// Record a journal entry (`ctx.add_journal_entry(...)`).
    AddJournalEntry {
        /// Deduplication key.
        dedup_key: String,
        /// Entry category.
        category: JournalCategory,
        /// Entry title.
        title: String,
        /// Entry body text.
        body: String,
    },
    /// Reveal a fog-of-war region on the automap (`ctx.reveal_map(...)`).
    RevealMap {
        /// Area identifier.
        area_id: ContentId,
        /// World `[x, z]` center in meters.
        center: [f32; 2],
        /// Dungeon floor level.
        floor_level: i32,
        /// Reveal radius in meters.
        radius_m: f32,
    },
}

/// Commands queued by one script run, in order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScriptOutcome {
    /// Queued commands.
    pub commands: Vec<ScriptCommand>,
}

/// A world read that has not been fetched yet.
#[derive(Debug, Clone)]
pub(crate) enum Read {
    Flag(String),
    Quest(ContentId),
    Item(ContentId),
    Gold,
    Skill(ContentId),
    StrongholdTier(Option<ContentId>),
}

/// World values fetched so far, kept across replays.
#[derive(Debug, Clone, Default)]
pub(crate) struct ReadCache {
    flags: BTreeMap<String, bool>,
    quests: BTreeMap<ContentId, Option<usize>>,
    items: BTreeMap<ContentId, u32>,
    gold: Option<u64>,
    skills: BTreeMap<ContentId, i32>,
    tiers: BTreeMap<Option<ContentId>, u32>,
}

impl ReadCache {
    pub(crate) fn fill(&mut self, read: Read, world: &dyn ScriptWorld) {
        match read {
            Read::Flag(f) => {
                let v = world.flag(&f);
                self.flags.insert(f, v);
            }
            Read::Quest(q) => {
                let v = world.quest_stage(&q);
                self.quests.insert(q, v);
            }
            Read::Item(i) => {
                let v = world.item_count(&i);
                self.items.insert(i, v);
            }
            Read::Gold => self.gold = Some(world.gold()),
            Read::Skill(s) => {
                let v = world.skill_value(&s);
                self.skills.insert(s, v);
            }
            Read::StrongholdTier(slot) => {
                let v = world.stronghold_tier(slot.as_ref());
                self.tiers.insert(slot, v);
            }
        }
    }
}

#[derive(Debug)]
struct RunState {
    cache: ReadCache,
    missing: Option<Read>,
    commands: Vec<ScriptCommand>,
    rng: ChaCha8Rng,
    flags: BTreeMap<String, bool>,
    /// `true` = start, `false` = advance, applied in order over the base stage.
    quest_ops: BTreeMap<ContentId, Vec<bool>>,
    item_delta: BTreeMap<ContentId, i64>,
    gold_delta: i64,
}

impl RunState {
    fn need(&mut self, read: Read) -> RhaiError {
        self.missing = Some(read);
        EvalAltResult::ErrorTerminated(Dynamic::UNIT, Position::NONE).into()
    }
}

/// The `ctx` object passed to scripts. Cheap to clone; all clones share state.
///
/// Scripts call its methods (`ctx.set_flag("a", true)`, `ctx.bark(..)`);
/// every write is queued as a [`ScriptCommand`].
#[derive(Debug, Clone)]
pub struct ScriptContext {
    state: Arc<Mutex<RunState>>,
}

/// State recovered from a finished (or aborted) run attempt.
pub(crate) struct Finished {
    pub cache: ReadCache,
    pub missing: Option<Read>,
    pub commands: Vec<ScriptCommand>,
}

fn rt_err(msg: impl Into<String>) -> RhaiError {
    EvalAltResult::ErrorRuntime(Dynamic::from(msg.into()), Position::NONE).into()
}

fn id(raw: &ImmutableString) -> Result<ContentId, RhaiError> {
    ContentId::new(raw.as_str()).map_err(|e| rt_err(format!("invalid id `{raw}`: {e}")))
}

fn qty(raw: i64) -> Result<u32, RhaiError> {
    u32::try_from(raw).map_err(|_| rt_err(format!("invalid quantity {raw}")))
}

impl ScriptContext {
    pub(crate) fn new(cache: ReadCache, seed: u64) -> Self {
        Self {
            state: Arc::new(Mutex::new(RunState {
                cache,
                missing: None,
                commands: Vec::new(),
                rng: ChaCha8Rng::seed_from_u64(seed),
                flags: BTreeMap::new(),
                quest_ops: BTreeMap::new(),
                item_delta: BTreeMap::new(),
                gold_delta: 0,
            })),
        }
    }

    pub(crate) fn finish(&self) -> Finished {
        let mut s = self.st();
        Finished {
            cache: std::mem::take(&mut s.cache),
            missing: s.missing.take(),
            commands: std::mem::take(&mut s.commands),
        }
    }

    fn st(&self) -> MutexGuard<'_, RunState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn push(&self, cmd: ScriptCommand) -> Result<(), RhaiError> {
        let mut s = self.st();
        if s.commands.len() >= MAX_QUEUED_COMMANDS {
            return Err(
                EvalAltResult::ErrorDataTooLarge("queued commands".into(), Position::NONE).into(),
            );
        }
        s.commands.push(cmd);
        Ok(())
    }

    fn get_flag(&self, name: &str) -> Result<bool, RhaiError> {
        let mut s = self.st();
        if let Some(v) = s.flags.get(name) {
            return Ok(*v);
        }
        match s.cache.flags.get(name) {
            Some(v) => Ok(*v),
            None => Err(s.need(Read::Flag(name.to_string()))),
        }
    }

    fn quest_stage(&self, quest: &ContentId) -> Result<i64, RhaiError> {
        let mut s = self.st();
        let Some(base) = s.cache.quests.get(quest).copied() else {
            return Err(s.need(Read::Quest(quest.clone())));
        };
        let mut stage = base;
        for start in s.quest_ops.get(quest).into_iter().flatten() {
            stage = match (*start, stage) {
                (true, None) => Some(0),
                (false, Some(n)) => Some(n + 1),
                (_, other) => other,
            };
        }
        Ok(stage.map_or(-1, |n| i64::try_from(n).unwrap_or(i64::MAX)))
    }

    fn item_count(&self, item: &ContentId) -> Result<i64, RhaiError> {
        let mut s = self.st();
        let Some(base) = s.cache.items.get(item).copied() else {
            return Err(s.need(Read::Item(item.clone())));
        };
        let delta = s.item_delta.get(item).copied().unwrap_or(0);
        Ok((i64::from(base) + delta).max(0))
    }

    fn gold(&self) -> Result<i64, RhaiError> {
        let mut s = self.st();
        let Some(base) = s.cache.gold else {
            return Err(s.need(Read::Gold));
        };
        let total = i64::try_from(base)
            .unwrap_or(i64::MAX)
            .saturating_add(s.gold_delta);
        Ok(total.max(0))
    }

    fn stronghold_tier(&self, slot: Option<ContentId>) -> Result<i64, RhaiError> {
        let mut s = self.st();
        match s.cache.tiers.get(&slot) {
            Some(v) => Ok(i64::from(*v)),
            None => Err(s.need(Read::StrongholdTier(slot))),
        }
    }

    fn roll_skill_check(&self, skill: &ContentId, dc: i64) -> Result<bool, RhaiError> {
        let mut s = self.st();
        let Some(value) = s.cache.skills.get(skill).copied() else {
            return Err(s.need(Read::Skill(skill.clone())));
        };
        let roll: i64 = s.rng.random_range(1..=20);
        Ok(roll + i64::from(value) >= dc)
    }

    fn give_item(&self, item: ContentId, quantity: u32) -> Result<(), RhaiError> {
        *self.st().item_delta.entry(item.clone()).or_insert(0) += i64::from(quantity);
        self.push(ScriptCommand::GiveItem {
            item_id: item,
            quantity,
        })
    }

    fn take_item(&self, item: ContentId, quantity: u32) -> Result<(), RhaiError> {
        *self.st().item_delta.entry(item.clone()).or_insert(0) -= i64::from(quantity);
        self.push(ScriptCommand::TakeItem {
            item_id: item,
            quantity,
        })
    }
}

fn quest_op(ctx: &ScriptContext, quest: &ImmutableString, start: bool) -> Result<(), RhaiError> {
    let quest_id = id(quest)?;
    ctx.st()
        .quest_ops
        .entry(quest_id.clone())
        .or_default()
        .push(start);
    ctx.push(if start {
        ScriptCommand::StartQuest { quest_id }
    } else {
        ScriptCommand::AdvanceQuest { quest_id }
    })
}

type S = ImmutableString;

/// Registers the `ScriptContext` type and its script API on `engine`.
#[allow(clippy::too_many_lines)]
pub(crate) fn register_api(engine: &mut Engine) {
    engine.register_type_with_name::<ScriptContext>("ScriptContext");

    engine.register_fn("get_flag", |c: ScriptContext, n: S| c.get_flag(n.as_str()));
    engine.register_fn("set_flag", |c: ScriptContext, n: S, v: bool| {
        c.st().flags.insert(n.to_string(), v);
        c.push(ScriptCommand::SetFlag {
            flag: n.to_string(),
            value: v,
        })
    });
    engine.register_fn("quest_stage", |c: ScriptContext, q: S| {
        c.quest_stage(&id(&q)?)
    });
    engine.register_fn("start_quest", |c: ScriptContext, q: S| {
        quest_op(&c, &q, true)
    });
    engine.register_fn("advance_quest", |c: ScriptContext, q: S| {
        quest_op(&c, &q, false)
    });
    engine.register_fn("roll_skill_check", |c: ScriptContext, s: S, dc: i64| {
        c.roll_skill_check(&id(&s)?, dc)
    });
    engine.register_fn(
        "has_item",
        |c: ScriptContext, i: S| -> Result<bool, RhaiError> { Ok(c.item_count(&id(&i)?)? >= 1) },
    );
    engine.register_fn(
        "has_item",
        |c: ScriptContext, i: S, q: i64| -> Result<bool, RhaiError> {
            Ok(c.item_count(&id(&i)?)? >= i64::from(qty(q)?))
        },
    );
    engine.register_fn(
        "give_item",
        |c: ScriptContext, i: S, q: i64| -> Result<(), RhaiError> { c.give_item(id(&i)?, qty(q)?) },
    );
    engine.register_fn(
        "take_item",
        |c: ScriptContext, i: S, q: i64| -> Result<(), RhaiError> { c.take_item(id(&i)?, qty(q)?) },
    );
    engine.register_fn("gold", |c: ScriptContext| c.gold());
    engine.register_fn("give_gold", |c: ScriptContext, amount: i64| {
        let amount =
            u64::try_from(amount).map_err(|_| rt_err(format!("invalid gold amount {amount}")))?;
        {
            let mut st = c.st();
            st.gold_delta = st
                .gold_delta
                .saturating_add(i64::try_from(amount).unwrap_or(i64::MAX));
        }
        c.push(ScriptCommand::GiveGold { amount })
    });
    engine.register_fn("spawn_actor", |c: ScriptContext, d: S, w: S| {
        c.push(ScriptCommand::SpawnActor {
            definition_id: id(&d)?,
            waypoint: w.to_string(),
            tag: None,
        })
    });
    engine.register_fn("spawn_actor", |c: ScriptContext, d: S, w: S, t: S| {
        c.push(ScriptCommand::SpawnActor {
            definition_id: id(&d)?,
            waypoint: w.to_string(),
            tag: Some(t.to_string()),
        })
    });
    engine.register_fn("despawn_actor", |c: ScriptContext, t: S| {
        c.push(ScriptCommand::DespawnActor {
            target: t.to_string(),
        })
    });
    engine.register_fn("move_to_waypoint", |c: ScriptContext, t: S, w: S| {
        c.push(ScriptCommand::MoveToWaypoint {
            target: t.to_string(),
            waypoint: w.to_string(),
        })
    });
    engine.register_fn("bark", |c: ScriptContext, s: S, t: S| {
        c.push(ScriptCommand::Bark {
            speaker: s.to_string(),
            text: t.to_string(),
        })
    });
    engine.register_fn("set_door_locked", |c: ScriptContext, d: S, l: bool| {
        c.push(ScriptCommand::SetDoorLocked {
            door: d.to_string(),
            locked: l,
        })
    });
    engine.register_fn("apply_condition", |c: ScriptContext, t: S, cond: S| {
        c.push(ScriptCommand::ApplyCondition {
            target: t.to_string(),
            condition_id: id(&cond)?,
        })
    });
    engine.register_fn(
        "modify_companion_approval",
        |c: ScriptContext, who: S, delta: i64| {
            let delta = i32::try_from(delta)
                .map_err(|_| rt_err(format!("invalid approval delta {delta}")))?;
            c.push(ScriptCommand::ModifyCompanionApproval {
                companion: who.to_string(),
                delta,
            })
        },
    );
    engine.register_fn("start_combat", |c: ScriptContext| {
        c.push(ScriptCommand::StartCombat {
            hostiles: Vec::new(),
        })
    });
    engine.register_fn("start_combat", |c: ScriptContext, hostiles: Array| {
        let hostiles = hostiles
            .into_iter()
            .map(|h| {
                h.into_immutable_string()
                    .map(|s| s.to_string())
                    .map_err(|t| rt_err(format!("hostile must be a string, got {t}")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        c.push(ScriptCommand::StartCombat { hostiles })
    });
    engine.register_fn("transition_area", |c: ScriptContext, a: S| {
        c.push(ScriptCommand::TransitionArea {
            area_id: id(&a)?,
            waypoint: None,
        })
    });
    engine.register_fn("transition_area", |c: ScriptContext, a: S, w: S| {
        c.push(ScriptCommand::TransitionArea {
            area_id: id(&a)?,
            waypoint: Some(w.to_string()),
        })
    });
    engine.register_fn("stronghold_tier", |c: ScriptContext| {
        c.stronghold_tier(None)
    });
    engine.register_fn("stronghold_tier", |c: ScriptContext, slot: S| {
        c.stronghold_tier(Some(id(&slot)?))
    });
    engine.register_fn("trigger_siege", |c: ScriptContext| {
        c.push(ScriptCommand::TriggerSiege { siege_id: None })
    });
    engine.register_fn("trigger_siege", |c: ScriptContext, siege: S| {
        c.push(ScriptCommand::TriggerSiege {
            siege_id: Some(id(&siege)?),
        })
    });
    engine.register_fn(
        "add_journal_entry",
        |c: ScriptContext, dedup_key: S, category: S, title: S, body: S| {
            let category = match category.to_ascii_lowercase().as_str() {
                "quest" => JournalCategory::Quest,
                "exploration" => JournalCategory::Exploration,
                "people" => JournalCategory::People,
                "lore" => JournalCategory::Lore,
                _ => {
                    return Err(rt_err(format!(
                        "invalid journal category `{category}` (expected quest, exploration, people, or lore)"
                    )));
                }
            };
            c.push(ScriptCommand::AddJournalEntry {
                dedup_key: dedup_key.to_string(),
                category,
                title: title.to_string(),
                body: body.to_string(),
            })
        },
    );
    engine.register_fn(
        "reveal_map",
        |c: ScriptContext, area_id: S, x: f64, z: f64, floor_level: i64, radius_m: f64| {
            let floor_level = i32::try_from(floor_level)
                .map_err(|_| rt_err(format!("invalid floor_level {floor_level}")))?;
            c.push(ScriptCommand::RevealMap {
                area_id: id(&area_id)?,
                center: [x as f32, z as f32],
                floor_level,
                radius_m: radius_m as f32,
            })
        },
    );
}
