// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Persistent fog-of-war exploration grid and player-placed map pins.

use crate::journal::sanitize_journal_text;
use crate::timestamp::utc_now_rfc3339;
use crate::types::{ContentId, EntityUid};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Edge length of a single fog-of-war grid cell in meters.
pub const AUTOMAP_CELL_SIZE_M: f32 = 2.0;

/// Number of cells per chunk edge (`16 x 16 = 256` cells = `32 m x 32 m`).
pub const AUTOMAP_CHUNK_CELLS: i32 = 16;

/// Maximum number of characters allowed in a map pin label.
pub const MAP_PIN_LABEL_MAX_CHARS: usize = 64;

/// Maximum number of characters allowed in a map pin note.
pub const MAP_PIN_NOTE_MAX_CHARS: usize = 256;

/// Maximum number of player map pins permitted per area.
pub const MAP_MAX_PINS_PER_AREA: usize = 64;

/// Three-tier fog-of-war visibility classification for map rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VisibilityTier {
    /// Never seen by the party.
    Unexplored,
    /// Previously seen, currently outside active party sight.
    Explored,
    /// Currently within active party sight.
    ActiveVision,
}

/// Visual icon category for a player-placed [`MapPin`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MapPinIcon {
    /// General note marker.
    Note,
    /// Danger or ambush warning.
    Danger,
    /// Treasure or loot cache.
    Treasure,
    /// Quest-related point of interest.
    Quest,
    /// Merchant or service location.
    Shop,
    /// Area entrance, exit, or staircase.
    Entrance,
}

impl MapPinIcon {
    /// All pin icon variants in display order.
    pub const ALL: [Self; 6] = [
        Self::Note,
        Self::Danger,
        Self::Treasure,
        Self::Quest,
        Self::Shop,
        Self::Entrance,
    ];

    /// Human-readable label for the pin icon.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::automap::MapPinIcon;
    ///
    /// assert_eq!(MapPinIcon::Danger.label(), "Danger");
    /// ```
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Note => "Note",
            Self::Danger => "Danger",
            Self::Treasure => "Treasure",
            Self::Quest => "Quest",
            Self::Shop => "Shop",
            Self::Entrance => "Entrance",
        }
    }
}

/// A persistent player-placed annotation on an area's automap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapPin {
    /// Unique runtime identifier for this pin.
    pub id: EntityUid,
    /// Area where the pin is placed.
    pub area_id: ContentId,
    /// Dungeon floor level (`0` for outdoors or ground floor).
    pub floor_level: i32,
    /// World `[x, z]` coordinates in meters.
    pub position: [f32; 2],
    /// Short pin label.
    pub label: String,
    /// Optional longer note.
    pub note: String,
    /// Pin icon category.
    pub icon: MapPinIcon,
    /// Wall-clock RFC-3339 UTC timestamp when the pin was created.
    pub created_utc: String,
}

/// Per-area fog-of-war bitset chunks and explored world bounds.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AreaExploration {
    /// Explored cells keyed by `floor_level` -> chunk `(cx, cz)` -> `[u64; 4]` bitset.
    #[serde(default)]
    pub chunks: BTreeMap<i32, BTreeMap<(i32, i32), [u64; 4]>>,
    /// World-space `[min_x, min_z, max_x, max_z]` bounding box of revealed cells.
    #[serde(default)]
    pub revealed_bounds: Option<[f32; 4]>,
}

/// Persistent automap exploration memory and player pins across all visited areas.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AutomapMemory {
    /// Exploration progress keyed by area identifier.
    #[serde(default)]
    pub areas: BTreeMap<ContentId, AreaExploration>,
    /// Player-placed map pins across all areas.
    #[serde(default)]
    pub pins: Vec<MapPin>,
    /// Monotonic revision counter incremented whenever any cell becomes newly explored.
    #[serde(skip)]
    pub explored_revision: u64,
}

/// Errors produced when mutating [`AutomapMemory`] pins.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum AutomapError {
    /// The supplied pin label was empty after sanitization.
    #[error("Map pin label cannot be empty")]
    EmptyLabel,
    /// No map pin with the given ID exists.
    #[error("Map pin '{0}' was not found")]
    PinNotFound(EntityUid),
    /// The area has reached [`MAP_MAX_PINS_PER_AREA`].
    #[error("Area '{0}' has reached the maximum number of map pins")]
    PinLimitReached(ContentId),
}

