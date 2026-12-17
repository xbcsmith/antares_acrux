// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Where save games are kept.

use bevy::prelude::Resource;
use std::path::{Path, PathBuf};

/// The directory the simulation reads and writes save slots in.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct SaveDirectory(pub PathBuf);

/// Picks the per-user save directory for a campaign from the environment
/// values that locate it, without touching the process environment itself.
///
/// The directory is `<data>/acrux/saves/<campaign>`, where `<data>` is
/// `XDG_DATA_HOME`, else `~/Library/Application Support` on macOS,
/// `%APPDATA%` on Windows, or `~/.local/share`. With no usable base (no
/// `HOME`) it falls back to a `saves` folder beside the campaign.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::save_dir_from;
/// use std::path::Path;
///
/// let dir = save_dir_from(
///     Some(Path::new("/home/ada")),
///     Some(Path::new("/data")),
///     None,
///     Path::new("/games/test_campaign"),
/// );
/// assert_eq!(dir, Path::new("/data/acrux/saves/test_campaign"));
/// ```
#[must_use]
pub fn save_dir_from(
    home: Option<&Path>,
    xdg_data_home: Option<&Path>,
    appdata: Option<&Path>,
    campaign_root: &Path,
) -> PathBuf {
    let name = campaign_root
        .file_name()
        .map_or_else(|| "campaign".into(), std::ffi::OsStr::to_os_string);
    let base = xdg_data_home
        .map(Path::to_path_buf)
        .or_else(|| appdata.map(Path::to_path_buf))
        .or_else(|| {
            home.map(|h| {
                if cfg!(target_os = "macos") {
                    h.join("Library/Application Support")
                } else {
                    h.join(".local/share")
                }
            })
        });
    match base {
        Some(base) => base.join("acrux").join("saves").join(name),
        None => campaign_root.join("saves"),
    }
}

/// [`save_dir_from`] using the process environment.
#[must_use]
pub fn default_save_dir(campaign_root: &Path) -> PathBuf {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    save_dir_from(
        var("HOME").as_deref(),
        var("XDG_DATA_HOME").as_deref(),
        var("APPDATA").as_deref(),
        campaign_root,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_save_dir_from_with_various_environments() {
        let root = Path::new("/c/camp");
        let home = Some(Path::new("/h"));
        let cases = [
            (home, Some("/x"), None, PathBuf::from("/x/acrux/saves/camp")),
            (home, None, Some("/a"), PathBuf::from("/a/acrux/saves/camp")),
            (None, None, None, PathBuf::from("/c/camp/saves")),
        ];
        for (home, xdg, appdata, expected) in cases {
            let dir = save_dir_from(home, xdg.map(Path::new), appdata.map(Path::new), root);
            assert_eq!(dir, expected);
        }
        let from_home = save_dir_from(home, None, None, root);
        assert!(from_home.starts_with("/h"));
        assert!(from_home.ends_with("acrux/saves/camp"));
    }
}
