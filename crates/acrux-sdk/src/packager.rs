// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Campaign distribution as `.tar.gz` archives with a SHA-256 manifest.
//!
//! Installation treats the archive as untrusted: only regular files with safe
//! relative paths are written, sizes are capped, and every file must match the
//! manifest before the campaign is moved into place.

use acrux_domain::path_security::{
    PathSecurityError, validate_campaign_relative_path, validate_identifier,
};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Archive entry holding the manifest.
pub const MANIFEST_NAME: &str = "MANIFEST.ron";

/// Default limit on the total unpacked size.
pub const MAX_UNPACKED_BYTES: u64 = 512 * 1024 * 1024;

/// Errors from packaging or installing a campaign.
#[derive(Error, Debug)]
pub enum PackageError {
    /// File system or archive failure.
    #[error("Package I/O error: {0}")]
    Io(#[from] io::Error),
    /// `campaign.ron` or the manifest did not parse.
    #[error("Invalid package metadata: {0}")]
    Metadata(String),
    /// A path or campaign identifier is unsafe.
    #[error("Unsafe package path: {0}")]
    Path(#[from] PathSecurityError),
    /// A link, device, or duplicate entry.
    #[error("Unsupported archive entry '{0}'")]
    Entry(String),
    /// Unpacked data exceeds the limit.
    #[error("Package exceeds {0} unpacked bytes")]
    TooLarge(u64),
    /// Files and manifest disagree.
    #[error("Package file '{0}' does not match the manifest")]
    Mismatch(String),
    /// The campaign is already installed.
    #[error("Campaign '{0}' is already installed")]
    Exists(String),
    /// The output archive would be inside the campaign it packages.
    #[error("Package output must be outside the campaign directory")]
    OutputInside,
}

#[derive(Debug, Deserialize)]
struct CampaignHeader {
    id: String,
    name: String,
    version: String,
}

/// Size and digest of one packaged file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDigest {
    /// Size in bytes.
    pub size: u64,
    /// Lowercase hexadecimal SHA-256.
    pub sha256: String,
}

/// Contents of a campaign package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageManifest {
    /// Campaign slug; also the install directory name.
    pub campaign_id: String,
    /// Title.
    pub name: String,
    /// Campaign version.
    pub version: String,
    /// RFC-3339 UTC creation time.
    pub created_at: String,
    /// Files keyed by `/`-separated relative path.
    pub files: BTreeMap<String, FileDigest>,
}

fn digest(bytes: &[u8]) -> FileDigest {
    FileDigest {
        size: bytes.len() as u64,
        sha256: Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    }
}

fn append(
    tar: &mut tar::Builder<GzEncoder<File>>,
    name: &str,
    bytes: &[u8],
) -> Result<(), PackageError> {
    let mut header = tar::Header::new_gnu();
    header.set_size(bytes.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, name, bytes)?;
    Ok(())
}

/// Sorted relative paths of regular files, skipping hidden entries and links.
fn collect(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), PackageError> {
    let mut entries = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            return Err(PackageError::Entry(entry.path().display().to_string()));
        };
        if name.starts_with('.') {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(root, &entry.path(), out)?;
        } else if kind.is_file() && !(dir == root && name == MANIFEST_NAME) {
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .map_err(|e| PackageError::Entry(e.to_string()))?;
            let parts: Vec<_> = relative.iter().filter_map(|p| p.to_str()).collect();
            out.push(parts.join("/"));
        }
    }
    Ok(())
}

/// Builds and installs campaign archives.
#[derive(Debug, Clone, Copy)]
pub struct CampaignPackager {
    max_unpacked_bytes: u64,
}

impl Default for CampaignPackager {
    fn default() -> Self {
        Self {
            max_unpacked_bytes: MAX_UNPACKED_BYTES,
        }
    }
}

