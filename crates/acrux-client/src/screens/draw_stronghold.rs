// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The multi-column stronghold management screen.

use super::draw_common::{DrawCtx, as_gate, gated_button, notice_line};
use super::layout::columns;
use super::state::ScreenAction;
use super::view_stronghold::{AgentChoice, DEFAULT_TREASURY_AMOUNT, StrongholdTab, StrongholdView};
use acrux_protocol::stronghold::StrongholdCommand;
use bevy_egui::egui;

const WARNING: egui::Color32 = egui::Color32::from_rgb(230, 190, 90);

fn send(ctx: &DrawCtx<'_>, command: StrongholdCommand) {
    ctx.act(ScreenAction::Stronghold(command));
}

/// A menu of agents; choosing one yields its index.
fn agent_menu(
    ui: &mut egui::Ui,
    label: &str,
    gate: Result<(), &str>,
    candidates: &[AgentChoice],
) -> Option<usize> {
    let mut chosen = None;
    let response = ui.add_enabled_ui(gate.is_ok(), |ui| {
        ui.menu_button(label, |ui| {
            if candidates.is_empty() {
                ui.weak("Nobody is quartered here.");
            }
            for (index, choice) in candidates.iter().enumerate() {
                if ui
                    .button(format!("{} ({})", choice.name, choice.rating))
                    .clicked()
                {
                    chosen = Some(index);
                    ui.close();
                }
            }
        });
    });
    if let Err(reason) = gate {
        response.response.on_disabled_hover_text(reason);
    }
    chosen
}

/// Draws the stronghold screen: a title row with key hints, tabs, and columns.
pub fn draw_stronghold(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    let Some(view) = ctx.stronghold else {
        ui.label("This campaign has no stronghold.");
        return;
    };
    let tab = ctx.state.stronghold_tab;
    ui.horizontal(|ui| {
        ui.heading(&view.name);
        ui.label(format!(
            "Day {} | Treasury {} gp | Party {} gp",
            view.day, view.treasury, view.party_gold
        ));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.weak(format!("{} or Esc: close", ctx.stronghold_key));
        });
    });
    ui.horizontal_wrapped(|ui| {
        for choice in StrongholdTab::ALL {
            if ui.selectable_label(choice == tab, choice.title()).clicked() {
                ctx.act(ScreenAction::StrongholdTab(choice));
            }
        }
    });
    notice_line(ui, ctx);
    ui.separator();
    match tab {
        StrongholdTab::Overview => columns(
            ui,
            "keep_overview",
            &[1.0, 1.0],
            &mut [&mut |ui| estate(ui, view), &mut |ui| {
                siege(ui, view);
                works(ui, view);
                stash(ui, ctx, view);
            }],
        ),
        StrongholdTab::Construction => columns(
            ui,
            "keep_construction",
            &[3.0, 2.0],
            &mut [&mut |ui| buildings(ui, ctx, view), &mut |ui| {
                research(ui, ctx, view);
            }],
        ),
        StrongholdTab::Roster => columns(
            ui,
            "keep_roster",
            &[1.0, 1.0, 1.0],
            &mut [
                &mut |ui| posts(ui, ctx, view),
                &mut |ui| specialists(ui, ctx, view),
                &mut |ui| roster(ui, ctx, view),
            ],
        ),
        StrongholdTab::Missions => columns(
            ui,
            "keep_missions",
            &[3.0, 2.0],
            &mut [&mut |ui| missions(ui, ctx, view), &mut |ui| {
                siege(ui, view);
                stash(ui, ctx, view);
            }],
        ),
        StrongholdTab::Treasury => columns(
            ui,
            "keep_treasury",
            &[1.0, 2.0],
            &mut [&mut |ui| treasury(ui, ctx, view), &mut |ui| {
                ledger(ui, view)
            }],
        ),
    }
}

fn balance(ui: &mut egui::Ui, view: &StrongholdView) {
    ui.label(format!("Treasury: {} gold", view.treasury));
    ui.label(format!(
        "Daily income {} gp, upkeep {} gp",
        view.income, view.upkeep
    ));
    if view.in_arrears {
        ui.colored_label(WARNING, "Upkeep is in arrears; specialists give nothing.");
    }
}

fn estate(ui: &mut egui::Ui, view: &StrongholdView) {
    ui.strong("Estate");
    balance(ui, view);
    ui.label(if view.at_keep {
        "The party is at the keep."
    } else {
        "The party is away."
    });
    ui.separator();
    ui.strong("Statistics");
    for (name, value) in [
        ("Security", view.stats.security),
        ("Prestige", view.stats.prestige),
        ("Economy", view.stats.economy),
        ("Research", view.stats.research),
    ] {
        ui.label(format!("{name}: {value}"));
    }
    ui.separator();
    ui.strong("Resources");
    if view.resources.is_empty() {
        ui.weak("None stored.");
    }
    for (name, amount) in &view.resources {
        ui.label(format!("{name}: {amount}"));
    }
}

