// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Side panels of the area editor: area list, tools, asset browser, generator
//! sliders, and the selected object's form.

use super::area_tab::{AreaOutcome, AreaState, Tool, edit};
use super::form::{self, Refs, combo, slugify};
use crate::editor::EditorProject;
use crate::editor::area::{self, is_outdoor_generator};
use crate::editor::document::{DocKey, Table, record_id};
use crate::editor::schema::procedural::GRASS_LAYER;
use crate::editor::schema::world::AREA_RECORD;
use crate::editor::schema::{RefKind, Shape, UNSET_ID};
use serde_json::{Value, json};
use std::ops::RangeInclusive;

/// A playable new area: terrain or an unconfigured dungeon, with a spawn.
fn new_area(id: &str, dungeon: bool) -> Value {
    let mut value = AREA_RECORD.default_value();
    value["id"] = json!(id);
    value["name"] = json!(form::label(id));
    value["waypoints"] = json!([{
        "id": "party_spawn", "position": [0.0, 0.0, 0.0], "yaw_deg": 0.0,
        "tags": ["party_spawn"],
    }]);
    if dungeon {
        value["is_outdoor"] = json!(false);
        let generator = dungeon_default();
        value["generator"] = json!({ "DungeonWfc": generator });
    } else {
        let mut layer = GRASS_LAYER.default_value();
        layer["id"] = json!("meadow_turf");
        value["generator"]["Outdoor"]["grass"]["layers"] = json!([layer]);
    }
    value
}

/// The schema default of a dungeon generator.
fn dungeon_default() -> Value {
    let Shape::Struct(fields) = &AREA_RECORD else {
        return Value::Null;
    };
    fields
        .iter()
        .find(|(name, _)| *name == "generator")
        .and_then(|(_, shape)| match shape {
            Shape::Enum(variants) => variants.iter().find(|v| v.name == "DungeonWfc"),
            _ => None,
        })
        .map(|v| v.default_value()["DungeonWfc"].take())
        .unwrap_or_default()
}

/// Shape of one entry of an area list field.
fn entry_shape(field: &str) -> Option<&'static Shape> {
    let Shape::Struct(fields) = &AREA_RECORD else {
        return None;
    };
    fields
        .iter()
        .find(|(name, _)| *name == field)
        .and_then(|(_, shape)| match shape {
            Shape::List(item) => Some(*item),
            _ => None,
        })
}

fn area_list(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut AreaState,
    outcome: &mut AreaOutcome,
) {
    ui.strong("Areas");
    for id in project.area_ids() {
        ui.push_id(&id, |ui| {
            let chosen = state.selected.as_deref() == Some(id.as_str());
            if ui.selectable_label(chosen, &id).clicked() && !chosen {
                state.open(&id);
                ui.ctx().request_repaint();
            }
        });
    }
    ui.add(
        egui::TextEdit::singleline(&mut state.new_id)
            .hint_text("new_area_id")
            .desired_width(180.0),
    );
    ui.horizontal(|ui| {
        for (label, dungeon) in [("+ Outdoor", false), ("+ Dungeon", true)] {
            if ui.button(label).clicked() {
                let id = slugify(state.new_id.trim());
                match project.add_area(&id, new_area(&id, dungeon)) {
                    Ok(()) => {
                        state.open(&id);
                        state.new_id.clear();
                    }
                    Err(err) => outcome.status = Some(err.to_string()),
                }
                ui.ctx().request_repaint();
            }
        }
    });
    if ui
        .add_enabled(state.selected.is_some(), egui::Button::new("Delete area"))
        .clicked()
        && let Some(id) = state.selected.take()
    {
        project.remove(DocKey::Area(id));
        ui.ctx().request_repaint();
    }
}

/// Area list, tool picker and options, and the asset browser.
pub fn left(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut AreaState,
    outcome: &mut AreaOutcome,
) {
    area_list(ui, project, state, outcome);
    ui.separator();
    ui.strong("Tool");
    for (tool, label) in Tool::ALL {
        ui.push_id(label, |ui| {
            if ui.selectable_label(state.tool == tool, label).clicked() {
                state.tool = tool;
                state.brush.anchor = None;
                ui.ctx().request_repaint();
            }
        });
    }
    ui.separator();
    tool_options(ui, project, state);
    ui.separator();
    ui.strong("Models");
    ui.weak("Drag into the view.");
    for (index, id) in project.ids(RefKind::Model).into_iter().enumerate() {
        ui.push_id(index, |ui| {
            // One widget that senses both: click to choose, drag to drop.
            let row = ui.add(
                egui::Button::selectable(state.asset == id, &id)
                    .sense(egui::Sense::click_and_drag()),
            );
            row.dnd_set_drag_payload(id.clone());
            if row.clicked() {
                state.asset = id.clone();
                state.tool = Tool::Place;
                ui.ctx().request_repaint();
            }
        });
    }
}

