// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Screen state and the translation from interface intents to commands.
//!
//! Drawing code only records a [`ScreenAction`]; [`ScreenState::apply`] turns
//! it into [`GameCommand`]s, so every button's effect is testable headlessly.

use super::creation::{CreationDraft, CreationEdit};
use super::routing::{NpcRole, Screen, ScreenStack};
use super::view_stronghold::StrongholdTab;
use acrux_domain::config::KeyAction;
use acrux_domain::inventory::EquipSlot;
use acrux_domain::party::Party;
use acrux_domain::resources::RestDuration;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::build::{BuildCommand, BuildEvent};
use acrux_protocol::combat::CombatCommand;
use acrux_protocol::economy::EconomyCommand;
use acrux_protocol::save::{SaveCommand, SaveEvent, SaveSlotInfo};
use acrux_protocol::stronghold::StrongholdCommand;
use acrux_protocol::{GameCommand, GameEvent};
use bevy::prelude::Resource;

/// Which half of the merchant screen is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MerchantTab {
    /// Goods for sale.
    #[default]
    Buy,
    /// The buyer's backpack.
    Sell,
}

/// Which tab of the character sheet is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CharacterSheetTab {
    /// Attributes, pools, and worn equipment.
    #[default]
    Stats,
    /// Character profile metadata and narrative backstory.
    Bio,
}

/// Something the player did on a screen.
#[derive(Debug, Clone, PartialEq)]
pub enum ScreenAction {
    /// Close a screen.
    Close(Screen),
    /// Show or leave the saved games list on the title screen.
    TitleLoad(bool),
    /// Start over from the campaign's opening state.
    NewGame,
    /// Leave the game in progress and go back to the title screen. The game
    /// waits there and can be resumed or replaced by a saved one.
    MainMenu,
    /// Choose whose backpack and sheet to show.
    SelectMember(EntityUid),
    /// Choose the merchant tab.
    MerchantTab(MerchantTab),
    /// Choose the character sheet tab.
    CharacterSheetTab(CharacterSheetTab),
    /// Show another service of the same NPC.
    SwitchRole {
        /// NPC.
        npc_id: ContentId,
        /// Service to show.
        role: NpcRole,
    },
    /// Wear or wield a backpack item.
    Equip {
        /// Backpack index.
        index: usize,
    },
    /// Take an item off.
    Unequip(EquipSlot),
    /// Use a consumable on a member.
    UseItem {
        /// Backpack index.
        index: usize,
        /// Who it is used on.
        target: EntityUid,
    },
    /// Drop an item on the ground.
    Drop {
        /// Backpack index.
        index: usize,
    },
    /// Hand an item to another member.
    Transfer {
        /// Backpack index.
        index: usize,
        /// Receiving member.
        to: EntityUid,
    },
    /// Take an item out of the open container.
    TakeFromContainer {
        /// Container.
        container: EntityUid,
        /// Index in the container.
        index: usize,
    },
    /// Put a backpack item into the open container.
    PutInContainer {
        /// Container.
        container: EntityUid,
        /// Backpack index.
        index: usize,
    },
    /// Buy one unit.
    Buy {
        /// Merchant.
        npc_id: ContentId,
        /// Item.
        item_id: ContentId,
    },
    /// Sell a backpack item.
    Sell {
        /// Merchant.
        npc_id: ContentId,
        /// Backpack index.
        index: usize,
    },
    /// Buy an inn or temple service.
    Service {
        /// Provider.
        npc_id: ContentId,
        /// Service.
        service_id: ContentId,
        /// Who it is for.
        target: EntityUid,
    },
    /// Pay a trainer for the next level.
    Train {
        /// Trainer.
        npc_id: ContentId,
        /// Member.
        member: EntityUid,
    },
    /// Take a character waiting at the inn into the party.
    JoinFromInn {
        /// Innkeeper.
        npc_id: ContentId,
        /// Character.
        character_id: ContentId,
    },
    /// Leave a party member at the inn.
    LeaveAtInn {
        /// Innkeeper.
        npc_id: ContentId,
        /// Member.
        member: EntityUid,
    },
    /// Pay a trainer to teach a spell.
    LearnSpell {
        /// Trainer.
        npc_id: ContentId,
        /// Spell.
        spell_id: ContentId,
    },
    /// Make camp.
    Rest(RestDuration),
    /// Cast a known spell outside combat.
    Cast {
        /// Spell.
        spell_id: ContentId,
        /// Who it is cast on.
        target: EntityUid,
    },
    /// Pick a spell to aim in combat.
    SelectSpell(ContentId),
    /// Write the current game to a slot.
    Save(String),
    /// Load a slot.
    Load(String),
    /// Delete a slot.
    DeleteSlot(String),
    /// Re-read the slot list.
    RefreshSlots,
    /// Ask before deleting a slot.
    ConfirmDelete(String),
    /// Wait for the next key press to bind to an action, or stop waiting.
    Rebind(Option<KeyAction>),
    /// Go back to the campaign's key map.
    ResetKeys,
    /// Ask before quitting the game, or take the question back.
    ConfirmQuit(bool),
    /// Quit the game.
    Quit,
    /// Choose who the next item or spell is used on.
    SelectTarget(EntityUid),
    /// Open another screen (pause menu entries).
    Open(Screen),
    /// Edit the character creation draft.
    Creation(CreationEdit),
    /// Submit the character creation draft.
    CreateCharacter,
    /// Advance a member one level in a class.
    LevelUp {
        /// Member.
        member: EntityUid,
        /// Class advanced.
        class_id: ContentId,
    },
    /// Show another tab of the stronghold screen.
    StrongholdTab(StrongholdTab),
    /// Choose how much gold the treasury buttons move.
    TreasuryAmount(u64),
    /// Manage the stronghold.
    Stronghold(StrongholdCommand),
    /// Take a feat with a free slot.
    TakeFeat {
        /// Member.
        member: EntityUid,
        /// Feat.
        feat_id: ContentId,
    },
    /// Rotate the 3D full-model portrait on the Character Sheet by `delta` radians.
    RotatePortrait(f32),
}

