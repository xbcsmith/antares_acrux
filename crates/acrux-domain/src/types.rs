// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Core domain value types: validated identifiers, spatial coordinates, units,
//! game time, and dice expressions.

use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use thiserror::Error;
use uuid::Uuid;

/// Number of feet equivalent to `1.5` meters in tactical RPG rules.
pub const TACTICAL_FEET_PER_1_5_METERS: f32 = 5.0;

/// Conversion factor from meters to tactical feet (`5.0 / 1.5`).
pub const METERS_TO_TACTICAL_FEET: f32 = TACTICAL_FEET_PER_1_5_METERS / 1.5;

/// Errors produced when parsing or validating a [`ContentId`].
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ContentIdError {
    /// The supplied content identifier was empty.
    #[error("ContentId cannot be empty")]
    Empty,
    /// The supplied content identifier contained characters outside `[a-z0-9_]`.
    #[error("ContentId '{0}' must contain only lowercase ASCII letters, digits, or underscores")]
    InvalidCharacters(String),
}

/// Validated lowercase ASCII slug (`^[a-z0-9_]+$`) for all authored RON content definitions.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct ContentId(String);

impl ContentId {
    /// Creates a new [`ContentId`] after verifying it matches `^[a-z0-9_]+$`.
    ///
    /// # Errors
    ///
    /// Returns [`ContentIdError::Empty`] if `value` is empty, or
    /// [`ContentIdError::InvalidCharacters`] if any character is not in `a..=z`,
    /// `0..=9`, or `_`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::ContentId;
    ///
    /// let id = ContentId::new("iron_longsword").expect("valid slug");
    /// assert_eq!(id.as_str(), "iron_longsword");
    /// assert!(ContentId::new("Bad-Slug").is_err());
    /// ```
    pub fn new(value: impl Into<String>) -> Result<Self, ContentIdError> {
        let s = value.into();
        if s.is_empty() {
            return Err(ContentIdError::Empty);
        }
        if !s
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(ContentIdError::InvalidCharacters(s));
        }
        Ok(Self(s))
    }

    /// Returns the underlying slug string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ContentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ContentId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::new(raw).map_err(serde::de::Error::custom)
    }
}

/// Runtime UUIDv7 identifier for spawned actors, items, containers, and sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EntityUid(Uuid);

impl EntityUid {
    /// Generates a new time-ordered UUIDv7 entity identifier.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::EntityUid;
    ///
    /// let uid = EntityUid::new();
    /// assert_eq!(uid.as_uuid().get_version_num(), 7);
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    /// Wraps an existing [`Uuid`].
    #[must_use]
    pub const fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Returns the inner [`Uuid`].
    #[must_use]
    pub const fn as_uuid(self) -> Uuid {
        self.0
    }
}

impl Default for EntityUid {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for EntityUid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Continuous 3D world position in meters (`XZ` horizontal plane, `+Y` up).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct WorldPos(pub [f32; 3]);

impl WorldPos {
    /// World origin `(0.0, 0.0, 0.0)`.
    pub const ZERO: Self = Self([0.0, 0.0, 0.0]);

    /// Constructs a world position from `(x, y, z)` meter coordinates.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::WorldPos;
    ///
    /// let p = WorldPos::from_xyz(3.0, 0.0, 4.0);
    /// assert!((p.distance_xz(WorldPos::ZERO) - 5.0).abs() < 1e-5);
    /// ```
    #[must_use]
    pub const fn from_xyz(x: f32, y: f32, z: f32) -> Self {
        Self([x, y, z])
    }

    /// Returns the X coordinate in meters.
    #[must_use]
    pub const fn x(self) -> f32 {
        self.0[0]
    }

    /// Returns the Y (elevation) coordinate in meters.
    #[must_use]
    pub const fn y(self) -> f32 {
        self.0[1]
    }

