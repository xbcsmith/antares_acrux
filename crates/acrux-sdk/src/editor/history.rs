// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Undo and redo as snapshots of the documents an edit touched.

use super::document::DocKey;
use serde_json::Value;

/// Edits kept before the oldest is dropped.
pub const DEFAULT_LIMIT: usize = 200;

/// One document before and after an edit; `None` means it did not exist.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// The edited document.
    pub key: DocKey,
    /// Value before the edit.
    pub before: Option<Value>,
    /// Value after the edit.
    pub after: Option<Value>,
}

#[derive(Debug, Clone)]
struct Entry {
    changes: Vec<Change>,
    coalesce: Option<String>,
}

/// Undo and redo stacks.
///
/// # Examples
///
/// ```
/// use acrux_sdk::editor::history::History;
///
/// let mut history = History::default();
/// assert!(history.undo().is_none());
/// ```
#[derive(Debug, Clone)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    limit: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::with_limit(DEFAULT_LIMIT)
    }
}

impl History {
    /// A history keeping at most `limit` edits.
    #[must_use]
    pub fn with_limit(limit: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// Records an edit and discards the redo stack. Consecutive edits with the
    /// same `coalesce` key over the same documents become one step, so typing a
    /// name is a single undo.
    pub fn record(&mut self, changes: Vec<Change>, coalesce: Option<&str>) {
        if changes.is_empty() {
            return;
        }
        self.redo.clear();
        if let (Some(key), Some(last)) = (coalesce, self.undo.last_mut())
            && last.coalesce.as_deref() == Some(key)
            && last.changes.len() == changes.len()
            && last
                .changes
                .iter()
                .zip(&changes)
                .all(|(a, b)| a.key == b.key)
        {
            for (old, new) in last.changes.iter_mut().zip(changes) {
                old.after = new.after;
            }
            return;
        }
        self.undo.push(Entry {
            changes,
            coalesce: coalesce.map(str::to_owned),
        });
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
    }

    /// Ends the current coalescing run.
    pub fn seal(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.coalesce = None;
        }
    }

    /// Steps back, returning the values to restore.
    pub fn undo(&mut self) -> Option<Vec<(DocKey, Option<Value>)>> {
        let mut entry = self.undo.pop()?;
        entry.coalesce = None;
        let restore = entry
            .changes
            .iter()
            .map(|c| (c.key.clone(), c.before.clone()))
            .collect();
        self.redo.push(entry);
        Some(restore)
    }

    /// Steps forward again, returning the values to restore.
    pub fn redo(&mut self) -> Option<Vec<(DocKey, Option<Value>)>> {
        let entry = self.redo.pop()?;
        let restore = entry
            .changes
            .iter()
            .map(|c| (c.key.clone(), c.after.clone()))
            .collect();
        self.undo.push(entry);
        Some(restore)
    }

    /// Whether [`Self::undo`] would do anything.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether [`Self::redo`] would do anything.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn change(before: i32, after: i32) -> Vec<Change> {
        vec![Change {
            key: DocKey::Script("s".to_string()),
            before: Some(json!(before)),
            after: Some(json!(after)),
        }]
    }

    fn value(restore: Option<Vec<(DocKey, Option<Value>)>>) -> Option<Value> {
        restore.and_then(|mut r| r.pop()).and_then(|(_, v)| v)
    }

    #[test]
    fn test_history_undo_redo_and_coalescing_follow_edit_order() {
        let mut history = History::with_limit(3);
        history.record(change(0, 1), Some("name"));
        history.record(change(1, 2), Some("name"));
        history.record(change(2, 3), None);
        assert_eq!(value(history.undo()), Some(json!(2)));
        assert_eq!(value(history.undo()), Some(json!(0)), "typing is one step");
        assert!(!history.can_undo());
        assert_eq!(value(history.redo()), Some(json!(2)));

        history.record(change(2, 9), Some("name"));
        assert!(!history.can_redo(), "a new edit discards redo");
        for i in 0..5 {
            history.record(change(i, i + 1), None);
        }
        assert_eq!(std::iter::from_fn(|| history.undo()).count(), 3, "limit");
    }
}
