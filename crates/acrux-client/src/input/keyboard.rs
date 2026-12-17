// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Lead Character switching and order cancelling.

use crate::session::{ClientSettings, SimCommand, SnapCameraToLead, key_code};
use acrux_protocol::GameCommand;
use bevy::prelude::*;

/// Detects two consecutive presses of the same party slot key.
///
/// # Examples
///
/// ```
/// use acrux_client::input::DoubleTap;
///
/// let mut taps = DoubleTap::default();
/// assert!(!taps.press(1, 10.0, 0.35));
/// assert!(taps.press(1, 10.2, 0.35));
/// // A third press starts over.
/// assert!(!taps.press(1, 10.3, 0.35));
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct DoubleTap {
    last: Option<(usize, f64)>,
}

impl DoubleTap {
    /// Records a press of `slot` at `now_secs` and returns `true` when it
    /// completes a double tap within `window_secs`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::input::DoubleTap;
    ///
    /// let mut taps = DoubleTap::default();
    /// assert!(!taps.press(0, 1.0, 0.35));
    /// // Another slot, then a press that comes too late.
    /// assert!(!taps.press(1, 1.1, 0.35));
    /// assert!(!taps.press(1, 2.0, 0.35));
    /// assert!(taps.press(1, 2.2, 0.35));
    /// ```
    pub fn press(&mut self, slot: usize, now_secs: f64, window_secs: f32) -> bool {
        let doubled = self.last.is_some_and(|(previous, at)| {
            previous == slot && now_secs - at <= f64::from(window_secs)
        });
        self.last = (!doubled).then_some((slot, now_secs));
        doubled
    }

    /// Forgets the previous press.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::input::DoubleTap;
    ///
    /// let mut taps = DoubleTap::default();
    /// taps.press(2, 1.0, 0.35);
    /// taps.reset();
    /// assert!(!taps.press(2, 1.1, 0.35));
    /// ```
    pub fn reset(&mut self) {
        self.last = None;
    }
}

/// Writes lead selection commands from the slot and cycle keys.
pub(super) fn switch_lead(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<ClientSettings>,
    time: Res<Time<Real>>,
    mut taps: Local<DoubleTap>,
    mut commands_out: MessageWriter<SimCommand>,
    mut snap: MessageWriter<SnapCameraToLead>,
) {
    let controls = &settings.0.controls;
    for (slot, key) in controls.keys.select_member.iter().enumerate() {
        if !keys.just_pressed(key_code(*key)) {
            continue;
        }
        let Ok(slot_id) = u8::try_from(slot) else {
            continue;
        };
        commands_out.write(SimCommand(GameCommand::SelectLeadSlot { slot: slot_id }));
        if taps.press(slot, time.elapsed_secs_f64(), controls.double_tap_secs) {
            snap.write(SnapCameraToLead);
        }
    }
    if keys.just_pressed(key_code(controls.keys.cycle_lead)) {
        taps.reset();
        commands_out.write(SimCommand(GameCommand::CycleLead));
    }
}

/// Writes [`GameCommand::CancelOrders`] when the cancel key is pressed.
pub(super) fn cancel_orders(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<ClientSettings>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    if keys.just_pressed(key_code(settings.0.controls.keys.cancel)) {
        commands_out.write(SimCommand(GameCommand::CancelOrders));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_double_tap_same_slot_within_window_detected() {
        let mut taps = DoubleTap::default();
        assert!(!taps.press(0, 1.0, 0.35));
        assert!(taps.press(0, 1.34, 0.35));
    }

    #[test]
    fn test_double_tap_too_slow_or_other_slot_ignored() {
        let mut taps = DoubleTap::default();
        assert!(!taps.press(0, 1.0, 0.35));
        assert!(!taps.press(0, 1.5, 0.35));
        assert!(!taps.press(1, 1.6, 0.35));
        assert!(!taps.press(0, 1.7, 0.35));
    }

    #[test]
    fn test_double_tap_reset_forgets_previous_press() {
        let mut taps = DoubleTap::default();
        assert!(!taps.press(2, 1.0, 0.35));
        taps.reset();
        assert!(!taps.press(2, 1.1, 0.35));
    }
}
