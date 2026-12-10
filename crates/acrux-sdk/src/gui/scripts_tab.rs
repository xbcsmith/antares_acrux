// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Rhai script editor with a live error gutter, and the Template Script Wizard.

use super::form::{combo, slugify};
use super::highlight;
use crate::editor::EditorProject;
use crate::editor::document::{DocKey, record_id};
use crate::editor::schema::RefKind;
use crate::editor::wizard::{Template, create_and_bind};
use acrux_script::check_syntax;
use serde_json::Value;

/// Width of the script list column.
const LIST_WIDTH: f32 = 220.0;
/// Width of the wizard column.
const WIZARD_WIDTH: f32 = 340.0;

/// Selection and wizard form values.
pub struct ScriptsState {
    selected: Option<String>,
    new_id: String,
    template: usize,
    recipe: Template,
    script_id: String,
    area: String,
    host: String,
}

impl Default for ScriptsState {
    fn default() -> Self {
        Self {
            selected: None,
            new_id: String::new(),
            template: 0,
            recipe: Template::LockedDoorKey {
                door: String::new(),
                key_item: String::new(),
            },
            script_id: String::new(),
            area: String::new(),
            host: String::new(),
        }
    }
}

/// Draws the tab. Returns a message for the status bar, if any.
pub fn show(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut ScriptsState,
    coalesce: Option<&str>,
) -> Option<String> {
    ui.heading("Scripts");
    ui.separator();
    let available = ui.available_size();
    let height = available.y;
    let separators = 2.0 * (1.0 + 2.0 * ui.spacing().item_spacing.x);
    let editor_width = (available.x - LIST_WIDTH - WIZARD_WIDTH - separators).max(280.0);
    let mut status = None;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(LIST_WIDTH, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| list(ui, project, state, &mut status));
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(editor_width, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| editor(ui, project, state, coalesce));
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(WIZARD_WIDTH, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("script_wizard")
                    .auto_shrink([true, false])
                    .show(ui, |ui| wizard(ui, project, state, &mut status));
            },
        );
    });
    status
}

fn list(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut ScriptsState,
    status: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.new_id)
                .hint_text("new_script_id")
                .desired_width(150.0),
        );
        if ui.button("New").clicked() {
            let id = slugify(state.new_id.trim());
            let source = "fn on_trigger_enter(ctx, event) {\n}\n";
            match project.add_script(&id, source) {
                Ok(()) => {
                    state.selected = Some(id);
                    state.new_id.clear();
                }
                Err(err) => *status = Some(err.to_string()),
            }
            ui.ctx().request_repaint();
        }
    });
    if ui
        .add_enabled(state.selected.is_some(), egui::Button::new("Delete script"))
        .clicked()
        && let Some(id) = state.selected.take()
    {
        project.remove(DocKey::Script(id));
        ui.ctx().request_repaint();
    }
    egui::ScrollArea::vertical()
        .id_salt("script_list")
        .auto_shrink([true, false])
        .show(ui, |ui| {
            for id in project.script_ids() {
                ui.push_id(&id, |ui| {
                    let broken = project
                        .value(&DocKey::Script(id.clone()))
                        .and_then(Value::as_str)
                        .is_some_and(|s| check_syntax(s).is_err());
                    let mut text = egui::RichText::new(&id);
                    if broken {
                        text = text.color(ui.visuals().error_fg_color);
                    }
                    let chosen = state.selected.as_deref() == Some(id.as_str());
                    if ui.selectable_label(chosen, text).clicked() {
                        state.selected = Some(id.clone());
                        ui.ctx().request_repaint();
                    }
                });
            }
        });
}

fn editor(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut ScriptsState,
    coalesce: Option<&str>,
) {
    let selected = state.selected.clone();
    let source = selected
        .as_ref()
        .and_then(|id| project.value(&DocKey::Script(id.clone())))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let (Some(id), Some(mut source)) = (selected, source) else {
        ui.weak("Select a script, create one, or use the wizard.");
        return;
    };
    let diagnostic = check_syntax(&source).err();
    match &diagnostic {
        Some(error) => ui.colored_label(
            ui.visuals().error_fg_color,
            format!(
                "Line {}{}: {}",
                error.line,
                error
                    .column
                    .map_or_else(String::new, |c| format!(", column {c}")),
                error.message
            ),
        ),
        None => ui.colored_label(egui::Color32::from_rgb(90, 180, 90), "Compiles"),
    };
    let dark = ui.visuals().dark_mode;
    egui::ScrollArea::both()
        .id_salt(("script_editor", &id))
        .auto_shrink([true, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let error_line = diagnostic.as_ref().map(|d| d.line);
                gutter(ui, source.split('\n').count(), error_line);
                let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _wrap: f32| {
                    let mut job = highlight::layout(text.as_str(), dark);
                    // Code does not wrap, so gutter lines stay aligned.
                    job.wrap.max_width = f32::INFINITY;
                    ui.ctx().fonts_mut(|f| f.layout_job(job))
                };
                let response = ui.add(
                    egui::TextEdit::multiline(&mut source)
                        .id_salt(("script_source", &id))
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(30)
                        .layouter(&mut layouter),
                );
                if response.changed() {
                    project.set(
                        DocKey::Script(id.clone()),
                        Value::from(source.clone()),
                        coalesce,
                    );
                    ui.ctx().request_repaint();
                }
            });
        });
}