fn siege(ui: &mut egui::Ui, view: &StrongholdView) {
    ui.strong("Siege watch");
    match &view.siege {
        None => {
            ui.weak("No enemy is approaching.");
        }
        Some(s) if s.engaged => {
            ui.colored_label(WARNING, format!("{} is attacking now!", s.name));
        }
        Some(s) => {
            ui.colored_label(
                WARNING,
                format!("{} approaches (day {}).", s.name, s.deadline_day),
            );
            ui.label(if view.at_keep {
                "The party will meet the attack."
            } else {
                "Return before then, or the garrison fights alone."
            });
        }
    }
    ui.separator();
}

fn works(ui: &mut egui::Ui, view: &StrongholdView) {
    ui.strong("Work under way");
    let mut any = false;
    for row in &view.buildings {
        if let Some(progress) = row.progress {
            any = true;
            ui.label(format!("{}: {} days left", row.name, progress.days_left));
        }
    }
    for order in &view.queue {
        any = true;
        ui.label(format!("{}: {} days left", order.name, order.days_left));
    }
    for mission in &view.missions {
        if let Some((agent, days)) = &mission.active {
            any = true;
            ui.label(format!("{}: {agent}, {days} days left", mission.name));
        }
    }
    if !any {
        ui.weak("Nothing in hand.");
    }
    ui.separator();
}

fn stash(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, view: &StrongholdView) {
    ui.strong("Stash");
    for (name, count) in &view.stash {
        ui.label(format!("{name} x{count}"));
    }
    if gated_button(ui, "Collect stash", as_gate(&view.collect)) {
        send(ctx, StrongholdCommand::CollectStash);
    }
}

fn buildings(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, view: &StrongholdView) {
    ui.strong("Buildings");
    for row in &view.buildings {
        ui.push_id(row.slot_id.as_str(), |ui| {
            ui.group(|ui| {
                ui.label(format!(
                    "{}: {} (tier {} of {})",
                    row.name, row.standing, row.tier, row.max_tier
                ));
                if let Some(progress) = row.progress {
                    ui.add(
                        egui::ProgressBar::new(progress.fraction)
                            .desired_width(220.0)
                            .text(format!("{} days left", progress.days_left)),
                    );
                    return;
                }
                let Some(next) = &row.next else {
                    ui.weak("Fully upgraded.");
                    return;
                };
                ui.label(format!(
                    "Next: {} | {} | {} days",
                    next.name, next.cost, next.days
                ));
                for (text, met) in &next.prerequisites {
                    if *met {
                        ui.weak(format!("{text} (met)"));
                    } else {
                        ui.colored_label(WARNING, format!("{text} (not met)"));
                    }
                }
                if gated_button(ui, "Start construction", as_gate(&row.upgrade)) {
                    send(
                        ctx,
                        StrongholdCommand::StartUpgrade {
                            slot_id: row.slot_id.clone(),
                        },
                    );
                }
                if let Err(reason) = &row.upgrade {
                    ui.weak(reason);
                }
            });
        });
    }
}

fn research(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, view: &StrongholdView) {
    ui.strong("Crafting & research");
    for row in &view.recipes {
        ui.push_id(row.id.as_str(), |ui| {
            ui.label(&row.name);
            ui.weak(&row.terms);
            if gated_button(ui, "Queue", as_gate(&row.gate)) {
                send(
                    ctx,
                    StrongholdCommand::QueueResearch {
                        recipe_id: row.id.clone(),
                    },
                );
            }
        });
    }
    ui.separator();
    ui.strong("Queue");
    if view.queue.is_empty() {
        ui.weak("Empty.");
    }
    for order in &view.queue {
        ui.label(format!("{}: {} days left", order.name, order.days_left));
    }
}

fn posts(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, view: &StrongholdView) {
    ui.strong("Advisors");
    for row in &view.roles {
        ui.push_id(row.role, |ui| {
            ui.label(format!(
                "{:?}: {}",
                row.role,
                row.holder.as_deref().unwrap_or("vacant")
            ));
            ui.horizontal(|ui| {
                if let Some(index) = agent_menu(ui, "Assign", Ok(()), &row.candidates) {
                    send(
                        ctx,
                        StrongholdCommand::AssignRole {
                            role: row.role,
                            agent: Some(row.candidates[index].agent.clone()),
                        },
                    );
                }
                let gate = row.holder.as_ref().map(|_| ()).ok_or("Already vacant");
                if gated_button(ui, "Vacate", gate) {
                    send(
                        ctx,
                        StrongholdCommand::AssignRole {
                            role: row.role,
                            agent: None,
                        },
                    );
                }
            });
        });
    }
}

