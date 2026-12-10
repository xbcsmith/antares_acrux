// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Campaign content database, RON loader, GLB and WAV asset builders,
//! validator, packager, and campaign editing model for Acrux. The visual
//! Campaign Builder lives in `gui`, behind the `gui` feature.

pub mod database;
pub mod editor;
mod glb_bin;
pub mod glb_builder;
#[cfg(feature = "gui")]
pub mod gui;
pub mod packager;
pub mod scaffold;
pub mod validation;
mod validation_ai;
mod validation_areas;
mod validation_builds;
mod validation_companions;
mod validation_error;
mod validation_nav_geometry;
mod validation_navmesh;
mod validation_rules;
mod validation_scripts;
mod validation_session;
mod validation_stronghold;
pub mod wav_builder;

pub use database::{ContentDatabase, DatabaseError};
pub use glb_builder::{build_rigged_avatar_glb, build_static_mesh_glb, write_test_campaign_glbs};
pub use packager::{CampaignPackager, PackageError, PackageManifest};
pub use scaffold::{CampaignSpec, ScaffoldError, init_campaign};
pub use validation::{CampaignValidationError, Severity, Validator};
pub use wav_builder::{encode_wav_pcm16_mono, write_test_campaign_audio};
