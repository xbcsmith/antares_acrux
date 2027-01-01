// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Container, spellbook, rest, and pause/save/load screens.

use super::draw_common::{
    DrawCtx, as_gate, gated_button, gold_line, member_bar, notice_line, pool_bar,
};
use super::layout::columns;
use super::preferences::{MAX_UI_SCALE, MIN_UI_SCALE, PlayerPreferences, WINDOW_SIZES};
use super::state::ScreenAction;
use super::view_saves::{next_slot_name, slot_rows, validate_slot_name};
use super::view_town::{container_view, rest_view, spell_rows};
use acrux_domain::config::{AudioConfig, KeyAction, KeyMap};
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
pub fn draw_pause(
    ui: &mut egui::Ui,
    ctx: &DrawCtx<'_>,
    slot_name: &mut String,
    prefs: &mut PlayerPreferences,
    current_audio: AudioConfig,
) {
    gold_line(ui, ctx.party);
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
        if ui.button("Controls").clicked() {
            ctx.act(ScreenAction::Open(super::routing::Screen::Controls));
        }
        if ctx.rules.stronghold.is_some() && gated_button(ui, "Stronghold", gate) {
            ctx.act(ScreenAction::Open(super::routing::Screen::Stronghold));
        }
    });
    ui.collapsing("Audio", |ui| draw_audio(ui, prefs, current_audio));
    ui.collapsing("Display", |ui| draw_display(ui, prefs));
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button("Refresh").clicked() {
            ctx.act(ScreenAction::RefreshSlots);
        }
        if ui.button("Resume").clicked() {
            ctx.act(ScreenAction::Close(super::routing::Screen::Pause));
        }
        if ui.button("Main menu").clicked() {
            ctx.act(ScreenAction::MainMenu);
        }
        if ctx.state.confirm_quit {
            ui.colored_label(
                egui::Color32::from_rgb(230, 190, 90),
                "Quit without saving?",
            );
            if ui.button("Yes, exit").clicked() {
                ctx.act(ScreenAction::Quit);
            }
            if ui.button("No").clicked() {
                ctx.act(ScreenAction::ConfirmQuit(false));
            }
        } else if ui.button("Exit game").clicked() {
            ctx.act(ScreenAction::ConfirmQuit(true));
        }
    });
    notice_line(ui, ctx);
}

/// Volume sliders, starting from the volumes now in effect. Preferences only
/// record a choice once a slider moves.
fn draw_audio(ui: &mut egui::Ui, prefs: &mut PlayerPreferences, current: AudioConfig) {
    let mut audio = current;
    let rows: [(&str, &mut f32); 5] = [
        ("Master", &mut audio.master_volume),
        ("Music", &mut audio.music_volume),
        ("Ambient", &mut audio.ambient_volume),
        ("Effects", &mut audio.sfx_volume),
        ("Interface", &mut audio.ui_volume),
    ];
    for (label, value) in rows {
        ui.add(egui::Slider::new(value, 0.0..=1.0).text(label));
    }
    if audio != current {
        prefs.audio = Some(audio);
    }
}

/// Fullscreen, window size, and interface scale.
fn draw_display(ui: &mut egui::Ui, prefs: &mut PlayerPreferences) {
    let display = &mut prefs.display;
    ui.checkbox(&mut display.fullscreen, "Fullscreen");
    ui.add_enabled_ui(!display.fullscreen, |ui| {
        egui::ComboBox::from_label("Window size")
            .selected_text(format!("{} x {}", display.width, display.height))
            .show_ui(ui, |ui| {
                for (w, h) in WINDOW_SIZES {
                    let chosen = (display.width, display.height) == (w, h);
                    if ui.selectable_label(chosen, format!("{w} x {h}")).clicked() {
                        (display.width, display.height) = (w, h);
                    }
                }
            });
    });
    ui.add(
        egui::Slider::new(&mut display.ui_scale, MIN_UI_SCALE..=MAX_UI_SCALE)
            .text("Interface scale"),
    );
}