/// A spell chosen in the spellbook during combat, for the tactical bar to aim.
#[derive(bevy::prelude::Message, Debug, Clone, PartialEq, Eq)]
pub struct SpellSelected {
    /// Caster.
    pub caster: EntityUid,
    /// Spell.
    pub spell_id: ContentId,
}

/// The player asked to drop their own key map and use the campaign's.
#[derive(bevy::prelude::Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResetKeyMap;

/// What applying an action produced.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActionOutcome {
    /// Commands for the simulation.
    pub commands: Vec<GameCommand>,
    /// A spell picked for aiming in combat.
    pub spell_selected: Option<SpellSelected>,
    /// The player confirmed quitting the game.
    pub quit: bool,
    /// The player asked to drop their own key map.
    pub reset_keys: bool,
}

/// Open screens and the choices made on them.
#[derive(Resource, Debug)]
pub struct ScreenState {
    /// Open screens.
    pub stack: ScreenStack,
    /// Whose backpack, sheet, and spellbook are showing.
    pub selected: Option<EntityUid>,
    /// Merchant tab.
    pub merchant_tab: MerchantTab,
    /// Character sheet tab.
    pub character_sheet_tab: CharacterSheetTab,
    /// Interactive 3D portrait turntable yaw in radians.
    pub portrait_yaw_rad: f32,
    /// Slots from the last [`SaveEvent::Slots`].
    pub slots: Vec<SaveSlotInfo>,
    /// Text in the save-name box.
    pub slot_name: String,
    /// Last problem or confirmation to show on screen.
    pub notice: Option<String>,
    /// Target of the next spell or item use.
    pub target: Option<EntityUid>,
    /// Slot awaiting delete confirmation.
    pub confirm_delete: Option<String>,
    /// The pause menu is asking whether to quit.
    pub confirm_quit: bool,
    /// The title screen is showing its saved games instead of its buttons.
    pub title_load: bool,
    /// The title screen was reached from a game in progress, so its first
    /// button resumes that game.
    pub title_resume: bool,
    /// The player chose New Game; `apply_new_game` carries it out.
    pub new_game_requested: bool,
    /// An area was entered and the game should be autosaved once the party
    /// has arrived.
    pub autosave_pending: bool,
    /// Action waiting for its new key on the controls screen.
    pub rebinding: Option<KeyAction>,
    /// Area to reload after a successful load, until the host handles it.
    pub reload_area: Option<Option<ContentId>>,
    /// Character creation wizard draft.
    pub creation: CreationDraft,
    /// Stronghold screen tab.
    pub stronghold_tab: StrongholdTab,
    /// Gold the treasury buttons move; `None` uses the default.
    pub treasury_amount: Option<u64>,
}