/// Converts continuous world `(x, z)` meters into `2.0 m` cell indices `(gx, gz)`.
///
/// # Examples
///
/// ```
/// use acrux_domain::automap::world_to_cell;
///
/// assert_eq!(world_to_cell(0.0, 0.0), (0, 0));
/// assert_eq!(world_to_cell(-0.1, 2.5), (-1, 1));
/// ```
#[must_use]
pub fn world_to_cell(x: f32, z: f32) -> (i32, i32) {
    (
        (x / AUTOMAP_CELL_SIZE_M).floor() as i32,
        (z / AUTOMAP_CELL_SIZE_M).floor() as i32,
    )
}

/// Maps a cell coordinate `(gx, gz)` to `(chunk_coords, u64_word_index, bit_mask)`.
///
/// Uses Euclidean division so negative coordinates map cleanly into `16 x 16` chunks.
///
/// # Examples
///
/// ```
/// use acrux_domain::automap::cell_to_chunk_bit;
///
/// let (chunk, word, mask) = cell_to_chunk_bit(-1, -1);
/// assert_eq!(chunk, (-1, -1));
/// assert_eq!(word, 3);
/// assert_eq!(mask, 1u64 << 63);
/// ```
#[must_use]
pub fn cell_to_chunk_bit(gx: i32, gz: i32) -> ((i32, i32), usize, u64) {
    let cx = gx.div_euclid(AUTOMAP_CHUNK_CELLS);
    let cz = gz.div_euclid(AUTOMAP_CHUNK_CELLS);
    let lx = gx.rem_euclid(AUTOMAP_CHUNK_CELLS);
    let lz = gz.rem_euclid(AUTOMAP_CHUNK_CELLS);
    let bit_index = (lz * AUTOMAP_CHUNK_CELLS + lx) as usize;
    let word = bit_index / 64;
    let mask = 1u64 << (bit_index % 64);
    ((cx, cz), word, mask)
}

impl AutomapMemory {
    /// Returns `true` if the world point `(x, z)` on `floor` in `area` has been explored.
    #[must_use]
    pub fn is_explored(&self, area: &ContentId, floor: i32, x: f32, z: f32) -> bool {
        let (gx, gz) = world_to_cell(x, z);
        self.is_cell_explored(area, floor, gx, gz)
    }

    /// Returns `true` if cell `(gx, gz)` on `floor` in `area` has been explored.
    #[must_use]
    pub fn is_cell_explored(&self, area: &ContentId, floor: i32, gx: i32, gz: i32) -> bool {
        let Some(area_exp) = self.areas.get(area) else {
            return false;
        };
        let Some(floor_chunks) = area_exp.chunks.get(&floor) else {
            return false;
        };
        let (chunk_key, word, mask) = cell_to_chunk_bit(gx, gz);
        floor_chunks
            .get(&chunk_key)
            .is_some_and(|bits| (bits[word] & mask) != 0)
    }

    /// Reveals all cells within `radius_m` of `(cx, cz)` on `floor` in `area`
    /// that have unobstructed 2D grid line-of-sight from the center cell.
    ///
    /// Returns the number of newly explored cells.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::automap::AutomapMemory;
    /// use acrux_domain::types::ContentId;
    ///
    /// let mut mem = AutomapMemory::default();
    /// let area = ContentId::new("meadow").expect("valid id");
    /// let count = mem.reveal_disc(&area, 0, 0.0, 0.0, 4.0, |_, _| false);
    /// assert!(count > 0);
    /// assert!(mem.is_explored(&area, 0, 0.0, 0.0));
    /// ```
    pub fn reveal_disc(
        &mut self,
        area: &ContentId,
        floor: i32,
        cx: f32,
        cz: f32,
        radius_m: f32,
        blocked: impl Fn(i32, i32) -> bool,
    ) -> usize {
        if !radius_m.is_finite() || radius_m <= 0.0 || !cx.is_finite() || !cz.is_finite() {
            return 0;
        }
        let (cgx, cgz) = world_to_cell(cx, cz);
        let r_cells = (radius_m / AUTOMAP_CELL_SIZE_M).ceil() as i32;
        let r_sq = radius_m * radius_m;

        let area_exp = self.areas.entry(area.clone()).or_default();
        let floor_chunks = area_exp.chunks.entry(floor).or_default();
        let mut newly_revealed = 0usize;

        for dz in -r_cells..=r_cells {
            for dx in -r_cells..=r_cells {
                let gx = cgx + dx;
                let gz = cgz + dz;
                let cell_cx = (gx as f32 + 0.5) * AUTOMAP_CELL_SIZE_M;
                let cell_cz = (gz as f32 + 0.5) * AUTOMAP_CELL_SIZE_M;
                let dist_sq = (cell_cx - cx) * (cell_cx - cx) + (cell_cz - cz) * (cell_cz - cz);
                if dist_sq > r_sq {
                    continue;
                }
                if !has_line_of_sight(cgx, cgz, gx, gz, &blocked) {
                    continue;
                }

                let (chunk_key, word, mask) = cell_to_chunk_bit(gx, gz);
                let bits = floor_chunks.entry(chunk_key).or_insert([0; 4]);
                if (bits[word] & mask) == 0 {
                    bits[word] |= mask;
                    newly_revealed += 1;

                    let min_x = gx as f32 * AUTOMAP_CELL_SIZE_M;
                    let min_z = gz as f32 * AUTOMAP_CELL_SIZE_M;
                    let max_x = min_x + AUTOMAP_CELL_SIZE_M;
                    let max_z = min_z + AUTOMAP_CELL_SIZE_M;
                    area_exp.revealed_bounds = Some(match area_exp.revealed_bounds {
                        Some([bx0, bz0, bx1, bz1]) => [
                            bx0.min(min_x),
                            bz0.min(min_z),
                            bx1.max(max_x),
                            bz1.max(max_z),
                        ],
                        None => [min_x, min_z, max_x, max_z],
                    });
                }
            }
        }

        if newly_revealed > 0 {
            self.explored_revision = self.explored_revision.saturating_add(1);
        }
        newly_revealed
    }