    /// Returns the Z coordinate in meters.
    #[must_use]
    pub const fn z(self) -> f32 {
        self.0[2]
    }

    /// Returns the coordinates as `[x, y, z]`.
    #[must_use]
    pub const fn to_array(self) -> [f32; 3] {
        self.0
    }

    /// Computes 3D Euclidean distance to `other` in meters.
    #[must_use]
    pub fn distance(self, other: Self) -> f32 {
        let dx = self.0[0] - other.0[0];
        let dy = self.0[1] - other.0[1];
        let dz = self.0[2] - other.0[2];
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    /// Computes horizontal (`XZ`) Euclidean distance to `other` in meters.
    #[must_use]
    pub fn distance_xz(self, other: Self) -> f32 {
        let dx = self.0[0] - other.0[0];
        let dz = self.0[2] - other.0[2];
        (dx * dx + dz * dz).sqrt()
    }
}

/// User-facing unit system for displaying world distances.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DisplayUnit {
    /// Metric meters (`1.0` world unit = `1.0 m`).
    #[default]
    Meters,
    /// Tactical tabletop feet (`1.5 m = 5 ft`).
    Feet,
}

impl DisplayUnit {
    /// Converts a distance in meters into the selected display unit value.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::DisplayUnit;
    ///
    /// assert!((DisplayUnit::Feet.convert_from_meters(9.0) - 30.0).abs() < 1e-4);
    /// assert!((DisplayUnit::Meters.convert_from_meters(9.0) - 9.0).abs() < 1e-4);
    /// ```
    #[must_use]
    pub fn convert_from_meters(self, meters: f32) -> f32 {
        match self {
            Self::Meters => meters,
            Self::Feet => meters * METERS_TO_TACTICAL_FEET,
        }
    }

    /// Formats a meter distance for UI presentation.
    #[must_use]
    pub fn format_distance(self, meters: f32) -> String {
        match self {
            Self::Meters => format!("{meters:.1} m"),
            Self::Feet => format!("{:.0} ft", self.convert_from_meters(meters)),
        }
    }
}

/// Coarse time-of-day period used for sky lighting and schedules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TimeOfDay {
    /// Deep night (`22:00..05:00`).
    Night,
    /// Dawn transition (`05:00..07:00`).
    Dawn,
    /// Morning daylight (`07:00..12:00`).
    Morning,
    /// Afternoon daylight (`12:00..17:00`).
    Afternoon,
    /// Dusk transition (`17:00..19:00`).
    Dusk,
    /// Evening twilight (`19:00..22:00`).
    Evening,
}

/// How adventure days group into months and years.
///
/// `GameTime::day` counts days from the start of the adventure; the calendar
/// only decides how that count is shown. The default is twelve months of
/// thirty days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Calendar {
    /// Days in one month (at least 1).
    pub days_per_month: u32,
    /// Months in one year (at least 1).
    pub months_per_year: u32,
    /// Year number on the first day of the adventure.
    pub start_year: u32,
    /// Name of each month in order. Empty means months are shown by number;
    /// otherwise there must be one name per month.
    pub month_names: Vec<String>,
}

impl Default for Calendar {
    fn default() -> Self {
        Self {
            days_per_month: 30,
            months_per_year: 12,
            start_year: 1,
            month_names: Vec::new(),
        }
    }
}

impl Calendar {
    /// The name of `month` (counted from 1), or `M<number>` when the calendar
    /// has no name for it.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::Calendar;
    ///
    /// let mut calendar = Calendar::default();
    /// assert_eq!(calendar.month_name(2), "M2");
    /// calendar.month_names = vec!["Frost".into(), "Thaw".into()];
    /// assert_eq!(calendar.month_name(2), "Thaw");
    /// ```
    #[must_use]
    pub fn month_name(&self, month: u32) -> String {
        usize::try_from(month.saturating_sub(1))
            .ok()
            .and_then(|i| self.month_names.get(i))
            .map_or_else(|| format!("M{month}"), Clone::clone)
    }

