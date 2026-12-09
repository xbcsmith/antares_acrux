// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Tactical combat presentation (Phase 4): the movement ribbon, ground decals,
//! initiative ribbon, turn-resource bar, overhead plates, floating numbers, and
//! combat input.
//!
//! The simulation owns every rule. This module turns
//! [`GameEvent::Combat`](acrux_protocol::GameEvent::Combat) events into a
//! [`CombatView`], draws it, and turns clicks and hotkeys into
//! [`CombatCommand`](acrux_protocol::combat::CombatCommand)s.
//!
//! Pure logic lives in the leaf modules so it can be tested without an engine:
//! [`spline`], [`ribbon`], [`decal`], [`numbers`], [`log`], and [`state`].

pub mod decal;
mod events;
pub mod hotbar;
mod hud;
mod input;
pub mod log;
pub mod numbers;
mod overlay;
pub mod ribbon;
pub mod spline;
pub mod state;

pub use input::{click_command, hotkey_command};
pub use state::{CombatView, RibbonEntry, TurnBar};

use crate::screens::SpellSelected;
use crate::session::{AcruxSet, GameSession};
use acrux_domain::config::CameraMode;
use acrux_domain::tactics::AoeShape;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_sim::MovePreview;
use bevy::gizmos::config::GizmoConfigStore;
use bevy::prelude::*;

/// What the player is aiming, if anything.
#[derive(Resource, Debug, Clone, PartialEq, Default)]
pub enum Targeting {
    /// Nothing; clicks move or attack.
    #[default]
    None,
    /// A spell waiting for a target.
    Spell {
        /// Spell being aimed.
        spell_id: ContentId,
        /// Area template, if the spell has one.
        shape: Option<AoeShape>,
        /// Casting range in meters.
        range_m: f32,
    },
}

/// The most recent movement preview under the cursor.
#[derive(Resource, Debug, Clone, Default)]
pub struct CombatPreview {
    /// Ground point the preview was computed for.
    pub target: Option<Vec3>,
    /// Movement remaining when it was computed.
    pub remaining_m: f32,
    /// The simulation's answer, if the destination is reachable.
    pub preview: Option<MovePreview>,
}

/// The camera mode to restore when combat ends.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct SavedCameraMode(pub Option<CameraMode>);

/// Run condition: no encounter is running.
///
/// Exploration-only input (click-to-move, click-to-interact) uses this.
#[must_use]
pub fn not_in_combat(view: Option<Res<CombatView>>) -> bool {
    view.is_none_or(|v| !v.active)
}

/// Spells the combatant `uid` knows, in a stable order, for the number keys.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::known_spells;
/// use acrux_client::session::GameSession;
/// use acrux_domain::types::EntityUid;
/// use acrux_sim::Simulation;
///
/// let session = GameSession(Simulation::new(1));
/// assert!(known_spells(&session, EntityUid::new()).is_empty());
/// ```
#[must_use]
pub fn known_spells(session: &GameSession, uid: EntityUid) -> Vec<ContentId> {
    session
        .0
        .party()
        .and_then(|p| p.member(uid))
        .and_then(|m| m.sheet.as_ref())
        .map(|sheet| sheet.known_spells.iter().cloned().collect())
        .unwrap_or_default()
}

/// Tactical combat visuals, HUD, and input. Add after
/// [`AcruxPhase2Plugin`](crate::AcruxPhase2Plugin).
pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        crate::session::ensure_session(app);
        app.init_resource::<CombatView>()
            .init_resource::<CombatPreview>()
            .init_resource::<Targeting>()
            .init_resource::<hotbar::HotbarState>()
            .add_message::<hotbar::HotbarPressed>()
            .init_resource::<SavedCameraMode>()
            .add_systems(Startup, (hud::spawn_combat_hud, hotbar::spawn_hotbar))
            .add_systems(
                Update,
                hotbar::hotbar_keys
                    .run_if(resource_exists::<ButtonInput<KeyCode>>)
                    .run_if(resource_exists::<crate::input::PointerProbe>)
                    .before(AcruxSet::Input),
            )
            .add_systems(
                Update,
                (
                    input::combat_input
                        .run_if(resource_exists::<ButtonInput<KeyCode>>)
                        .run_if(resource_exists::<ButtonInput<MouseButton>>),
                    hotbar::hotbar_clicks,
                    input::apply_spell_selection.run_if(resource_exists::<Messages<SpellSelected>>),
                )
                    .in_set(AcruxSet::Input),
            )
            .add_systems(
                Update,
                (
                    events::ingest_events,
                    hotbar::ingest_hotbar_events,
                    overlay::update_preview,
                    (
                        hud::update_ribbon,
                        hud::update_turn_bar,
                        hud::update_hint,
                        hud::sync_plates,
                        hud::update_plates,
                        hud::animate_floating,
                        overlay::update_preview_label,
                    ),
                    overlay::draw_overlays.run_if(resource_exists::<GizmoConfigStore>),
                    hotbar::update_hotbar,
                )
                    .chain()
                    .in_set(AcruxSet::Present),
            );
    }
}
