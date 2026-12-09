// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shared RON loading for the character rule databases.

use crate::types::ContentId;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

/// Errors produced while loading or validating a rule database.
#[derive(Error, Debug)]
pub enum RulesError {
    /// The file could not be read.
    #[error("Failed to read '{path}': {source}")]
    Io {
        /// File path.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
    /// The RON text did not match the schema.
    #[error("Failed to parse rule RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
    /// Two entries share an identifier.
    #[error("Duplicate id '{0}'")]
    Duplicate(ContentId),
    /// An entry broke a rule of its schema.
    #[error("Invalid entry '{id}': {reason}")]
    Invalid {
        /// Offending entry.
        id: ContentId,
        /// What is wrong.
        reason: String,
    },
}

/// Parses a RON list into a map keyed by `id_of`, rejecting duplicate keys.
pub(crate) fn parse_keyed<T: DeserializeOwned>(
    text: &str,
    id_of: impl Fn(&T) -> &ContentId,
) -> Result<BTreeMap<ContentId, T>, RulesError> {
    let entries: Vec<T> = ron::from_str(text)?;
    let mut map = BTreeMap::new();
    for entry in entries {
        let id = id_of(&entry).clone();
        if map.insert(id.clone(), entry).is_some() {
            return Err(RulesError::Duplicate(id));
        }
    }
    Ok(map)
}

pub(crate) fn read(path: &Path) -> Result<String, RulesError> {
    std::fs::read_to_string(path).map_err(|source| RulesError::Io {
        path: path.display().to_string(),
        source,
    })
}