    /// Days in one year, never less than 1.
    #[must_use]
    pub fn days_per_year(&self) -> u32 {
        self.days_per_month
            .max(1)
            .saturating_mul(self.months_per_year.max(1))
    }
}

/// A calendar year, month, and day of month, all counted from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Date {
    /// Year number.
    pub year: u32,
    /// Month of the year.
    pub month: u32,
    /// Day of the month.
    pub day: u32,
}

/// In-game calendar and clock state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameTime {
    /// 1-indexed adventure day.
    pub day: u32,
    /// Hour of day (`0..24`).
    pub hour: u8,
    /// Minute of hour (`0..60`).
    pub minute: u8,
    /// Second of minute (`0..60`). Saves from before seconds existed read 0.
    #[serde(default)]
    pub second: u8,
}

impl Default for GameTime {
    fn default() -> Self {
        Self {
            day: 1,
            hour: 9,
            minute: 0,
            second: 0,
        }
    }
}

impl GameTime {
    /// Returns the coarse [`TimeOfDay`] bucket for the current hour.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::{GameTime, TimeOfDay};
    ///
    /// let t = GameTime { day: 1, hour: 6, minute: 30, second: 0 };
    /// assert_eq!(t.time_of_day(), TimeOfDay::Dawn);
    /// ```
    #[must_use]
    pub const fn time_of_day(self) -> TimeOfDay {
        match self.hour {
            5..=6 => TimeOfDay::Dawn,
            7..=11 => TimeOfDay::Morning,
            12..=16 => TimeOfDay::Afternoon,
            17..=18 => TimeOfDay::Dusk,
            19..=21 => TimeOfDay::Evening,
            _ => TimeOfDay::Night,
        }
    }

    /// Returns fractional hours since midnight in `[0.0, 24.0)`.
    #[must_use]
    pub fn fractional_hour(self) -> f32 {
        f32::from(self.hour % 24) + f32::from(self.minute % 60) / 60.0
    }

    /// Whether the hour falls in the dark period (`Night`).
    #[must_use]
    pub const fn is_night(self) -> bool {
        matches!(self.time_of_day(), TimeOfDay::Night)
    }

    /// The calendar date of this day under `calendar`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::{Calendar, GameTime};
    ///
    /// let t = GameTime { day: 31, hour: 8, minute: 0, second: 0 };
    /// let date = t.date(&Calendar::default());
    /// assert_eq!((date.year, date.month, date.day), (1, 2, 1));
    /// ```
    #[must_use]
    pub fn date(self, calendar: &Calendar) -> Date {
        let days_per_month = calendar.days_per_month.max(1);
        let days_per_year = calendar.days_per_year();
        let index = self.day.saturating_sub(1);
        let in_year = index % days_per_year;
        Date {
            year: calendar.start_year.saturating_add(index / days_per_year),
            month: in_year / days_per_month + 1,
            day: in_year % days_per_month + 1,
        }
    }

    /// Advances the game clock by `seconds` seconds, rolling over minutes,
    /// hours, and days. Returns the number of whole minute boundaries crossed,
    /// which is what conditions and spell durations count down on.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::GameTime;
    ///
    /// let mut t = GameTime { day: 1, hour: 0, minute: 0, second: 50 };
    /// assert_eq!(t.advance_seconds(20), 1);
    /// assert_eq!((t.minute, t.second), (1, 10));
    /// ```
    pub fn advance_seconds(&mut self, seconds: u32) -> u32 {
        let total = u32::from(self.second).saturating_add(seconds);
        self.second = (total % 60) as u8;
        let minutes = total / 60;
        self.advance_minutes(minutes);
        minutes
    }

    /// Advances the game clock by `hours` hours.
    pub fn advance_hours(&mut self, hours: u32) {
        self.advance_minutes(hours.saturating_mul(60));
    }