fn tool_options(ui: &mut egui::Ui, project: &EditorProject, state: &mut AreaState) {
    let brush = &mut state.brush;
    match state.tool {
        Tool::Select => {
            ui.label("Click to select, drag to move. Every click sets the playtest cursor.");
        }
        Tool::Flatten => {
            ui.add(egui::Slider::new(&mut brush.radius, 1.0..=32.0).text("radius m"));
            ui.add(egui::Slider::new(&mut brush.falloff, 0.0..=16.0).text("falloff m"));
            ui.label("The pad takes the height under the click.");
        }
        Tool::Road => {
            ui.add(egui::Slider::new(&mut brush.road_width, 1.0..=12.0).text("width m"));
            if ui.button("Start a new road").clicked() {
                brush.road = None;
            }
        }
        Tool::Pin => {
            let pieces: Vec<String> = state
                .selected
                .as_ref()
                .and_then(|id| project.value(&DocKey::Area(id.clone())))
                .and_then(|a| a["generator"]["DungeonWfc"]["kit_registry"].as_array())
                .into_iter()
                .flatten()
                .filter_map(record_id)
                .map(str::to_owned)
                .collect();
            if pieces.is_empty() {
                ui.label("Add kit pieces to the dungeon's kit registry first.");
            }
            ui.label("Piece");
            combo(ui, "pin_piece", &mut brush.piece, &pieces);
            ui.horizontal(|ui| {
                ui.label("Room");
                ui.add(egui::TextEdit::singleline(&mut brush.room).desired_width(130.0));
            });
            ui.add(egui::Slider::new(&mut brush.rotation, 0..=3).text("quarter turns"));
            ui.add(egui::Slider::new(&mut brush.level, 0..=8).text("level"));
            ui.checkbox(&mut brush.unpin, "Remove pins");
        }
        Tool::Place => {
            ui.label(if state.asset.is_empty() {
                "Choose an asset below."
            } else {
                state.asset.as_str()
            });
        }
        Tool::Waypoint => {
            ui.label("Click to drop a waypoint.");
        }
        Tool::Patrol => {
            let actors: Vec<String> = state
                .selected
                .as_ref()
                .and_then(|id| project.value(&DocKey::Area(id.clone())))
                .and_then(|a| a["actors"].as_array())
                .into_iter()
                .flatten()
                .filter_map(record_id)
                .map(str::to_owned)
                .collect();
            ui.label("Actor");
            combo(ui, "patrol_actor", &mut brush.actor, &actors);
            ui.label("Each click adds a waypoint to the actor's route.");
        }
        Tool::Trigger => {
            ui.radio_value(&mut brush.sphere, true, "Sphere (center, edge)");
            ui.radio_value(&mut brush.sphere, false, "Box (two corners)");
            if !brush.sphere {
                ui.add(egui::Slider::new(&mut brush.height, 1.0..=12.0).text("height m"));
            }
        }
    }
}

/// A slider over a numeric JSON field.
fn slider(ui: &mut egui::Ui, name: &str, value: &mut Value, range: RangeInclusive<f64>) -> bool {
    let Some(mut number) = value.as_f64() else {
        return false;
    };
    let integer = value.is_u64() || value.is_i64();
    let mut widget = egui::Slider::new(&mut number, range)
        .text(name)
        .clamping(egui::SliderClamping::Never);
    if integer {
        widget = widget.integer();
    }
    let changed = ui.add(widget).changed();
    if changed {
        *value = if integer {
            json!(number.max(0.0) as u64)
        } else {
            json!(number)
        };
    }
    changed
}

/// Interactive noise and biome sliders; returns whether anything changed.
fn terrain_sliders(ui: &mut egui::Ui, area: &mut Value) -> bool {
    let mut changed = false;
    let outdoor = &mut area["generator"]["Outdoor"];
    ui.strong("Terrain noise");
    changed |= slider(ui, "seed", &mut outdoor["seed"], 0.0..=10_000.0);
    let noise = &mut outdoor["noise"];
    for (name, range) in [
        ("octaves", 1.0..=8.0),
        ("frequency", 0.001..=0.08),
        ("lacunarity", 1.0..=4.0),
        ("persistence", 0.1..=0.9),
        ("amplitude", 0.0..=60.0),
        ("base_elevation", -10.0..=30.0),
        ("domain_warp_strength", 0.0..=20.0),
        ("terrace_steps", 0.0..=24.0),
        ("cliff_slope_deg", 10.0..=85.0),
        ("moisture_frequency", 0.001..=0.05),
        ("temperature_frequency", 0.001..=0.05),
    ] {
        changed |= slider(ui, name, &mut noise[name], range);
    }
    ui.strong("Biome layers");
    if let Some(layers) = outdoor["biome_splat_layers"].as_array_mut() {
        for (index, layer) in layers.iter_mut().enumerate() {
            ui.push_id(index, |ui| {
                let title = layer["name"].as_str().unwrap_or("layer").to_string();
                egui::CollapsingHeader::new(title)
                    .id_salt(index)
                    .show(ui, |ui| {
                        for (name, range) in [
                            ("min_elevation", -50.0..=80.0),
                            ("max_elevation", -50.0..=120.0),
                            ("max_slope_deg", 0.0..=90.0),
                            ("min_moisture", 0.0..=1.0),
                            ("max_moisture", 0.0..=1.0),
                        ] {
                            changed |= slider(ui, name, &mut layer[name], range);
                        }
                        let color = &mut layer["albedo_color"];
                        let mut rgb: [f32; 3] =
                            std::array::from_fn(|i| color[i].as_f64().unwrap_or(0.5) as f32);
                        if ui.color_edit_button_rgb(&mut rgb).changed() {
                            for (i, channel) in rgb.iter().enumerate() {
                                color[i] = json!(channel);
                            }
                            changed = true;
                        }
                    });
            });
        }
    }
    changed
}

