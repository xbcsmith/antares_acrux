// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The d20 skill-check overlay: a tumbling die that settles on the natural
//! roll, then the `natural + bonuses = total vs DC` breakdown.
//!
//! The state machine is plain data advanced by `dt`, so it is deterministic
//! and testable without a window.

use acrux_protocol::dialogue::DialogueEvent;
use bevy::prelude::*;

/// How long the overlay stays up in total, in seconds.
pub const OVERLAY_SECS: f32 = 2.5;
/// How long the die tumbles before it settles, in seconds.
pub const TUMBLE_SECS: f32 = 1.0;
/// Fade-out at the end of the overlay, in seconds.
pub const FADE_SECS: f32 = 0.4;
/// Faces shown per second while tumbling.
const TUMBLE_RATE: f32 = 24.0;

/// A rolled check as shown by the overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollInfo {
    /// Tag label, such as `[Persuasion DC 14]`.
    pub label: String,
    /// The d20 result.
    pub natural: u8,
    /// Named parts of the bonus.
    pub breakdown: Vec<(String, i32)>,
    /// `natural + bonus`.
    pub total: i32,
    /// Difficulty class.
    pub dc: i32,
    /// Whether the check passed.
    pub success: bool,
}

impl RollInfo {
    /// Builds the info from a `CheckRolled` event; `None` for other events.
    #[must_use]
    pub fn from_event(event: &DialogueEvent) -> Option<Self> {
        match event {
            DialogueEvent::CheckRolled {
                label,
                natural,
                breakdown,
                total,
                dc,
                success,
                ..
            } => Some(Self {
                label: label.clone(),
                natural: *natural,
                breakdown: breakdown.clone(),
                total: *total,
                dc: *dc,
                success: *success,
            }),
            _ => None,
        }
    }

    /// `12 +3 scaling +2 trained = 17 vs DC 14`. Zero parts are omitted.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::dialogue::roll_overlay::RollInfo;
    ///
    /// let info = RollInfo {
    ///     label: "[Persuasion DC 14]".into(),
    ///     natural: 12,
    ///     breakdown: vec![("scaling".into(), 3), ("race".into(), 0), ("trained".into(), 2)],
    ///     total: 17,
    ///     dc: 14,
    ///     success: true,
    /// };
    /// assert_eq!(info.breakdown_line(), "12 +3 scaling +2 trained = 17 vs DC 14");
    /// ```
    #[must_use]
    pub fn breakdown_line(&self) -> String {
        let mut line = self.natural.to_string();
        for (label, value) in self.breakdown.iter().filter(|(_, v)| *v != 0) {
            line.push_str(&format!(" {value:+} {label}"));
        }
        line.push_str(&format!(" = {} vs DC {}", self.total, self.dc));
        line
    }
}

/// Phase of the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RollPhase {
    /// The die is still tumbling.
    Tumbling,
    /// The die shows the natural roll and the breakdown is visible.
    Settled,
}

/// The timed d20 overlay.
///
/// # Examples
///
/// ```
/// use acrux_client::dialogue::roll_overlay::{RollInfo, RollOverlay, RollPhase};
///
/// let mut overlay = RollOverlay::default();
/// assert!(!overlay.is_active());
/// overlay.start(RollInfo {
///     label: "[Stat DC 10]".into(),
///     natural: 17,
///     breakdown: vec![],
///     total: 17,
///     dc: 10,
///     success: true,
/// });
/// assert_eq!(overlay.phase(), Some(RollPhase::Tumbling));
/// overlay.advance(1.5);
/// assert_eq!(overlay.displayed_value(), Some(17));
/// overlay.advance(2.0);
/// assert!(!overlay.is_active());
/// ```
#[derive(Resource, Debug, Clone, Default)]
pub struct RollOverlay {
    roll: Option<RollInfo>,
    elapsed: f32,
}

impl RollOverlay {
    /// Shows `roll`, replacing any overlay still up.
    pub fn start(&mut self, roll: RollInfo) {
        self.roll = Some(roll);
        self.elapsed = 0.0;
    }

    /// Advances time; the overlay expires after [`OVERLAY_SECS`].
    pub fn advance(&mut self, dt: f32) {
        if self.roll.is_none() {
            return;
        }
        self.elapsed += dt.max(0.0);
        if self.elapsed >= OVERLAY_SECS {
            self.roll = None;
            self.elapsed = 0.0;
        }
    }

    /// Whether the overlay is showing.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.roll.is_some()
    }

    /// The roll being shown.
    #[must_use]
    pub const fn roll(&self) -> Option<&RollInfo> {
        self.roll.as_ref()
    }

    /// Tumbling or settled; `None` when inactive.
    #[must_use]
    pub fn phase(&self) -> Option<RollPhase> {
        self.roll.as_ref()?;
        Some(if self.elapsed < TUMBLE_SECS {
            RollPhase::Tumbling
        } else {
            RollPhase::Settled
        })
    }

    /// The face to draw: a deterministic sequence while tumbling, then the
    /// natural roll.
    #[must_use]
    pub fn displayed_value(&self) -> Option<u8> {
        let roll = self.roll.as_ref()?;
        if self.elapsed >= TUMBLE_SECS {
            return Some(roll.natural);
        }
        // Truncation is intended: this counts whole faces shown so far.
        let tick = (self.elapsed * TUMBLE_RATE) as u32;
        let face = (tick * 7 + u32::from(roll.natural)) % 20 + 1;
        Some(u8::try_from(face).unwrap_or(1))
    }

    /// Opacity from `1.0` down to `0.0` over the last [`FADE_SECS`].
    #[must_use]
    pub fn alpha(&self) -> f32 {
        if self.roll.is_none() {
            return 0.0;
        }
        ((OVERLAY_SECS - self.elapsed) / FADE_SECS).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(natural: u8) -> RollInfo {
        RollInfo {
            label: String::new(),
            natural,
            breakdown: vec![("a".into(), 2), ("b".into(), 0), ("c".into(), -1)],
            total: i32::from(natural) + 1,
            dc: 12,
            success: false,
        }
    }

    #[test]
    fn test_advance_with_elapsed_time_tumbles_settles_and_expires() {
        // (time advanced, phase, displayed value, alpha)
        let cases = [
            (0.0, Some(RollPhase::Tumbling), None, 1.0),
            (0.99, Some(RollPhase::Tumbling), None, 1.0),
            (1.0, Some(RollPhase::Settled), Some(9), 1.0),
            (2.2, Some(RollPhase::Settled), Some(9), 0.75),
            (2.5, None, None, 0.0),
        ];
        for (time, phase, shown, alpha) in cases {
            let mut overlay = RollOverlay::default();
            overlay.start(info(9));
            overlay.advance(time);
            assert_eq!(overlay.phase(), phase, "t={time}");
            if let Some(shown) = shown {
                assert_eq!(overlay.displayed_value(), Some(shown), "t={time}");
            } else if phase.is_some() {
                let face = overlay.displayed_value().unwrap_or(0);
                assert!((1..=20).contains(&face), "t={time}");
            }
            assert!((overlay.alpha() - alpha).abs() < 0.01, "t={time}");
            assert_eq!(overlay.is_active(), phase.is_some(), "t={time}");
        }
    }

    #[test]
    fn test_breakdown_line_with_zero_and_negative_parts_omits_zero() {
        assert_eq!(info(9).breakdown_line(), "9 +2 a -1 c = 10 vs DC 12");
    }
}