impl Default for ScreenState {
    fn default() -> Self {
        Self {
            stack: ScreenStack::default(),
            selected: None,
            merchant_tab: MerchantTab::default(),
            character_sheet_tab: CharacterSheetTab::default(),
            portrait_yaw_rad: super::portrait_studio::DEFAULT_PORTRAIT_YAW_RAD,
            slots: Vec::new(),
            slot_name: String::new(),
            notice: None,
            target: None,
            confirm_delete: None,
            confirm_quit: false,
            title_load: false,
            title_resume: false,
            new_game_requested: false,
            autosave_pending: false,
            rebinding: None,
            reload_area: None,
            creation: CreationDraft::default(),
            stronghold_tab: StrongholdTab::default(),
            treasury_amount: None,
        }
    }
}

impl ScreenState {
    /// The member the screens act on: the selected one if still in the party,
    /// otherwise the Lead Character.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::ScreenState;
    /// use acrux_domain::party::{Party, PartyDefinition};
    /// use acrux_domain::types::{EntityUid, WorldPos};
    ///
    /// let def: PartyDefinition = ron::from_str(
    ///     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
    /// ).expect("valid RON");
    /// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("party");
    /// let mut state = ScreenState::default();
    /// state.selected = Some(EntityUid::new()); // not in the party
    /// assert_eq!(state.acting_member(&party), party.lead_member_uid());
    /// ```
    #[must_use]
    pub fn acting_member(&self, party: &Party) -> EntityUid {
        self.selected
            .filter(|uid| party.member(*uid).is_some())
            .unwrap_or_else(|| party.lead_member_uid())
    }

    /// Opens `screen` and returns the commands that prepare it: merchants are
    /// restocked on opening and the pause menu lists the save slots.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::{Screen, ScreenState};
    /// use acrux_protocol::GameCommand;
    /// use acrux_protocol::save::SaveCommand;
    ///
    /// let mut state = ScreenState::default();
    /// let commands = state.open(Screen::Pause);
    /// assert_eq!(commands, [GameCommand::Save(SaveCommand::ListSlots)]);
    /// ```
    pub fn open(&mut self, screen: Screen) -> Vec<GameCommand> {
        let commands = Self::prepare(&screen);
        self.notice = None;
        self.stack.open(screen);
        commands
    }

    /// Commands a screen needs when it becomes visible.
    #[must_use]
    pub fn prepare(screen: &Screen) -> Vec<GameCommand> {
        match screen {
            Screen::Npc {
                npc_id,
                role: NpcRole::Merchant,
            } => vec![GameCommand::Economy(EconomyCommand::OpenShop {
                npc_id: npc_id.clone(),
            })],
            Screen::Pause | Screen::Title => vec![GameCommand::Save(SaveCommand::ListSlots)],
            _ => Vec::new(),
        }
    }

