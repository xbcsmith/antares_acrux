// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Modal thumbnail grid picker for selecting and importing HUD portrait images.

use crate::validation_session::PORTRAIT_EXTENSIONS;
use acrux_domain::path_security::validate_campaign_relative_path;
use egui::{Color32, Stroke};
use std::collections::BTreeMap;
use std::path::{Component, Path};
use std::time::SystemTime;

/// Campaign-relative directory where imported portraits are stored.
pub const PORTRAITS_DIR: &str = "assets/portraits";
/// Square thumbnail edge length in logical pixels.
pub const THUMBNAIL_SIZE: f32 = 80.0;
/// Minimum number of thumbnail columns in the picker grid.
pub const MIN_COLUMNS: usize = 3;
/// Maximum number of thumbnail columns in the picker grid.
pub const MAX_COLUMNS: usize = 8;
/// Width allocated per grid cell (thumbnail plus padding).
pub const CELL_WIDTH: f32 = THUMBNAIL_SIZE + 18.0;
/// Margin inside the application viewport for constraining the modal window.
pub const WINDOW_MARGIN: f32 = 48.0;
/// Default modal window width in logical pixels.
pub const DEFAULT_WIDTH: f32 = 640.0;
/// Default modal window height in logical pixels.
pub const DEFAULT_HEIGHT: f32 = 560.0;
/// Minimum modal window width in logical pixels.
pub const MIN_WIDTH: f32 = 360.0;
/// Minimum modal window height in logical pixels.
pub const MIN_HEIGHT: f32 = 320.0;

fn has_supported_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
        .is_some_and(|ext| PORTRAIT_EXTENSIONS.contains(&ext))
}

fn to_forward_slash_relative(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(seg) => parts.push(seg.to_str()?.to_string()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn collect_portraits(campaign_root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_portraits(campaign_root, &path, out);
        } else if path.is_file()
            && has_supported_extension(&path)
            && let Some(rel) = to_forward_slash_relative(campaign_root, &path)
            && validate_campaign_relative_path(campaign_root, &rel).is_ok()
        {
            out.push(rel);
        }
    }
}

/// Recursively scans `<campaign_root>/assets/portraits/` for supported portrait
/// images and returns deterministically sorted campaign-relative paths.
#[must_use]
pub fn scan_campaign_portraits(campaign_root: &Path) -> Vec<String> {
    let portraits_root = campaign_root.join(PORTRAITS_DIR);
    if !portraits_root.is_dir() {
        return Vec::new();
    }
    let mut found = Vec::new();
    collect_portraits(campaign_root, &portraits_root, &mut found);
    found.sort();
    found.dedup();
    found
}

/// Imports a portrait image into the campaign.
///
/// If `source` is already inside `campaign_root`, returns its validated
/// campaign-relative path. Otherwise copies `source` into
/// `<campaign_root>/assets/portraits/`, resolving filename collisions with a
/// numeric suffix (e.g. `stem_1.ext`), and returns the new relative path.
///
/// # Errors
///
/// Returns an error string if `source` is missing, has an unsupported
/// extension, escapes `campaign_root`, or cannot be copied.
pub fn import_portrait_file(campaign_root: &Path, source: &Path) -> Result<String, String> {
    if !source.is_file() {
        return Err(format!(
            "portrait file '{}' does not exist",
            source.display()
        ));
    }
    if !has_supported_extension(source) {
        return Err(format!(
            "unsupported portrait extension; expected one of {}",
            PORTRAIT_EXTENSIONS.join(", ")
        ));
    }

    if let (Ok(canon_root), Ok(canon_source)) =
        (campaign_root.canonicalize(), source.canonicalize())
        && canon_source.starts_with(&canon_root)
        && let Some(rel) = to_forward_slash_relative(&canon_root, &canon_source)
    {
        validate_campaign_relative_path(campaign_root, &rel).map_err(|e| e.to_string())?;
        return Ok(rel);
    }

    let portraits_dir = campaign_root.join(PORTRAITS_DIR);
    std::fs::create_dir_all(&portraits_dir).map_err(|e| e.to_string())?;

    let stem = source
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("portrait");
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .ok_or_else(|| "portrait file is missing an extension".to_string())?
        .to_ascii_lowercase();

    let mut candidate = format!("{stem}.{ext}");
    let mut suffix = 1usize;
    while portraits_dir.join(&candidate).exists() {
        candidate = format!("{stem}_{suffix}.{ext}");
        suffix += 1;
    }

    let target = portraits_dir.join(&candidate);
    std::fs::copy(source, &target).map_err(|e| e.to_string())?;

    let relative = format!("{PORTRAITS_DIR}/{candidate}");
    validate_campaign_relative_path(campaign_root, &relative).map_err(|e| e.to_string())?;
    Ok(relative)
}

