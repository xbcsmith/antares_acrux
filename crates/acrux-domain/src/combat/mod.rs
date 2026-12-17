// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Gridless tactical combat rules: dice math, turn resources, movement
//! budgets, opportunity attacks, cover, areas of effect, monsters, and loot.
//!
//! Everything here is pure and deterministic. Randomness comes from a
//! caller-supplied [`dice::DiceRoller`], and line-of-sight rays are cast by the
//! host and passed in as results.

pub mod aoe;
pub mod cover;
pub mod dice;
pub mod loot;
pub mod math;
pub mod monster;
pub mod movement;
pub mod opportunity;
pub mod turn;
