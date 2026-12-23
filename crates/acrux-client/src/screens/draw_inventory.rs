// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The inventory, equipment, and character sheet screen.

use super::draw_common::{
    DrawCtx, as_gate, gated_button, gold_line, member_bar, notice_line, pool_bar,
};
use super::layout::columns;
use super::portrait_studio::{
    DEFAULT_PORTRAIT_YAW_RAD, PORTRAIT_STUDIO_HEIGHT, PORTRAIT_STUDIO_WIDTH,
};
use super::state::{CharacterSheetTab, ScreenAction};
use super::view_items::inventory_view;
use bevy_egui::egui;

/// Draws the inventory screen for the acting member.
pub fn draw_inventory(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    member_bar(ui, ctx);
    gold_line(ui, ctx.party);
    if ctx.in_combat {
        ui.label("In combat: using an item costs the current turn's action.");
    }
    let member_uid = ctx.member();
    let Some(character) = ctx.party.member(member_uid) else {
        return;
    };
    let Some(view) = inventory_view(character, ctx.rules) else {
        ui.label("This character has no sheet.");
        return;
    };
    let mut portrait_column = |ui: &mut egui::Ui| {
        let aspect = PORTRAIT_STUDIO_WIDTH as f32 / PORTRAIT_STUDIO_HEIGHT as f32;
        let width = ui.available_width().max(120.0);
        let size = egui::vec2(width, (width / aspect).max(160.0));
        if let Some(tex_id) = ctx.portrait_texture {
            let response = ui.add(
                egui::Image::new(egui::load::SizedTexture::new(tex_id, size))
                    .sense(egui::Sense::drag()),
            );
            if response.dragged() {
                let delta = response.drag_delta().x;
                if delta.abs() > f32::EPSILON {
                    ctx.act(ScreenAction::RotatePortrait(delta * 0.01));
                }
            }
        } else {
            let [r, g, b] = character.portrait_color;
            let color = egui::Color32::from_rgb(
                (r.clamp(0.0, 1.0) * 255.0) as u8,
                (g.clamp(0.0, 1.0) * 255.0) as u8,
                (b.clamp(0.0, 1.0) * 255.0) as u8,
            );
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.painter().rect_filled(rect, 4.0, color);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                &character.name,
                egui::FontId::proportional(14.0),
                egui::Color32::WHITE,
            );
        }
        ui.horizontal(|ui| {
            ui.weak("Drag to rotate");
            if ui.button("Reset View").clicked() {
                ctx.act(ScreenAction::RotatePortrait(
                    DEFAULT_PORTRAIT_YAW_RAD - ctx.state.portrait_yaw_rad,
                ));
            }
        });
    };
    let mut sheet_column = |ui: &mut egui::Ui| {
        ui.horizontal(|ui| {
            if ui
                .selectable_label(
                    ctx.state.character_sheet_tab == CharacterSheetTab::Stats,
                    "Stats & Gear",
                )
                .clicked()
            {
                ctx.act(ScreenAction::CharacterSheetTab(CharacterSheetTab::Stats));
            }
            if ui
                .selectable_label(
                    ctx.state.character_sheet_tab == CharacterSheetTab::Bio,
                    "Bio",
                )
                .clicked()
            {
                ctx.act(ScreenAction::CharacterSheetTab(CharacterSheetTab::Bio));
            }
        });
        ui.separator();
        if let Some(summary) = &view.summary {
            ui.heading(&summary.name);
            ui.label(format!(
                "{} {} - Level {} ({:?})",
                summary.sex.label(),
                summary.title,
                summary.level,
                summary.alignment
            ));
            if !summary.description.is_empty() {
                ui.label(egui::RichText::new(&summary.description).italics());
            }
            match ctx.state.character_sheet_tab {
                CharacterSheetTab::Stats => {
                    pool_bar(ui, "HP", summary.hp, egui::Color32::from_rgb(150, 40, 40));
                    pool_bar(ui, "SP", summary.sp, egui::Color32::from_rgb(40, 80, 160));
                    ui.label(format!(
                        "XP {} / {}",
                        summary.experience, summary.next_level_xp
                    ));
                    egui::Grid::new("stat_grid").show(ui, |ui| {
                        for (name, current, base) in &summary.stats {
                            ui.label(*name);
                            if current == base {
                                ui.label(base.to_string());
                            } else {
                                ui.label(format!("{current} ({base})"));
                            }
                            ui.end_row();
                        }
                    });
                    ui.label(format!("Armor bonus: {:+}", summary.armor_bonus));
                    ui.separator();
                    ui.strong("Equipment");
                    for slot in &view.slots {
                        ui.horizontal(|ui| {
                            ui.label(format!("{}:", slot.label));
                            match &slot.item {
                                Some((_, name)) => {
                                    ui.label(name);
                                    let gate = if ctx.in_combat {
                                        Err("Not during combat")
                                    } else {
                                        Ok(())
                                    };
                                    if gated_button(ui, "Remove", gate) {
                                        ctx.act(ScreenAction::Unequip(slot.slot));
                                    }
                                }
                                None => {
                                    ui.weak("empty");
                                }
                            }
                        });
                    }
                }
                CharacterSheetTab::Bio => {
                    ui.separator();
                    if let Some(lore) = &summary.lore {
                        let profile_rows = [
                            ("Title", lore.profile.title.as_str()),
                            ("Archetype", lore.profile.archetype.as_str()),
                            ("Motivation", lore.profile.core_motivation.as_str()),
                            ("Combat Style", lore.profile.combat_style.as_str()),
                        ];
                        let has_profile = profile_rows.iter().any(|(_, val)| !val.is_empty());
                        if has_profile {
                            egui::Grid::new("lore_profile_grid")
                                .num_columns(2)
                                .show(ui, |ui| {
                                    for (label, value) in profile_rows {
                                        if !value.is_empty() {
                                            ui.strong(label);
                                            ui.label(value);
                                            ui.end_row();
                                        }
                                    }
                                });
                            ui.add_space(6.0);
                        }
                        if !lore.backstory.trim().is_empty() {
                            ui.label(&lore.backstory);
                        } else if !has_profile {
                            ui.weak("No biography recorded.");
                        }
                    } else {
                        ui.weak("No biography recorded.");
                    }
                }
            }
        }
    };
    let mut backpack_column = |ui: &mut egui::Ui| {
        ui.strong(format!(
            "Backpack ({} / {})",
            view.rows.len(),
            acrux_domain::inventory::Inventory::MAX_ITEMS
        ));
        for row in &view.rows {
            ui.horizontal(|ui| {
                ui.label(format!("{} ({})", row.name, row.kind));
                if row.charges > 0 {
                    ui.weak(format!("{} charges", row.charges));
                }
                let equip_gate = match (&row.equip, ctx.in_combat) {
                    (_, true) => Err("Not during combat".to_string()),
                    (Err(reason), _) => Err(format!("Cannot equip: {reason}")),
                    (Ok(_), false) => Ok(()),
                };
                if row.equip.is_ok() || !row.usable {
                    let gate = as_gate(&equip_gate);
                    if gated_button(ui, "Equip", gate) {
                        ctx.act(ScreenAction::Equip { index: row.index });
                    }
                }
                if row.usable {
                    ui.menu_button("Use on", |ui| {
                        for member in ctx.party.members() {
                            if ui.button(&member.name).clicked() {
                                ctx.act(ScreenAction::UseItem {
                                    index: row.index,
                                    target: member.uid,
                                });
                                ui.close();
                            }
                        }
                    });
                }
                if !ctx.in_combat && ctx.party.members().len() > 1 {
                    ui.menu_button("Give", |ui| {
                        for other in ctx.party.members().iter().filter(|m| m.uid != member_uid) {
                            if ui.button(&other.name).clicked() {
                                ctx.act(ScreenAction::Transfer {
                                    index: row.index,
                                    to: other.uid,
                                });
                                ui.close();
                            }
                        }
                    });
                }
                let drop_gate = if ctx.in_combat {
                    Err("Not during combat")
                } else if !row.discardable {
                    Err("Key items cannot be dropped")
                } else {
                    Ok(())
                };
                if gated_button(ui, "Drop", drop_gate) {
                    ctx.act(ScreenAction::Drop { index: row.index });
                }
            });
        }
        if view.rows.is_empty() {
            ui.weak("Nothing here.");
        }
    };
    columns(
        ui,
        "inventory",
        &[1.0, 1.35, 1.45],
        &mut [
            &mut portrait_column,
            &mut sheet_column,
            &mut backpack_column,
        ],
    );
    notice_line(ui, ctx);
}