/// Persistent state and thumbnail texture cache for the modal portrait picker.
#[derive(Default)]
pub struct PortraitPickerState {
    /// Whether the modal window is currently open.
    pub open: bool,
    /// Case-insensitive substring filter applied to portrait paths.
    pub filter: String,
    /// Cached list of campaign-relative portrait paths under `assets/portraits/`.
    pub available: Vec<String>,
    textures: BTreeMap<String, (Option<SystemTime>, Option<egui::TextureHandle>)>,
    status: Option<String>,
}

impl PortraitPickerState {
    /// Re-scans `<campaign_root>/assets/portraits/` for available portraits.
    pub fn refresh(&mut self, campaign_root: &Path) {
        self.available = scan_campaign_portraits(campaign_root);
    }

    /// Opens the modal window and refreshes the portrait list.
    pub fn open_for(&mut self, campaign_root: &Path) {
        self.open = true;
        self.status = None;
        self.refresh(campaign_root);
    }

    /// Loads (or returns the mtime-cached) egui texture for `rel_path`.
    pub fn texture_for(
        &mut self,
        ctx: &egui::Context,
        campaign_root: &Path,
        rel_path: &str,
    ) -> Option<egui::TextureHandle> {
        let resolved = validate_campaign_relative_path(campaign_root, rel_path).ok()?;
        let modified = std::fs::metadata(&resolved)
            .ok()
            .and_then(|meta| meta.modified().ok());
        if let Some((cached_time, cached_tex)) = self.textures.get(rel_path)
            && *cached_time == modified
        {
            return cached_tex.clone();
        }

        let handle = std::fs::read(&resolved)
            .ok()
            .and_then(|bytes| image::load_from_memory(&bytes).ok())
            .map(|img| {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                ctx.load_texture(
                    format!("portrait:{rel_path}"),
                    color_image,
                    egui::TextureOptions::LINEAR,
                )
            });

        self.textures
            .insert(rel_path.to_string(), (modified, handle.clone()));
        handle
    }

    /// Draws the modal portrait picker window if open.
    ///
    /// Returns `Some(Some(path))` when a portrait is selected, `Some(None)`
    /// when `"Clear Portrait"` is clicked, or `None` while still browsing or closed.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        campaign_root: &Path,
        current_path: Option<&str>,
    ) -> Option<Option<String>> {
        if !self.open {
            return None;
        }

        let mut picked: Option<Option<String>> = None;
        let mut open = self.open;
        let content_rect = ctx.content_rect();
        let max_size = (content_rect.size() - egui::vec2(WINDOW_MARGIN, WINDOW_MARGIN))
            .max(egui::vec2(MIN_WIDTH, MIN_HEIGHT));

        egui::Window::new("Select Portrait")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .constrain_to(content_rect)
            .default_size([DEFAULT_WIDTH.min(max_size.x), DEFAULT_HEIGHT.min(max_size.y)])
            .min_size([MIN_WIDTH, MIN_HEIGHT])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter)
                            .hint_text("Filter portraits...")
                            .desired_width(220.0),
                    );
                    if ui.button("Refresh").clicked() {
                        self.refresh(campaign_root);
                    }
                    if ui.button("Import...").clicked()
                        && let Some(source) = rfd::FileDialog::new()
                            .add_filter("Portrait Images", &PORTRAIT_EXTENSIONS)
                            .pick_file()
                    {
                        match import_portrait_file(campaign_root, &source) {
                            Ok(rel) => {
                                self.status = Some(format!("Imported {rel}"));
                                self.refresh(campaign_root);
                            }
                            Err(err) => {
                                self.status = Some(format!("Import failed: {err}"));
                            }
                        }
                    }
                });
                if let Some(status) = &self.status {
                    ui.weak(status);
                }
                ui.separator();

                let needle = self.filter.trim().to_ascii_lowercase();
                let filtered: Vec<String> = self
                    .available
                    .iter()
                    .filter(|path| {
                        needle.is_empty() || path.to_ascii_lowercase().contains(&needle)
                    })
                    .cloned()
                    .collect();

                let columns = ((ui.available_width() / CELL_WIDTH).floor() as usize)
                    .clamp(MIN_COLUMNS, MAX_COLUMNS);

                let footer_reserve = 36.0;
                let grid_height = (ui.available_height() - footer_reserve).max(120.0);
                ui.allocate_ui(egui::vec2(ui.available_width(), grid_height), |ui| {
                    egui::ScrollArea::both()
                        .id_salt("portrait_picker_grid")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if filtered.is_empty() {
                                ui.weak(
                                    "No portraits found under assets/portraits/. Use Import... to add one.",
                                );
                                return;
                            }
                            for row in filtered.chunks(columns) {
                                ui.horizontal(|ui| {
                                    for rel_path in row {
                                        ui.push_id(rel_path, |ui| {
                                            let is_selected = current_path == Some(rel_path.as_str());
                                            let tex =
                                                self.texture_for(ctx, campaign_root, rel_path);
                                            if draw_portrait_cell(ui, rel_path, tex.as_ref(), is_selected) {
                                                picked = Some(Some(rel_path.clone()));
                                            }
                                        });
                                    }
                                });
                            }
                        });
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Clear Portrait").clicked() {
                        picked = Some(None);
                    }
                    if ui.button("Close").clicked() {
                        self.open = false;
                    }
                });
            });

        if picked.is_some() {
            self.open = false;
        } else {
            self.open = open;
        }
        picked
    }
}