impl CampaignPackager {
    /// A packager with a custom unpacked-size limit.
    #[must_use]
    pub const fn with_limit(max_unpacked_bytes: u64) -> Self {
        Self { max_unpacked_bytes }
    }

    /// Archives `campaign_dir` into `output`.
    ///
    /// # Errors
    ///
    /// Returns [`PackageError`] if `campaign.ron` is missing or invalid, the
    /// output is inside the campaign, or writing fails.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use acrux_sdk::packager::CampaignPackager;
    /// use std::path::Path;
    ///
    /// let packager = CampaignPackager::default();
    /// let manifest = packager.package(Path::new("data/test_campaign"), Path::new("demo.tar.gz"))?;
    /// packager.install(Path::new("demo.tar.gz"), Path::new("installed"))?;
    /// # Ok::<(), acrux_sdk::packager::PackageError>(())
    /// ```
    pub fn package(
        &self,
        campaign_dir: &Path,
        output: &Path,
    ) -> Result<PackageManifest, PackageError> {
        let header: CampaignHeader =
            ron::from_str(&fs::read_to_string(campaign_dir.join("campaign.ron"))?)
                .map_err(|e| PackageError::Metadata(e.to_string()))?;
        validate_identifier(&header.id)?;
        let parent = match output.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        if fs::canonicalize(parent)?.starts_with(fs::canonicalize(campaign_dir)?) {
            return Err(PackageError::OutputInside);
        }

        let mut paths = Vec::new();
        collect(campaign_dir, campaign_dir, &mut paths)?;
        let mut manifest = PackageManifest {
            campaign_id: header.id,
            name: header.name,
            version: header.version,
            created_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
            files: BTreeMap::new(),
        };
        let mut tar = tar::Builder::new(GzEncoder::new(
            File::create(output)?,
            Compression::default(),
        ));
        let mut total = 0_u64;
        for path in paths {
            let bytes = fs::read(campaign_dir.join(&path))?;
            total = total.saturating_add(bytes.len() as u64);
            if total > self.max_unpacked_bytes {
                return Err(PackageError::TooLarge(self.max_unpacked_bytes));
            }
            append(&mut tar, &path, &bytes)?;
            manifest.files.insert(path, digest(&bytes));
        }
        let text = ron::ser::to_string_pretty(&manifest, ron::ser::PrettyConfig::default())
            .map_err(|e| PackageError::Metadata(e.to_string()))?;
        append(&mut tar, MANIFEST_NAME, text.as_bytes())?;
        tar.into_inner()?.finish()?.flush()?;
        Ok(manifest)
    }

    /// Verifies and unpacks `package` into `campaigns_dir/<campaign_id>`.
    ///
    /// # Errors
    ///
    /// Returns [`PackageError`] for unsafe, oversized, tampered, or already
    /// installed packages. Nothing is left behind on failure.
    pub fn install(&self, package: &Path, campaigns_dir: &Path) -> Result<PathBuf, PackageError> {
        fs::create_dir_all(campaigns_dir)?;
        let staging = campaigns_dir.join(format!(
            ".install_{}",
            acrux_domain::types::EntityUid::new()
        ));
        fs::create_dir(&staging)?;
        let result = self.unpack(package, &staging).and_then(|manifest| {
            validate_identifier(&manifest.campaign_id)?;
            let target = campaigns_dir.join(&manifest.campaign_id);
            if target.exists() {
                return Err(PackageError::Exists(manifest.campaign_id));
            }
            fs::rename(&staging, &target)?;
            Ok(target)
        });
        if result.is_err()
            && let Err(error) = fs::remove_dir_all(&staging)
        {
            return Err(PackageError::Io(error));
        }
        result
    }

