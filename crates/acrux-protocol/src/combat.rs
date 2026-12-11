// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Tactical combat commands and events (Phase 4).
//!
//! Combat is gridless and turn based. Commands act for whoever holds the
//! current turn, so they carry no actor identifier.

use acrux_domain::feats::{ManeuverKind, Metamagic};
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use serde::{Deserialize, Serialize};

/// Where a spell is aimed.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::WorldPos;
/// use acrux_protocol::combat::SpellAim;
///
/// let aim = SpellAim::Point(WorldPos::ZERO);
/// assert_eq!(aim, SpellAim::Point(WorldPos::ZERO));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SpellAim {
    /// A creature.
    Entity(EntityUid),
    /// A point on the ground or in the air.
    Point(WorldPos),
}

/// A command for the combatant whose turn it is.
///
/// # Examples
///
/// ```
/// use acrux_protocol::combat::CombatCommand;
///
/// let start = CombatCommand::Start { hostiles: Vec::new() };
/// assert_eq!(start, CombatCommand::Start { hostiles: Vec::new() });
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CombatCommand {
    /// Begin an encounter at everyone's current positions. An empty list
    /// engages every monster that is currently hostile.
    Start {
        /// Monsters to engage.
        hostiles: Vec<EntityUid>,
    },
    /// Walk toward a point, stopping when the movement budget runs out.
    Move {
        /// Destination in meters.
        target: WorldPos,
    },
    /// Spend the Action to double the movement budget this turn.
    Dash,
    /// Spend the Action so leaving melee reach provokes nothing this turn.
    Disengage,
    /// Attack with the equipped weapon.
    Attack {
        /// Creature to attack.
        target_uid: EntityUid,
    },
    /// Cast a known spell.
    CastSpell {
        /// Spell in `spells.ron`.
        spell_id: ContentId,
        /// Where it is aimed.
        aim: SpellAim,
        /// Metamagic applied to the cast; each must be known through a feat.
        #[serde(default)]
        metamagic: Vec<Metamagic>,
    },
    /// Make an attack with a feat maneuver (power attack, knockdown, cleave,
    /// sneak attack). The attack spends the maneuver's cost, or the weapon's
    /// when the maneuver is free.
    UseManeuver {
        /// Maneuver; the character must hold a feat granting it.
        maneuver: ManeuverKind,
        /// Creature to attack.
        target_uid: Option<EntityUid>,
    },
    /// Switch a stance maneuver (defensive stance) on or off.
    ToggleStance {
        /// Stance maneuver.
        maneuver: ManeuverKind,
    },
    /// Use a consumable from the backpack.
    UseItem {
        /// Backpack slot.
        inventory_index: usize,
        /// Creature to use it on; defaults to the user.
        target_uid: Option<EntityUid>,
    },
    /// End the current turn.
    EndTurn,
    /// Try to escape the encounter with the whole party.
    Flee,
}

/// One entry of the initiative order.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::EntityUid;
/// use acrux_protocol::combat::InitiativeSlot;
///
/// let slot = InitiativeSlot {
///     uid: EntityUid::new(),
///     name: "Goblin".to_string(),
///     initiative: 14,
///     is_party: false,
/// };
/// assert!(!slot.is_party);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InitiativeSlot {
    /// Combatant.
    pub uid: EntityUid,
    /// Display name.
    pub name: String,
    /// Initiative total.
    pub initiative: i32,
    /// Whether the combatant is on the party's side.
    pub is_party: bool,
}

/// Result of a spell or item on one creature.
///
/// # Examples
///
/// ```
/// use acrux_protocol::combat::EffectResult;
///
/// assert_eq!(EffectResult::Damage(7), EffectResult::Damage(7));
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EffectResult {
    /// The target shrugged off a hostile spell.
    Resisted,
    /// Hit points lost.
    Damage(u32),
    /// Hit points restored.
    Heal(u32),
    /// Condition inflicted.
    Condition(ContentId),
    /// Condition removed.
    Cure(ContentId),
    /// The target was immune to a condition.
    Immune(ContentId),
    /// A fallen creature rose with this many hit points.
    Resurrected(u32),
    /// The caster leapt to the aim point.
    Leaped,
    /// A timed buff started (not tracked inside an encounter).
    Buffed,
}

/// How an encounter ended.
///
/// # Examples
///
/// ```
/// use acrux_protocol::combat::CombatOutcome;
///
/// assert_ne!(CombatOutcome::Victory, CombatOutcome::Defeat);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CombatOutcome {
    /// Every hostile was defeated.
    Victory,
    /// The whole party fell.
    Defeat,
    /// The party escaped.
    Fled,
}

/// What a combat produced for the party.
///
/// # Examples
///
/// ```
/// use acrux_protocol::combat::CombatSummary;
///
/// assert_eq!(CombatSummary::default().experience, 0);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CombatSummary {
    /// Experience shared among the surviving party.
    pub experience: u32,
    /// Gold added to the party purse.
    pub gold: u32,
    /// Items placed in a backpack.
    pub items: Vec<ContentId>,
    /// Members who gained a level and the level reached.
    pub level_ups: Vec<(EntityUid, u32)>,
}

