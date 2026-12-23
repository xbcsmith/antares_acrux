// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The `egui` pass that draws every open screen and forwards its actions.

use super::draw_build::{draw_creation, draw_levelup};
use super::draw_common::DrawCtx;
use super::draw_inventory::draw_inventory;
use super::draw_stronghold::draw_stronghold;
use super::draw_system::{
    draw_container, draw_controls, draw_pause, draw_rest, draw_spellbook, draw_title,
};
use super::draw_town::draw_npc;
use super::portrait_studio::PortraitStudioState;
use super::preferences::PlayerPreferences;
use super::routing::Screen;
use super::state::{ResetKeyMap, ScreenAction, ScreenState, SpellSelected};
use super::view_stronghold::stronghold_view;
use crate::area_loader::ActiveCampaign;
use crate::session::{ClientSettings, GameSession, SimCommand, UiPointerState};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use std::cell::RefCell;

fn title(screen: &Screen, session: &GameSession) -> String {
    match screen {
        Screen::Inventory => "Inventory".to_string(),
        Screen::SpellBook => "Spellbook".to_string(),
        Screen::Rest => "Camp".to_string(),
        Screen::Pause => "Paused".to_string(),
        Screen::Title => String::new(),
        Screen::Controls => "Controls".to_string(),
        Screen::Creation => "Create Character".to_string(),
        Screen::LevelUp => "Level Up".to_string(),
        Screen::Stronghold => "Stronghold".to_string(),
        Screen::Npc { npc_id, role } => session.0.rules().npcs.get(npc_id).map_or_else(
            || role.title().to_string(),
            |n| format!("{} - {}", n.name, role.title()),
        ),
        Screen::Container { .. } => "Container".to_string(),
    }
}

fn default_size(screen: &Screen) -> [f32; 2] {
    match screen {
        Screen::Inventory => [920.0, 540.0],
        Screen::Container { .. } => [720.0, 460.0],
        Screen::Pause | Screen::Title => [520.0, 420.0],
        Screen::Controls => [460.0, 520.0],
        Screen::Rest | Screen::SpellBook => [480.0, 360.0],
        Screen::Creation | Screen::LevelUp => [560.0, 460.0],
        Screen::Npc { .. } => [600.0, 420.0],
        Screen::Stronghold => [940.0, 560.0],
    }
}

/// Draws all open screens, then applies the actions they recorded.
#[allow(clippy::too_many_arguments)] // Bevy system parameters.
pub fn draw_screens(
    mut contexts: EguiContexts,
    session: Res<GameSession>,
    settings: Res<ClientSettings>,
    mut state: ResMut<ScreenState>,
    mut pointer: ResMut<UiPointerState>,
    mut commands_out: MessageWriter<SimCommand>,
    mut spells: MessageWriter<SpellSelected>,
    mut prefs: ResMut<PlayerPreferences>,
    mut exit: MessageWriter<AppExit>,
    mut resets: MessageWriter<ResetKeyMap>,
    campaign: Option<Res<ActiveCampaign>>,
    mut studio: Option<ResMut<PortraitStudioState>>,
) -> Result {
    let portrait_texture = studio.as_mut().map(|s| {
        if let Some(id) = s.egui_texture_id {
            id
        } else {
            let id = contexts.add_image(bevy_egui::EguiTextureHandle::Weak(s.image_handle.id()));
            s.egui_texture_id = Some(id);
            id
        }
    });
    let ctx = contexts.ctx_mut()?;
    if ctx.is_pointer_over_egui() {
        pointer.over_ui = true;
    }
    ctx.set_zoom_factor(prefs.display.ui_scale);
    let Some(party) = session.0.party() else {
        return Ok(());
    };
    let in_combat = session.0.combat_active();
    let customized = session.0.key_overrides().is_some();
    let screens = state.stack.screens().to_vec();
    let mut slot_name = std::mem::take(&mut state.slot_name);
    let mut edited = *prefs;
    let mut actions = Vec::new();
    let keep = screens
        .contains(&Screen::Stronghold)
        .then(|| stronghold_view(&session.0))
        .flatten();
    let keep_key = format!("{:?}", settings.0.controls.keys.stronghold);
    {
        let rules = session.0.rules();
        for screen in &screens {
            let draw = DrawCtx {
                rules,
                party,
                state: &state,
                in_combat,
                hostile_nearby: session.0.in_combat(),
                merchant: match screen {
                    Screen::Npc { npc_id, .. } => session.0.merchant(npc_id),
                    _ => None,
                },
                container: match screen {
                    Screen::Container { uid } => session.0.container(*uid),
                    _ => None,
                },
                stronghold: keep.as_ref(),
                stronghold_key: &keep_key,
                portrait_texture,
                lodgers: session.0.lodgers(),
                actions: RefCell::new(Vec::new()),
            };
            if matches!(screen, Screen::Title) {
                let name = campaign
                    .as_ref()
                    .map_or("Acrux", |c| c.database.metadata.name.as_str());
                draw_title(ctx, &draw, name);
                actions.extend(draw.actions.into_inner());
                continue;
            }
            let mut open = true;
            egui::Window::new(title(screen, &session))
                .id(egui::Id::new(("acrux_screen", screen_key(screen))))
                .default_size(default_size(screen))
                .collapsible(false)
                .open(&mut open)
                .show(ctx, |ui| match screen {
                    Screen::Inventory => draw_inventory(ui, &draw),
                    Screen::SpellBook => draw_spellbook(ui, &draw),
                    Screen::Rest => draw_rest(ui, &draw),
                    Screen::Title => {}
                    Screen::Pause => {
                        draw_pause(ui, &draw, &mut slot_name, &mut edited, settings.0.audio)
                    }
                    Screen::Controls => {
                        draw_controls(ui, &draw, &settings.0.controls.keys, customized);
                    }
                    Screen::Creation => draw_creation(ui, &draw),
                    Screen::LevelUp => draw_levelup(ui, &draw),
                    Screen::Stronghold => draw_stronghold(ui, &draw),
                    Screen::Npc { npc_id, role } => draw_npc(ui, &draw, npc_id, *role),
                    Screen::Container { uid } => draw_container(ui, &draw, *uid),
                });
            if !open {
                draw.act(ScreenAction::Close(screen.clone()));
            }
            actions.extend(draw.actions.into_inner());
        }
    }
    state.slot_name = slot_name;
    if edited != *prefs {
        *prefs = edited;
    }
    for action in actions {
        let outcome = state.apply(action, party, in_combat);
        for command in outcome.commands {
            commands_out.write(SimCommand(command));
        }
        if outcome.reset_keys {
            resets.write(ResetKeyMap);
        }
        if outcome.quit {
            exit.write(AppExit::Success);
        }
        if let Some(selected) = outcome.spell_selected {
            spells.write(selected);
        }
    }
    Ok(())
}

/// A stable window identity so positions persist while a screen is open.
fn screen_key(screen: &Screen) -> String {
    match screen {
        Screen::Npc { npc_id, .. } => format!("npc:{npc_id}"),
        Screen::Container { uid } => format!("container:{uid}"),
        other => format!("{other:?}"),
    }
}