    /// Records what a simulation event means for the screens. Returns nothing:
    /// the views read the simulation itself, so only slot lists, notices, and
    /// the post-load reload need remembering.
    pub fn observe(&mut self, event: &GameEvent) {
        match event {
            GameEvent::AreaLoaded { .. } => {
                // Not the area the world starts in behind the title screen.
                self.autosave_pending = self.stack.top() != Some(&Screen::Title);
            }
            GameEvent::Save(SaveEvent::Slots { slots }) => self.slots.clone_from(slots),
            GameEvent::Save(SaveEvent::Saved { info }) => {
                self.notice = Some(format!("Saved to '{}'.", info.slot));
                self.slots.retain(|s| s.slot != info.slot);
                self.slots.push(info.clone());
            }
            GameEvent::Save(SaveEvent::Deleted { slot }) => {
                self.slots.retain(|s| &s.slot != slot);
                self.confirm_delete = None;
            }
            GameEvent::Save(SaveEvent::Loaded { area_id, .. }) => {
                self.reload_area = Some(area_id.clone());
                self.stack.clear();
            }
            GameEvent::Save(SaveEvent::Failed { reason, .. }) => {
                self.notice = Some(reason.clone());
            }
            GameEvent::CommandRejected { reason } => {
                self.creation.awaiting = false;
                self.notice = Some(reason.clone());
            }
            _ => {}
        }
    }

    /// Reacts to build events and returns the follow-up commands: once a
    /// created character exists, the feat picked in the wizard is taken and
    /// the wizard closes. A level-up or feat selects the member and notes it.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::ScreenState;
    /// use acrux_domain::types::EntityUid;
    /// use acrux_protocol::GameEvent;
    /// use acrux_protocol::build::BuildEvent;
    ///
    /// let mut state = ScreenState::default();
    /// let event = GameEvent::Build(BuildEvent::CharacterCreated {
    ///     member: EntityUid::new(),
    ///     name: "Ada".into(),
    /// });
    /// // No create was pending, so nothing follows.
    /// assert!(state.observe_build(&event).is_empty());
    /// ```
    pub fn observe_build(&mut self, event: &GameEvent) -> Vec<GameCommand> {
        let GameEvent::Build(build) = event else {
            return Vec::new();
        };
        match build {
            BuildEvent::CharacterCreated { member, name } => {
                if !self.creation.awaiting {
                    return Vec::new();
                }
                let feat = self.creation.feat.take();
                self.creation = CreationDraft::default();
                self.stack.close(&Screen::Creation);
                self.selected = Some(*member);
                self.notice = Some(format!("{name} joins the party."));
                feat.map(|feat_id| {
                    GameCommand::Build(BuildCommand::TakeFeat {
                        member: *member,
                        feat_id,
                    })
                })
                .into_iter()
                .collect()
            }
            BuildEvent::LeveledUp {
                level,
                hp_gained,
                sp_gained,
                ..
            } => {
                self.notice = Some(format!(
                    "Reached level {level}: +{hp_gained} HP, +{sp_gained} SP."
                ));
                Vec::new()
            }
            BuildEvent::FeatTaken { .. } => Vec::new(),
        }
    }

    /// Whether the world holds still because the pause menu or the title
    /// screen is open, even when another screen is stacked on top of it.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::{Screen, ScreenState};
    ///
    /// let mut state = ScreenState::default();
    /// state.open(Screen::Inventory);
    /// assert!(!state.time_frozen());
    /// state.open(Screen::Pause);
    /// state.open(Screen::Controls);
    /// assert!(state.time_frozen());
    /// ```
    #[must_use]
    pub fn time_frozen(&self) -> bool {
        self.stack
            .screens()
            .iter()
            .any(|s| matches!(s, Screen::Pause | Screen::Title))
    }

