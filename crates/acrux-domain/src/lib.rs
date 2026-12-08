// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Engine-independent domain types and RPG data definitions for Acrux.
//!
//! This crate intentionally has zero `bevy` dependencies so it can be shared
//! across simulation, terrain generation, SDK validation, CLI, and GUI tools.

pub mod areas;
pub mod campaign;
pub mod models;
pub mod path_security;
pub mod types;
