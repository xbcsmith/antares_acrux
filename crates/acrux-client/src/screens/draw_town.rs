// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Merchant, inn, temple, and training screens.

use super::draw_common::{DrawCtx, gated_button, gold_line, member_bar, notice_line};
use super::layout::columns;
use super::routing::{NpcRole, npc_roles};
use super::state::{MerchantTab, ScreenAction};
use super::view_town::{member_choices, merchant_view, service_rows, training_rows, tutor_rows};
use acrux_domain::npc::NpcDefinition;
use acrux_domain::party::MAX_PARTY_SIZE;
use acrux_domain::types::ContentId;
use bevy_egui::egui;

/// Tabs for the services one NPC offers.
fn role_tabs(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, npc: &NpcDefinition, current: NpcRole) {
    let roles = npc_roles(&npc.features);
    if roles.len() < 2 {
        return;
    }
    ui.horizontal(|ui| {
        for role in roles {
            if ui.selectable_label(role == current, role.title()).clicked() && role != current {
                ctx.act(ScreenAction::SwitchRole {
                    npc_id: npc.id.clone(),
                    role,
                });
            }
        }
    });
    ui.separator();
}

/// Draws the screen an NPC's `role` calls for.
pub fn draw_npc(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, npc_id: &ContentId, role: NpcRole) {
    let Some(npc) = ctx.rules.npcs.get(npc_id) else {
        ui.label("This person has nothing to offer.");
        return;
    };
    role_tabs(ui, ctx, npc, role);
    match role {
        NpcRole::Merchant => draw_merchant(ui, ctx, npc),
        NpcRole::Inn => {
            draw_services(ui, ctx, npc, role);
            draw_lodging(ui, ctx, npc);
        }
        NpcRole::Temple => draw_services(ui, ctx, npc, role),
        NpcRole::Training => draw_training(ui, ctx, npc),
    }
    notice_line(ui, ctx);
}

fn draw_merchant(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, npc: &NpcDefinition) {
    member_bar(ui, ctx);
    gold_line(ui, ctx.party);
    let Some(buyer) = ctx.party.member(ctx.member()) else {
        return;
    };
    let view = merchant_view(npc, ctx.merchant, buyer, ctx.party.gold, ctx.rules);
    ui.horizontal(|ui| {
        for (tab, label) in [(MerchantTab::Buy, "Buy"), (MerchantTab::Sell, "Sell")] {
            if ui
                .selectable_label(ctx.state.merchant_tab == tab, label)
                .clicked()
            {
                ctx.act(ScreenAction::MerchantTab(tab));
            }
        }
    });
    ui.separator();
    let mut buy_column = |ui: &mut egui::Ui| {
        if view.buy.is_empty() {
            ui.weak("Nothing for sale.");
        }
        for row in &view.buy {
            ui.horizontal(|ui| {
                ui.label(format!("{} ({}) x{}", row.name, row.kind, row.quantity));
                ui.label(format!("{} gp", row.price));
                if let Some(note) = &row.buyer_note {
                    ui.weak(format!("{} cannot use: {note}", buyer.name));
                }
                let gate = if ctx.party.gold < u64::from(row.price) {
                    Err("Not enough gold")
                } else if !row.can_buy {
                    Err("Backpack is full")
                } else {
                    Ok(())
                };
                if gated_button(ui, "Buy", gate) {
                    ctx.act(ScreenAction::Buy {
                        npc_id: npc.id.clone(),
                        item_id: row.item_id.clone(),
                    });
                }
            });
        }
    };
    let mut sell_column = |ui: &mut egui::Ui| {
        if view.sell.is_empty() {
            ui.weak("Nothing to sell.");
        }
        for row in &view.sell {
            ui.horizontal(|ui| {
                ui.label(&row.name);
                ui.label(format!("{} gp", row.price));
                if ui.button("Sell").clicked() {
                    ctx.act(ScreenAction::Sell {
                        npc_id: npc.id.clone(),
                        index: row.index,
                    });
                }
            });
        }
    };
    match ctx.state.merchant_tab {
        MerchantTab::Buy => columns(ui, "merchant_buy", &[1.0], &mut [&mut buy_column]),
        MerchantTab::Sell => columns(ui, "merchant_sell", &[1.0], &mut [&mut sell_column]),
    }
}