    /// Adds a player map pin to `area_id`.
    ///
    /// # Errors
    ///
    /// Returns [`AutomapError::EmptyLabel`] if `label` is empty after sanitization,
    /// or [`AutomapError::PinLimitReached`] if `area_id` already has [`MAP_MAX_PINS_PER_AREA`] pins.
    pub fn add_pin(
        &mut self,
        area_id: ContentId,
        floor_level: i32,
        position: [f32; 2],
        label: &str,
        note: &str,
        icon: MapPinIcon,
    ) -> Result<MapPin, AutomapError> {
        let clean_label = sanitize_journal_text(label, MAP_PIN_LABEL_MAX_CHARS);
        if clean_label.is_empty() {
            return Err(AutomapError::EmptyLabel);
        }
        let area_count = self.pins.iter().filter(|p| p.area_id == area_id).count();
        if area_count >= MAP_MAX_PINS_PER_AREA {
            return Err(AutomapError::PinLimitReached(area_id));
        }
        let clean_note = sanitize_journal_text(note, MAP_PIN_NOTE_MAX_CHARS);
        let pin = MapPin {
            id: EntityUid::new(),
            area_id,
            floor_level,
            position,
            label: clean_label,
            note: clean_note,
            icon,
            created_utc: utc_now_rfc3339(),
        };
        self.pins.push(pin.clone());
        Ok(pin)
    }

    /// Updates an existing map pin's label, note, and icon.
    ///
    /// # Errors
    ///
    /// Returns [`AutomapError::EmptyLabel`] if `label` is empty after sanitization,
    /// or [`AutomapError::PinNotFound`] if `id` does not exist.
    pub fn edit_pin(
        &mut self,
        id: EntityUid,
        label: &str,
        note: &str,
        icon: MapPinIcon,
    ) -> Result<MapPin, AutomapError> {
        let clean_label = sanitize_journal_text(label, MAP_PIN_LABEL_MAX_CHARS);
        if clean_label.is_empty() {
            return Err(AutomapError::EmptyLabel);
        }
        let clean_note = sanitize_journal_text(note, MAP_PIN_NOTE_MAX_CHARS);
        let pin = self
            .pins
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or(AutomapError::PinNotFound(id))?;
        pin.label = clean_label;
        pin.note = clean_note;
        pin.icon = icon;
        Ok(pin.clone())
    }

    /// Removes a map pin by ID.
    ///
    /// # Errors
    ///
    /// Returns [`AutomapError::PinNotFound`] if `id` does not exist.
    pub fn remove_pin(&mut self, id: EntityUid) -> Result<(), AutomapError> {
        let idx = self
            .pins
            .iter()
            .position(|p| p.id == id)
            .ok_or(AutomapError::PinNotFound(id))?;
        self.pins.remove(idx);
        Ok(())
    }

    /// Returns all pins belonging to `area_id`.
    #[must_use]
    pub fn pins_in_area(&self, area_id: &ContentId) -> Vec<&MapPin> {
        self.pins.iter().filter(|p| &p.area_id == area_id).collect()
    }
}

