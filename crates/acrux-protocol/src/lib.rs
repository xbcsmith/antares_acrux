// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Command and event protocol types for Acrux simulation boundaries.

mod command;
mod event;

pub use command::GameCommand;
pub use event::GameEvent;
