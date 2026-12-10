// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Audio clip preview for the Audio tab.

use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};
use std::fs::File;
use std::path::Path;

/// Plays one clip at a time. The output device opens on first use.
#[derive(Default)]
pub struct AudioPreview {
    output: Option<MixerDeviceSink>,
    player: Option<Player>,
}

impl AudioPreview {
    /// Stops any current clip and plays `path` at `volume`.
    ///
    /// # Errors
    ///
    /// Returns a message when there is no output device or the file cannot be
    /// decoded.
    pub fn play(&mut self, path: &Path, volume: f32) -> Result<(), String> {
        self.stop();
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let source = Decoder::try_from(file).map_err(|e| format!("{}: {e}", path.display()))?;
        if self.output.is_none() {
            let mut output = DeviceSinkBuilder::open_default_sink()
                .map_err(|e| format!("no audio output: {e}"))?;
            output.log_on_drop(false);
            self.output = Some(output);
        }
        if let Some(output) = &self.output {
            let player = Player::connect_new(output.mixer());
            player.set_volume(volume.clamp(0.0, 1.0));
            player.append(source);
            self.player = Some(player);
        }
        Ok(())
    }

    /// Stops the current clip.
    pub fn stop(&mut self) {
        if let Some(player) = self.player.take() {
            player.stop();
        }
    }
}