/// 2D Bresenham grid ray from `(x0, z0)` to `(x1, z1)`.
///
/// Intermediate cells (strictly between start and target) block sight if
/// `blocked(x, z)` returns `true`. The target cell itself is still visible so
/// dungeon wall faces are revealed on the automap.
fn has_line_of_sight(
    x0: i32,
    z0: i32,
    x1: i32,
    z1: i32,
    blocked: &impl Fn(i32, i32) -> bool,
) -> bool {
    if x0 == x1 && z0 == z1 {
        return true;
    }
    let dx = (x1 - x0).abs();
    let dz = -(z1 - z0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sz = if z0 < z1 { 1 } else { -1 };
    let mut err = dx + dz;
    let mut x = x0;
    let mut z = z0;

    loop {
        if (x != x0 || z != z0) && (x != x1 || z != z1) && blocked(x, z) {
            return false;
        }
        if x == x1 && z == z1 {
            return true;
        }
        let e2 = 2 * err;
        if e2 >= dz {
            if x == x1 {
                return true;
            }
            err += dz;
            x += sx;
        }
        if e2 <= dx {
            if z == z1 {
                return true;
            }
            err += dx;
            z += sz;
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_automap_cell_chunk_indexing_handles_negative_and_positive_coords() {
        let cases = [
            ((0.0, 0.0), (0, 0), (0, 0), 0usize, 1u64),
            ((31.9, 31.9), (15, 15), (0, 0), 3usize, 1u64 << 63),
            ((32.0, 0.0), (16, 0), (1, 0), 0usize, 1u64),
            ((-0.1, -0.1), (-1, -1), (-1, -1), 3usize, 1u64 << 63),
            ((-32.0, -32.0), (-16, -16), (-1, -1), 0usize, 1u64),
        ];
        for ((wx, wz), expected_cell, expected_chunk, expected_word, expected_mask) in cases {
            let cell = world_to_cell(wx, wz);
            assert_eq!(cell, expected_cell, "world=({wx}, {wz})");
            let (chunk, word, mask) = cell_to_chunk_bit(cell.0, cell.1);
            assert_eq!(
                (chunk, word, mask),
                (expected_chunk, expected_word, expected_mask),
                "cell={cell:?}"
            );
        }
    }

    #[test]
    fn test_automap_reveal_disc_respects_wall_occlusion_and_floor_isolation() {
        let mut mem = AutomapMemory::default();
        let area = ContentId::new("crypt").expect("valid id");
        // Wall along gx = 2
        let count = mem.reveal_disc(&area, 1, 1.0, 1.0, 10.0, |gx, _gz| gx == 2);
        assert!(count > 0);
        // Center and wall cell itself are revealed on floor 1
        assert!(mem.is_cell_explored(&area, 1, 0, 0));
        assert!(mem.is_cell_explored(&area, 1, 2, 0));
        // Cell behind wall (gx = 3) is occluded
        assert!(!mem.is_cell_explored(&area, 1, 3, 0));
        // Floor 0 remains completely unexplored
        assert!(!mem.is_cell_explored(&area, 0, 0, 0));
    }

    #[test]
    fn test_automap_pins_crud_validation_and_ron_roundtrip() {
        let mut mem = AutomapMemory::default();
        let area = ContentId::new("meadow").expect("valid id");

        assert_eq!(
            mem.add_pin(area.clone(), 0, [1.0, 2.0], "   ", "", MapPinIcon::Note),
            Err(AutomapError::EmptyLabel)
        );

        let pin = mem
            .add_pin(
                area.clone(),
                0,
                [10.0, -5.0],
                "Bandit Camp",
                "Watch for archers.",
                MapPinIcon::Danger,
            )
            .expect("pin added");
        assert_eq!(mem.pins_in_area(&area).len(), 1);

        let updated = mem
            .edit_pin(pin.id, "Cleared Camp", "Safe now.", MapPinIcon::Treasure)
            .expect("pin edited");
        assert_eq!(updated.label, "Cleared Camp");
        assert_eq!(updated.icon, MapPinIcon::Treasure);

        let encoded = ron::to_string(&mem).expect("serialize");
        let decoded: AutomapMemory = ron::from_str(&encoded).expect("deserialize");
        assert_eq!(decoded.pins.len(), 1);
        assert_eq!(decoded.pins[0].label, "Cleared Camp");

        mem.remove_pin(pin.id).expect("pin removed");
        assert!(mem.pins.is_empty());
    }
}
