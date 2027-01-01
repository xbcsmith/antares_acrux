// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The open campaign: every editable file, its unsaved changes, and undo.

use super::EditorError;
use super::document::{DocKey, Layout, Table, parse_area, record_id, render_area};
use super::history::{Change, History};
use super::schema::{RefKind, Shape};
use acrux_domain::party::migrate_party_file;
use acrux_domain::path_security::validate_campaign_relative_path;
use acrux_domain::types::ContentId;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
struct Doc {
    path: String,
    /// Leading comment block, re-emitted on save.
    header: String,
    value: Option<Value>,
    saved: Option<Value>,
}

/// A campaign opened for editing.
///
/// # Examples
///
/// ```no_run
/// use acrux_sdk::editor::{EditorProject, document::Table};
/// use std::path::Path;
///
/// let mut project = EditorProject::open(Path::new("data/test_campaign"))?;
/// let index = project.add_record(Table::Items)?;
/// assert!(project.is_dirty());
/// project.undo();
/// assert!(!project.is_dirty());
/// # let _ = index;
/// # Ok::<(), acrux_sdk::editor::EditorError>(())
/// ```
#[derive(Debug, Clone)]
pub struct EditorProject {
    root: PathBuf,
    docs: BTreeMap<DocKey, Doc>,
    history: History,
}

fn io_error(path: &Path, source: std::io::Error) -> EditorError {
    EditorError::Io {
        path: path.display().to_string(),
        source,
    }
}

/// The comment lines at the top of a file.
fn leading_comment(text: &str) -> String {
    let mut header = String::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if !(trimmed.starts_with("//") || trimmed.is_empty()) {
            break;
        }
        header.push_str(line);
        header.push('\n');
    }
    header
}

fn read_optional(path: &Path) -> Result<Option<String>, EditorError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error(path, e)),
    }
}

/// Sorted file stems with `extension` directly inside `dir`.
fn stems(dir: &Path, extension: &str) -> Result<Vec<String>, EditorError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_error(dir, e)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| io_error(dir, e))?.path();
        if path.is_file()
            && path.extension().is_some_and(|e| e == extension)
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            found.push(stem.to_string());
        }
    }
    found.sort();
    Ok(found)
}

/// Writes `text` beside `path` and renames it into place.
pub(crate) fn write_atomic(path: &Path, text: &str) -> Result<(), EditorError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| io_error(parent, e))?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| io_error(parent, e))?;
    file.write_all(text.as_bytes())
        .map_err(|e| io_error(path, e))?;
    // Temporary files are private by default; content files are not secrets.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path).map_or(0o644, |m| m.permissions().mode() & 0o777);
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(mode))
            .map_err(|e| io_error(path, e))?;
    }
    file.persist(path).map_err(|e| io_error(path, e.error))?;
    Ok(())
}

fn slug(id: &str) -> Result<(), EditorError> {
    ContentId::new(id)
        .map(|_| ())
        .map_err(|e| EditorError::InvalidId(e.to_string()))
}

/// `base`, or `base_2`, `base_3`, ... until it is not in `taken`.
fn unique_id(base: &str, taken: &[String]) -> String {
    let mut candidate = base.to_string();
    let mut n = 2;
    while taken.contains(&candidate) {
        candidate = format!("{base}_{n}");
        n += 1;
    }
    candidate
}

