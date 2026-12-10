// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Container, spellbook, rest, and pause/save/load screens.

use super::draw_common::{
    DrawCtx, as_gate, gated_button, gold_line, member_bar, notice_line, pool_bar,
};
use super::layout::columns;
use super::state::ScreenAction;
use super::view_saves::{next_slot_name, slot_rows, validate_slot_name};
use super::view_town::{container_view, rest_view, spell_rows};
use acrux_domain::magic::SpellTarget;
use acrux_domain::types::EntityUid;
use bevy_egui::egui;

/// Draws an open container next to the acting member's backpack.
pub fn draw_container(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, container: EntityUid) {
    member_bar(ui, ctx);
    let (Some(contents), Some(member)) = (ctx.container, ctx.party.member(ctx.member())) else {
        ui.label("It is empty.");
        return;
    };
    let view = container_view(contents, member, ctx.rules);
    let mut inside = |ui: &mut egui::Ui| {
        ui.strong("Container");
        if view.contents.is_empty() {
            ui.weak("Empty.");
        }
        for row in &view.contents {
            ui.horizontal(|ui| {
                ui.label(format!("{} ({})", row.name, row.kind));
                let gate = if view.backpack_full {
                    Err("Backpack is full")
                } else {
                    Ok(())
                };
                if gated_button(ui, "Take", gate) {
                    ctx.act(ScreenAction::TakeFromContainer {
                        container,
                        index: row.index,
                    });
                }
            });
        }
    };
    let mut carried = |ui: &mut egui::Ui| {
        ui.strong(format!("{}'s backpack", member.name));
        for row in &view.backpack {
            ui.horizontal(|ui| {
                ui.label(format!("{} ({})", row.name, row.kind));
                if ui.button("Put in").clicked() {
                    ctx.act(ScreenAction::PutInContainer {
                        container,
                        index: row.index,
                    });
                }
            });
        }
    };
    columns(
        ui,
        "container",
        &[1.0, 1.0],
        &mut [&mut inside, &mut carried],
    );
    notice_line(ui, ctx);
}

/// Draws the acting member's spellbook.
pub fn draw_spellbook(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    member_bar(ui, ctx);
    let Some(member) = ctx.party.member(ctx.member()) else {
        return;
    };
    if let Some(sheet) = &member.sheet {
        pool_bar(
            ui,
            "SP",
            (u32::from(sheet.sp.current), u32::from(sheet.sp.base)),
            egui::Color32::from_rgb(40, 80, 160),
        );
    }
    let rows = spell_rows(member, ctx.rules, ctx.in_combat);
    if rows.is_empty() {
        ui.weak("No spells known.");
    }
    for row in rows {
        ui.horizontal(|ui| {
            ui.label(format!(
                "{} (level {} {}, {} SP)",
                row.name, row.level, row.school, row.sp_cost
            ))
            .on_hover_text(&row.description);
            let gate = row.usable;
            if ctx.in_combat {
                if gated_button(ui, "Select", gate) {
                    ctx.act(ScreenAction::SelectSpell(row.spell_id.clone()));
                }
            } else if matches!(row.target, SpellTarget::Enemy | SpellTarget::Point) {
                ui.weak("Combat target");
            } else {
                ui.menu_button("Cast on", |ui| {
                    for ally in ctx.party.members() {
                        let label = ally.name.as_str();
                        if ui
                            .add_enabled(gate.is_ok(), egui::Button::new(label))
                            .clicked()
                        {
                            ctx.act(ScreenAction::Cast {
                                spell_id: row.spell_id.clone(),
                                target: ally.uid,
                            });
                            ui.close();
                        }
                    }
                });
            }
            if let Err(reason) = gate {
                ui.weak(reason);
            }
        });
    }
    notice_line(ui, ctx);
}

