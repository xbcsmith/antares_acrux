// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Declarative descriptions of every authored RON type.
//!
//! The builder edits content as [`serde_json::Value`] trees and writes it back
//! through the typed domain structs. A [`Shape`] says what each node of that
//! tree is, so one form engine can offer labeled fields, enum drop-downs, and
//! cross-reference pickers for all databases. The JSON encoding is serde's
//! default: unit variants are strings, other variants are single-key objects.

pub mod content;
pub mod procedural;
pub mod rules;
pub mod story;
pub mod world;

use serde_json::{Map, Value};

/// Kinds of identifiers a field can point at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RefKind {
    /// `models.ron` entry.
    Model,
    /// `items.ron` entry.
    Item,
    /// `spells.ron` entry.
    Spell,
    /// `conditions.ron` entry.
    Condition,
    /// `monsters.ron` entry.
    Monster,
    /// `classes.ron` entry.
    Class,
    /// `races.ron` entry.
    Race,
    /// `proficiencies.ron` entry.
    Proficiency,
    /// `skills.ron` entry.
    Skill,
    /// `quests.ron` entry.
    Quest,
    /// `dialogues.ron` entry.
    Dialogue,
    /// `npcs.ron` entry.
    Npc,
    /// `npc_stock_templates.ron` entry.
    StockTemplate,
    /// `companions.ron` entry.
    Companion,
    /// `feats.ron` entry.
    Feat,
    /// `data/areas/*.ron` area.
    Area,
    /// `scripts/*.rhai` file stem.
    Script,
    /// `audio.ron` clip.
    Audio,
    /// A waypoint in any area.
    Waypoint,
    /// A trigger volume in any area.
    Trigger,
    /// A starting party member.
    Character,
    /// A stronghold building slot.
    BuildingSlot,
}

