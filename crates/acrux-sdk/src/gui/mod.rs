// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The `acrux-sdk` Campaign Builder window (feature `gui`).
//!
//! All editing goes through [`EditorProject`]; this module only draws it.

mod area_marks;
mod area_panels;
mod area_tab;
mod audio;
mod characters_tab;
mod dialogs;
mod dialogues_tab;
mod form;
mod highlight;
mod model_preview;
mod models_tab;
mod npcs_tab;
mod portrait_picker;
mod records;
mod scripts_tab;
mod validation_tab;
mod viewport;

use crate::editor::EditorProject;
use crate::editor::document::Table;
use crate::editor::playtest::{Playtest, locate_client};
use crate::editor::workspace::Workspace;
use dialogs::{NewCampaign, Pending};
use egui::{Key, Modifiers, ViewportCommand};
use std::path::{Path, PathBuf};
use std::process::Child;

/// Width of the tab list.
const TABS_WIDTH: f32 = 170.0;
/// Width of the GLTF inspector beside the model records.
const INSPECTOR_WIDTH: f32 = 380.0;

/// One entry of the tab list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Table(Table),
    Areas,
    Scripts,
    Validation,
}

impl Tab {
    fn all() -> impl Iterator<Item = Self> {
        [Self::Areas, Self::Scripts]
            .into_iter()
            .chain(Table::ALL.iter().copied().map(Self::Table))
            .chain([Self::Validation])
    }

    fn title(self) -> &'static str {
        match self {
            Self::Table(table) => table.title(),
            Self::Areas => "Areas",
            Self::Scripts => "Scripts",
            Self::Validation => "Validation",
        }
    }

    /// The tab whose title matches `name`, ignoring case.
    fn named(name: &str) -> Option<Self> {
        Self::all().find(|tab| tab.title().eq_ignore_ascii_case(name))
    }
}

/// Everything that is reset when another campaign is opened.
#[derive(Default)]
struct TabStates {
    records: records::RecordsState,
    characters: characters_tab::CharactersState,
    pub dialogues: dialogues_tab::DialoguesState,
    models: models_tab::ModelsState,
    npcs: npcs_tab::NpcsState,
    scripts: scripts_tab::ScriptsState,
    areas: area_tab::AreaState,
    validation: validation_tab::ValidationState,
}

/// The application.
struct SdkApp {
    workspace: Workspace,
    project: Option<EditorProject>,
    tab: Tab,
    states: TabStates,
    audio: audio::AudioPreview,
    status: String,
    new_campaign: Option<NewCampaign>,
    /// An action waiting for the unsaved-changes dialog.
    pending: Option<Pending>,
    closing: bool,
    playtests: Vec<Child>,
}

impl SdkApp {
    fn new(workspace: Workspace) -> Self {
        let campaign = workspace.campaign.clone();
        let mut app = Self {
            workspace,
            project: None,
            tab: Tab::Table(Table::Metadata),
            states: TabStates::default(),
            audio: audio::AudioPreview::default(),
            status: String::new(),
            new_campaign: None,
            pending: None,
            closing: false,
            playtests: Vec::new(),
        };
        if let Some(path) = campaign {
            app.open(&path);
        }
        app
    }

    fn open(&mut self, path: &Path) {
        match EditorProject::open(path) {
            Ok(project) => {
                self.project = Some(project);
                self.states = TabStates::default();
                self.audio.stop();
                self.status = format!("Opened {}", path.display());
            }
            Err(err) => self.status = err.to_string(),
        }
    }

    /// Writes modified files; returns whether the campaign is now saved.
    fn save(&mut self) -> bool {
        let Some(project) = &mut self.project else {
            return false;
        };
        let lore_saved = match self.states.characters.flush_dirty_lore(project.root()) {
            Ok(saved) => saved,
            Err(err) => {
                self.status = format!("Save failed: {err}");
                return false;
            }
        };
        match project.save() {
            Ok(written) => {
                let total = written.len() + usize::from(lore_saved);
                self.status = format!("Saved {total} file(s)");
                true
            }
            Err(err) => {
                self.status = format!("Save failed: {err}");
                false
            }
        }
    }