impl EditorProject {
    /// Opens the campaign directory containing `campaign.ron`.
    ///
    /// # Errors
    ///
    /// Returns [`EditorError`] if `campaign.ron` is missing or any content file
    /// cannot be read or parsed.
    pub fn open(root: &Path) -> Result<Self, EditorError> {
        if !root.join("campaign.ron").is_file() {
            return Err(EditorError::NotACampaign(root.display().to_string()));
        }
        // A campaign from before `party.ron` became `characters.ron` is
        // converted so it opens and saves under the new name.
        migrate_party_file(&root.join("data")).map_err(|e| EditorError::Parse {
            file: "data/party.ron".to_string(),
            message: e.to_string(),
        })?;
        let mut project = Self {
            root: root.to_path_buf(),
            docs: BTreeMap::new(),
            history: History::default(),
        };
        // Metadata comes first: it may move the stronghold file.
        for &table in Table::ALL {
            let mut relative = table.file().to_string();
            if table == Table::Stronghold
                && let Some(named) = project
                    .value(&DocKey::Table(Table::Metadata))
                    .and_then(|m| m.get("stronghold"))
                    .and_then(Value::as_str)
            {
                validate_campaign_relative_path(root, named)
                    .map_err(|e| EditorError::UnsafePath(e.to_string()))?;
                relative = named.to_string();
            }
            let empty = (table.layout() != Layout::Single).then(|| Value::Array(Vec::new()));
            project.load(DocKey::Table(table), relative, empty, |t| table.parse(t))?;
        }
        for stem in stems(&root.join("data/areas"), "ron")? {
            let relative = format!("data/areas/{stem}.ron");
            project.load(DocKey::Area(stem), relative, None, parse_area)?;
        }
        for stem in stems(&root.join("scripts"), "rhai")? {
            let relative = format!("scripts/{stem}.rhai");
            project.load(DocKey::Script(stem), relative, None, |t| Ok(Value::from(t)))?;
        }
        Ok(project)
    }

    fn load(
        &mut self,
        key: DocKey,
        path: String,
        absent: Option<Value>,
        parse: impl Fn(&str) -> Result<Value, String>,
    ) -> Result<(), EditorError> {
        let text = read_optional(&self.root.join(&path))?;
        let (value, header) = match &text {
            Some(text) => {
                let value = parse(text).map_err(|message| EditorError::Parse {
                    file: path.clone(),
                    message,
                })?;
                let header = match key {
                    DocKey::Script(_) => String::new(),
                    _ => leading_comment(text),
                };
                (Some(value), header)
            }
            None => (absent, String::new()),
        };
        self.docs.insert(
            key,
            Doc {
                path,
                header,
                saved: value.clone(),
                value,
            },
        );
        Ok(())
    }

    /// The campaign directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The current value of a document.
    #[must_use]
    pub fn value(&self, key: &DocKey) -> Option<&Value> {
        self.docs.get(key).and_then(|d| d.value.as_ref())
    }

    /// Campaign-relative path of a document.
    #[must_use]
    pub fn path(&self, key: &DocKey) -> Option<&str> {
        self.docs.get(key).map(|d| d.path.as_str())
    }

    /// Records of a list table.
    #[must_use]
    pub fn records(&self, table: Table) -> &[Value] {
        self.value(&DocKey::Table(table))
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }

    /// Stems of the areas that exist.
    #[must_use]
    pub fn area_ids(&self) -> Vec<String> {
        self.keys_where(|key| match key {
            DocKey::Area(stem) => Some(stem),
            _ => None,
        })
    }

    /// Stems of the scripts that exist.
    #[must_use]
    pub fn script_ids(&self) -> Vec<String> {
        self.keys_where(|key| match key {
            DocKey::Script(stem) => Some(stem),
            _ => None,
        })
    }

    fn keys_where<'a>(&'a self, pick: impl Fn(&'a DocKey) -> Option<&'a String>) -> Vec<String> {
        self.docs
            .iter()
            .filter(|(_, doc)| doc.value.is_some())
            .filter_map(|(key, _)| pick(key))
            .cloned()
            .collect()
    }

    /// Applies edits to several documents as one undo step.
    pub fn apply(&mut self, edits: Vec<(DocKey, Option<Value>)>, coalesce: Option<&str>) {
        let mut changes = Vec::new();
        for (key, after) in edits {
            let before = self.value(&key).cloned();
            if before == after {
                continue;
            }
            self.put(&key, after.clone());
            changes.push(Change { key, before, after });
        }
        self.history.record(changes, coalesce);
    }

    fn put(&mut self, key: &DocKey, value: Option<Value>) {
        let doc = self.docs.entry(key.clone()).or_insert_with(|| Doc {
            path: match key {
                DocKey::Table(table) => table.file().to_string(),
                DocKey::Area(stem) => format!("data/areas/{stem}.ron"),
                DocKey::Script(stem) => format!("scripts/{stem}.rhai"),
            },
            header: String::new(),
            value: None,
            saved: None,
        });
        doc.value = value;
    }