/// Payload of an enum variant.
#[derive(Debug, Clone, Copy)]
pub enum Payload {
    /// `"Name"`.
    Unit,
    /// `{"Name": value}`; struct and tuple variants use `Struct` and `Tuple`.
    Value(&'static Shape),
}

/// One variant of an enum.
#[derive(Debug, Clone, Copy)]
pub struct Variant {
    /// Variant name as serialized.
    pub name: &'static str,
    /// What it carries.
    pub payload: Payload,
}

/// A named struct field.
pub type Field = (&'static str, &'static Shape);

/// The type of one node of authored content.
#[derive(Debug)]
pub enum Shape {
    /// A boolean with its default.
    Bool(bool),
    /// A bounded integer.
    Int {
        /// Value for new records.
        default: i64,
        /// Smallest allowed value.
        min: i64,
        /// Largest allowed value.
        max: i64,
    },
    /// A floating point number with its default.
    Float(f64),
    /// Single-line text with its default.
    Text(&'static str),
    /// Multi-line text.
    Multiline,
    /// A slug that is defined here rather than picked from a database.
    Id,
    /// A slug naming an entry of another database.
    Ref(RefKind),
    /// A unit-only enum.
    Choice(&'static [&'static str]),
    /// An enum with payloads.
    Enum(&'static [Variant]),
    /// A struct.
    Struct(&'static [Field]),
    /// A variable-length list.
    List(&'static Shape),
    /// An `Option`.
    Optional(&'static Shape),
    /// A map from the first shape to the second.
    Map(&'static Shape, &'static Shape),
    /// A fixed-length array or tuple.
    Tuple(&'static [&'static Shape]),
}

/// Placeholder written into a new, not yet chosen reference.
pub const UNSET_ID: &str = "unset";

impl Shape {
    /// A value of this shape for a newly added record, list item, or option.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::editor::schema::content::DICE;
    ///
    /// assert_eq!(DICE.default_value()["sides"], 6);
    /// ```
    #[must_use]
    pub fn default_value(&self) -> Value {
        match self {
            Self::Bool(value) => Value::from(*value),
            Self::Int { default, .. } => Value::from(*default),
            Self::Float(value) => Value::from(*value),
            Self::Text(value) => Value::from(*value),
            Self::Multiline => Value::from(""),
            Self::Id => Value::from("new_id"),
            Self::Ref(_) => Value::from(UNSET_ID),
            Self::Choice(names) => Value::from(names.first().copied().unwrap_or_default()),
            Self::Enum(variants) => variants.first().map_or(Value::Null, Variant::default_value),
            Self::Struct(fields) => Value::Object(
                fields
                    .iter()
                    .map(|(name, shape)| ((*name).to_string(), shape.default_value()))
                    .collect(),
            ),
            Self::List(_) => Value::Array(Vec::new()),
            Self::Optional(_) => Value::Null,
            Self::Map(..) => Value::Object(Map::new()),
            Self::Tuple(items) => Value::Array(items.iter().map(|s| s.default_value()).collect()),
        }
    }
}

impl Variant {
    /// The JSON encoding of this variant with a default payload.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::editor::schema::{Payload, Variant};
    ///
    /// let variant = Variant { name: "Idle", payload: Payload::Unit };
    /// assert_eq!(variant.default_value(), "Idle");
    /// ```
    #[must_use]
    pub fn default_value(&self) -> Value {
        match self.payload {
            Payload::Unit => Value::from(self.name),
            Payload::Value(shape) => {
                let mut map = Map::new();
                map.insert(self.name.to_string(), shape.default_value());
                Value::Object(map)
            }
        }
    }
}

/// The variant name of an enum value, for either encoding.
///
/// # Examples
///
/// ```
/// use acrux_sdk::editor::schema::variant_name;
/// use serde_json::json;
///
/// assert_eq!(variant_name(&json!("Idle")), Some("Idle"));
/// assert_eq!(variant_name(&json!({"Heal": 3})), Some("Heal"));
/// ```
#[must_use]
pub fn variant_name(value: &Value) -> Option<&str> {
    match value {
        Value::String(name) => Some(name),
        Value::Object(map) if map.len() == 1 => map.keys().next().map(String::as_str),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::editor::document::{Layout, Table, parse_area, render_area};
    use crate::editor::schema::world::AREA_RECORD;
    use serde_json::json;

    /// Deeper than any authored type nests before it recurses.
    const DEPTH: u8 = 12;

    /// The default value, then one value per enum variant anywhere inside it,
    /// with lists, options, and maps given one element. Recursive shapes stop
    /// after `depth` levels.
    fn variations(shape: &Shape, depth: u8) -> Vec<Value> {
        if depth == 0 {
            return vec![shape.default_value()];
        }
        let next = depth - 1;
        match shape {
            Shape::Enum(variants) => variants
                .iter()
                .flat_map(|variant| match variant.payload {
                    Payload::Unit => vec![variant.default_value()],
                    Payload::Value(inner) => variations(inner, next)
                        .into_iter()
                        .map(|v| json!({ variant.name: v }))
                        .collect(),
                })
                .collect(),
            Shape::Choice(names) => names.iter().map(|n| json!(n)).collect(),
            Shape::Struct(fields) => {
                let base = shape.default_value();
                let mut out = vec![base.clone()];
                for (name, field) in *fields {
                    for value in variations(field, next) {
                        let mut changed = base.clone();
                        changed[*name] = value;
                        out.push(changed);
                    }
                }
                out
            }
            Shape::List(item) => variations(item, next)
                .into_iter()
                .map(|v| json!([v]))
                .collect(),
            Shape::Optional(inner) => {
                let mut out = variations(inner, next);
                out.push(Value::Null);
                out
            }
            Shape::Map(key, value) => variations(value, next)
                .into_iter()
                .map(|v| {
                    let key = variations(key, 0)[0].as_str().unwrap_or("1").to_string();
                    json!({ key: v })
                })
                .collect(),
            _ => vec![shape.default_value()],
        }
    }

    /// Every object key of `value` has a field in `shape`, so no content is
    /// hidden from the forms.
    pub(crate) fn assert_covered(shape: &Shape, value: &Value, at: &str) {
        match (shape, value) {
            (Shape::Struct(fields), Value::Object(map)) => {
                for (key, inner) in map {
                    let field = fields.iter().find(|(name, _)| name == key);
                    assert!(field.is_some(), "no form field for {at}.{key}");
                    if let Some((_, shape)) = field {
                        assert_covered(shape, inner, &format!("{at}.{key}"));
                    }
                }
            }
            (Shape::List(item), Value::Array(values)) => {
                for inner in values {
                    assert_covered(item, inner, at);
                }
            }
            (Shape::Optional(inner), value) if !value.is_null() => assert_covered(inner, value, at),
            (Shape::Map(_, item), Value::Object(map)) => {
                for inner in map.values() {
                    assert_covered(item, inner, at);
                }
            }
            (Shape::Enum(variants), Value::Object(map)) => {
                for (name, inner) in map {
                    let variant = variants.iter().find(|v| v.name == name);
                    assert!(variant.is_some(), "no variant {at}.{name}");
                    if let Some(Payload::Value(shape)) = variant.map(|v| v.payload) {
                        assert_covered(shape, inner, &format!("{at}.{name}"));
                    }
                }
            }
            _ => {}
        }
    }

    /// Every non-null key a form writes survives a read, so no field is
    /// silently ignored.
    fn assert_kept(written: &Value, read: &Value, at: &str) {
        match (written, read) {
            (Value::Object(written), Value::Object(read)) => {
                for (key, inner) in written {
                    let empty = inner.is_null()
                        || inner.as_object().is_some_and(serde_json::Map::is_empty)
                        || inner.as_array().is_some_and(Vec::is_empty);
                    match read.get(key) {
                        Some(read) => assert_kept(inner, read, &format!("{at}.{key}")),
                        None => assert!(empty, "{at}.{key} is not read back"),
                    }
                }
            }
            (Value::Array(written), Value::Array(read)) => {
                for (written, read) in written.iter().zip(read) {
                    assert_kept(written, read, at);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn test_render_every_shape_variant_of_every_document_succeeds() {
        for &table in Table::ALL {
            for record in variations(table.shape(), DEPTH) {
                let value = match table.layout() {
                    Layout::Single => record.clone(),
                    _ => json!([record]),
                };
                let result = table.render(&value).and_then(|t| table.parse(&t));
                assert!(result.is_ok(), "{table:?}: {result:?}\n{record}");
                // What was read back has no field the form cannot edit.
                if let Ok(read) = &result {
                    assert_kept(&value, read, table.title());
                }
                match result {
                    Ok(Value::Array(records)) => {
                        for read in &records {
                            assert_covered(table.shape(), read, table.title());
                        }
                    }
                    Ok(read) => assert_covered(table.shape(), &read, table.title()),
                    Err(_) => {}
                }
            }
        }
        for area in variations(&AREA_RECORD, DEPTH) {
            let result = render_area(&area).and_then(|t| parse_area(&t));
            assert!(result.is_ok(), "area: {result:?}\n{area}");
            if let Ok(read) = result {
                assert_kept(&area, &read, "area");
                assert_covered(&AREA_RECORD, &read, "area");
            }
        }
    }
}
