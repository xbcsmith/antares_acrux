// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Sandboxed scripting host placeholder (implemented in Phase 5).

use thiserror::Error;

/// Errors returned by the Acrux scripting subsystem.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ScriptError {
    /// The scripting runtime has not been initialized yet.
    #[error("Scripting runtime is not initialized")]
    NotInitialized,
}
