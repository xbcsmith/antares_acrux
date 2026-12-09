// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Loading and validating `items.ron`.

use super::types::{Item, ItemType};
use crate::tactics::AoeShape;
use crate::types::ContentId;
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

/// Errors produced when loading items.
#[derive(Error, Debug)]
pub enum ItemDatabaseError {
    /// The file could not be read.
    #[error("Failed to read items file '{path}': {source}")]
    Io {
        /// File path.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
    /// The RON was malformed.
    #[error("Failed to parse items RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
    /// Two items share an identifier.
    #[error("Duplicate item id '{0}'")]
    Duplicate(ContentId),
    /// An item has an impossible value.
    #[error("Invalid item '{id}': {reason}")]
    Invalid {
        /// Offending item.
        id: ContentId,
        /// What is wrong.
        reason: &'static str,
    },
}

/// All authored items keyed by identifier.
#[derive(Debug, Clone, Default)]
pub struct ItemDatabase {
    items: BTreeMap<ContentId, Item>,
}

fn positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

fn shape_is_valid(shape: AoeShape) -> bool {
    match shape {
        AoeShape::Sphere { radius_m } => positive(radius_m),
        AoeShape::Cone {
            length_m,
            angle_deg,
        } => positive(length_m) && positive(angle_deg) && angle_deg < 360.0,
        AoeShape::Line { length_m, width_m } => positive(length_m) && positive(width_m),
        AoeShape::Cylinder { radius_m, height_m } => positive(radius_m) && positive(height_m),
    }
}

fn problem(item: &Item) -> Option<&'static str> {
    let ItemType::Weapon(weapon) = &item.item_type else {
        return None;
    };
    if weapon.damage.count == 0 || weapon.damage.sides == 0 {
        Some("damage dice must be non-zero")
    } else if !(1..=2).contains(&weapon.hands_required) {
        Some("hands_required must be 1 or 2")
    } else if !positive(weapon.reach_m) {
        Some("reach_m must be positive")
    } else if weapon.range_m.is_some_and(|range| !positive(range)) {
        Some("range_m must be positive")
    } else if weapon.aoe_shape.is_some_and(|shape| !shape_is_valid(shape)) {
        Some("aoe_shape dimensions must be positive")
    } else {
        None
    }
}

impl ItemDatabase {
    /// Parses a RON list of items.
    ///
    /// # Errors
    ///
    /// Returns [`ItemDatabaseError`] for bad RON, duplicates, or invalid values.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::items::ItemDatabase;
    ///
    /// let db = ItemDatabase::from_ron("[]").expect("empty list");
    /// assert!(db.is_empty());
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, ItemDatabaseError> {
        let list: Vec<Item> = ron::from_str(text)?;
        let mut db = Self::default();
        for item in list {
            db.insert(item)?;
        }
        Ok(db)
    }

    /// Loads `items.ron`.
    ///
    /// # Errors
    ///
    /// Returns [`ItemDatabaseError`] on I/O, parse, or validation failure.
    pub fn load_from_file(path: &Path) -> Result<Self, ItemDatabaseError> {
        let text = std::fs::read_to_string(path).map_err(|source| ItemDatabaseError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::from_ron(&text)
    }

    /// Adds one validated item.
    ///
    /// # Errors
    ///
    /// Returns [`ItemDatabaseError::Duplicate`] or [`ItemDatabaseError::Invalid`].
    pub fn insert(&mut self, item: Item) -> Result<(), ItemDatabaseError> {
        if let Some(reason) = problem(&item) {
            return Err(ItemDatabaseError::Invalid {
                id: item.id,
                reason,
            });
        }
        if self.items.contains_key(&item.id) {
            return Err(ItemDatabaseError::Duplicate(item.id));
        }
        self.items.insert(item.id.clone(), item);
        Ok(())
    }

    /// Looks up an item.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&Item> {
        self.items.get(id)
    }

    /// All items in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &Item> {
        self.items.values()
    }

    /// Number of items.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether the database has no items.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_from_ron_with_various_items_validates() {
        let weapon = |extra: &str| {
            format!(
                r#"(id: "w", name: "W", item_type: Weapon((damage: (count: 1, sides: 6, bonus: 0){extra})))"#
            )
        };
        let cases = [
            (format!("[{}]", weapon("")), true),
            (format!("[{}, {}]", weapon(""), weapon("")), false),
            (format!("[{}]", weapon(", hands_required: 3")), false),
            (format!("[{}]", weapon(", reach_m: 0.0")), false),
            (format!("[{}]", weapon(", range_m: Some(-1.0)")), false),
            (
                format!("[{}]", weapon(", aoe_shape: Some(Sphere(radius_m: 0.0))")),
                false,
            ),
        ];
        for (text, ok) in cases {
            assert_eq!(ItemDatabase::from_ron(&text).is_ok(), ok, "input: {text}");
        }
    }

    #[test]
    fn test_fixture_items_load() {
        let db = ItemDatabase::from_ron(include_str!(
            "../../../../data/test_campaign/data/items.ron"
        ));
        assert!(db.is_ok(), "{:?}", db.err());
    }
}