    /// Advances the game clock by `days` whole days.
    pub fn advance_days(&mut self, days: u32) {
        self.day = self.day.saturating_add(days);
    }

    /// Advances the game clock by `minutes` minutes, rolling over hours and days.
    pub fn advance_minutes(&mut self, minutes: u32) {
        let total_minutes = u32::from(self.hour) * 60 + u32::from(self.minute) + minutes;
        let extra_days = total_minutes / (24 * 60);
        let rem = total_minutes % (24 * 60);
        self.day = self.day.saturating_add(extra_days);
        self.hour = (rem / 60) as u8;
        self.minute = (rem % 60) as u8;
    }
}

/// Standard tabletop dice roll specification (`count`d`sides` + `bonus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiceRoll {
    /// Number of dice to roll.
    pub count: u8,
    /// Number of faces per die.
    pub sides: u8,
    /// Flat modifier added to the sum.
    pub bonus: i16,
}

impl DiceRoll {
    /// Creates a new dice expression.
    #[must_use]
    pub const fn new(count: u8, sides: u8, bonus: i16) -> Self {
        Self {
            count,
            sides,
            bonus,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_content_id_valid_slugs() {
        let id = ContentId::new("goblin_archer_01");
        assert!(id.is_ok());
        assert_eq!(
            id.map(|v| v.as_str().to_string()),
            Ok("goblin_archer_01".to_string())
        );
    }

    #[test]
    fn test_content_id_rejects_invalid_inputs() {
        assert_eq!(ContentId::new(""), Err(ContentIdError::Empty));
        assert!(matches!(
            ContentId::new("UpperCase"),
            Err(ContentIdError::InvalidCharacters(_))
        ));
        assert!(matches!(
            ContentId::new("kebab-case"),
            Err(ContentIdError::InvalidCharacters(_))
        ));
        assert!(matches!(
            ContentId::new("has space"),
            Err(ContentIdError::InvalidCharacters(_))
        ));
    }

    #[test]
    fn test_entity_uid_roundtrip_and_v7() {
        let uid = EntityUid::new();
        assert_eq!(uid.as_uuid().get_version_num(), 7);
        let encoded = ron::to_string(&uid);
        assert!(encoded.is_ok());
        if let Ok(text) = encoded {
            let decoded: Result<EntityUid, _> = ron::from_str(&text);
            assert_eq!(decoded, Ok(uid));
        }
    }

    #[test]
    fn test_display_unit_formatting() {
        assert_eq!(DisplayUnit::Meters.format_distance(9.0), "9.0 m");
        assert_eq!(DisplayUnit::Feet.format_distance(9.0), "30 ft");
    }

    #[test]
    fn test_game_time_rollover() {
        let mut t = GameTime {
            day: 1,
            hour: 23,
            minute: 30,
            second: 0,
        };
        t.advance_minutes(90);
        assert_eq!(t.day, 2);
        assert_eq!(t.hour, 1);
        assert_eq!(t.minute, 0);
        assert_eq!(t.time_of_day(), TimeOfDay::Night);
    }

    #[test]
    fn test_game_time_date_follows_the_calendar() {
        let default = Calendar::default();
        let short = Calendar {
            days_per_month: 10,
            months_per_year: 4,
            start_year: 1000,
            month_names: Vec::new(),
        };
        let cases = [
            (1, &default, (1, 1, 1)),
            (30, &default, (1, 1, 30)),
            (31, &default, (1, 2, 1)),
            (361, &default, (2, 1, 1)),
            (41, &short, (1001, 1, 1)),
            (35, &short, (1000, 4, 5)),
        ];
        for (day, calendar, expected) in cases {
            let time = GameTime {
                day,
                hour: 0,
                minute: 0,
                second: 0,
            };
            let d = time.date(calendar);
            assert_eq!((d.year, d.month, d.day), expected, "day {day}");
        }
    }
}
