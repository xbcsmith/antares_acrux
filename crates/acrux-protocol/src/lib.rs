// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Command and event protocol types for Acrux simulation boundaries.

pub mod combat;
mod command;
pub mod economy;
mod event;
pub mod save;
pub mod script;
pub mod snapshot;

pub use command::GameCommand;
pub use event::GameEvent;
pub use script::ScriptNotice;
