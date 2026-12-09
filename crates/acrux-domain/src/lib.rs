// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Engine-independent domain types and RPG data definitions for Acrux.
//!
//! This crate intentionally has zero `bevy` dependencies so it can be shared
//! across simulation, terrain generation, SDK validation, CLI, and GUI tools.

pub mod ai;
pub mod areas;
pub mod audio;
pub mod campaign;
pub mod config;
pub mod formation;
pub mod interaction;
pub mod models;
pub mod party;
pub mod path_security;
pub mod types;
