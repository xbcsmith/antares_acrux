// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The Validation tab: validates the unsaved working copy, and packages and
//! installs `.tar.gz` campaign archives.

use crate::editor::EditorProject;
use crate::editor::validate::{Finding, validate_project};
use crate::packager::CampaignPackager;
use crate::validation::Severity;

/// The last validation run.
#[derive(Default)]
pub struct ValidationState {
    pub(super) findings: Option<Vec<Finding>>,
}

/// Saves the campaign and writes it to an archive the user chooses.
fn package(project: &mut EditorProject) -> Option<String> {
    let suggested = project
        .root()
        .file_name()
        .map(|n| format!("{}.tar.gz", n.to_string_lossy()))
        .unwrap_or_else(|| "campaign.tar.gz".to_string());
    let output = rfd::FileDialog::new()
        .set_file_name(suggested)
        .save_file()?;
    if let Err(err) = project.save() {
        return Some(format!("Not packaged, save failed: {err}"));
    }
    Some(
        match CampaignPackager::default().package(project.root(), &output) {
            Ok(manifest) => format!(
                "Packaged {} files into {}",
                manifest.files.len(),
                output.display()
            ),
            Err(err) => format!("Packaging failed: {err}"),
        },
    )
}

/// Installs a chosen archive into a chosen campaigns directory.
fn install() -> Option<String> {
    let archive = rfd::FileDialog::new()
        .set_title("Campaign package")
        .add_filter("campaign archive", &["gz"])
        .pick_file()?;
    let campaigns = rfd::FileDialog::new()
        .set_title("Install into campaigns folder")
        .pick_folder()?;
    Some(
        match CampaignPackager::default().install(&archive, &campaigns) {
            Ok(target) => format!("Installed to {}", target.display()),
            Err(err) => format!("Install failed: {err}"),
        },
    )
}

/// Draws the tab. Returns a message for the status bar, if any.
pub fn show(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut ValidationState,
) -> Option<String> {
    ui.heading("Validation");
    ui.separator();
    let mut status = None;
    ui.horizontal(|ui| {
        if ui.button("Validate").clicked() {
            match validate_project(project) {
                Ok(findings) => state.findings = Some(findings),
                Err(err) => status = Some(err.to_string()),
            }
            ui.ctx().request_repaint();
        }
        if ui.button("Save and package...").clicked() {
            status = package(project);
        }
        if ui.button("Install package...").clicked() {
            status = install();
        }
    });
    let Some(findings) = &state.findings else {
        ui.weak("Validate checks the campaign as it would be after saving.");
        return status;
    };
    let errors = findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .count();
    ui.label(format!(
        "{errors} error(s), {} warning(s)",
        findings.len() - errors
    ));
    egui::ScrollArea::vertical()
        .id_salt("findings")
        .auto_shrink([true, false])
        .show(ui, |ui| {
            for (index, finding) in findings.iter().enumerate() {
                ui.push_id(index, |ui| {
                    let tint = if finding.severity == Severity::Error {
                        ui.visuals().error_fg_color
                    } else {
                        ui.visuals().warn_fg_color
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(tint, format!("[{}]", finding.severity));
                        ui.label(&finding.message);
                    });
                });
            }
        });
    status
}
