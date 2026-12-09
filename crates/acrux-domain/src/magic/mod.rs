// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Spells (`data/spells.ron`), casting validation, and effect resolution.

mod casting;
mod types;

pub use casting::{
    Caster, EffectOutcome, SpellTargetState, fizzle_chance, resolve_spell, save_difficulty,
    validate_cast, validate_leap,
};
pub use types::{
    SavingThrow, Spell, SpellContext, SpellDatabase, SpellEffect, SpellError, SpellSchool,
    SpellTarget,
};
