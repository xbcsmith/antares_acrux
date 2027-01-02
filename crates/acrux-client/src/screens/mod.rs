// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! `bevy_egui` management screens: inventory and equipment, merchant, container,
//! spellbook, inn, temple, training, rest, and the pause/save/load menu.
//!
//! Screens never change the game. Drawing records a [`ScreenAction`],
//! [`ScreenState::apply`] turns it into a [`acrux_protocol::GameCommand`], and
//! the views read the simulation again on the next frame, so what is on screen
//! is always what the simulation holds. The pure parts (view-models, routing,
//! key handling, command translation) are separate from the `egui` drawing so
//! they run in headless tests.
//!
//! Bindings (the campaign's `key_map` in `campaign.ron`; the player can change
//! them on the Controls screen, and the changes are saved with the game):
//!
//! | Action                   | Default                                            |
//! | ------------------------ | -------------------------------------------------- |
//! | Inventory and sheet      | `I`                                                |
//! | Spellbook                | `B`                                                |
//! | Make camp                | `R`                                                |
//! | Character creation       | `N`                                                |
//! | Multiclass level-up      | `U`                                                |
//! | Stronghold management    | `K` (campaigns with a stronghold)                  |
//! | Journal                  | `J`                                                |
//! | Automap                  | `M`                                                |
//! | Close screen / pause     | `Escape` (closes a screen, else cancels orders, else pauses) |
//! | Merchant, inn, and so on | interact with the NPC                              |
//!
//! During tactical combat only the inventory, spellbook, and pause menu stay
//! available; item use goes through the combat protocol and costs an action.

mod automap_render;
mod creation;
mod draw_automap;
mod draw_build;
mod draw_common;
mod draw_inventory;
mod draw_journal;
mod draw_stronghold;
mod draw_system;
mod draw_town;
mod egui_system;
mod feedback;
mod layout;
mod levelup;
mod portrait_studio;
mod preferences;
mod routing;
mod saves;
mod state;
mod stronghold_feedback;
mod systems;
#[cfg(test)]
mod test_support;
mod view_items;
mod view_journal;
mod view_saves;
mod view_stronghold;
mod view_town;

pub use automap_render::{
    AUTOMAP_TEXTURE_PX, AutomapRenderState, apply_automap_focus, canvas_to_world,
    compute_area_bounds, world_to_canvas,
};
pub use creation::{
    ATTRIBUTES, AttributeRow, CreationDraft, CreationEdit, CreationError, CreationStep, FeatRow,
    MAX_DESCRIPTION_CHARS, MAX_NAME_CHARS, attribute_label, attribute_rows, describe_prerequisite,
    feat_rows, preview_sheet, slug_from_name, unique_slug,
};
pub use draw_common::DrawCtx;
pub use feedback::describe_event;
pub use layout::{COLUMN_GAP, column_widths};
pub use levelup::{ClassChoice, LevelUpView, levelup_members, levelup_view, member_feat_rows};
pub use portrait_studio::{
    DEFAULT_PORTRAIT_YAW_RAD, PORTRAIT_CAMERA_ORDER, PORTRAIT_STUDIO_HEIGHT, PORTRAIT_STUDIO_LAYER,
    PORTRAIT_STUDIO_ORIGIN, PORTRAIT_STUDIO_WIDTH, PortraitStudioState, mannequin_needs_rebuild,
    studio_camera_transform,
};
pub use preferences::{
    DisplayPrefs, MAX_UI_SCALE, MIN_UI_SCALE, PlayerPreferences, PreferencesPath, WINDOW_SIZES,
    apply_preferences, default_preferences_path, preferences_path_from,
};
pub use routing::{
    EscapeAction, Hotkey, NpcRole, Screen, ScreenStack, escape_action, npc_roles, press_hotkey,
};
pub use saves::{SaveDirectory, default_save_dir, save_dir_from};
pub use state::{
    ActionOutcome, CharacterSheetTab, MerchantTab, ResetKeyMap, ScreenAction, ScreenState,
    SpellSelected,
};
pub use stronghold_feedback::describe_stronghold_event;
pub use systems::{AUTOSAVE_SLOT, QUICKSAVE_SLOT, ScreenTargets, ShowTitle};
pub use view_items::{
    InventoryView, ItemRow, SheetSummary, SlotRow, equip_status, inventory_view, item_kind_label,
    item_rows, sheet_summary, slot_label,
};
pub use view_journal::{
    ChronicleFilter, JournalEntryRow, JournalObjectiveRow, JournalQuestDetail, JournalQuestRow,
    JournalTab, QuestFilter, chronicle_rows, format_game_date, format_objective, note_rows,
    quest_detail, quest_rows,
};
pub use view_saves::{
    SaveSlotRow, display_timestamp, next_slot_name, slot_rows, validate_slot_name,
};
pub use view_stronghold::{
    AgentChoice, BenchRow, BuildingRow, ConstructionProgress, DEFAULT_TREASURY_AMOUNT, LedgerRow,
    MissionRow, NextTierRow, PartyRow, QueueRow, RecipeRow, RoleRow, SiegeStatus, SpecialistRow,
    StrongholdTab, StrongholdView, stronghold_view,
};
pub use view_town::{
    BuyRow, ContainerView, MemberChoice, MerchantView, RestView, SellRow, ServiceRow, SpellRow,
    TrainingRow, TutorRow, VitalsRow, container_view, food_units, member_choices, merchant_view,
    rest_view, service_applicable, service_rows, spell_rows, training_rows, tutor_rows,
};

