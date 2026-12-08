// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Visual campaign builder GUI placeholder (implemented in Phase 8).

/// Returns the crate version string for the campaign builder.
///
/// # Examples
///
/// ```
/// assert!(!acrux_builder::builder_version().is_empty());
/// ```
#[must_use]
pub fn builder_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
