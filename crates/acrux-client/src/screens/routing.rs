// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Which management screens are open, and how keys and interactions open them.
//!
//! Everything here is plain data so routing rules (hotkeys, Escape
//! precedence, combat gating) can be tested without a window.

use acrux_domain::npc::NpcFeatures;
use acrux_domain::types::{ContentId, EntityUid};

/// The service an NPC offers through one screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NpcRole {
    /// Buy and sell goods.
    Merchant,
    /// Rest and recover at an inn.
    Inn,
    /// Healing, cures, and resurrection.
    Temple,
    /// Level training and spell tutoring.
    Training,
}

impl NpcRole {
    /// Tab and window title.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::NpcRole;
    ///
    /// assert_eq!(NpcRole::Inn.title(), "Inn");
    /// ```
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Merchant => "Merchant",
            Self::Inn => "Inn",
            Self::Temple => "Temple",
            Self::Training => "Training",
        }
    }
}

/// Every role an NPC offers, in the order its tabs appear.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::{NpcRole, npc_roles};
/// use acrux_domain::npc::NpcFeatures;
///
/// let features = NpcFeatures { is_priest: true, is_trainer: true, ..NpcFeatures::default() };
/// assert_eq!(npc_roles(&features), [NpcRole::Temple, NpcRole::Training]);
/// ```
#[must_use]
pub fn npc_roles(features: &NpcFeatures) -> Vec<NpcRole> {
    [
        (features.is_merchant, NpcRole::Merchant),
        (features.is_innkeeper, NpcRole::Inn),
        (features.is_priest, NpcRole::Temple),
        (features.is_trainer, NpcRole::Training),
    ]
    .into_iter()
    .filter_map(|(offered, role)| offered.then_some(role))
    .collect()
}

/// One management screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    /// Backpack, equipment, and character sheet.
    Inventory,
    /// Known spells.
    SpellBook,
    /// Camp and rest.
    Rest,
    /// Pause menu with save and load.
    Pause,
    /// The title screen shown before play starts.
    Title,
    /// Key bindings.
    Controls,
    /// Character creation wizard.
    Creation,
    /// Multiclass level-up wizard.
    LevelUp,
    /// Stronghold management.
    Stronghold,
    /// Auto journal and quest log.
    Journal,
    /// Full-area automap with fog of war and map pins.
    Automap,
    /// An NPC's merchant, inn, temple, or training screen.
    Npc {
        /// NPC definition in `npcs.ron`.
        npc_id: ContentId,
        /// Which of the NPC's services is showing.
        role: NpcRole,
    },
    /// A container's contents.
    Container {
        /// Runtime identifier of the container interactable.
        uid: EntityUid,
    },
}

impl Screen {
    /// Whether the screen stays usable during tactical combat.
    ///
    /// Only the inventory (item use costs an action), the spellbook (spell
    /// selection), and the pause menu (without saving) remain.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::Screen;
    ///
    /// assert!(Screen::Inventory.allowed_in_combat());
    /// assert!(!Screen::Rest.allowed_in_combat());
    /// ```
    #[must_use]
    pub const fn allowed_in_combat(&self) -> bool {
        matches!(
            self,
            Self::Inventory | Self::SpellBook | Self::Pause | Self::Controls
        )
    }
}

/// The open screens, topmost last.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScreenStack {
    open: Vec<Screen>,
}

impl ScreenStack {
    /// The screen drawn on top.
    #[must_use]
    pub fn top(&self) -> Option<&Screen> {
        self.open.last()
    }

    /// Whether any screen is open.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Open screens from bottom to top.
    #[must_use]
    pub fn screens(&self) -> &[Screen] {
        &self.open
    }

    /// Opens `screen` on top. An equal screen already open moves to the top,
    /// and a different role of the same NPC replaces its tab.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::{Screen, ScreenStack};
    ///
    /// let mut stack = ScreenStack::default();
    /// stack.open(Screen::Inventory);
    /// stack.open(Screen::Rest);
    /// stack.open(Screen::Inventory);
    /// assert_eq!(stack.screens(), [Screen::Rest, Screen::Inventory]);
    /// ```
    pub fn open(&mut self, screen: Screen) {
        self.open.retain(|s| match (s, &screen) {
            (Screen::Npc { npc_id: a, .. }, Screen::Npc { npc_id: b, .. }) => a != b,
            _ => *s != screen,
        });
        self.open.push(screen);
    }

    /// Closes `screen` when it is open, otherwise opens it (hotkey behavior).
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::{Screen, ScreenStack};
    ///
    /// let mut stack = ScreenStack::default();
    /// stack.toggle(Screen::SpellBook);
    /// assert!(!stack.is_empty());
    /// stack.toggle(Screen::SpellBook);
    /// assert!(stack.is_empty());
    /// ```
    pub fn toggle(&mut self, screen: Screen) {
        if self.open.contains(&screen) {
            self.open.retain(|s| *s != screen);
        } else {
            self.open(screen);
        }
    }

    /// Closes `screen` if it is open. An NPC screen closes whatever role it
    /// is showing.
    pub fn close(&mut self, screen: &Screen) {
        self.open.retain(|s| match (s, screen) {
            (Screen::Npc { npc_id: a, .. }, Screen::Npc { npc_id: b, .. }) => a != b,
            _ => s != screen,
        });
    }

    /// Closes and returns the top screen.
    pub fn close_top(&mut self) -> Option<Screen> {
        self.open.pop()
    }