fn specialists(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, view: &StrongholdView) {
    ui.strong("Specialists");
    for row in &view.specialists {
        ui.push_id(row.id.as_str(), |ui| {
            ui.label(format!("{} ({:?} {})", row.name, row.role, row.rating));
            ui.weak(format!(
                "{} gp to hire, {} gp a day",
                row.hire_cost, row.upkeep
            ));
            let label = if row.hired { "Dismiss" } else { "Hire" };
            if gated_button(ui, label, as_gate(&row.gate)) {
                let specialist_id = row.id.clone();
                send(
                    ctx,
                    if row.hired {
                        StrongholdCommand::DismissSpecialist { specialist_id }
                    } else {
                        StrongholdCommand::HireSpecialist { specialist_id }
                    },
                );
            }
        });
    }
}

fn roster(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, view: &StrongholdView) {
    ui.strong("Party");
    for row in &view.party {
        ui.push_id(row.uid, |ui| {
            ui.horizontal(|ui| {
                ui.label(&row.name);
                if gated_button(ui, "Bench", as_gate(&row.gate)) {
                    send(ctx, StrongholdCommand::Bench { member: row.uid });
                }
            });
        });
    }
    ui.separator();
    ui.strong("At the keep");
    if view.bench.is_empty() {
        ui.weak("Nobody is waiting here.");
    }
    for row in &view.bench {
        ui.push_id(row.character_id.as_str(), |ui| {
            ui.horizontal(|ui| {
                ui.label(&row.name);
                if row.away {
                    ui.weak("(away)");
                }
                if gated_button(ui, "Recall", as_gate(&row.gate)) {
                    send(
                        ctx,
                        StrongholdCommand::Recall {
                            character_id: row.character_id.clone(),
                        },
                    );
                }
            });
        });
    }
}

fn missions(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, view: &StrongholdView) {
    ui.strong("Missions");
    for row in &view.missions {
        ui.push_id(row.id.as_str(), |ui| {
            ui.group(|ui| {
                ui.label(&row.name);
                if !row.description.is_empty() {
                    ui.weak(&row.description);
                }
                ui.label(&row.terms);
                if let Some((agent, days)) = &row.active {
                    ui.label(format!("{agent} is away, {days} days left."));
                    return;
                }
                if let Some(index) = agent_menu(ui, "Dispatch", as_gate(&row.gate), &row.candidates)
                {
                    send(
                        ctx,
                        StrongholdCommand::DispatchMission {
                            mission_id: row.id.clone(),
                            agent: row.candidates[index].agent.clone(),
                        },
                    );
                }
                if let Err(reason) = &row.gate {
                    ui.weak(reason);
                }
            });
        });
    }
}

fn treasury(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, view: &StrongholdView) {
    ui.strong("Treasury");
    balance(ui, view);
    ui.label(format!("Party carries {} gold", view.party_gold));
    ui.separator();
    let mut amount = ctx.state.treasury_amount.unwrap_or(DEFAULT_TREASURY_AMOUNT);
    ui.horizontal(|ui| {
        ui.label("Amount:");
        if ui
            .add(egui::DragValue::new(&mut amount).range(1..=1_000_000))
            .changed()
        {
            ctx.act(ScreenAction::TreasuryAmount(amount));
        }
    });
    ui.horizontal(|ui| {
        let deposit = (amount <= view.party_gold)
            .then_some(())
            .ok_or("The party does not have that much");
        if gated_button(ui, "Deposit", deposit) {
            send(ctx, StrongholdCommand::Deposit { amount });
        }
        let withdraw = (amount <= view.treasury)
            .then_some(())
            .ok_or("The treasury does not have that much");
        if gated_button(ui, "Withdraw", withdraw) {
            send(ctx, StrongholdCommand::Withdraw { amount });
        }
    });
}

fn ledger(ui: &mut egui::Ui, view: &StrongholdView) {
    ui.strong("Treasury log");
    if view.ledger.is_empty() {
        ui.weak("No entries yet.");
    }
    for row in &view.ledger {
        ui.label(format!(
            "Day {}: {} ({:+} gp)",
            row.day, row.description, row.gold_delta
        ));
    }
}