    fn is_dirty(&self) -> bool {
        self.project.as_ref().is_some_and(EditorProject::is_dirty)
            || self.states.characters.is_lore_dirty()
    }

    /// Runs `action` now, or after asking about unsaved changes.
    fn request(&mut self, action: Pending, ctx: &egui::Context) {
        if self.is_dirty() {
            self.pending = Some(action);
        } else {
            self.perform(action, ctx);
        }
    }

    fn perform(&mut self, action: Pending, ctx: &egui::Context) {
        match action {
            Pending::Open => {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.open(&path);
                }
            }
            Pending::New => self.new_campaign = Some(NewCampaign::default()),
            Pending::Quit => {
                self.closing = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        ctx.request_repaint();
    }

    fn history(&mut self, redo: bool) {
        if let Some(project) = &mut self.project {
            let applied = if redo { project.redo() } else { project.undo() };
            if applied {
                self.status = if redo { "Redone" } else { "Undone" }.to_string();
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        if pressed(Modifiers::COMMAND, Key::S) {
            self.save();
        }
        // Text fields keep their own undo.
        if !ctx.egui_wants_keyboard_input() {
            // Redo first: the plain shortcut also matches with Shift held.
            if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) {
                self.history(true);
            } else if pressed(Modifiers::COMMAND, Key::Z) {
                self.history(false);
            }
        }
    }

    fn playtest(&mut self, area: String, spawn: [f32; 3]) {
        // The client reads from disk.
        if !self.save() {
            return;
        }
        let Some(project) = &self.project else {
            return;
        };
        let request = Playtest {
            campaign: project.root().to_path_buf(),
            area,
            spawn,
        };
        let client = locate_client(self.workspace.client_path.as_deref());
        match request.launch(&client) {
            Ok(child) => {
                self.playtests.push(child);
                self.status = format!("Playtesting {}", request.area);
            }
            Err(err) => {
                self.status = format!("Could not start {}: {err}", client.display());
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            if ui.button("New campaign...").clicked() {
                self.request(Pending::New, &ctx);
            }
            if ui.button("Open...").clicked() {
                self.request(Pending::Open, &ctx);
            }
            let open = self.project.is_some();
            let dirty = self.is_dirty();
            if ui.add_enabled(dirty, egui::Button::new("Save")).clicked() {
                self.save();
            }
            let can_undo = self.project.as_ref().is_some_and(EditorProject::can_undo);
            let can_redo = self.project.as_ref().is_some_and(EditorProject::can_redo);
            if ui
                .add_enabled(can_undo, egui::Button::new("Undo"))
                .clicked()
            {
                self.history(false);
                ctx.request_repaint();
            }
            if ui
                .add_enabled(can_redo, egui::Button::new("Redo"))
                .clicked()
            {
                self.history(true);
                ctx.request_repaint();
            }
            if ui
                .add_enabled(open, egui::Button::new("Playtest From Cursor"))
                .on_hover_text("Saves, then starts acrux-client")
                .clicked()
            {
                let areas = &self.states.areas;
                let area = areas.selected.clone().or_else(|| {
                    self.project
                        .as_ref()
                        .and_then(|p| p.area_ids().into_iter().next())
                });
                let spawn = areas.cursor.unwrap_or(areas.camera.target);
                match area {
                    Some(area) => self.playtest(area, spawn),
                    None => self.status = "This campaign has no area to play".to_string(),
                }
            }
            if dirty {
                ui.colored_label(ui.visuals().warn_fg_color, "unsaved");
            }
            ui.label(&self.status);
        });
    }

    fn central(&mut self, ui: &mut egui::Ui) {
        let Some(project) = &mut self.project else {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() / 3.0);
                ui.heading("Acrux Campaign Builder");
                ui.label("Create a new campaign or open a campaign folder.");
            });
            return;
        };
        // Edits made while one widget stays focused or dragged undo together.
        let ctx = ui.ctx().clone();
        let widget = ctx.memory(|m| m.focused()).or_else(|| ctx.dragged_id());
        let coalesce = widget.map(|id| format!("{id:?}"));
        if coalesce.is_none() {
            project.seal_history();
        }
        let coalesce = coalesce.as_deref();
        let states = &mut self.states;
        let mut playtest = None;
        let mut open_dialogue = None;
        let status = match self.tab {
            Tab::Table(Table::Models) => {
                let available = ui.available_size();
                let width = (available.x - INSPECTOR_WIDTH - 24.0).max(480.0);
                let mut status = None;
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, available.y),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.vertical(|ui| {
                                status = records::show(
                                    ui,
                                    project,
                                    &mut states.records,
                                    &mut self.audio,
                                    Table::Models,
                                    coalesce,
                                );
                            });
                        },
                    );
                    ui.separator();
                    ui.allocate_ui_with_layout(
                        egui::vec2(INSPECTOR_WIDTH, available.y),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.vertical(|ui| {
                                let inspected = models_tab::inspector(
                                    ui,
                                    project,
                                    &mut states.records,
                                    &mut states.models,
                                );
                                status = inspected.or(status.take());
                            });
                        },
                    );
                });
                status
            }
            Tab::Table(Table::Party) => characters_tab::show(
                ui,
                project,
                &mut states.records,
                &mut states.characters,
                coalesce,
            ),
            Tab::Table(Table::Dialogues) => {
                dialogues_tab::show(ui, project, &mut states.dialogues, coalesce)
            }
            Tab::Table(Table::Npcs) => {
                let outcome = npcs_tab::show(
                    ui,
                    project,
                    &mut states.records,
                    &mut states.npcs,
                    &mut self.audio,
                    coalesce,
                );
                open_dialogue = outcome.open_dialogue;
                outcome.status
            }
            Tab::Table(table) => records::show(
                ui,
                project,
                &mut states.records,
                &mut self.audio,
                table,
                coalesce,
            ),
            Tab::Areas => {
                let radius = self.workspace.preview_radius_chunks;
                let outcome = area_tab::show(ui, project, &mut states.areas, radius, coalesce);
                playtest = outcome.playtest;
                outcome.status
            }
            Tab::Scripts => scripts_tab::show(ui, project, &mut states.scripts, coalesce),
            Tab::Validation => validation_tab::show(ui, project, &mut states.validation),
        };
        if let Some(status) = status {
            self.status = status;
        }
        if let Some(dialogue_id) = open_dialogue {
            if states.dialogues.select_by_id(project, &dialogue_id) {
                self.tab = Tab::Table(Table::Dialogues);
                ui.ctx().request_repaint();
            } else {
                self.status = format!("Dialogue '{dialogue_id}' was not found");
            }
        }
        if let Some((area, spawn)) = playtest {
            self.playtest(area, spawn);
        }
    }

    /// Draws one frame.
    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.playtests
            .retain_mut(|child| matches!(child.try_wait(), Ok(None)));
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing && self.is_dirty() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
        self.shortcuts(&ctx);

        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        egui::Panel::left("tabs")
            .default_size(TABS_WIDTH)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("tab_list")
                    .auto_shrink([true, false])
                    .show(ui, |ui| {
                        for tab in Tab::all() {
                            ui.push_id(tab.title(), |ui| {
                                if ui.selectable_label(self.tab == tab, tab.title()).clicked() {
                                    self.tab = tab;
                                    ui.ctx().request_repaint();
                                }
                            });
                        }
                    });
            });
        egui::CentralPanel::default().show(ui, |ui| self.central(ui));

        dialogs::unsaved(self, &ctx);
        dialogs::new_campaign(self, &ctx);
    }
}

