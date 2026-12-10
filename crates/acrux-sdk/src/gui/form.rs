// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Draws an editable form for any [`Shape`]: labeled fields, enum drop-downs,
//! cross-reference pickers, and list, option, and map editors.

use crate::editor::EditorProject;
use crate::editor::schema::{Payload, RefKind, Shape, Variant, variant_name};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Cross-reference choices, computed at most once per frame and kind.
pub struct Refs<'a> {
    project: &'a EditorProject,
    cache: RefCell<BTreeMap<RefKind, Rc<Vec<String>>>>,
}

impl<'a> Refs<'a> {
    /// Choices drawn from `project`.
    #[must_use]
    pub fn new(project: &'a EditorProject) -> Self {
        Self {
            project,
            cache: RefCell::default(),
        }
    }

    /// Identifiers a reference of `kind` may name.
    #[must_use]
    pub fn ids(&self, kind: RefKind) -> Rc<Vec<String>> {
        Rc::clone(
            self.cache
                .borrow_mut()
                .entry(kind)
                .or_insert_with(|| Rc::new(self.project.ids(kind))),
        )
    }
}

/// A drop-down over `options`; returns whether the selection changed.
pub fn combo<S: AsRef<str>>(
    ui: &mut egui::Ui,
    salt: &str,
    current: &mut String,
    options: &[S],
) -> bool {
    let mut changed = false;
    let known = options.iter().any(|o| o.as_ref() == current);
    let shown = if known || current.is_empty() {
        egui::RichText::new(current.as_str())
    } else {
        egui::RichText::new(format!("{current} (missing)")).color(ui.visuals().warn_fg_color)
    };
    egui::ComboBox::from_id_salt(ui.scope_id().with(salt))
        .selected_text(shown)
        .width(180.0)
        .show_ui(ui, |ui| {
            for (index, option) in options.iter().enumerate() {
                ui.push_id(index, |ui| {
                    let option = option.as_ref();
                    if ui.selectable_label(current == option, option).clicked() && current != option
                    {
                        *current = option.to_string();
                        changed = true;
                    }
                });
            }
        });
    changed
}