/// Something that happened in an encounter.
///
/// # Examples
///
/// ```
/// use acrux_protocol::combat::CombatEvent;
///
/// let event = CombatEvent::RoundStarted { round: 1 };
/// assert_eq!(event, CombatEvent::RoundStarted { round: 1 });
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CombatEvent {
    /// An encounter began.
    Started {
        /// Encounter identifier.
        encounter_uid: EntityUid,
        /// Initiative order, first to act first.
        order: Vec<InitiativeSlot>,
    },
    /// A creature entered an ongoing encounter.
    Joined {
        /// Creature.
        slot: InitiativeSlot,
        /// Position in the order.
        order_index: usize,
    },
    /// A new round began.
    RoundStarted {
        /// Round number from 1.
        round: u32,
    },
    /// A combatant's turn began.
    TurnStarted {
        /// Combatant.
        uid: EntityUid,
        /// Current round.
        round: u32,
        /// Movement budget this turn in meters.
        movement_budget_m: f32,
    },
    /// A combatant's turn ended.
    TurnEnded {
        /// Combatant.
        uid: EntityUid,
    },
    /// A combatant walked.
    Moved {
        /// Combatant.
        uid: EntityUid,
        /// Points walked, in order, ending at the new position.
        path: Vec<WorldPos>,
        /// Movement spent, in meters, including slope costs.
        spent_m: f32,
        /// Whether the budget cut the walk short of the target.
        truncated: bool,
    },
    /// Remaining turn resources changed.
    ResourcesChanged {
        /// Combatant.
        uid: EntityUid,
        /// Movement left in meters.
        movement_remaining_m: f32,
        /// Action available.
        action: bool,
        /// Bonus Action available.
        bonus_action: bool,
        /// Reaction available.
        reaction: bool,
    },
    /// A creature took an Opportunity Attack on someone leaving its reach.
    OpportunityAttack {
        /// Creature striking.
        attacker: EntityUid,
        /// Creature leaving.
        target: EntityUid,
    },
    /// An attack was rolled.
    AttackResolved {
        /// Attacker.
        attacker: EntityUid,
        /// Defender.
        target: EntityUid,
        /// Weapon or attack name.
        weapon: String,
        /// Natural d20 roll; `0` for area attacks that do not roll.
        natural: u8,
        /// Roll plus modifiers.
        total: i32,
        /// Armor class beaten, including cover.
        armor_class: i32,
        /// Whether it hit.
        hit: bool,
        /// Whether it was a critical hit.
        critical: bool,
        /// Damage dealt after resistance.
        damage: u32,
        /// Armor class bonus from cover.
        cover_bonus: i32,
        /// Attack bonus from elevation.
        elevation_bonus: i32,
        /// Whether the attack was made at range.
        ranged: bool,
    },
    /// A feat maneuver was used. The attack itself follows as
    /// `AttackResolved`.
    ManeuverUsed {
        /// User.
        uid: EntityUid,
        /// Maneuver.
        maneuver: ManeuverKind,
        /// Creature attacked.
        target: Option<EntityUid>,
    },
    /// A stance was switched on or off.
    StanceChanged {
        /// User.
        uid: EntityUid,
        /// Stance.
        maneuver: ManeuverKind,
        /// Whether it is now active.
        active: bool,
    },
    /// A spell was cast.
    SpellCast {
        /// Caster.
        caster: EntityUid,
        /// Spell.
        spell_id: ContentId,
        /// Where it was aimed.
        aim: SpellAim,
        /// Effects on each creature it touched.
        results: Vec<(EntityUid, Vec<EffectResult>)>,
    },
    /// A consumable was used.
    ItemUsed {
        /// User.
        uid: EntityUid,
        /// Item.
        item_id: ContentId,
        /// Creature it was used on.
        target: EntityUid,
        /// Effects on the target.
        results: Vec<EffectResult>,
    },
    /// Hit points changed.
    HealthChanged {
        /// Creature.
        uid: EntityUid,
        /// Hit points now.
        hp: u32,
        /// Maximum hit points.
        max_hp: u32,
    },
    /// A condition began or ended.
    ConditionChanged {
        /// Creature.
        uid: EntityUid,
        /// Condition.
        condition_id: ContentId,
        /// `true` when applied, `false` when removed or expired.
        applied: bool,
    },
    /// Damage over time or healing over time ticked at the end of a turn.
    OverTime {
        /// Creature.
        uid: EntityUid,
        /// Damage taken.
        damage: u32,
        /// Healing received.
        healing: u32,
    },
    /// A creature fell.
    ActorDied {
        /// Creature.
        uid: EntityUid,
    },
    /// A creature ran away and left the encounter.
    ActorFled {
        /// Creature.
        uid: EntityUid,
    },
    /// The encounter is over.
    Ended {
        /// Encounter identifier.
        encounter_uid: EntityUid,
        /// Result.
        outcome: CombatOutcome,
        /// Rewards.
        summary: CombatSummary,
    },
}