fn dungeon_sliders(ui: &mut egui::Ui, area: &mut Value) -> bool {
    let dungeon = &mut area["generator"]["DungeonWfc"];
    let mut changed = false;
    ui.strong("Dungeon");
    changed |= slider(ui, "seed", &mut dungeon["seed"], 0.0..=10_000.0);
    changed |= slider(ui, "tile_size_m", &mut dungeon["tile_size_m"], 1.0..=12.0);
    for (axis, name) in ["cells x", "levels", "cells z"].iter().enumerate() {
        changed |= slider(ui, name, &mut dungeon["grid_bounds"][axis], 1.0..=16.0);
    }
    changed
}

fn selection_form(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut AreaState,
    area_id: &str,
    coalesce: Option<&str>,
    outcome: &mut AreaOutcome,
) {
    let Some(at) = state.selection.clone() else {
        return;
    };
    let entry = project
        .value(&DocKey::Area(area_id.to_string()))
        .and_then(|a| a[at.field].get(at.index))
        .cloned();
    let (Some(mut entry), Some(shape)) = (entry, entry_shape(at.field)) else {
        state.selection = None;
        return;
    };
    ui.separator();
    ui.horizontal(|ui| {
        ui.strong(format!("Selected: {}", form::label(at.field)));
        if ui.button("Delete").clicked() {
            outcome.status = edit(project, area_id, None, |a| area::remove_placement(a, &at));
            state.selection = None;
            ui.ctx().request_repaint();
        }
    });
    if state.selection.is_none() {
        return;
    }
    let changed = {
        let refs = Refs::new(project);
        ui.push_id((at.field, at.index), |ui| {
            form::show(ui, &refs, shape, &mut entry)
        })
        .inner
    };
    if changed {
        outcome.status = edit(project, area_id, coalesce, |a| {
            a[at.field][at.index] = entry;
            Ok(())
        });
        ui.ctx().request_repaint();
    }
}

/// Playtest, overlay toggles, selection form, sliders, and the full area form.
pub fn right(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut AreaState,
    coalesce: Option<&str>,
    outcome: &mut AreaOutcome,
) {
    let Some(area_id) = state.selected.clone() else {
        ui.weak("No area selected.");
        return;
    };
    let spawn = state.cursor.unwrap_or(state.camera.target);
    if ui
        .button("Playtest From Cursor")
        .on_hover_text("Saves, then starts acrux-client at the red cursor")
        .clicked()
    {
        outcome.playtest = Some((area_id.clone(), spawn));
    }
    ui.label(format!(
        "Cursor: {:.1}, {:.1}, {:.1}",
        spawn[0], spawn[1], spawn[2]
    ));
    ui.horizontal(|ui| {
        if ui
            .checkbox(&mut state.show_nav, "NavMesh overlay")
            .changed()
        {
            ui.ctx().request_repaint();
        }
        if ui
            .button("Center preview here")
            .on_hover_text("Builds terrain around the cursor")
            .clicked()
        {
            state.center = [spawn[0], spawn[2]];
            state.camera.target = spawn;
            ui.ctx().request_repaint();
        }
    });
    if state.show_nav
        && let Some(Err(err)) = &state.nav
    {
        ui.colored_label(ui.visuals().error_fg_color, err);
    }

    selection_form(ui, project, state, &area_id, coalesce, outcome);

    let key = DocKey::Area(area_id.clone());
    let Some(mut value) = project.value(&key).cloned() else {
        return;
    };
    ui.separator();
    let mut changed = if is_outdoor_generator(&value) {
        terrain_sliders(ui, &mut value)
    } else {
        dungeon_sliders(ui, &mut value)
    };
    ui.separator();
    egui::CollapsingHeader::new("All area settings")
        .id_salt("area_form")
        .show(ui, |ui| {
            let refs = Refs::new(project);
            ui.push_id(&area_id, |ui| {
                changed |= form::show(ui, &refs, &AREA_RECORD, &mut value);
            });
        });
    if changed {
        project.set(key, value, coalesce);
        ui.ctx().request_repaint();
    }
    let music_unset = project
        .value(&DocKey::Table(Table::Audio))
        .and_then(Value::as_array)
        .is_none_or(Vec::is_empty);
    if music_unset {
        ui.weak(format!(
            "Add clips on the Audio tab to set area music ({UNSET_ID} = none)."
        ));
    }
}