    /// Replaces one document's value.
    pub fn set(&mut self, key: DocKey, value: Value, coalesce: Option<&str>) {
        self.apply(vec![(key, Some(value))], coalesce);
    }

    /// Ends the current coalescing run, e.g. when a text field loses focus.
    pub fn seal_history(&mut self) {
        self.history.seal();
    }

    /// Reverts the last edit.
    pub fn undo(&mut self) -> bool {
        let Some(restore) = self.history.undo() else {
            return false;
        };
        for (key, value) in restore {
            self.put(&key, value);
        }
        true
    }

    /// Reapplies the last reverted edit.
    pub fn redo(&mut self) -> bool {
        let Some(restore) = self.history.redo() else {
            return false;
        };
        for (key, value) in restore {
            self.put(&key, value);
        }
        true
    }

    /// Whether there is something to undo.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    /// Whether there is something to redo.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Whether a document differs from disk.
    #[must_use]
    pub fn is_modified(&self, key: &DocKey) -> bool {
        self.docs.get(key).is_some_and(|d| d.value != d.saved)
    }

    /// Whether any document differs from disk.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.docs.values().any(|d| d.value != d.saved)
    }

    /// Replaces the records of a list table.
    pub fn set_records(&mut self, table: Table, records: Vec<Value>, coalesce: Option<&str>) {
        self.set(DocKey::Table(table), Value::Array(records), coalesce);
    }

    fn record_ids(&self, table: Table) -> Vec<String> {
        self.records(table)
            .iter()
            .filter_map(record_id)
            .map(str::to_owned)
            .collect()
    }

    /// Appends a default record with an unused id and returns its index.
    ///
    /// For [`Table::Models`], defaults to a baked-in humanoid template model so
    /// new entries are immediately previewable without requiring a `.glb` file.
    /// For [`Table::Dialogues`], defaults to a [`DialogueTemplateKind::SimpleGreeting`]
    /// tree with root node `1` so new entries pass validation immediately.
    ///
    /// # Errors
    ///
    /// Returns [`EditorError::NotAList`] for single-struct tables.
    pub fn add_record(&mut self, table: Table) -> Result<usize, EditorError> {
        let default_record = if table == Table::Models {
            super::model_templates::new_from_humanoid_template(
                acrux_domain::procedural::HumanoidTemplate::MaleRegular,
            )
            .unwrap_or_else(|_| table.shape().default_value())
        } else if table == Table::Dialogues {
            super::dialogue_ops::new_dialogue_from_template(
                super::dialogue_ops::DialogueTemplateKind::SimpleGreeting,
                "new_dialogue",
                "Speaker",
            )
            .unwrap_or_else(|_| table.shape().default_value())
        } else {
            table.shape().default_value()
        };
        self.insert_record(table, default_record)
    }

    /// Appends a caller-constructed record with an unused id and returns its
    /// index.
    ///
    /// # Errors
    ///
    /// Returns [`EditorError::NotAList`] for single-struct tables.
    pub fn add_record_value(&mut self, table: Table, record: Value) -> Result<usize, EditorError> {
        self.insert_record(table, record)
    }

    /// Appends a copy of record `index` with an unused id.
    ///
    /// # Errors
    ///
    /// Returns [`EditorError`] for single-struct tables or a bad index.
    pub fn duplicate_record(&mut self, table: Table, index: usize) -> Result<usize, EditorError> {
        let copy = self
            .records(table)
            .get(index)
            .cloned()
            .ok_or_else(|| EditorError::Missing(format!("record {index}")))?;
        self.insert_record(table, copy)
    }

    fn insert_record(&mut self, table: Table, mut record: Value) -> Result<usize, EditorError> {
        if table.layout() == Layout::Single {
            return Err(EditorError::NotAList(table.title()));
        }
        if let Some(base) = record_id(&record) {
            // A level table is keyed by an existing class, not a new slug.
            let base = if table == Table::Levels {
                let used = self.record_ids(table);
                self.ids(RefKind::Class)
                    .into_iter()
                    .find(|c| !used.contains(c))
                    .unwrap_or_else(|| base.to_string())
            } else {
                base.to_string()
            };
            let id = unique_id(&base, &self.record_ids(table));
            record["id"] = Value::from(id);
        }
        let mut records = self.records(table).to_vec();
        records.push(record);
        let index = records.len() - 1;
        self.history.seal();
        self.set_records(table, records, None);
        Ok(index)
    }

    /// Deletes record `index`.
    pub fn remove_record(&mut self, table: Table, index: usize) {
        let mut records = self.records(table).to_vec();
        if index < records.len() {
            records.remove(index);
            self.set_records(table, records, None);
        }
    }

    /// Creates a missing single-struct file (party, stronghold, config).
    pub fn create_table(&mut self, table: Table) {
        let key = DocKey::Table(table);
        if self.value(&key).is_none() {
            self.set(key, table.shape().default_value(), None);
        }
    }

    /// Adds an area with the given generator variant (`Outdoor` or
    /// `DungeonWfc`).
    ///
    /// # Errors
    ///
    /// Returns [`EditorError`] if the id is invalid or taken.
    pub fn add_area(&mut self, id: &str, area: Value) -> Result<(), EditorError> {
        self.add_file(DocKey::Area(id.to_string()), id, area)
    }

    /// Adds a script.
    ///
    /// # Errors
    ///
    /// Returns [`EditorError`] if the id is invalid or taken.
    pub fn add_script(&mut self, id: &str, source: &str) -> Result<(), EditorError> {
        self.add_file(DocKey::Script(id.to_string()), id, Value::from(source))
    }

    fn add_file(&mut self, key: DocKey, id: &str, value: Value) -> Result<(), EditorError> {
        slug(id)?;
        if self.value(&key).is_some() {
            return Err(EditorError::Exists(id.to_string()));
        }
        self.history.seal();
        self.set(key, value, None);
        Ok(())
    }

    /// Deletes a document (the file goes on the next save).
    pub fn remove(&mut self, key: DocKey) {
        self.apply(vec![(key, None)], None);
    }

    /// Every identifier a reference of `kind` may name, sorted.
    #[must_use]
    pub fn ids(&self, kind: RefKind) -> Vec<String> {
        let mut ids: Vec<String> = match kind {
            RefKind::Area => self.area_ids(),
            RefKind::Script => self.script_ids(),
            RefKind::Waypoint => self.area_entries("waypoints"),
            RefKind::Trigger => self.area_entries("triggers"),
            RefKind::Character => self
                .value(&DocKey::Table(Table::Party))
                .and_then(|p| p.get("members"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(record_id)
                .map(str::to_owned)
                .collect(),
            RefKind::BuildingSlot => self
                .value(&DocKey::Table(Table::Stronghold))
                .and_then(|s| s.get("building_slots"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(record_id)
                .map(str::to_owned)
                .collect(),
            _ => Table::ALL
                .iter()
                .filter(|t| t.defines() == Some(kind))
                .flat_map(|&t| self.record_ids(t))
                .collect(),
        };
        ids.sort();
        ids.dedup();
        ids
    }

    fn area_entries(&self, field: &str) -> Vec<String> {
        self.area_ids()
            .into_iter()
            .filter_map(|id| self.value(&DocKey::Area(id)))
            .filter_map(|area| area.get(field).and_then(Value::as_array))
            .flatten()
            .filter_map(record_id)
            .map(str::to_owned)
            .collect()
    }

    /// The RON or Rhai text each modified document would be written as; `None`
    /// means the file is deleted.
    ///
    /// # Errors
    ///
    /// Returns [`EditorError::Invalid`] naming the first document that does not
    /// fit its schema.
    pub fn pending_writes(&self) -> Result<Vec<(String, Option<String>)>, EditorError> {
        let mut writes = Vec::new();
        for (key, doc) in &self.docs {
            if doc.value == doc.saved {
                continue;
            }
            let Some(value) = &doc.value else {
                writes.push((doc.path.clone(), None));
                continue;
            };
            let text = match key {
                DocKey::Table(table) => table.render(value),
                DocKey::Area(_) => render_area(value),
                DocKey::Script(_) => Ok(value.as_str().unwrap_or_default().to_string()),
            }
            .map_err(|message| EditorError::Invalid {
                file: doc.path.clone(),
                message,
            })?;
            writes.push((doc.path.clone(), Some(format!("{}{text}", doc.header))));
        }
        Ok(writes)
    }

    /// Writes every modified document. Nothing is written if any of them is
    /// invalid. Returns the campaign-relative paths changed.
    ///
    /// # Errors
    ///
    /// Returns [`EditorError`] on invalid content or I/O failure.
    pub fn save(&mut self) -> Result<Vec<String>, EditorError> {
        let writes = self.pending_writes()?;
        for (relative, text) in &writes {
            let path = self.root.join(relative);
            match text {
                Some(text) => write_atomic(&path, text)?,
                None => match fs::remove_file(&path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        return Err(io_error(&path, e));
                    }
                    _ => {}
                },
            }
        }
        for doc in self.docs.values_mut() {
            doc.saved.clone_from(&doc.value);
        }
        self.history.seal();
        Ok(writes.into_iter().map(|(path, _)| path).collect())
    }

    /// The shape of a document, if it is form-edited.
    #[must_use]
    pub fn shape_of(key: &DocKey) -> Option<&'static Shape> {
        match key {
            DocKey::Table(table) => Some(table.shape()),
            DocKey::Area(_) => Some(&super::schema::world::AREA_RECORD),
            DocKey::Script(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::document::{parse_area, render_area};
    use crate::editor::schema::tests::assert_covered;

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign")
    }

    #[test]
    fn test_open_fixture_round_trips_every_document_through_ron_and_forms()
    -> Result<(), EditorError> {
        let project = EditorProject::open(&fixture())?;
        assert!(!project.is_dirty());
        for (key, doc) in &project.docs {
            let Some(value) = &doc.value else { continue };
            let reparsed = match key {
                DocKey::Table(table) => table.render(value).and_then(|t| table.parse(&t)),
                DocKey::Area(_) => render_area(value).and_then(|t| parse_area(&t)),
                DocKey::Script(_) => continue,
            };
            assert_eq!(reparsed.as_ref(), Ok(value), "{key:?}");
            let Some(shape) = EditorProject::shape_of(key) else {
                continue;
            };
            match value {
                Value::Array(records) => {
                    for record in records {
                        assert_covered(shape, record, &doc.path);
                    }
                }
                value => assert_covered(shape, value, &doc.path),
            }
        }
        Ok(())
    }

    #[test]
    fn test_edit_undo_redo_save_writes_only_modified_files()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let spec = crate::scaffold::CampaignSpec {
            id: "demo".to_string(),
            name: "Demo".to_string(),
            author: "Tester".to_string(),
        };
        let root = dir.path().join("demo");
        crate::scaffold::init_campaign(&root, &spec)?;
        let items = root.join("data/items.ron");
        fs::write(
            &items,
            format!("// Keep me.\n{}", fs::read_to_string(&items)?),
        )?;

        let mut project = EditorProject::open(&root)?;
        let count = project.records(Table::Items).len();
        let index = project.add_record(Table::Items)?;
        let copy = project.duplicate_record(Table::Items, index)?;
        assert_ne!(
            project.records(Table::Items)[index]["id"],
            project.records(Table::Items)[copy]["id"]
        );
        project.remove_record(Table::Items, copy);

        assert!(project.undo() && project.undo() && project.undo());
        assert!(
            !project.is_dirty(),
            "undoing everything restores the disk state"
        );
        assert!(project.redo());
        assert_eq!(project.records(Table::Items).len(), count + 1);

        assert_eq!(project.save()?, ["data/items.ron"]);
        assert!(!project.is_dirty());
        assert!(fs::read_to_string(&items)?.starts_with("// Keep me.\n"));
        let reopened = EditorProject::open(&root)?;
        assert_eq!(
            reopened.records(Table::Items),
            project.records(Table::Items)
        );

        // An invalid document blocks the whole save.
        project.set_records(Table::Items, vec![Value::from(1)], None);
        assert!(matches!(project.save(), Err(EditorError::Invalid { .. })));
        Ok(())
    }
}