    /// Closes everything.
    pub fn clear(&mut self) {
        self.open.clear();
    }

    /// Closes every screen that cannot be used in tactical combat.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::{Screen, ScreenStack};
    ///
    /// let mut stack = ScreenStack::default();
    /// stack.open(Screen::Rest);
    /// stack.open(Screen::Inventory);
    /// stack.retain_combat_allowed();
    /// assert_eq!(stack.screens(), [Screen::Inventory]);
    /// ```
    pub fn retain_combat_allowed(&mut self) {
        self.open.retain(Screen::allowed_in_combat);
    }
}

/// What Escape does this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscapeAction {
    /// Close the topmost screen.
    CloseTop,
    /// Open the pause menu.
    OpenPause,
    /// Leave the key to the exploration input, which cancels orders.
    PassThrough,
}

/// Decides what Escape does: a screen always closes first, then orders are
/// cancelled, and only with neither does it open the pause menu.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::{EscapeAction, escape_action};
///
/// assert_eq!(escape_action(true, true), EscapeAction::CloseTop);
/// assert_eq!(escape_action(false, true), EscapeAction::PassThrough);
/// assert_eq!(escape_action(false, false), EscapeAction::OpenPause);
/// ```
#[must_use]
pub const fn escape_action(screen_open: bool, orders_active: bool) -> EscapeAction {
    if screen_open {
        EscapeAction::CloseTop
    } else if orders_active {
        EscapeAction::PassThrough
    } else {
        EscapeAction::OpenPause
    }
}

/// A hotkey bound to a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hotkey {
    /// Inventory key.
    Inventory,
    /// Spellbook key.
    SpellBook,
    /// Rest key.
    Rest,
    /// Character creation key.
    Creation,
    /// Level-up key.
    LevelUp,
    /// Stronghold management key.
    Stronghold,
    /// Auto journal key.
    Journal,
    /// Full-area automap key.
    Automap,
}

impl Hotkey {
    /// The screen the key toggles.
    #[must_use]
    pub const fn screen(self) -> Screen {
        match self {
            Self::Inventory => Screen::Inventory,
            Self::SpellBook => Screen::SpellBook,
            Self::Rest => Screen::Rest,
            Self::Creation => Screen::Creation,
            Self::LevelUp => Screen::LevelUp,
            Self::Stronghold => Screen::Stronghold,
            Self::Journal => Screen::Journal,
            Self::Automap => Screen::Automap,
        }
    }
}

/// Applies a hotkey press to the stack, honoring combat gating.
///
/// Returns whether the stack changed.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::{Hotkey, ScreenStack, press_hotkey};
///
/// let mut stack = ScreenStack::default();
/// // Resting is refused in combat; the inventory is not.
/// assert!(!press_hotkey(&mut stack, Hotkey::Rest, true));
/// assert!(press_hotkey(&mut stack, Hotkey::Inventory, true));
/// ```
pub fn press_hotkey(stack: &mut ScreenStack, key: Hotkey, in_combat: bool) -> bool {
    let screen = key.screen();
    if in_combat && !screen.allowed_in_combat() {
        return false;
    }
    stack.toggle(screen);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_escape_action_with_various_states_follows_precedence() {
        let cases = [
            (true, true, EscapeAction::CloseTop),
            (true, false, EscapeAction::CloseTop),
            (false, true, EscapeAction::PassThrough),
            (false, false, EscapeAction::OpenPause),
        ];
        for (screen_open, orders, expected) in cases {
            assert_eq!(escape_action(screen_open, orders), expected);
        }
    }

    #[test]
    fn test_press_hotkey_in_combat_blocks_town_screens_only() {
        let cases = [
            (Hotkey::Inventory, false, true),
            (Hotkey::SpellBook, true, true),
            (Hotkey::Rest, false, true),
            (Hotkey::Rest, true, false),
            (Hotkey::Stronghold, false, true),
            (Hotkey::Stronghold, true, false),
        ];
        for (key, combat, opens) in cases {
            let mut stack = ScreenStack::default();
            assert_eq!(press_hotkey(&mut stack, key, combat), opens, "{key:?}");
            assert_eq!(!stack.is_empty(), opens, "{key:?}");
        }
    }

    #[test]
    fn test_press_hotkey_journal_and_automap_blocked_in_combat() {
        let cases = [
            (Hotkey::Journal, false, true),
            (Hotkey::Journal, true, false),
            (Hotkey::Automap, false, true),
            (Hotkey::Automap, true, false),
        ];
        for (key, combat, opens) in cases {
            let mut stack = ScreenStack::default();
            assert_eq!(press_hotkey(&mut stack, key, combat), opens, "{key:?}");
            assert_eq!(!stack.is_empty(), opens, "{key:?}");
        }
    }

    #[test]
    fn test_screen_stack_open_npc_replaces_role_tab_of_same_npc() {
        let Ok(npc_id) = ContentId::new("smith") else {
            return;
        };
        let mut stack = ScreenStack::default();
        stack.open(Screen::Npc {
            npc_id: npc_id.clone(),
            role: NpcRole::Merchant,
        });
        stack.open(Screen::Npc {
            npc_id: npc_id.clone(),
            role: NpcRole::Training,
        });
        assert_eq!(stack.screens().len(), 1);
        assert_eq!(
            stack.top(),
            Some(&Screen::Npc {
                npc_id,
                role: NpcRole::Training
            })
        );
        stack.retain_combat_allowed();
        assert!(stack.is_empty());
    }
}