/// Draws the camp screen.
pub fn draw_rest(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    let view = rest_view(ctx.party, ctx.rules, ctx.hostile_nearby);
    ui.label(format!(
        "Food carried: {} (camping eats {})",
        view.food, view.food_needed
    ));
    for member in &view.members {
        ui.horizontal(|ui| {
            ui.label(&member.name);
            pool_bar(ui, "HP", member.hp, egui::Color32::from_rgb(150, 40, 40));
            if member.sp.1 > 0 {
                pool_bar(ui, "SP", member.sp, egui::Color32::from_rgb(40, 80, 160));
            }
        });
    }
    ui.separator();
    if let Some(note) = view.note {
        ui.colored_label(egui::Color32::from_rgb(230, 190, 90), note);
    }
    ui.horizontal(|ui| {
        for (duration, label) in &view.options {
            let gate = if view.available {
                Ok(())
            } else {
                Err("Cannot rest now")
            };
            if gated_button(ui, &format!("Rest {label}"), gate) {
                ctx.act(ScreenAction::Rest(*duration));
            }
        }
    });
    notice_line(ui, ctx);
}

/// Draws the pause menu with the save slot list. `slot_name` is the text box.
pub fn draw_pause(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, slot_name: &mut String) {
    gold_line(ui, ctx.party.gold);
    let rows = slot_rows(ctx.state.slots.clone());
    ui.heading("Save game");
    if ctx.in_combat {
        ui.colored_label(
            egui::Color32::from_rgb(230, 190, 90),
            "Saving and loading are unavailable during combat.",
        );
    }
    ui.horizontal(|ui| {
        if slot_name.is_empty() {
            *slot_name = next_slot_name(rows.iter().map(|r| r.slot.as_str()));
        }
        ui.text_edit_singleline(slot_name);
        let gate = if ctx.in_combat {
            Err("Not during combat".to_string())
        } else {
            validate_slot_name(slot_name)
        };
        if gated_button(ui, "Save", as_gate(&gate)) {
            ctx.act(ScreenAction::Save(slot_name.clone()));
        }
    });
    ui.separator();
    ui.heading("Saved games");
    if rows.is_empty() {
        ui.weak("No saved games yet.");
    }
    for row in rows {
        ui.horizontal(|ui| {
            ui.label(format!(
                "{} | {} | {} | day {} | {} members",
                row.slot, row.saved_at, row.area, row.day, row.party_size
            ));
            let load_gate = if ctx.in_combat {
                Err("Not during combat")
            } else if !row.loadable {
                Err("Saved by an incompatible version")
            } else {
                Ok(())
            };
            if gated_button(ui, "Load", load_gate) {
                ctx.act(ScreenAction::Load(row.slot.clone()));
            }
            if ctx.state.confirm_delete.as_deref() == Some(row.slot.as_str()) {
                if ui.button("Really delete?").clicked() {
                    ctx.act(ScreenAction::DeleteSlot(row.slot.clone()));
                }
            } else if ui.button("Delete").clicked() {
                ctx.act(ScreenAction::ConfirmDelete(row.slot.clone()));
            }
        });
    }
    ui.separator();
    ui.horizontal(|ui| {
        let gate = if ctx.in_combat {
            Err("Not during combat")
        } else {
            Ok(())
        };
        if gated_button(ui, "Create character", gate) {
            ctx.act(ScreenAction::Open(super::routing::Screen::Creation));
        }
        if gated_button(ui, "Level up", gate) {
            ctx.act(ScreenAction::Open(super::routing::Screen::LevelUp));
        }
        if ctx.rules.stronghold.is_some() && gated_button(ui, "Stronghold", gate) {
            ctx.act(ScreenAction::Open(super::routing::Screen::Stronghold));
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Refresh").clicked() {
            ctx.act(ScreenAction::RefreshSlots);
        }
        if ui.button("Resume").clicked() {
            ctx.act(ScreenAction::Close(super::routing::Screen::Pause));
        }
    });
    notice_line(ui, ctx);
}