    fn unpack(&self, package: &Path, staging: &Path) -> Result<PackageManifest, PackageError> {
        let mut archive = tar::Archive::new(GzDecoder::new(File::open(package)?));
        let mut found = BTreeMap::new();
        let mut manifest: Option<PackageManifest> = None;
        let mut remaining = self.max_unpacked_bytes;
        for entry in archive.entries()? {
            let entry = entry?;
            let name = entry
                .path()?
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| PackageError::Entry("non UTF-8 path".to_owned()))?;
            if !entry.header().entry_type().is_file() {
                return Err(PackageError::Entry(name));
            }
            let target = validate_campaign_relative_path(staging, &name)?;
            let mut bytes = Vec::new();
            entry
                .take(remaining.saturating_add(1))
                .read_to_end(&mut bytes)?;
            remaining = remaining
                .checked_sub(bytes.len() as u64)
                .ok_or(PackageError::TooLarge(self.max_unpacked_bytes))?;
            if name == MANIFEST_NAME {
                let text =
                    String::from_utf8(bytes).map_err(|e| PackageError::Metadata(e.to_string()))?;
                manifest =
                    Some(ron::from_str(&text).map_err(|e| PackageError::Metadata(e.to_string()))?);
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            // `create_new` rejects a second entry for the same path.
            File::create_new(&target)
                .map_err(|_| PackageError::Entry(name.clone()))?
                .write_all(&bytes)?;
            found.insert(name, digest(&bytes));
        }
        let manifest =
            manifest.ok_or_else(|| PackageError::Metadata(format!("missing {MANIFEST_NAME}")))?;
        let differing = manifest
            .files
            .keys()
            .chain(found.keys())
            .find(|path| manifest.files.get(*path) != found.get(*path));
        match differing {
            Some(path) => Err(PackageError::Mismatch(path.clone())),
            None => Ok(manifest),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(path: &Path, entries: &[(&str, &[u8])]) -> Result<(), PackageError> {
        let mut tar = tar::Builder::new(GzEncoder::new(File::create(path)?, Compression::fast()));
        for (name, bytes) in entries {
            let mut header = tar::Header::new_gnu();
            // Written directly so hostile names bypass the builder's checks.
            if let Some(gnu) = header.as_gnu_mut() {
                gnu.name[..name.len()].copy_from_slice(name.as_bytes());
            }
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append(&header, *bytes)?;
        }
        tar.into_inner()?.finish()?;
        Ok(())
    }

    #[test]
    fn test_package_roundtrip_and_hostile_archives_are_rejected()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("source");
        fs::create_dir_all(source.join("data"))?;
        fs::write(
            source.join("campaign.ron"),
            r#"(id: "demo", name: "Demo", version: "1.0.0", author: "a")"#,
        )?;
        fs::write(source.join("data/items.ron"), "[]")?;
        let packager = CampaignPackager::default();
        let output = root.path().join("demo.tar.gz");
        assert_eq!(packager.package(&source, &output)?.files.len(), 2);

        let installed = root.path().join("installed");
        let target = packager.install(&output, &installed)?;
        assert_eq!(fs::read_to_string(target.join("data/items.ron"))?, "[]");
        assert!(matches!(
            packager.install(&output, &installed),
            Err(PackageError::Exists(_))
        ));
        assert!(matches!(
            CampaignPackager::with_limit(8).install(&output, &installed),
            Err(PackageError::TooLarge(_))
        ));

        let manifest = br#"(campaign_id: "evil", name: "e", version: "1", created_at: "x",
            files: {"a": (size: 1, sha256: "00")})"#;
        let cases: [&[(&str, &[u8])]; 3] = [
            &[("../escape", b"x")],
            &[("a", b"x"), (MANIFEST_NAME, manifest)],
            &[("a", b"x")],
        ];
        for entries in cases {
            let hostile = root.path().join("hostile.tar.gz");
            archive(&hostile, entries)?;
            assert!(
                packager.install(&hostile, &installed).is_err(),
                "{entries:?}"
            );
        }
        assert!(!root.path().join("escape").exists());
        assert_eq!(fs::read_dir(&installed)?.count(), 1, "no staging left");
        Ok(())
    }
}
