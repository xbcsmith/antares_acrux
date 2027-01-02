// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Drawing code for the interactive full-area Automap screen.

use super::automap_render::{automap_ppm, canvas_to_world, world_to_canvas};
use super::draw_common::{DrawCtx, notice_line};
use super::state::{AutomapLayers, ScreenAction};
use crate::hud::minimap::MarkerStyle;
use crate::hud::minimap_math::{classify_point_visibility, marker_visible_in_fog, scale_bar};
use acrux_domain::automap::{MapPin, MapPinIcon, VisibilityTier};
use acrux_domain::interaction::InteractableKind;
use acrux_domain::quest::QuestObjective;
use acrux_domain::types::ContentId;
use bevy::math::Vec2;
use bevy_egui::egui;
use std::collections::BTreeSet;

fn pin_color(icon: MapPinIcon) -> egui::Color32 {
    match icon {
        MapPinIcon::Note => egui::Color32::from_rgb(245, 225, 110),
        MapPinIcon::Danger => egui::Color32::from_rgb(240, 80, 70),
        MapPinIcon::Treasure => egui::Color32::from_rgb(245, 185, 45),
        MapPinIcon::Quest => egui::Color32::from_rgb(100, 210, 250),
        MapPinIcon::Shop => egui::Color32::from_rgb(100, 230, 120),
        MapPinIcon::Entrance => egui::Color32::from_rgb(210, 150, 245),
    }
}