use crate::session::{AcruxSet, MainCamera, ensure_session};
use bevy::prelude::*;
use bevy_egui::{
    EguiGlobalSettings, EguiPlugin, EguiPreUpdateSet, EguiPrimaryContextPass, PrimaryEguiContext,
};

/// Screen routing, hotkeys, and event handling without any drawing.
///
/// Runs under `MinimalPlugins`, which is how the headless tests drive it.
pub struct ScreensLogicPlugin;

impl Plugin for ScreensLogicPlugin {
    fn build(&self, app: &mut App) {
        ensure_session(app);
        app.init_resource::<crate::party::PartySpawnState>()
            .init_resource::<ScreenState>()
            .init_resource::<ScreenTargets>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<systems::NewGameSnapshot>()
            .add_message::<SpellSelected>()
            .add_message::<ResetKeyMap>()
            .add_systems(Startup, (systems::configure_save_dir, systems::open_title))
            .add_systems(
                Update,
                (
                    (systems::capture_rebind, systems::sync_key_map)
                        .chain()
                        .before(systems::handle_hotkeys),
                    systems::handle_hotkeys.before(AcruxSet::Input),
                    systems::enforce_combat_gating.before(AcruxSet::Input),
                    systems::block_world_pointer.before(AcruxSet::Input),
                    // After the area loader, so an area is never set up
                    // between its loading and the party being marked as kept.
                    systems::apply_loaded_game
                        .after(crate::area_loader::sync_active_area)
                        .before(AcruxSet::Simulate),
                    (systems::open_from_interactions, systems::observe_events)
                        .after(AcruxSet::Simulate),
                    systems::autosave.after(AcruxSet::Simulate),
                    systems::capture_new_game.after(AcruxSet::Simulate),
                    systems::apply_new_game
                        .before(systems::apply_loaded_game)
                        .before(AcruxSet::Simulate),
                    systems::register_targets.in_set(AcruxSet::Sync),
                ),
            );
    }
}

/// Attaches [`PrimaryEguiContext`] exclusively to [`MainCamera`] so offscreen
/// cameras such as [`portrait_studio::PortraitStudioCamera`] never steal the
/// primary `egui` context.
fn attach_primary_egui_context(
    mut commands: Commands,
    cameras: Query<Entity, (With<MainCamera>, Without<PrimaryEguiContext>)>,
) {
    for entity in &cameras {
        commands.entity(entity).insert(PrimaryEguiContext);
    }
}

/// The management screens with their `egui` drawing. Add after the gameplay
/// plugins; it needs a renderer, so tests use [`ScreensLogicPlugin`].
pub struct ScreensPlugin;

impl Plugin for ScreensPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((EguiPlugin::default(), ScreensLogicPlugin));
        // Bind the primary egui context explicitly to `MainCamera` (never to
        // offscreen render-to-texture cameras like the portrait studio), and
        // let egui keep clicks and keystrokes it is using away from the world.
        {
            let mut egui_settings = app.world_mut().resource_mut::<EguiGlobalSettings>();
            egui_settings.auto_create_primary_context = false;
            egui_settings.enable_absorb_bevy_input_system = true;
        }
        app.init_resource::<PlayerPreferences>()
            .add_systems(
                Startup,
                (
                    portrait_studio::setup_portrait_studio,
                    automap_render::setup_automap_render,
                ),
            )
            .add_systems(
                PreUpdate,
                attach_primary_egui_context.before(EguiPreUpdateSet::InitContexts),
            )
            .add_systems(
                Update,
                (
                    apply_preferences,
                    automap_render::sync_automap_texture.after(AcruxSet::Simulate),
                    (
                        portrait_studio::sync_portrait_studio,
                        portrait_studio::propagate_portrait_studio_layer,
                    )
                        .chain()
                        .after(AcruxSet::Sync),
                ),
            )
            .add_systems(EguiPrimaryContextPass, egui_system::draw_screens);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_attach_primary_egui_context_targets_main_camera_only() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_systems(PreUpdate, attach_primary_egui_context);

        let offscreen = app
            .world_mut()
            .spawn((
                portrait_studio::PortraitStudioCamera,
                Camera3d::default(),
                Camera {
                    order: PORTRAIT_CAMERA_ORDER,
                    is_active: false,
                    ..default()
                },
            ))
            .id();
        let main = app
            .world_mut()
            .spawn((MainCamera, Camera3d::default()))
            .id();

        app.update();

        assert!(
            app.world().get::<PrimaryEguiContext>(main).is_some(),
            "MainCamera must receive PrimaryEguiContext"
        );
        assert!(
            app.world().get::<PrimaryEguiContext>(offscreen).is_none(),
            "Offscreen PortraitStudioCamera must not receive PrimaryEguiContext"
        );
    }
}