impl eframe::App for SdkApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

/// Opens the Campaign Builder window and runs until it is closed.
///
/// `tab` selects the starting tab by title, e.g. `"Areas"`.
///
/// # Errors
///
/// Returns [`eframe::Error`] if the window or graphics context cannot be
/// created.
///
/// # Examples
///
/// ```no_run
/// use acrux_sdk::editor::workspace::{Overrides, Workspace};
/// use std::path::Path;
///
/// let workspace = Workspace::resolve(None, Path::new("absent.yaml"), |_| None, Overrides::default())?;
/// acrux_sdk::gui::run(workspace, Some("Areas"))?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn run(workspace: Workspace, tab: Option<&str>) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Acrux Campaign Builder")
            .with_inner_size([1440.0, 900.0]),
        ..Default::default()
    };
    let tab = tab.and_then(Tab::named);
    let campaign: Option<PathBuf> = workspace.campaign.clone();
    tracing::info!(?campaign, "starting the campaign builder");
    eframe::run_native(
        "acrux-sdk",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_zoom_factor(workspace.ui_scale);
            let mut app = SdkApp::new(workspace);
            if let Some(tab) = tab {
                app.tab = tab;
            }
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::document::DocKey;
    use crate::editor::workspace::Overrides;

    #[test]
    fn test_draw_every_tab_with_fixture_campaign_keeps_it_unmodified() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
        let flags = Overrides {
            campaign: Some(fixture),
            ..Overrides::default()
        };
        let workspace = Workspace::resolve(None, Path::new("absent.yaml"), |_| None, flags);
        // SAFETY: no file, environment, or out-of-range flag can fail here.
        #[allow(clippy::expect_used)]
        let mut app = SdkApp::new(workspace.expect("default workspace"));
        assert!(app.project.is_some(), "{}", app.status);

        let ctx = egui::Context::default();
        for tab in Tab::all() {
            app.tab = tab;
            if let Tab::Table(table) = tab {
                app.states.records.select(table, 0);
            }
            // Two frames: the first lays out, the second draws with sizes known.
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1440.0, 900.0),
                    )),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |ui| app.draw(ui));
                // No renderer applies the font texture here.
                output.textures_delta.clear();
                assert!(!output.shapes.is_empty(), "{}", tab.title());
            }
            assert!(
                !app.is_dirty(),
                "drawing {} edited the campaign",
                tab.title()
            );
        }
    }

    const SCREEN: egui::Vec2 = egui::vec2(1440.0, 900.0);

    fn frame(ctx: &egui::Context, app: &mut SdkApp, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.draw(ui));
        output.textures_delta.clear();
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn test_viewport_click_and_asset_drop_edit_the_area_and_undo() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
        let flags = Overrides {
            campaign: Some(fixture),
            ..Overrides::default()
        };
        let workspace = Workspace::resolve(None, Path::new("absent.yaml"), |_| None, flags);
        // SAFETY: no file, environment, or out-of-range flag can fail here.
        #[allow(clippy::expect_used)]
        let mut app = SdkApp::new(workspace.expect("default workspace"));
        app.tab = Tab::Areas;
        app.states.areas.open("outdoor_meadow");
        app.states.areas.tool = area_tab::Tool::Waypoint;

        let count = |app: &SdkApp, field: &str| {
            let key = DocKey::Area("outdoor_meadow".to_string());
            app.project
                .as_ref()
                .and_then(|p| p.value(&key))
                .and_then(|a| a[field].as_array())
                .map_or(0, Vec::len)
        };
        let waypoints = count(&app, "waypoints");
        let structures = count(&app, "placed_structures");
        // Inside the viewport, which fills the middle of the window.
        let at = egui::pos2(700.0, 500.0);

        let ctx = egui::Context::default();
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![egui::Event::PointerMoved(at)]);
        frame(&ctx, &mut app, vec![button(at, true)]);
        frame(&ctx, &mut app, vec![button(at, false)]);
        assert_eq!(count(&app, "waypoints"), waypoints + 1, "{}", app.status);
        assert!(app.states.areas.cursor.is_some());

        // Release an asset dragged from the browser.
        frame(&ctx, &mut app, vec![button(at, true)]);
        egui::DragAndDrop::set_payload(&ctx, "oak_tree".to_string());
        frame(&ctx, &mut app, vec![button(at, false)]);
        assert_eq!(
            count(&app, "placed_structures"),
            structures + 1,
            "{}",
            app.status
        );

        app.history(false);
        app.history(false);
        assert!(!app.is_dirty(), "two undos restore the fixture");
    }
}