/// Line numbers, marking the line with the error.
fn gutter(ui: &mut egui::Ui, lines: usize, error_line: Option<usize>) {
    let mut job = egui::text::LayoutJob::default();
    let font = egui::FontId::monospace(13.0);
    for line in 1..=lines {
        let wrong = error_line == Some(line);
        let color = if wrong {
            ui.visuals().error_fg_color
        } else {
            ui.visuals().weak_text_color()
        };
        let marker = if wrong { ">" } else { " " };
        job.append(
            &format!("{marker}{line:>4}\n"),
            0.0,
            egui::TextFormat::simple(font.clone(), color),
        );
    }
    ui.vertical(|ui| {
        // Matches the text box's inner top margin.
        ui.add_space(2.0);
        ui.label(job);
    });
}

fn pick(ui: &mut egui::Ui, name: &str, value: &mut String, options: &[String]) {
    ui.push_id(name, |ui| {
        ui.horizontal(|ui| {
            ui.add_sized([100.0, 18.0], egui::Label::new(name));
            combo(ui, name, value, options);
        });
    });
}

fn text(ui: &mut egui::Ui, name: &str, value: &mut String) {
    ui.push_id(name, |ui| {
        ui.horizontal(|ui| {
            ui.add_sized([100.0, 18.0], egui::Label::new(name));
            ui.text_edit_singleline(value);
        });
    });
}

/// The ids of the hosts of the recipe's kind in the chosen area.
fn hosts(project: &EditorProject, area: &str, field: &str) -> Vec<String> {
    project
        .value(&DocKey::Area(area.to_string()))
        .and_then(|a| a.get(field))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(record_id)
        .map(str::to_owned)
        .collect()
}

fn recipe_fields(ui: &mut egui::Ui, project: &EditorProject, recipe: &mut Template) {
    let ids = |kind| project.ids(kind);
    match recipe {
        Template::LockedDoorKey { door: _, key_item } => {
            pick(ui, "Key item", key_item, &ids(RefKind::Item));
        }
        Template::TrapSkillCheck {
            skill,
            dc,
            condition,
        } => {
            pick(ui, "Skill", skill, &ids(RefKind::Skill));
            ui.horizontal(|ui| {
                ui.add_sized([100.0, 18.0], egui::Label::new("Difficulty"));
                ui.add(egui::DragValue::new(dc).range(1..=40));
            });
            pick(ui, "Condition", condition, &ids(RefKind::Condition));
        }
        Template::Ambush {
            monster,
            waypoint,
            count,
        } => {
            pick(ui, "Monster", monster, &ids(RefKind::Monster));
            pick(ui, "Waypoint", waypoint, &ids(RefKind::Waypoint));
            ui.horizontal(|ui| {
                ui.add_sized([100.0, 18.0], egui::Label::new("Count"));
                ui.add(egui::DragValue::new(count).range(1..=6));
            });
        }
        Template::MerchantGreeting { speaker, line } => {
            text(ui, "Speaker", speaker);
            text(ui, "Line", line);
        }
        Template::QuestTrigger {
            quest,
            from_stage,
            line,
        } => {
            pick(ui, "Quest", quest, &ids(RefKind::Quest));
            let mut advance = from_stage.is_some();
            if ui.checkbox(&mut advance, "Advance from a stage").changed() {
                *from_stage = advance.then_some(0);
            }
            if let Some(stage) = from_stage {
                ui.add(egui::DragValue::new(stage).range(0..=32).prefix("stage "));
            }
            text(ui, "Narration", line);
        }
    }
}

fn wizard(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut ScriptsState,
    status: &mut Option<String>,
) {
    ui.strong("Template Script Wizard");
    let catalog = Template::catalog();
    let names: Vec<&str> = catalog.iter().map(|(name, _)| *name).collect();
    let mut current = names
        .get(state.template)
        .copied()
        .unwrap_or_default()
        .to_string();
    if combo(ui, "template", &mut current, &names)
        && let Some(index) = names.iter().position(|n| *n == current)
    {
        state.template = index;
        state.recipe = catalog[index].1.clone();
        state.host.clear();
    }

    let areas = project.area_ids();
    pick(ui, "Area", &mut state.area, &areas);
    let options = hosts(project, &state.area, state.recipe.host().field());
    let host_label = match state.recipe.host().field() {
        "triggers" => "Trigger",
        _ => "Door",
    };
    pick(ui, host_label, &mut state.host, &options);
    if let Template::LockedDoorKey { door, .. } = &mut state.recipe {
        door.clone_from(&state.host);
    }
    recipe_fields(ui, project, &mut state.recipe);
    text(ui, "Script id", &mut state.script_id);
    state.script_id = slugify(&state.script_id);

    let preview = state.recipe.generate(&state.script_id);
    let ready = preview.is_ok() && !state.host.is_empty();
    if ui
        .add_enabled(ready, egui::Button::new("Create and bind"))
        .clicked()
    {
        match create_and_bind(
            project,
            &state.recipe,
            &state.script_id,
            &state.area,
            &state.host,
        ) {
            Ok(()) => {
                state.selected = Some(state.script_id.clone());
                *status = Some(format!(
                    "Created '{}' and bound it to '{}'",
                    state.script_id, state.host
                ));
            }
            Err(err) => *status = Some(err.to_string()),
        }
        ui.ctx().request_repaint();
    }
    match preview {
        Ok(source) => {
            ui.label(highlight::layout(&source, ui.visuals().dark_mode));
        }
        Err(err) => {
            ui.weak(err.to_string());
        }
    }
}