fn draw_portrait_cell(
    ui: &mut egui::Ui,
    rel_path: &str,
    texture: Option<&egui::TextureHandle>,
    is_selected: bool,
) -> bool {
    let mut clicked = false;
    let border = if is_selected {
        Stroke::new(2.0, ui.visuals().selection.stroke.color)
    } else {
        Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
    };
    let stem = Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(rel_path);

    ui.allocate_ui(egui::vec2(CELL_WIDTH, THUMBNAIL_SIZE + 28.0), |ui| {
        ui.vertical_centered(|ui| {
            let response = match texture {
                Some(tex) => {
                    let image = egui::Image::new(tex)
                        .fit_to_exact_size(egui::vec2(THUMBNAIL_SIZE, THUMBNAIL_SIZE));
                    ui.add(egui::Button::image(image).stroke(border))
                }
                None => {
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(THUMBNAIL_SIZE, THUMBNAIL_SIZE),
                        egui::Sense::click(),
                    );
                    ui.painter().rect_filled(rect, 4.0, Color32::from_gray(64));
                    ui.painter()
                        .rect_stroke(rect, 4.0, border, egui::StrokeKind::Inside);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Unreadable",
                        egui::FontId::proportional(11.0),
                        Color32::LIGHT_GRAY,
                    );
                    response
                }
            };
            let response = response.on_hover_text(rel_path);
            if response.clicked() {
                clicked = true;
            }
            ui.add(egui::Label::new(egui::RichText::new(stem).small()).truncate());
        });
    });

    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scan_campaign_portraits_filters_extensions_and_sorts_relative_paths()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let portraits = root.join("assets/portraits");
        let nested = portraits.join("companions");
        std::fs::create_dir_all(&nested)?;

        let cases = [
            ("assets/portraits/zara.webp", true),
            ("assets/portraits/companions/aldric.jpg", true),
            ("assets/portraits/roland.png", true),
            ("assets/portraits/notes.txt", false),
            ("assets/portraits/legacy.bmp", false),
        ];
        for (rel, _) in cases {
            std::fs::write(root.join(rel), b"stub")?;
        }

        let scanned = scan_campaign_portraits(root);
        let expected = vec![
            "assets/portraits/companions/aldric.jpg".to_string(),
            "assets/portraits/roland.png".to_string(),
            "assets/portraits/zara.webp".to_string(),
        ];
        assert_eq!(scanned, expected);
        Ok(())
    }

    #[test]
    fn test_import_portrait_file_copies_external_and_preserves_internal_relative()
    -> Result<(), Box<dyn std::error::Error>> {
        let campaign_dir = tempfile::tempdir()?;
        let external_dir = tempfile::tempdir()?;
        let root = campaign_dir.path();

        let internal_dir = root.join("assets/portraits/custom");
        std::fs::create_dir_all(&internal_dir)?;
        let internal_file = internal_dir.join("hero.png");
        std::fs::write(&internal_file, b"png-bytes")?;

        let internal_rel = import_portrait_file(root, &internal_file)?;
        assert_eq!(internal_rel, "assets/portraits/custom/hero.png");

        let external_file = external_dir.path().join("seraphine.png");
        std::fs::write(&external_file, b"external-png")?;

        let first_rel = import_portrait_file(root, &external_file)?;
        assert_eq!(first_rel, "assets/portraits/seraphine.png");
        assert!(root.join(&first_rel).is_file());

        let second_rel = import_portrait_file(root, &external_file)?;
        assert_eq!(second_rel, "assets/portraits/seraphine_1.png");
        assert!(root.join(&second_rel).is_file());
        Ok(())
    }
}