fn marker_egui_color(kind: InteractableKind, dimmed: bool) -> egui::Color32 {
    let [r, g, b] = match kind {
        InteractableKind::Npc => [90, 230, 102],
        InteractableKind::Monster => [242, 56, 46],
        InteractableKind::Door => [184, 117, 56],
        InteractableKind::Container => [242, 158, 30],
        InteractableKind::GroundItem => [220, 115, 242],
        InteractableKind::Body => [140, 140, 140],
    };
    let a = if dimmed { 140 } else { 255 };
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn layer_enabled(layers: AutomapLayers, kind: InteractableKind) -> bool {
    match kind {
        InteractableKind::Npc => layers.npcs,
        InteractableKind::Door => layers.doors,
        InteractableKind::Container => layers.containers,
        InteractableKind::Monster | InteractableKind::GroundItem | InteractableKind::Body => true,
    }
}

/// Renders the interactive full-area Automap screen.
#[allow(clippy::too_many_lines)]
pub fn draw_automap(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    let mut visited_areas: BTreeSet<ContentId> = ctx.automap.areas.keys().cloned().collect();
    if let Some(cur) = ctx.current_area_id {
        visited_areas.insert(cur.clone());
    }
    let selected_area = ctx
        .state
        .automap_area
        .clone()
        .or_else(|| ctx.current_area_id.cloned())
        .or_else(|| visited_areas.iter().next().cloned());

    // Top toolbar: area selector, floor selector, zoom controls, layer toggles.
    ui.horizontal_wrapped(|ui| {
        if let Some(ref active_area) = selected_area {
            let active_label = ctx
                .area_names
                .get(active_area)
                .map_or(active_area.as_str(), String::as_str);
            egui::ComboBox::from_id_salt("automap_area_select")
                .selected_text(active_label)
                .show_ui(ui, |ui| {
                    for area_id in &visited_areas {
                        let label = ctx
                            .area_names
                            .get(area_id)
                            .map_or(area_id.as_str(), String::as_str);
                        if ui.selectable_label(area_id == active_area, label).clicked() {
                            ctx.act(ScreenAction::AutomapSelectArea(area_id.clone()));
                        }
                    }
                });
        }

        let mut floors: Vec<i32> = selected_area
            .as_ref()
            .and_then(|id| ctx.automap.areas.get(id))
            .map(|exp| exp.chunks.keys().copied().collect())
            .unwrap_or_default();
        if !floors.contains(&ctx.state.automap_floor) {
            floors.push(ctx.state.automap_floor);
        }
        floors.sort_unstable();
        if floors.len() > 1 {
            ui.separator();
            ui.label("Floor:");
            for fl in floors {
                if ui
                    .selectable_label(ctx.state.automap_floor == fl, format!("{fl:+}"))
                    .clicked()
                {
                    ctx.act(ScreenAction::AutomapSelectFloor(fl));
                }
            }
        }

        ui.separator();
        if ui.button("-").clicked() {
            ctx.act(ScreenAction::AutomapZoom(
                (ctx.state.automap_zoom - 0.25).max(0.5),
            ));
        }
        ui.label(format!("{:.1}x", ctx.state.automap_zoom));
        if ui.button("+").clicked() {
            ctx.act(ScreenAction::AutomapZoom(
                (ctx.state.automap_zoom + 0.25).min(4.0),
            ));
        }
        if ui.button("Fit").clicked() {
            let b = ctx.automap_bounds;
            ctx.act(ScreenAction::AutomapPan([
                (b[0] + b[2]) * 0.5,
                (b[1] + b[3]) * 0.5,
            ]));
            ctx.act(ScreenAction::AutomapZoom(1.0));
        }
        if ui.button("Center on Party").clicked() {
            let lead = ctx.party.lead().position;
            if let Some(cur) = ctx.current_area_id {
                ctx.act(ScreenAction::AutomapSelectArea(cur.clone()));
            }
            ctx.act(ScreenAction::AutomapPan([lead.x(), lead.z()]));
        }

        ui.separator();
        let add_pin_label = if ctx.state.automap_adding_pin {
            "Cancel Pin"
        } else {
            "+ Add Pin"
        };
        if ui
            .selectable_label(ctx.state.automap_adding_pin, add_pin_label)
            .clicked()
        {
            ctx.act(ScreenAction::AutomapToggleAddPin);
        }
    });

    ui.horizontal_wrapped(|ui| {
        let mut layers = ctx.state.automap_layers;
        let mut changed = false;
        changed |= ui.checkbox(&mut layers.npcs, "NPCs").changed();
        changed |= ui.checkbox(&mut layers.doors, "Doors").changed();
        changed |= ui.checkbox(&mut layers.containers, "Containers").changed();
        changed |= ui
            .checkbox(&mut layers.quest_objectives, "Quest Objectives")
            .changed();
        changed |= ui.checkbox(&mut layers.pins, "Pins").changed();
        if changed {
            ctx.act(ScreenAction::AutomapSetLayers(layers));
        }
    });
    ui.separator();

    let sidebar_width = 220.0;
    let total_height = (ui.available_height() - 28.0).max(240.0);

    ui.horizontal_top(|ui| {
        let canvas_width = (ui.available_width() - sidebar_width - 12.0).max(240.0);
        let (canvas_rect, response) = ui.allocate_exact_size(
            egui::vec2(canvas_width, total_height),
            egui::Sense::click_and_drag(),
        );

        let bounds = ctx.automap_bounds;
        let pan = ctx.state.automap_pan;
        let zoom = ctx.state.automap_zoom;
        let ppm = automap_ppm(bounds, zoom, canvas_rect);

        if response.dragged_by(egui::PointerButton::Primary) {
            let delta = response.drag_delta();
            if delta.length_sq() > 0.0 {
                ctx.act(ScreenAction::AutomapPan([
                    pan[0] - delta.x / ppm,
                    pan[1] - delta.y / ppm,
                ]));
            }
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let next_zoom = (zoom + scroll * 0.004).clamp(0.5, 4.0);
                ctx.act(ScreenAction::AutomapZoom(next_zoom));
            }
        }

        let painter = ui.painter_at(canvas_rect);
        painter.rect_filled(canvas_rect, 4.0, egui::Color32::from_rgb(10, 10, 14));

        if let Some(tex_id) = ctx.automap_texture {
            let top_left = world_to_canvas([bounds[0], bounds[1]], pan, zoom, bounds, canvas_rect);
            let bot_right = world_to_canvas([bounds[2], bounds[3]], pan, zoom, bounds, canvas_rect);
            let img_rect = egui::Rect::from_min_max(top_left, bot_right);
            painter.image(
                tex_id,
                img_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }

        let viewing_current = selected_area.as_ref() == ctx.current_area_id;
        let area_exp = selected_area
            .as_ref()
            .and_then(|id| ctx.automap.areas.get(id));
        let floor = ctx.state.automap_floor;
        let active_viewers: Vec<Vec2> = if viewing_current {
            ctx.party
                .members()
                .iter()
                .filter(|m| m.hp > 0)
                .map(|m| Vec2::new(m.position.x(), m.position.z()))
                .collect()
        } else {
            Vec::new()
        };

        // Static interactable markers (when viewing current area)
        if viewing_current {
            for marker in ctx.automap_markers {
                if !layer_enabled(ctx.state.automap_layers, marker.kind) {
                    continue;
                }
                let style = MarkerStyle::Interactable(marker.kind);
                let tier = classify_point_visibility(
                    Vec2::new(marker.position[0], marker.position[1]),
                    area_exp,
                    floor,
                    &active_viewers,
                    ctx.automap_sight_radius_m,
                    ctx.automap_fog_enabled,
                );
                if !marker_visible_in_fog(style, tier) {
                    continue;
                }
                let pos = world_to_canvas(marker.position, pan, zoom, bounds, canvas_rect);
                let color = marker_egui_color(marker.kind, tier == VisibilityTier::Explored);
                painter.circle_filled(pos, 4.0, color);
                if response.hover_pos().is_some_and(|h| h.distance(pos) <= 7.0) {
                    egui::Tooltip::always_open(
                        ui.ctx().clone(),
                        ui.layer_id(),
                        egui::Id::new("automap_marker_tip"),
                        egui::PopupAnchor::Pointer,
                    )
                    .show(|ui| {
                        ui.label(&marker.name);
                        ui.label(format!(
                            "({:.1}, {:.1})",
                            marker.position[0], marker.position[1]
                        ));
                    });
                }
            }
        }

        // Tracked quest objective ring
        if ctx.state.automap_layers.quest_objectives
            && let Some(ref tracked_id) = ctx.journal.tracked_quest
            && let Some(progress) = ctx.quest_log.entries.get(tracked_id)
            && !progress.completed
            && let Some(quest) = ctx.rules.quests.get(tracked_id)
            && let Some(stage) = quest.stages.get(progress.stage)
        {
            for (idx, obj) in stage.objectives.iter().enumerate() {
                if progress.counts.get(idx).copied().unwrap_or(0) >= obj.required() {
                    continue;
                }
                let target = match obj {
                    QuestObjective::ReachLocation {
                        area_id, position, ..
                    }
                    | QuestObjective::EscortNpc {
                        area_id, position, ..
                    } if selected_area.as_ref() == Some(area_id) => {
                        Some([position.x(), position.z()])
                    }
                    _ => None,
                };
                if let Some(pt) = target {
                    let pos = world_to_canvas(pt, pan, zoom, bounds, canvas_rect);
                    let t = ui.ctx().input(|i| i.time);
                    let pulse = (t * 3.5).sin() as f32 * 0.5 + 0.5;
                    let radius = 8.0 + pulse * 5.0;
                    let alpha = (140.0 + pulse * 115.0) as u8;
                    painter.circle_stroke(
                        pos,
                        radius,
                        egui::Stroke::new(
                            2.0,
                            egui::Color32::from_rgba_unmultiplied(100, 210, 250, alpha),
                        ),
                    );
                    ui.ctx().request_repaint();
                }
            }
        }

        // Player MapPins
        let area_pins: Vec<&MapPin> = selected_area
            .as_ref()
            .map(|id| ctx.automap.pins_in_area(id))
            .unwrap_or_default();
        if ctx.state.automap_layers.pins {
            for pin in &area_pins {
                if pin.floor_level != floor {
                    continue;
                }
                let pos = world_to_canvas(pin.position, pan, zoom, bounds, canvas_rect);
                let color = pin_color(pin.icon);
                painter.circle_filled(pos, 5.5, color);
                painter.circle_stroke(pos, 5.5, egui::Stroke::new(1.0, egui::Color32::BLACK));
                if response.hover_pos().is_some_and(|h| h.distance(pos) <= 8.0) {
                    egui::Tooltip::always_open(
                        ui.ctx().clone(),
                        ui.layer_id(),
                        egui::Id::new("automap_pin_tip"),
                        egui::PopupAnchor::Pointer,
                    )
                    .show(|ui| {
                        ui.strong(&pin.label);
                        if !pin.note.is_empty() {
                            ui.label(&pin.note);
                        }
                        ui.label(format!(
                            "{} ({:.1}, {:.1})",
                            pin.icon.label(),
                            pin.position[0],
                            pin.position[1]
                        ));
                    });
                }
                if response.clicked_by(egui::PointerButton::Primary)
                    && !ctx.state.automap_adding_pin
                    && response
                        .interact_pointer_pos()
                        .is_some_and(|p| p.distance(pos) <= 8.0)
                {
                    ctx.act(ScreenAction::AutomapOpenPinEditor {
                        id: Some(pin.id),
                        position: pin.position,
                        label: pin.label.clone(),
                        note: pin.note.clone(),
                        icon: pin.icon,
                    });
                }
            }
        }

        // Party markers
        if viewing_current {
            for member in ctx.party.members() {
                let is_lead = member.uid == ctx.party.lead_member_uid();
                let pos = world_to_canvas(
                    [member.position.x(), member.position.z()],
                    pan,
                    zoom,
                    bounds,
                    canvas_rect,
                );
                let color = if is_lead {
                    egui::Color32::from_rgb(255, 242, 90)
                } else {
                    egui::Color32::from_rgb(90, 204, 255)
                };
                painter.circle_filled(pos, if is_lead { 6.0 } else { 4.5 }, color);
                if is_lead {
                    let dir = egui::vec2(member.yaw_rad.sin(), member.yaw_rad.cos()) * 11.0;
                    painter.line_segment([pos, pos + dir], egui::Stroke::new(2.0, color));
                }
            }
        }

        // North indicator & scale bar
        painter.text(
            egui::pos2(canvas_rect.center().x, canvas_rect.top() + 8.0),
            egui::Align2::CENTER_TOP,
            "N",
            egui::FontId::proportional(14.0),
            egui::Color32::WHITE,
        );
        let (scale_m, scale_text) = scale_bar(ctx.display_unit);
        let bar_px = scale_m * ppm;
        let bar_start = egui::pos2(canvas_rect.left() + 12.0, canvas_rect.bottom() - 14.0);
        painter.line_segment(
            [bar_start, bar_start + egui::vec2(bar_px, 0.0)],
            egui::Stroke::new(2.5, egui::Color32::WHITE),
        );
        painter.text(
            bar_start + egui::vec2(0.0, -4.0),
            egui::Align2::LEFT_BOTTOM,
            scale_text,
            egui::FontId::proportional(11.0),
            egui::Color32::WHITE,
        );

        // Right-click or "+ Add Pin" click on an explored location opens pin editor
        let wants_new_pin = response.secondary_clicked()
            || (ctx.state.automap_adding_pin && response.clicked_by(egui::PointerButton::Primary));
        if wants_new_pin && let Some(click_pos) = response.interact_pointer_pos() {
            let world = canvas_to_world(click_pos, pan, zoom, bounds, canvas_rect);
            let tier = classify_point_visibility(
                Vec2::new(world[0], world[1]),
                area_exp,
                floor,
                &active_viewers,
                ctx.automap_sight_radius_m,
                ctx.automap_fog_enabled,
            );
            if tier != VisibilityTier::Unexplored {
                ctx.act(ScreenAction::AutomapOpenPinEditor {
                    id: None,
                    position: world,
                    label: String::new(),
                    note: String::new(),
                    icon: MapPinIcon::Note,
                });
            }
        }

        // Right sidebar: pin editor (when open), legend, and pin list
        ui.allocate_ui_with_layout(
            egui::vec2(sidebar_width, total_height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(sidebar_width);
                if let Some(ref editor) = ctx.state.automap_pin_editor {
                    ui.strong(if editor.id.is_some() {
                        "Edit Pin"
                    } else {
                        "New Pin"
                    });
                    let mut label = editor.label.clone();
                    let mut note = editor.note.clone();
                    let mut icon = editor.icon;
                    let mut changed = false;
                    ui.label("Label:");
                    changed |= ui.text_edit_singleline(&mut label).changed();
                    ui.label("Icon:");
                    egui::ComboBox::from_id_salt("automap_pin_icon")
                        .selected_text(icon.label())
                        .show_ui(ui, |ui| {
                            for candidate in MapPinIcon::ALL {
                                if ui
                                    .selectable_label(icon == candidate, candidate.label())
                                    .clicked()
                                {
                                    icon = candidate;
                                    changed = true;
                                }
                            }
                        });
                    ui.label("Note:");
                    changed |= ui
                        .add(egui::TextEdit::multiline(&mut note).desired_rows(3))
                        .changed();
                    if changed {
                        ctx.act(ScreenAction::AutomapUpdatePinDraft {
                            label: label.clone(),
                            note: note.clone(),
                            icon,
                        });
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked()
                            && let Some(ref area_id) = selected_area
                        {
                            if let Some(id) = editor.id {
                                ctx.act(ScreenAction::EditAutomapPin {
                                    id,
                                    label,
                                    note,
                                    icon,
                                });
                            } else {
                                ctx.act(ScreenAction::AddAutomapPin {
                                    area_id: area_id.clone(),
                                    floor_level: floor,
                                    position: editor.position,
                                    label,
                                    note,
                                    icon,
                                });
                            }
                        }
                        if let Some(id) = editor.id
                            && ui.button("Delete").clicked()
                        {
                            ctx.act(ScreenAction::RemoveAutomapPin(id));
                        }
                        if ui.button("Cancel").clicked() {
                            ctx.act(ScreenAction::AutomapClosePinEditor);
                        }
                    });
                    ui.separator();
                }

                ui.strong("Pins");
                egui::ScrollArea::vertical()
                    .id_salt("automap_pin_list")
                    .max_height((total_height * 0.45).max(100.0))
                    .show(ui, |ui| {
                        if area_pins.is_empty() {
                            ui.label("Right-click map to add a pin.");
                            return;
                        }
                        for pin in &area_pins {
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(
                                        false,
                                        format!("[{}] {}", pin.icon.label(), pin.label),
                                    )
                                    .clicked()
                                {
                                    ctx.act(ScreenAction::AutomapSelectFloor(pin.floor_level));
                                    ctx.act(ScreenAction::AutomapPan(pin.position));
                                }
                                if ui.small_button("Edit").clicked() {
                                    ctx.act(ScreenAction::AutomapOpenPinEditor {
                                        id: Some(pin.id),
                                        position: pin.position,
                                        label: pin.label.clone(),
                                        note: pin.note.clone(),
                                        icon: pin.icon,
                                    });
                                }
                                if ui.small_button("Del").clicked() {
                                    ctx.act(ScreenAction::RemoveAutomapPin(pin.id));
                                }
                            });
                        }
                    });

                ui.separator();
                ui.strong("Legend");
                ui.label("Yellow: Party Lead");
                ui.label("Blue: Companion / Quest");
                ui.label("Green: NPC");
                ui.label("Brown: Door | Orange: Loot");
            },
        );
    });

    notice_line(ui, ctx);
}
