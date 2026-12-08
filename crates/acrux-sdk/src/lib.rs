// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Campaign content database, RON loader, GLB asset builder, and validator for Acrux.

pub mod database;
mod glb_bin;
pub mod glb_builder;
pub mod validation;
mod validation_areas;

pub use database::{ContentDatabase, DatabaseError};
pub use glb_builder::{build_rigged_avatar_glb, build_static_mesh_glb, write_test_campaign_glbs};
pub use validation::{CampaignValidationError, Severity, Validator};
