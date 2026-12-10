// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Sandboxed Rhai scripting host.
//!
//! Campaign `.rhai` files are compiled once into a [`ScriptLibrary`]. Hooks and
//! conditions run against a read-only [`ScriptWorld`] snapshot and produce a
//! [`ScriptOutcome`] of queued [`ScriptCommand`]s; scripts never mutate game
//! state themselves.

pub mod context;
pub mod engine;
pub mod error;
pub mod library;

pub use context::{
    ScriptCommand, ScriptContext, ScriptEvent, ScriptOutcome, ScriptValue, ScriptWorld,
};
pub use engine::{SandboxLimits, SyntaxDiagnostic, check_syntax, sandboxed_engine};
pub use error::ScriptError;
pub use library::ScriptLibrary;