    /// Translates a player action into commands, updating screen choices.
    ///
    /// `in_combat` routes item use through the combat protocol, where it
    /// costs the current combatant an action, and refuses actions that only
    /// make sense in exploration.
    pub fn apply(&mut self, action: ScreenAction, party: &Party, in_combat: bool) -> ActionOutcome {
        let member = self.acting_member(party);
        let mut out = ActionOutcome::default();
        let economy = |command| GameCommand::Economy(command);
        match action {
            ScreenAction::Close(screen) => self.stack.close(&screen),
            ScreenAction::TitleLoad(show) => self.title_load = show,
            ScreenAction::NewGame => self.new_game_requested = true,
            ScreenAction::MainMenu => {
                self.stack.clear();
                self.title_load = false;
                self.title_resume = true;
                out.commands = self.open(Screen::Title);
            }
            ScreenAction::SelectMember(uid) => self.selected = Some(uid),
            ScreenAction::MerchantTab(tab) => self.merchant_tab = tab,
            ScreenAction::CharacterSheetTab(tab) => self.character_sheet_tab = tab,
            ScreenAction::RotatePortrait(delta) => {
                self.portrait_yaw_rad += delta;
            }
            ScreenAction::SelectTarget(uid) => self.target = Some(uid),
            ScreenAction::StrongholdTab(tab) => self.stronghold_tab = tab,
            ScreenAction::TreasuryAmount(amount) => self.treasury_amount = Some(amount),
            ScreenAction::ConfirmDelete(slot) => self.confirm_delete = Some(slot),
            ScreenAction::Rebind(action) => self.rebinding = action,
            ScreenAction::ResetKeys => {
                self.rebinding = None;
                out.reset_keys = true;
            }
            ScreenAction::ConfirmQuit(ask) => self.confirm_quit = ask,
            ScreenAction::Quit => out.quit = self.confirm_quit,
            ScreenAction::SwitchRole { npc_id, role } => {
                out.commands = self.open(Screen::Npc { npc_id, role });
            }
            ScreenAction::SelectSpell(spell_id) => {
                self.stack.close(&Screen::SpellBook);
                out.spell_selected = Some(SpellSelected {
                    caster: member,
                    spell_id,
                });
            }
            ScreenAction::RefreshSlots => {
                out.commands.push(GameCommand::Save(SaveCommand::ListSlots));
            }
            ScreenAction::UseItem { index, target } if in_combat => {
                out.commands
                    .push(GameCommand::Combat(CombatCommand::UseItem {
                        inventory_index: index,
                        target_uid: Some(target),
                    }));
            }
            // Everything below changes the party outside a tactical turn.
            _ if in_combat => {
                self.notice = Some("Not during combat.".to_string());
            }
            ScreenAction::Equip { index } => out.commands.push(economy(EconomyCommand::Equip {
                member,
                inventory_index: index,
            })),
            ScreenAction::Unequip(slot) => {
                out.commands
                    .push(economy(EconomyCommand::Unequip { member, slot }));
            }
            ScreenAction::UseItem { index, target } => {
                out.commands.push(economy(EconomyCommand::UseItem {
                    member,
                    inventory_index: index,
                    target,
                }));
            }
            ScreenAction::Drop { index } => out.commands.push(economy(EconomyCommand::DropItem {
                member,
                inventory_index: index,
            })),
            ScreenAction::Transfer { index, to } => {
                out.commands.push(economy(EconomyCommand::TransferItem {
                    from: member,
                    to,
                    inventory_index: index,
                }));
            }
            ScreenAction::TakeFromContainer { container, index } => {
                out.commands
                    .push(economy(EconomyCommand::TakeFromContainer {
                        container,
                        member,
                        container_index: index,
                    }));
            }
            ScreenAction::PutInContainer { container, index } => {
                out.commands.push(economy(EconomyCommand::PutInContainer {
                    container,
                    member,
                    inventory_index: index,
                }));
            }
            ScreenAction::Buy { npc_id, item_id } => {
                out.commands.push(economy(EconomyCommand::Buy {
                    npc_id,
                    member,
                    item_id,
                }));
            }
            ScreenAction::Sell { npc_id, index } => {
                out.commands.push(economy(EconomyCommand::Sell {
                    npc_id,
                    member,
                    inventory_index: index,
                }));
            }
            ScreenAction::Service {
                npc_id,
                service_id,
                target,
            } => out.commands.push(economy(EconomyCommand::PurchaseService {
                npc_id,
                service_id,
                target,
            })),
            ScreenAction::Train { npc_id, member } => {
                out.commands
                    .push(economy(EconomyCommand::Train { npc_id, member }));
            }
            ScreenAction::JoinFromInn {
                npc_id,
                character_id,
            } => {
                out.commands.push(economy(EconomyCommand::JoinFromInn {
                    npc_id,
                    character_id,
                }));
            }
            ScreenAction::LeaveAtInn { npc_id, member } => {
                out.commands
                    .push(economy(EconomyCommand::LeaveAtInn { npc_id, member }));
            }
            ScreenAction::LearnSpell { npc_id, spell_id } => {
                out.commands.push(economy(EconomyCommand::LearnSpell {
                    member,
                    spell_id,
                    npc_id,
                }));
            }
            ScreenAction::Rest(duration) => {
                out.commands
                    .push(economy(EconomyCommand::Rest { duration }));
            }
            ScreenAction::Cast { spell_id, target } => {
                out.commands.push(economy(EconomyCommand::CastSpell {
                    caster: member,
                    spell_id,
                    target,
                }));
            }
            ScreenAction::Open(screen) => out.commands = self.open(screen),
            ScreenAction::Stronghold(command) => {
                self.notice = None;
                out.commands.push(GameCommand::Stronghold(command));
            }
            ScreenAction::Creation(edit) => self.creation.edit(edit),
            ScreenAction::CreateCharacter => {
                let taken = |slug: &str| party.members().iter().any(|m| m.id.as_str() == slug);
                match self.creation.command(taken) {
                    Ok(command) => {
                        self.creation.awaiting = true;
                        self.notice = None;
                        out.commands.push(GameCommand::Build(command));
                    }
                    Err(error) => self.notice = Some(error.to_string()),
                }
            }
            ScreenAction::LevelUp { member, class_id } => {
                out.commands
                    .push(GameCommand::Build(BuildCommand::LevelUpInClass {
                        member,
                        class_id,
                    }));
            }
            ScreenAction::TakeFeat { member, feat_id } => {
                out.commands
                    .push(GameCommand::Build(BuildCommand::TakeFeat {
                        member,
                        feat_id,
                    }));
            }
            ScreenAction::Save(slot) => out
                .commands
                .push(GameCommand::Save(SaveCommand::Save { slot })),
            ScreenAction::Load(slot) => out
                .commands
                .push(GameCommand::Save(SaveCommand::Load { slot })),
            ScreenAction::DeleteSlot(slot) => {
                self.confirm_delete = None;
                out.commands
                    .push(GameCommand::Save(SaveCommand::Delete { slot }));
            }
        }
        out
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // Tests read checked-in fixtures; a failure is the assertion.
mod tests {
    use super::*;
    use crate::screens::test_support::{rules, test_party};

    #[test]
    fn test_apply_quit_requires_confirmation_first() {
        let rules = rules();
        let party = test_party(&rules);
        let mut state = ScreenState::default();
        assert!(!state.apply(ScreenAction::Quit, &party, false).quit);
        state.apply(ScreenAction::ConfirmQuit(true), &party, false);
        assert!(state.apply(ScreenAction::Quit, &party, true).quit);
        state.apply(ScreenAction::ConfirmQuit(false), &party, false);
        assert!(!state.apply(ScreenAction::Quit, &party, false).quit);
    }

    #[test]
    fn test_apply_with_exploration_and_combat_routes_item_use() {
        let rules = rules();
        let party = test_party(&rules);
        let target = party.lead_member_uid();
        let use_item = ScreenAction::UseItem { index: 2, target };
        let mut state = ScreenState::default();
        let explore = state.apply(use_item.clone(), &party, false);
        assert!(matches!(
            explore.commands.as_slice(),
            [GameCommand::Economy(EconomyCommand::UseItem {
                inventory_index: 2,
                ..
            })]
        ));
        let combat = state.apply(use_item, &party, true);
        assert!(matches!(
            combat.commands.as_slice(),
            [GameCommand::Combat(CombatCommand::UseItem {
                inventory_index: 2,
                target_uid: Some(_)
            })]
        ));
        // Equipping and buying are refused in combat with a notice.
        let refused = state.apply(ScreenAction::Equip { index: 0 }, &party, true);
        assert!(refused.commands.is_empty());
        assert!(state.notice.is_some());
    }

    #[test]
    fn test_observe_with_save_events_tracks_slots_and_reload() {
        let info = |slot: &str| SaveSlotInfo {
            slot: slot.to_string(),
            saved_at: "2026-01-01T00:00:00Z".to_string(),
            area_id: None,
            day: 1,
            party_size: 2,
            version: acrux_protocol::snapshot::SAVE_VERSION,
        };
        let mut state = ScreenState::default();
        state.observe(&GameEvent::Save(SaveEvent::Slots {
            slots: vec![info("a")],
        }));
        state.observe(&GameEvent::Save(SaveEvent::Saved { info: info("b") }));
        assert_eq!(state.slots.len(), 2);
        state.observe(&GameEvent::Save(SaveEvent::Deleted {
            slot: "a".to_string(),
        }));
        assert_eq!(state.slots.len(), 1);
        state.stack.open(Screen::Pause);
        state.observe(&GameEvent::Save(SaveEvent::Loaded {
            slot: "b".to_string(),
            area_id: None,
        }));
        assert_eq!(state.reload_area, Some(None));
        assert!(state.stack.is_empty());
    }

    #[test]
    fn test_character_sheet_tab_action_switches_between_stats_and_bio() {
        let rules = rules();
        let party = test_party(&rules);
        let mut state = ScreenState::default();
        assert_eq!(state.character_sheet_tab, CharacterSheetTab::Stats);

        state.apply(
            ScreenAction::CharacterSheetTab(CharacterSheetTab::Bio),
            &party,
            false,
        );
        assert_eq!(state.character_sheet_tab, CharacterSheetTab::Bio);

        // Switching party members preserves the active character sheet tab.
        if let Some(other) = party.members().get(1) {
            state.apply(ScreenAction::SelectMember(other.uid), &party, false);
            assert_eq!(state.character_sheet_tab, CharacterSheetTab::Bio);
        }

        state.apply(
            ScreenAction::CharacterSheetTab(CharacterSheetTab::Stats),
            &party,
            true,
        );
        assert_eq!(state.character_sheet_tab, CharacterSheetTab::Stats);
    }

    #[test]
    fn test_rotate_portrait_action_updates_yaw_without_sim_commands() {
        let rules = rules();
        let party = test_party(&rules);
        let mut state = ScreenState::default();
        let initial = state.portrait_yaw_rad;

        let outcome = state.apply(ScreenAction::RotatePortrait(0.5), &party, false);
        assert!(outcome.commands.is_empty());
        assert!((state.portrait_yaw_rad - (initial + 0.5)).abs() < 1e-6);

        let reset = state.apply(
            ScreenAction::RotatePortrait(initial - state.portrait_yaw_rad),
            &party,
            true,
        );
        assert!(reset.commands.is_empty());
        assert!(
            (state.portrait_yaw_rad - initial).abs() < 1e-6,
            "got {}, expected {}",
            state.portrait_yaw_rad,
            initial
        );
    }
}
