// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! 3D navigation mesh and crowd steering subsystem (implemented in Phase 3).

pub mod formation;

use thiserror::Error;

/// Errors returned by the navigation subsystem.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum NavError {
    /// Navigation mesh has not been built yet.
    #[error("Navigation mesh is not built")]
    NotBuilt,
}
