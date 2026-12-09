// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The banter queue: lines play one at a time, each for a reading time based
//! on its length, and never while a dialogue is open.

use acrux_domain::types::EntityUid;
use bevy::prelude::*;
use std::collections::VecDeque;

/// Base time every bubble is shown, seconds.
pub const BASE_SECS: f32 = 1.5;
/// Extra reading time per character, seconds.
pub const SECS_PER_CHAR: f32 = 0.04;
/// Fade-out at the end of a bubble, seconds.
pub const FADE_SECS: f32 = 0.4;

/// One line of banter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BanterLine {
    /// Speaker display name.
    pub speaker: String,
    /// Spoken text.
    pub text: String,
    /// Speaking party member; `None` shows the bubble over the lead.
    pub uid: Option<EntityUid>,
}

/// How long a bubble with `text` is shown.
///
/// # Examples
///
/// ```
/// use acrux_client::banter::duration_for;
///
/// assert!((duration_for("") - 1.5).abs() < 1e-6);
/// assert!((duration_for("0123456789") - 1.9).abs() < 1e-5);
/// ```
#[must_use]
pub fn duration_for(text: &str) -> f32 {
    // Precision loss is irrelevant for a text length.
    BASE_SECS + SECS_PER_CHAR * text.chars().count() as f32
}

/// A bubble on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Playing {
    /// The line shown.
    pub line: BanterLine,
    /// Seconds shown so far.
    pub elapsed: f32,
    /// Total seconds it is shown.
    pub duration: f32,
}

impl Playing {
    /// Opacity, fading over the last [`FADE_SECS`].
    #[must_use]
    pub fn alpha(&self) -> f32 {
        ((self.duration - self.elapsed) / FADE_SECS).clamp(0.0, 1.0)
    }
}

/// Pending and playing banter.
///
/// # Examples
///
/// ```
/// use acrux_client::banter::{BanterLine, BanterQueue};
///
/// let line = |t: &str| BanterLine { speaker: "A".into(), text: t.into(), uid: None };
/// let mut queue = BanterQueue::default();
/// queue.push([line("one"), line("two")]);
/// assert_eq!(queue.advance(0.0, false).len(), 1);
/// assert_eq!(queue.current().map(|p| p.line.text.as_str()), Some("one"));
/// ```
#[derive(Resource, Debug, Clone, Default)]
pub struct BanterQueue {
    pending: VecDeque<BanterLine>,
    playing: Option<Playing>,
}

impl BanterQueue {
    /// Queues lines behind everything already waiting.
    pub fn push(&mut self, lines: impl IntoIterator<Item = BanterLine>) {
        self.pending.extend(lines);
    }

    /// The bubble on screen.
    #[must_use]
    pub const fn current(&self) -> Option<&Playing> {
        self.playing.as_ref()
    }

    /// Lines still waiting.
    #[must_use]
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Advances time by `dt`. While `hold` is set (a dialogue is open) the
    /// clock stops and nothing new starts. Returns the lines that started
    /// playing, for the log.
    pub fn advance(&mut self, dt: f32, hold: bool) -> Vec<BanterLine> {
        let mut started = Vec::new();
        if hold {
            return started;
        }
        let mut left = dt.max(0.0);
        loop {
            if let Some(playing) = self.playing.as_mut() {
                let remaining = playing.duration - playing.elapsed;
                if left < remaining {
                    playing.elapsed += left;
                    break;
                }
                left -= remaining;
                self.playing = None;
            }
            let Some(line) = self.pending.pop_front() else {
                break;
            };
            self.playing = Some(Playing {
                duration: duration_for(&line.text),
                elapsed: 0.0,
                line: line.clone(),
            });
            started.push(line);
        }
        started
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> BanterLine {
        BanterLine {
            speaker: "A".into(),
            text: text.into(),
            uid: None,
        }
    }

    #[test]
    fn test_advance_with_queued_banter_plays_in_order_and_holds_for_dialogue() {
        let mut queue = BanterQueue::default();
        queue.push([line("aaaaaaaaaa"), line("b")]);
        // Held: nothing starts, no time passes.
        assert!(queue.advance(5.0, true).is_empty());
        assert!(queue.current().is_none());
        // First line starts; a new banter queues behind the second.
        assert_eq!(queue.advance(0.0, false)[0].text, "aaaaaaaaaa");
        queue.push([line("c")]);
        assert_eq!(queue.pending_len(), 2);
        // 1.9 s of the first line, then the second starts within the same step.
        let started = queue.advance(1.95, false);
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].text, "b");
        assert!((queue.current().map_or(0.0, |p| p.elapsed) - 0.05).abs() < 1e-4);
        // A large step drains the rest in order.
        let started = queue.advance(10.0, false);
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].text, "c");
        queue.advance(10.0, false);
        assert!(queue.current().is_none());
    }

    #[test]
    fn test_alpha_near_end_fades_out() {
        let mut queue = BanterQueue::default();
        queue.push([line("")]);
        queue.advance(0.0, false);
        assert!((queue.current().map_or(0.0, Playing::alpha) - 1.0).abs() < 1e-5);
        queue.advance(1.4, false);
        let alpha = queue.current().map_or(0.0, Playing::alpha);
        assert!((alpha - 0.25).abs() < 1e-4, "alpha {alpha}");
    }
}
