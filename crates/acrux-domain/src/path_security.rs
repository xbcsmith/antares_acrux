// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Path traversal and identifier validation guards for untrusted campaign paths.

use std::path::{Component, Path, PathBuf};
use thiserror::Error;

/// Errors returned when validating campaign-relative paths or identifiers.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum PathSecurityError {
    /// The provided path or name was empty or whitespace-only.
    #[error("Path cannot be empty")]
    Empty,
    /// An absolute path was provided where a relative path is required.
    #[error("Absolute path is not allowed: '{0}'")]
    Absolute(String),
    /// A parent directory traversal (`..`) segment was detected.
    #[error("Parent directory traversal is not allowed: '{0}'")]
    ParentTraversal(String),
    /// An identifier contained disallowed characters.
    #[error("Invalid identifier '{0}': expected [A-Za-z0-9_-]+")]
    InvalidIdentifier(String),
    /// A filename stem contained path separators or multiple components.
    #[error("Expected a single filename component, got '{0}'")]
    NotSingleComponent(String),
    /// Canonicalizing the path revealed a symlink escape outside the base directory.
    #[error("Resolved path '{resolved}' escapes campaign root '{base}'")]
    Escapes {
        /// Canonical base directory path.
        base: String,
        /// Canonical resolved target path.
        resolved: String,
    },
}

/// Validates that `candidate` is a safe relative path confined inside `base`.
///
/// Rejects empty paths, absolute paths, drive prefixes, and `..` components.
/// When both `base` and the resolved path exist on disk, canonicalizes both and
/// verifies the resolved path does not escape `base` via symlinks.
///
/// # Errors
///
/// Returns a [`PathSecurityError`] variant describing the security violation.
///
/// # Examples
///
/// ```
/// use std::path::Path;
/// use acrux_domain::path_security::validate_campaign_relative_path;
///
/// let safe = validate_campaign_relative_path(Path::new("data/test_campaign"), "assets/models/hero.glb");
/// assert!(safe.is_ok());
///
/// let unsafe_path = validate_campaign_relative_path(Path::new("data/test_campaign"), "../secret.glb");
/// assert!(unsafe_path.is_err());
/// ```
pub fn validate_campaign_relative_path(
    base: &Path,
    candidate: &str,
) -> Result<PathBuf, PathSecurityError> {
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return Err(PathSecurityError::Empty);
    }

    let candidate_path = Path::new(trimmed);
    if candidate_path.is_absolute() {
        return Err(PathSecurityError::Absolute(trimmed.to_string()));
    }

    for component in candidate_path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => {
                return Err(PathSecurityError::Absolute(trimmed.to_string()));
            }
            Component::ParentDir => {
                return Err(PathSecurityError::ParentTraversal(trimmed.to_string()));
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }

    let resolved = base.join(candidate_path);
    if base.exists()
        && resolved.exists()
        && let (Ok(canon_base), Ok(canon_resolved)) = (
            std::fs::canonicalize(base),
            std::fs::canonicalize(&resolved),
        )
        && !canon_resolved.starts_with(&canon_base)
    {
        return Err(PathSecurityError::Escapes {
            base: canon_base.display().to_string(),
            resolved: canon_resolved.display().to_string(),
        });
    }

    Ok(resolved)
}

/// Validates a single directory/campaign identifier (`^[A-Za-z0-9_-]+$`).
///
/// # Errors
///
/// Returns [`PathSecurityError::Empty`] or [`PathSecurityError::InvalidIdentifier`].
pub fn validate_identifier(id: &str) -> Result<(), PathSecurityError> {
    if id.is_empty() {
        return Err(PathSecurityError::Empty);
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(PathSecurityError::InvalidIdentifier(id.to_string()));
    }
    Ok(())
}

/// Validates that `name` is a single normal path component without separators.
///
/// # Errors
///
/// Returns [`PathSecurityError::Empty`] or [`PathSecurityError::NotSingleComponent`].
pub fn validate_filename_component(name: &str) -> Result<(), PathSecurityError> {
    if name.trim().is_empty() {
        return Err(PathSecurityError::Empty);
    }
    let mut comps = Path::new(name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(PathSecurityError::NotSingleComponent(name.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_campaign_relative_path_accepts_valid() {
        let result =
            validate_campaign_relative_path(Path::new("/tmp/campaign"), "assets/models/hero.glb");
        assert_eq!(
            result,
            Ok(PathBuf::from("/tmp/campaign/assets/models/hero.glb"))
        );
    }

    #[test]
    fn test_validate_campaign_relative_path_rejects_traversal_and_absolute() {
        assert_eq!(
            validate_campaign_relative_path(Path::new("/tmp/campaign"), ""),
            Err(PathSecurityError::Empty)
        );
        assert!(matches!(
            validate_campaign_relative_path(Path::new("/tmp/campaign"), "/etc/passwd"),
            Err(PathSecurityError::Absolute(_))
        ));
        assert!(matches!(
            validate_campaign_relative_path(Path::new("/tmp/campaign"), "assets/../../escape.glb"),
            Err(PathSecurityError::ParentTraversal(_))
        ));
    }

    #[test]
    fn test_validate_filename_component_cases() {
        assert!(validate_filename_component("slot_01").is_ok());
        assert!(validate_filename_component("dir/slot_01").is_err());
        assert!(validate_filename_component("..").is_err());
    }
}
