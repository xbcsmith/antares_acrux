// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shared drawing context and widgets for the management screens.

use super::state::{ScreenAction, ScreenState};
use super::view_stronghold::StrongholdView;
use acrux_domain::automap::AutomapMemory;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::inventory::Inventory;
use acrux_domain::journal::JournalLog;
use acrux_domain::npc::MerchantState;
use acrux_domain::party::Party;
use acrux_domain::quest::QuestLog;
use acrux_domain::rules::RulesContent;
use acrux_domain::types::{ContentId, DisplayUnit, EntityUid};
use bevy_egui::egui;
use std::cell::RefCell;
use std::collections::BTreeMap;

/// Lightweight interactable marker projected onto the full-area Automap.
#[derive(Debug, Clone, PartialEq)]
pub struct AutomapMarkerInfo {
    /// Display name shown on hover.
    pub name: String,
    /// Interactable category.
    pub kind: InteractableKind,
    /// World `[x, z]` position in meters.
    pub position: [f32; 2],
}

/// Everything a screen reads while drawing. Nothing here is mutable: a click
/// only records a [`ScreenAction`].
pub struct DrawCtx<'a> {
    /// Campaign rules content.
    pub rules: &'a RulesContent,
    /// The party being managed.
    pub party: &'a Party,
    /// Screen choices.
    pub state: &'a ScreenState,
    /// Whether a tactical encounter is running.
    pub in_combat: bool,
    /// Whether hostile creatures are aware of the party.
    pub hostile_nearby: bool,
    /// Stock of the merchant being shown, if any.
    pub merchant: Option<&'a MerchantState>,
    /// Contents of the container being shown, if any.
    /// Characters waiting at inns.
    pub lodgers: &'a [acrux_protocol::snapshot::Lodger],
    pub container: Option<&'a Inventory>,
    /// The stronghold, when its screen is showing.
    pub stronghold: Option<&'a StrongholdView>,
    /// Key that opens and closes the stronghold screen.
    pub stronghold_key: &'a str,
    /// Optional registered `egui` texture for the live 3D Character Sheet portrait.
    pub portrait_texture: Option<egui::TextureId>,
    /// Persistent journal chronicle, tracked quest, and player notes.
    pub journal: &'a JournalLog,
    /// Active and completed quests.
    pub quest_log: &'a QuestLog,
    /// Currently loaded area identifier, if any.
    pub current_area_id: Option<&'a ContentId>,
    /// Map of area identifiers to human-readable area display names.
    pub area_names: &'a BTreeMap<ContentId, String>,
    /// Persistent automap exploration memory and pins.
    pub automap: &'a AutomapMemory,
    /// Registered `egui` texture for the full-area Automap.
    pub automap_texture: Option<egui::TextureId>,
    /// World `[min_x, min_z, max_x, max_z]` bounding box of the automap texture.
    pub automap_bounds: [f32; 4],
    /// Interactables in the currently loaded area for Automap overlay.
    pub automap_markers: &'a [AutomapMarkerInfo],
    /// Whether fog of war is active on the Automap.
    pub automap_fog_enabled: bool,
    /// Active sight radius in meters for the selected Automap area.
    pub automap_sight_radius_m: f32,
    /// Display unit for distance scale bars.
    pub display_unit: DisplayUnit,
    /// Actions recorded this frame.
    pub actions: RefCell<Vec<ScreenAction>>,
}

impl DrawCtx<'_> {
    /// Records an action for the host to apply after drawing.
    pub fn act(&self, action: ScreenAction) {
        self.actions.borrow_mut().push(action);
    }

    /// The member the screens act on.
    #[must_use]
    pub fn member(&self) -> EntityUid {
        self.state.acting_member(self.party)
    }

    /// Who an item or spell is used on: the chosen target, else the member.
    #[must_use]
    pub fn target(&self) -> EntityUid {
        self.state
            .target
            .filter(|uid| self.party.member(*uid).is_some())
            .unwrap_or_else(|| self.member())
    }
}

/// A row of party members to choose from; the acting member is highlighted.
pub fn member_bar(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    let current = ctx.member();
    ui.horizontal_wrapped(|ui| {
        for member in ctx.party.members() {
            let label = if member.hp == 0 {
                format!("{} (down)", member.name)
            } else {
                member.name.clone()
            };
            if ui.selectable_label(member.uid == current, label).clicked() {
                ctx.act(ScreenAction::SelectMember(member.uid));
            }
        }
    });
}

/// Party gold, shown the same whatever the distance unit.
pub fn gold_line(ui: &mut egui::Ui, party: &Party) {
    ui.label(egui::RichText::new(format!("Gold: {}    Gems: {}", party.gold, party.gems)).strong());
}

/// A labelled bar such as `HP 12 / 30`.
pub fn pool_bar(ui: &mut egui::Ui, label: &str, (current, max): (u32, u32), color: egui::Color32) {
    let fraction = if max == 0 {
        0.0
    } else {
        current as f32 / max as f32
    };
    ui.add(
        egui::ProgressBar::new(fraction.clamp(0.0, 1.0))
            .desired_width(180.0)
            .fill(color)
            .text(format!("{label} {current} / {max}")),
    );
}

/// A button that is greyed out with an explanation when `enabled` is false.
pub fn gated_button(ui: &mut egui::Ui, text: &str, gate: Result<(), &str>) -> bool {
    let response = ui.add_enabled(gate.is_ok(), egui::Button::new(text));
    let response = match gate {
        Ok(()) => response,
        Err(reason) => response.on_disabled_hover_text(reason),
    };
    response.clicked()
}

/// The last problem or confirmation, in the window footer.
pub fn notice_line(ui: &mut egui::Ui, ctx: &DrawCtx<'_>) {
    if let Some(notice) = &ctx.state.notice {
        ui.separator();
        ui.colored_label(egui::Color32::from_rgb(230, 190, 90), notice);
    }
}

/// Borrows an owned gate reason for [`gated_button`].
pub fn as_gate(gate: &Result<(), String>) -> Result<(), &str> {
    match gate {
        Ok(()) => Ok(()),
        Err(reason) => Err(reason.as_str()),
    }
}
