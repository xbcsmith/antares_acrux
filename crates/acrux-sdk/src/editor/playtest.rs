// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! "Playtest From Cursor": starts `acrux-client` in the edited area.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};

/// Where to drop the party.
#[derive(Debug, Clone, PartialEq)]
pub struct Playtest {
    /// Campaign directory.
    pub campaign: PathBuf,
    /// Area to load.
    pub area: String,
    /// World position of the cursor in meters.
    pub spawn: [f32; 3],
}

impl Playtest {
    /// The `acrux-client` arguments for this request.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::editor::playtest::Playtest;
    ///
    /// let request = Playtest {
    ///     campaign: "camp".into(),
    ///     area: "meadow".to_string(),
    ///     spawn: [1.0, 2.0, -3.5],
    /// };
    /// assert_eq!(request.args()[5], "--spawn=1.00,2.00,-3.50");
    /// ```
    #[must_use]
    pub fn args(&self) -> Vec<std::ffi::OsString> {
        let [x, y, z] = self.spawn;
        vec![
            "--campaign".into(),
            self.campaign.clone().into_os_string(),
            "--area".into(),
            self.area.clone().into(),
            "--stream-radius=1".into(),
            // One token, so a negative coordinate is not read as a flag.
            format!("--spawn={x:.2},{y:.2},{z:.2}").into(),
        ]
    }

    /// Starts the client.
    ///
    /// # Errors
    ///
    /// Returns the spawn error, e.g. when the client binary does not exist.
    pub fn launch(&self, client: &Path) -> std::io::Result<Child> {
        Command::new(client).args(self.args()).spawn()
    }
}

/// The client binary: the configured path, else `acrux-client` beside this
/// executable, else whatever `PATH` finds.
#[must_use]
pub fn locate_client(configured: Option<&Path>) -> PathBuf {
    if let Some(path) = configured {
        return path.to_path_buf();
    }
    let name = format!("acrux-client{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&name)))
        .filter(|sibling| sibling.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}
