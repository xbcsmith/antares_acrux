// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! View-models and rules for the save and load screen.

use acrux_domain::path_security::validate_identifier;
use acrux_protocol::save::SaveSlotInfo;
use acrux_protocol::snapshot::SAVE_VERSION;

/// One line of the slot list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSlotRow {
    /// Slot name.
    pub slot: String,
    /// `YYYY-MM-DD HH:MM` in UTC, or the raw stamp when it is not RFC-3339.
    pub saved_at: String,
    /// Area the party was in, or `"Unknown"`.
    pub area: String,
    /// Adventure day.
    pub day: u32,
    /// Members in the party.
    pub party_size: usize,
    /// Whether this build can load it.
    pub loadable: bool,
}

/// Shortens an RFC-3339 timestamp to minutes for display.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::display_timestamp;
///
/// assert_eq!(display_timestamp("2026-12-06T18:09:41.000000Z"), "2026-12-06 18:09");
/// assert_eq!(display_timestamp("yesterday"), "yesterday");
/// ```
#[must_use]
pub fn display_timestamp(rfc3339: &str) -> String {
    match (rfc3339.get(..10), rfc3339.get(11..16)) {
        (Some(date), Some(time)) if rfc3339.as_bytes().get(10) == Some(&b'T') => {
            format!("{date} {time}")
        }
        _ => rfc3339.to_string(),
    }
}

/// Orders slots newest first and prepares them for display. RFC-3339 UTC
/// stamps sort chronologically as text, so no parsing is needed.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::slot_rows;
/// use acrux_protocol::save::SaveSlotInfo;
///
/// let info = |slot: &str, at: &str| SaveSlotInfo {
///     slot: slot.to_string(),
///     saved_at: at.to_string(),
///     area_id: None,
///     day: 1,
///     party_size: 6,
///     version: acrux_protocol::snapshot::SAVE_VERSION,
/// };
/// let rows = slot_rows(vec![
///     info("old", "2026-01-01T00:00:00Z"),
///     info("new", "2026-06-01T00:00:00Z"),
/// ]);
/// assert_eq!(rows[0].slot, "new");
/// ```
#[must_use]
pub fn slot_rows(mut slots: Vec<SaveSlotInfo>) -> Vec<SaveSlotRow> {
    slots.sort_by(|a, b| {
        b.saved_at
            .cmp(&a.saved_at)
            .then_with(|| a.slot.cmp(&b.slot))
    });
    slots
        .into_iter()
        .map(|info| SaveSlotRow {
            saved_at: display_timestamp(&info.saved_at),
            area: info
                .area_id
                .map_or_else(|| "Unknown".to_string(), |id| id.to_string()),
            day: info.day,
            party_size: info.party_size,
            loadable: info.version == SAVE_VERSION,
            slot: info.slot,
        })
        .collect()
}

/// Checks a slot name typed by the player.
///
/// # Errors
///
/// Returns a message when the name is empty, too long, or has characters other
/// than letters, digits, `_` and `-`.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::validate_slot_name;
///
/// assert!(validate_slot_name("before_boss").is_ok());
/// assert!(validate_slot_name("../escape").is_err());
/// assert!(validate_slot_name("").is_err());
/// ```
pub fn validate_slot_name(name: &str) -> Result<(), String> {
    if name.len() > 48 {
        return Err("Use at most 48 characters".to_string());
    }
    validate_identifier(name).map_err(|_| "Use letters, digits, '_' and '-' only".to_string())
}

/// A free slot name of the form `save_N`.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::next_slot_name;
///
/// assert_eq!(next_slot_name(["save_1", "save_2"].into_iter()), "save_3");
/// assert_eq!(next_slot_name(std::iter::empty::<&str>()), "save_1");
/// ```
#[must_use]
pub fn next_slot_name<'a>(existing: impl Iterator<Item = &'a str>) -> String {
    let highest = existing
        .filter_map(|name| name.strip_prefix("save_")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("save_{}", highest.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(slot: &str, at: &str, version: u32) -> SaveSlotInfo {
        SaveSlotInfo {
            slot: slot.to_string(),
            saved_at: at.to_string(),
            area_id: None,
            day: 3,
            party_size: 4,
            version,
        }
    }

    #[test]
    fn test_slot_rows_sort_newest_first_and_flag_old_versions() {
        let rows = slot_rows(vec![
            info("b", "2026-02-01T10:00:00Z", SAVE_VERSION),
            info("a", "2026-02-01T10:00:00Z", SAVE_VERSION),
            info("c", "2026-03-01T10:00:00Z", SAVE_VERSION + 1),
        ]);
        let order: Vec<&str> = rows.iter().map(|r| r.slot.as_str()).collect();
        assert_eq!(order, ["c", "a", "b"]);
        assert_eq!(
            rows.iter().map(|r| r.loadable).collect::<Vec<_>>(),
            [false, true, true]
        );
    }

    #[test]
    fn test_validate_slot_name_with_various_inputs() {
        let long = "x".repeat(49);
        let cases = [
            ("save_1", true),
            ("My-Save", true),
            ("", false),
            ("a/b", false),
            ("a b", false),
            ("..", false),
            (long.as_str(), false),
        ];
        for (name, ok) in cases {
            assert_eq!(validate_slot_name(name).is_ok(), ok, "{name:?}");
        }
    }
}
