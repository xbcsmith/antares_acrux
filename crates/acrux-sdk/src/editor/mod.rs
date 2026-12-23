// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The Campaign Builder's model: everything the GUI does, without a GUI.
//!
//! [`EditorProject`] holds the open campaign and its undo history; the other
//! modules implement the area tools, previews, model inspection, script wizard,
//! playtest launch, and workspace settings on top of it. None of them depend on
//! `egui`, so they are testable headlessly and usable from tools.

pub mod area;
pub mod dialogue_ops;
pub mod document;
pub mod gltf_info;
pub mod history;
pub mod model_templates;
pub mod playtest;
pub mod preview;
pub mod project;
pub mod schema;
pub mod validate;
pub mod view3d;
pub mod wizard;
pub mod workspace;

pub use project::EditorProject;

use thiserror::Error;

/// Errors from editing a campaign.
#[derive(Error, Debug)]
pub enum EditorError {
    /// The directory has no `campaign.ron`.
    #[error("'{0}' is not a campaign directory (no campaign.ron)")]
    NotACampaign(String),
    /// Reading or writing failed.
    #[error("I/O error on '{path}': {source}")]
    Io {
        /// Offending path.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
    /// A file on disk could not be parsed.
    #[error("Failed to parse '{file}': {message}")]
    Parse {
        /// Campaign-relative file.
        file: String,
        /// Parser message.
        message: String,
    },
    /// An edited document does not fit its schema.
    #[error("'{file}' is invalid: {message}")]
    Invalid {
        /// Campaign-relative file.
        file: String,
        /// What is wrong.
        message: String,
    },
    /// Not a valid content identifier.
    #[error("Invalid identifier: {0}")]
    InvalidId(String),
    /// A path leaves the campaign directory.
    #[error("Unsafe path: {0}")]
    UnsafePath(String),
    /// The identifier is taken.
    #[error("'{0}' already exists")]
    Exists(String),
    /// Something the operation needs is absent.
    #[error("Missing {0}")]
    Missing(String),
    /// A record operation on a single-struct file.
    #[error("{0} is not a list of records")]
    NotAList(&'static str),
}
