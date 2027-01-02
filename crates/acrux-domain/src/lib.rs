// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Engine-independent domain types and RPG data definitions for Acrux.
//!
//! This crate intentionally has zero `bevy` dependencies so it can be shared
//! across simulation, terrain generation, SDK validation, CLI, and GUI tools.

pub mod ai;
pub mod areas;
pub mod audio;
pub mod automap;
pub mod banter;
pub mod campaign;
pub mod character;
pub mod classes;
pub mod combat;
pub mod companion;
pub mod conditions;
pub mod config;
pub mod dialogue;
pub mod feats;
pub mod formation;
pub mod interaction;
pub mod inventory;
pub mod items;
pub mod journal;
pub mod levels;
pub mod magic;
pub mod models;
pub mod multiclass;
pub mod npc;
pub mod party;
pub mod path_security;
pub mod point_buy;
pub mod procedural;
pub mod proficiency;
pub mod progression;
pub mod quest;
pub mod races;
pub mod reputation;
pub mod resources;
pub mod roster;
pub mod rules;
pub mod rules_loader;
pub mod scripting;
pub mod skill_checks;
pub mod skill_resolver;
pub mod skills;
pub mod stats;
pub mod stronghold;
pub mod system_rules;
pub mod tactics;
pub mod timestamp;
pub mod transactions;
pub mod types;