/// Draws the key list. `keys` is the key map in effect; a row waiting for a
/// key shows a prompt in place of its key.
pub fn draw_controls(ui: &mut egui::Ui, ctx: &DrawCtx<'_>, keys: &KeyMap, customized: bool) {
    ui.weak(if customized {
        "Using your own keys. They are saved with the game."
    } else {
        "Using the campaign's keys. Changes are saved with the game."
    });
    ui.weak("Pressing a key another action uses swaps the two. Esc cancels.");
    ui.separator();
    egui::ScrollArea::vertical().show(ui, |ui| {
        let mut group = "";
        for action in KeyAction::ALL {
            if action.group() != group {
                group = action.group();
                ui.strong(group);
            }
            ui.horizontal(|ui| {
                ui.label(action.label());
                let waiting = ctx.state.rebinding == Some(action);
                let text = if waiting {
                    "Press a key...".to_string()
                } else {
                    format!("{:?}", keys.key(action))
                };
                if ui.selectable_label(waiting, text).clicked() {
                    ctx.act(ScreenAction::Rebind((!waiting).then_some(action)));
                }
            });
        }
        ui.separator();
        ui.weak("Fixed: Esc closes screens and pauses; F1 to F5 use maneuvers in combat; F1 to F6 select party members.");
    });
    ui.separator();
    ui.horizontal(|ui| {
        if ui
            .add_enabled(customized, egui::Button::new("Use campaign keys"))
            .clicked()
        {
            ctx.act(ScreenAction::ResetKeys);
        }
        if ui.button("Done").clicked() {
            ctx.act(ScreenAction::Close(super::routing::Screen::Controls));
        }
    });
}

/// Draws the title screen over the whole window: New Game, Load, and Quit, or
/// the saved games when Load was chosen.
pub fn draw_title(ctx: &egui::Context, draw: &DrawCtx<'_>, campaign_name: &str) {
    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::new("acrux_title"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(20, 20, 24))
                .show(ui, |ui| {
                    // An Area offers unbounded width, which would put the
                    // centered column far off to the right. Pin it to the window.
                    ui.set_min_size(screen.size());
                    ui.set_max_size(screen.size());
                    title_contents(ui, draw, campaign_name);
                });
        });
}

fn title_contents(ui: &mut egui::Ui, draw: &DrawCtx<'_>, campaign_name: &str) {
    {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.18).max(24.0));
            ui.label(egui::RichText::new("Acrux").size(56.0).strong());
            ui.label(egui::RichText::new(campaign_name).size(20.0));
            ui.add_space(32.0);
            let size = egui::vec2(220.0, 40.0);
            if draw.state.title_load {
                title_saves(ui, draw);
                ui.add_space(12.0);
                if ui.add_sized(size, egui::Button::new("Back")).clicked() {
                    draw.act(ScreenAction::TitleLoad(false));
                }
                return;
            }
            if draw.state.title_resume {
                if ui.add_sized(size, egui::Button::new("Resume")).clicked() {
                    draw.act(ScreenAction::Close(super::routing::Screen::Title));
                }
                ui.add_space(8.0);
            }
            if ui.add_sized(size, egui::Button::new("New Game")).clicked() {
                draw.act(ScreenAction::NewGame);
            }
            ui.add_space(8.0);
            let has_saves = !draw.state.slots.is_empty();
            let load = ui.add_enabled(has_saves, egui::Button::new("Load").min_size(size));
            if load.clicked() {
                draw.act(ScreenAction::TitleLoad(true));
            }
            ui.add_space(8.0);
            if ui.add_sized(size, egui::Button::new("Quit")).clicked() {
                // The title screen has nothing to lose, so it asks nothing.
                draw.act(ScreenAction::ConfirmQuit(true));
                draw.act(ScreenAction::Quit);
            }
            notice_line(ui, draw);
        });
    }
}

fn title_saves(ui: &mut egui::Ui, draw: &DrawCtx<'_>) {
    ui.heading("Saved games");
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .show(ui, |ui| {
            for row in slot_rows(draw.state.slots.clone()) {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "{} | {} | {} | day {} | {} members",
                        row.slot, row.saved_at, row.area, row.day, row.party_size
                    ));
                    let gate = if row.loadable {
                        Ok(())
                    } else {
                        Err("Saved by an incompatible version")
                    };
                    if gated_button(ui, "Load", gate) {
                        draw.act(ScreenAction::Load(row.slot.clone()));
                    }
                });
            }
        });
    notice_line(ui, draw);
}
