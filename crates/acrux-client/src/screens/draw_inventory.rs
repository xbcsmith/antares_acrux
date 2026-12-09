// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The inventory, equipment, and character sheet screen.

use super::draw_common::{
    DrawCtx, as_gate, gated_button, gold_line, member_bar, notice_line, pool_bar,
};
use super::layout::columns;
use super::state::ScreenAction;
use super::view_items::inventory_view;
use bevy_egui::egui;

/// Draws the inventory screen for the acting member.
pub fn draw_inventory(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    member_bar(ui, ctx);
    gold_line(ui, ctx.party.gold);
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
    let mut sheet_column = |ui: &mut egui::Ui| {
        if let Some(summary) = &view.summary {
            ui.heading(&summary.name);
            ui.label(format!("{}, level {}", summary.title, summary.level));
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
        }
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
        &[1.0, 1.7],
        &mut [&mut sheet_column, &mut backpack_column],
    );
    notice_line(ui, ctx);
}
