// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Validates the unsaved working copy by running the real loader and
//! [`Validator`] over a scratch copy of the campaign.

use super::EditorError;
use super::project::{EditorProject, write_atomic};
use crate::database::ContentDatabase;
use crate::validation::{Severity, Validator};
use std::fs;
use std::path::Path;

/// One validator or loader finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Error or warning.
    pub severity: Severity,
    /// Human-readable description.
    pub message: String,
    /// Whether this finding is a missing NPC service dialogue action.
    pub is_missing_npc_service_action: bool,
    /// Whether this finding is an untriggered NPC combat switch warning.
    pub is_untriggered_npc_combat_switch: bool,
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), EditorError> {
    let io = |path: &Path, source| EditorError::Io {
        path: path.display().to_string(),
        source,
    };
    fs::create_dir_all(to).map_err(|e| io(to, e))?;
    for entry in fs::read_dir(from).map_err(|e| io(from, e))? {
        let entry = entry.map_err(|e| io(from, e))?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let kind = entry.file_type().map_err(|e| io(&entry.path(), e))?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &target).map_err(|e| io(&target, e))?;
        }
    }
    Ok(())
}

/// Loads and validates the campaign as it would be after saving.
///
/// A campaign that cannot be loaded yields a single error finding.
///
/// # Errors
///
/// Returns [`EditorError`] if an edited document is invalid or the scratch copy
/// cannot be written.
///
/// # Examples
///
/// ```no_run
/// use acrux_sdk::editor::{EditorProject, validate::validate_project};
///
/// let project = EditorProject::open(std::path::Path::new("data/test_campaign"))?;
/// for finding in validate_project(&project)? {
///     println!("[{}] {}", finding.severity, finding.message);
/// }
/// # Ok::<(), acrux_sdk::editor::EditorError>(())
/// ```
pub fn validate_project(project: &EditorProject) -> Result<Vec<Finding>, EditorError> {
    let writes = project.pending_writes()?;
    let scratch = tempfile::tempdir().map_err(|source| EditorError::Io {
        path: "temporary directory".to_string(),
        source,
    })?;
    copy_tree(project.root(), scratch.path())?;
    for (relative, text) in writes {
        let path = scratch.path().join(&relative);
        match text {
            Some(text) => write_atomic(&path, &text)?,
            None => match fs::remove_file(&path) {
                Err(source) if source.kind() != std::io::ErrorKind::NotFound => {
                    return Err(EditorError::Io {
                        path: relative,
                        source,
                    });
                }
                _ => {}
            },
        }
    }

    let db = match ContentDatabase::load_campaign(scratch.path()) {
        Ok(db) => db,
        Err(err) => {
            return Ok(vec![Finding {
                severity: Severity::Error,
                message: err.to_string(),
                is_missing_npc_service_action: false,
                is_untriggered_npc_combat_switch: false,
            }]);
        }
    };
    Ok(Validator::new(&db)
        .validate_all()
        .iter()
        .map(|finding| Finding {
            severity: finding.severity(),
            message: finding.to_string(),
            is_missing_npc_service_action: matches!(
                finding,
                crate::validation::CampaignValidationError::MissingNpcServiceAction { .. }
            ),
            is_untriggered_npc_combat_switch: matches!(
                finding,
                crate::validation::CampaignValidationError::UntriggeredNpcCombatSwitch { .. }
            ),
        })
        .collect())
}