fn draw_services(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, npc: &NpcDefinition, role: NpcRole) {
    gold_line(ui, ctx.party);
    ui.label(match role {
        NpcRole::Inn => "Choose a service for the party.",
        _ => "Choose a service, then who receives it.",
    });
    member_bar(ui, ctx);
    let target = ctx.target();
    ui.horizontal(|ui| {
        ui.label("For:");
        for choice in member_choices(ctx.party) {
            let label = if choice.alive {
                choice.name.clone()
            } else {
                format!("{} (down)", choice.name)
            };
            if ui.selectable_label(choice.uid == target, label).clicked() {
                ctx.act(ScreenAction::SelectTarget(choice.uid));
            }
        }
    });
    ui.separator();
    let alive = ctx.party.member(target).map(|m| m.hp > 0);
    for row in service_rows(npc, ctx.party.gold, alive) {
        ui.horizontal(|ui| {
            ui.label(&row.description);
            ui.label(format!("{} gp", row.cost));
            let gate = if !row.affordable {
                Err("Not enough gold")
            } else if !row.applicable {
                Err("That would have no effect")
            } else if row.party_wide && ctx.hostile_nearby {
                Err("Enemies are nearby")
            } else {
                Ok(())
            };
            if gated_button(ui, "Buy", gate) {
                ctx.act(ScreenAction::Service {
                    npc_id: npc.id.clone(),
                    service_id: row.service_id.clone(),
                    target,
                });
            }
        });
    }
}

/// Who waits at this inn, and who may stay behind.
fn draw_lodging(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, npc: &NpcDefinition) {
    ui.separator();
    ui.strong("Companions");
    for lodger in ctx.lodgers.iter().filter(|l| l.innkeeper_id == npc.id) {
        ui.horizontal(|ui| {
            ui.label(format!("{} waits here", lodger.member.name));
            let full = ctx.party.members().len() >= MAX_PARTY_SIZE;
            let gate = if full {
                Err("The party is full")
            } else {
                Ok(())
            };
            if gated_button(ui, "Join", gate) {
                ctx.act(ScreenAction::JoinFromInn {
                    npc_id: npc.id.clone(),
                    character_id: lodger.member.id.clone(),
                });
            }
        });
    }
    for member in ctx.party.members() {
        ui.horizontal(|ui| {
            ui.label(&member.name);
            let alone = ctx.party.members().len() <= 1;
            let gate = if alone {
                Err("Someone must travel")
            } else {
                Ok(())
            };
            if gated_button(ui, "Leave here", gate) {
                ctx.act(ScreenAction::LeaveAtInn {
                    npc_id: npc.id.clone(),
                    member: member.uid,
                });
            }
        });
    }
}

fn draw_training(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, npc: &NpcDefinition) {
    gold_line(ui, ctx.party);
    ui.strong("Training");
    for row in training_rows(npc, ctx.party, ctx.rules) {
        ui.horizontal(|ui| {
            ui.label(format!(
                "{}: level {} (XP {} / {})",
                row.name, row.level, row.experience, row.next_level_xp
            ));
            ui.label(format!("{} gp", row.cost));
            let gate = row.note.map_or(Ok(()), Err);
            if gated_button(ui, "Train", gate) {
                ctx.act(ScreenAction::Train {
                    npc_id: npc.id.clone(),
                    member: row.member,
                });
            }
        });
    }
    ui.separator();
    ui.strong("Spell tutoring");
    member_bar(ui, ctx);
    let Some(member) = ctx.party.member(ctx.member()) else {
        return;
    };
    for row in tutor_rows(npc, member, ctx.party.gold, ctx.rules) {
        ui.horizontal(|ui| {
            ui.label(format!("{} (level {})", row.name, row.level));
            ui.label(format!("{} gp", row.fee));
            let gate = if row.known {
                Err("Already known")
            } else if !row.affordable {
                Err("Not enough gold")
            } else {
                Ok(())
            };
            if gated_button(ui, "Learn", gate) {
                ctx.act(ScreenAction::LearnSpell {
                    npc_id: npc.id.clone(),
                    spell_id: row.spell_id.clone(),
                });
            }
        });
    }
}
