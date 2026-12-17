// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The new-campaign and unsaved-changes windows.

use super::SdkApp;
use super::form::slugify;
use crate::scaffold::{CampaignSpec, init_campaign};
use std::path::PathBuf;

/// An action that discards the open campaign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    /// Open another campaign.
    Open,
    /// Create a new campaign.
    New,
    /// Close the window.
    Quit,
}

/// Fields of the new-campaign form.
#[derive(Default)]
pub struct NewCampaign {
    id: String,
    name: String,
    author: String,
    parent: Option<PathBuf>,
    error: String,
}

/// Asks what to do with unsaved changes before running the pending action.
pub(super) fn unsaved(app: &mut SdkApp, ctx: &egui::Context) {
    let Some(action) = app.pending else {
        return;
    };
    egui::Window::new("Unsaved changes")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label("Save the changes to this campaign first?");
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    app.pending = None;
                    if app.save() {
                        app.perform(action, ctx);
                    }
                }
                if ui.button("Discard").clicked() {
                    app.pending = None;
                    app.perform(action, ctx);
                }
                if ui.button("Cancel").clicked() {
                    app.pending = None;
                    ctx.request_repaint();
                }
            });
        });
}

/// The new-campaign window; creates the template and opens it.
pub(super) fn new_campaign(app: &mut SdkApp, ctx: &egui::Context) {
    let Some(mut form) = app.new_campaign.take() else {
        return;
    };
    let mut keep = true;
    let mut created = None;
    egui::Window::new("New campaign")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            egui::Grid::new("new_campaign_fields")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut form.name);
                    ui.end_row();
                    ui.label("Id");
                    ui.add(egui::TextEdit::singleline(&mut form.id).hint_text(slugify(&form.name)));
                    ui.end_row();
                    ui.label("Author");
                    ui.text_edit_singleline(&mut form.author);
                    ui.end_row();
                    ui.label("Folder");
                    if ui.button("Choose...").clicked() {
                        form.parent = rfd::FileDialog::new().pick_folder();
                    }
                    ui.end_row();
                });
            let id = if form.id.trim().is_empty() {
                slugify(&form.name)
            } else {
                slugify(&form.id)
            };
            if let Some(parent) = &form.parent {
                ui.weak(format!("Creates {}", parent.join(&id).display()));
            }
            if !form.error.is_empty() {
                ui.colored_label(ui.visuals().error_fg_color, &form.error);
            }
            ui.horizontal(|ui| {
                let ready = form.parent.is_some() && !form.name.trim().is_empty();
                if ui.add_enabled(ready, egui::Button::new("Create")).clicked()
                    && let Some(parent) = &form.parent
                {
                    let target = parent.join(&id);
                    let spec = CampaignSpec {
                        id: id.clone(),
                        name: form.name.trim().to_string(),
                        author: form.author.trim().to_string(),
                    };
                    match init_campaign(&target, &spec) {
                        Ok(_) => created = Some(target),
                        Err(err) => form.error = err.to_string(),
                    }
                    ctx.request_repaint();
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                    ctx.request_repaint();
                }
            });
        });
    if let Some(path) = created {
        app.open(&path);
    } else if keep {
        app.new_campaign = Some(form);
    }
}