/// Lowercases and replaces anything a `ContentId` rejects.
#[must_use]
pub fn slugify(text: &str) -> String {
    text.chars()
        .map(|c| {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Whether the shape fits on one row beside its label.
fn is_inline(shape: &Shape) -> bool {
    match shape {
        Shape::Struct(_) | Shape::List(_) | Shape::Map(..) | Shape::Enum(_) => false,
        Shape::Optional(inner) => is_inline(inner),
        Shape::Tuple(items) => items.iter().all(|s| is_inline(s)),
        _ => true,
    }
}

/// `trigger_ids` as `Trigger ids`.
#[must_use]
pub fn label(name: &str) -> String {
    let mut text = name.replace('_', " ");
    if let Some(first) = text.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    text
}

/// A short summary of a list item for its header.
fn summary(index: usize, value: &Value) -> String {
    let detail = [
        "id",
        "name",
        "text",
        "slot",
        "service_id",
        "item_id",
        "monster_id",
    ]
    .iter()
    .find_map(|key| value.get(*key).and_then(Value::as_str))
    .or_else(|| variant_name(value))
    .unwrap_or_default();
    let detail: String = detail.chars().take(48).collect();
    format!("{}. {detail}", index + 1)
}

/// Draws the editor for `value`. Returns whether it changed.
pub fn show(ui: &mut egui::Ui, refs: &Refs<'_>, shape: &'static Shape, value: &mut Value) -> bool {
    match shape {
        Shape::Bool(_) => {
            let mut flag = value.as_bool().unwrap_or_default();
            let changed = ui.checkbox(&mut flag, "").changed();
            if changed {
                *value = Value::from(flag);
            }
            changed
        }
        Shape::Int { min, max, .. } => {
            let mut number = value.as_i64().unwrap_or_default();
            let changed = ui
                .add(egui::DragValue::new(&mut number).range(*min..=*max))
                .changed();
            if changed {
                *value = Value::from(number);
            }
            changed
        }
        Shape::Float(_) => {
            let mut number = value.as_f64().unwrap_or_default();
            let speed = (number.abs() * 0.01).clamp(0.01, 1.0);
            let changed = ui
                .add(
                    egui::DragValue::new(&mut number)
                        .speed(speed)
                        .max_decimals(4),
                )
                .changed();
            if changed {
                *value = Value::from(number);
            }
            changed
        }
        Shape::Text(_) | Shape::Id => {
            let mut text = value.as_str().unwrap_or_default().to_string();
            let response = ui.add(egui::TextEdit::singleline(&mut text).desired_width(220.0));
            if response.changed() {
                if matches!(shape, Shape::Id) {
                    text = slugify(&text);
                }
                *value = Value::from(text);
            }
            response.changed()
        }
        Shape::Multiline => {
            let mut text = value.as_str().unwrap_or_default().to_string();
            let changed = ui
                .add(
                    egui::TextEdit::multiline(&mut text)
                        .desired_rows(2)
                        .desired_width(360.0),
                )
                .changed();
            if changed {
                *value = Value::from(text);
            }
            changed
        }
        Shape::Ref(kind) => {
            let mut current = value.as_str().unwrap_or_default().to_string();
            let changed = combo(ui, "ref", &mut current, &refs.ids(*kind));
            if changed {
                *value = Value::from(current);
            }
            changed
        }
        Shape::Choice(names) => {
            let mut current = value.as_str().unwrap_or_default().to_string();
            let changed = combo(ui, "choice", &mut current, names);
            if changed {
                *value = Value::from(current);
            }
            changed
        }
        Shape::Enum(variants) => enum_editor(ui, refs, variants, value),
        Shape::Struct(fields) => struct_editor(ui, refs, fields, value),
        Shape::List(item) => list_editor(ui, refs, item, value),
        Shape::Optional(inner) => optional_editor(ui, refs, inner, value),
        Shape::Map(key, item) => map_editor(ui, refs, key, item, value),
        Shape::Tuple(items) => tuple_editor(ui, refs, items, value),
    }
}

fn enum_editor(
    ui: &mut egui::Ui,
    refs: &Refs<'_>,
    variants: &'static [Variant],
    value: &mut Value,
) -> bool {
    let mut current = variant_name(value).unwrap_or_default().to_string();
    let names: Vec<&str> = variants.iter().map(|v| v.name).collect();
    let mut changed = false;
    ui.vertical(|ui| {
        if combo(ui, "variant", &mut current, &names)
            && let Some(variant) = variants.iter().find(|v| v.name == current)
        {
            *value = variant.default_value();
            changed = true;
        }
        let payload = variants
            .iter()
            .find(|v| v.name == current)
            .and_then(|v| match v.payload {
                Payload::Value(shape) => Some((v.name, shape)),
                Payload::Unit => None,
            });
        if let Some((name, shape)) = payload
            && let Some(inner) = value.get_mut(name)
        {
            ui.indent(name, |ui| {
                ui.push_id(name, |ui| changed |= show(ui, refs, shape, inner));
            });
        }
    });
    changed
}

fn struct_editor(
    ui: &mut egui::Ui,
    refs: &Refs<'_>,
    fields: &'static [(&'static str, &'static Shape)],
    value: &mut Value,
) -> bool {
    if !value.is_object() {
        *value = Value::Object(Map::new());
    }
    let mut changed = false;
    ui.vertical(|ui| {
        for (name, shape) in fields {
            ui.push_id(name, |ui| {
                let slot = value.as_object_mut().map(|map| {
                    map.entry((*name).to_string())
                        .or_insert_with(|| shape.default_value())
                });
                let Some(slot) = slot else {
                    return;
                };
                if is_inline(shape) {
                    ui.horizontal(|ui| {
                        ui.add_sized([150.0, 18.0], egui::Label::new(label(name)).truncate());
                        changed |= show(ui, refs, shape, slot);
                    });
                } else {
                    egui::CollapsingHeader::new(label(name))
                        .id_salt(name)
                        .show(ui, |ui| changed |= show(ui, refs, shape, slot));
                }
            });
        }
    });
    changed
}

fn list_editor(
    ui: &mut egui::Ui,
    refs: &Refs<'_>,
    item: &'static Shape,
    value: &mut Value,
) -> bool {
    if !value.is_array() {
        *value = Value::Array(Vec::new());
    }
    let Some(items) = value.as_array_mut() else {
        return false;
    };
    let mut changed = false;
    let mut remove = None;
    let mut raise = None;
    ui.vertical(|ui| {
        for (index, entry) in items.iter_mut().enumerate() {
            ui.push_id(index, |ui| {
                let controls =
                    |ui: &mut egui::Ui, remove: &mut Option<usize>, raise: &mut Option<usize>| {
                        if ui.small_button("x").on_hover_text("Remove").clicked() {
                            *remove = Some(index);
                        }
                        if index > 0 && ui.small_button("^").on_hover_text("Move up").clicked() {
                            *raise = Some(index);
                        }
                    };
                if is_inline(item) {
                    ui.horizontal(|ui| {
                        controls(ui, &mut remove, &mut raise);
                        changed |= show(ui, refs, item, entry);
                    });
                } else {
                    ui.horizontal_top(|ui| {
                        controls(ui, &mut remove, &mut raise);
                        egui::CollapsingHeader::new(summary(index, entry))
                            .id_salt(index)
                            .show(ui, |ui| changed |= show(ui, refs, item, entry));
                    });
                }
            });
        }
        if ui.button("+ Add").clicked() {
            items.push(item.default_value());
            changed = true;
        }
    });
    if let Some(index) = remove {
        items.remove(index);
        changed = true;
    } else if let Some(index) = raise {
        items.swap(index, index - 1);
        changed = true;
    }
    changed
}

fn optional_editor(
    ui: &mut egui::Ui,
    refs: &Refs<'_>,
    inner: &'static Shape,
    value: &mut Value,
) -> bool {
    let mut present = !value.is_null();
    let mut changed = false;
    ui.horizontal_top(|ui| {
        if ui.checkbox(&mut present, "").changed() {
            *value = if present {
                inner.default_value()
            } else {
                Value::Null
            };
            changed = true;
        }
        if present {
            changed |= show(ui, refs, inner, value);
        } else {
            ui.weak("none");
        }
    });
    changed
}

fn map_editor(
    ui: &mut egui::Ui,
    refs: &Refs<'_>,
    key: &'static Shape,
    item: &'static Shape,
    value: &mut Value,
) -> bool {
    if !value.is_object() {
        *value = Value::Object(Map::new());
    }
    let Some(map) = value.as_object_mut() else {
        return false;
    };
    let mut keys: Vec<String> = map.keys().cloned().collect();
    // Dialogue node ids are numbers; list `2` before `10`.
    keys.sort_by(|a, b| match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        _ => a.cmp(b),
    });
    let mut changed = false;
    let mut remove = None;
    ui.vertical(|ui| {
        for name in &keys {
            ui.push_id(name, |ui| {
                let Some(entry) = map.get_mut(name) else {
                    return;
                };
                ui.horizontal_top(|ui| {
                    if ui.small_button("x").on_hover_text("Remove").clicked() {
                        remove = Some(name.clone());
                    }
                    if is_inline(item) {
                        ui.label(name.as_str());
                        changed |= show(ui, refs, item, entry);
                    } else {
                        egui::CollapsingHeader::new(name.as_str())
                            .id_salt(name)
                            .show(ui, |ui| changed |= show(ui, refs, item, entry));
                    }
                });
            });
        }
        ui.horizontal(|ui| {
            // The key being typed lives in egui memory until it is added.
            let memory = ui.scope_id().with("new_key");
            let mut draft: Value = ui
                .data(|d| d.get_temp::<String>(memory))
                .map_or_else(|| next_key(key, &keys), Value::from);
            if matches!(key, Shape::Int { .. }) {
                draft = draft
                    .as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .map_or(draft, Value::from);
            }
            if show(ui, refs, key, &mut draft) {
                ui.data_mut(|d| d.insert_temp(memory, key_text(&draft)));
            }
            let text = key_text(&draft);
            let free = !text.is_empty() && !map.contains_key(&text);
            if ui.add_enabled(free, egui::Button::new("+ Add")).clicked() {
                map.insert(text, item.default_value());
                ui.data_mut(|d| d.remove::<String>(memory));
                changed = true;
            }
        });
    });
    if let Some(name) = remove {
        map.remove(&name);
        changed = true;
    }
    changed
}

fn key_text(key: &Value) -> String {
    match key {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// A sensible unused key to offer.
fn next_key(shape: &Shape, taken: &[String]) -> Value {
    match shape {
        Shape::Int { .. } => {
            let next = taken
                .iter()
                .filter_map(|k| k.parse::<u64>().ok())
                .max()
                .map_or(1, |k| k + 1);
            Value::from(next.to_string())
        }
        Shape::Choice(names) => Value::from(
            names
                .iter()
                .find(|n| !taken.iter().any(|t| t == *n))
                .copied()
                .unwrap_or_default(),
        ),
        _ => Value::from(""),
    }
}

fn tuple_editor(
    ui: &mut egui::Ui,
    refs: &Refs<'_>,
    items: &'static [&'static Shape],
    value: &mut Value,
) -> bool {
    if value.as_array().is_none_or(|a| a.len() != items.len()) {
        *value = Value::Array(items.iter().map(|s| s.default_value()).collect());
    }
    let Some(entries) = value.as_array_mut() else {
        return false;
    };
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        for (index, (shape, entry)) in items.iter().zip(entries).enumerate() {
            ui.push_id(index, |ui| changed |= show(ui, refs, shape, entry));
        }
    });
    changed
}
