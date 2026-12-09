// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Party formation and follow-mode choices.
//!
//! Slot geometry lives in `acrux-nav`.

use serde::{Deserialize, Serialize};

/// Shape companions take around the Lead Character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FormationKind {
    /// Two columns, three ranks.
    #[default]
    Column2x3,
    /// A V trailing the lead.
    Wedge,
    /// A compact rectangle.
    Box,
    /// Wide spacing against area attacks.
    Spread,
}

impl FormationKind {
    /// The next formation in the cycling order.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::formation::FormationKind;
    ///
    /// assert_eq!(FormationKind::Column2x3.next(), FormationKind::Wedge);
    /// assert_eq!(FormationKind::Spread.next(), FormationKind::Column2x3);
    /// ```
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Column2x3 => Self::Wedge,
            Self::Wedge => Self::Box,
            Self::Box => Self::Spread,
            Self::Spread => Self::Column2x3,
        }
    }

    /// Player-facing name.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::formation::FormationKind;
    ///
    /// assert_eq!(FormationKind::Column2x3.label(), "Column");
    /// ```
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Column2x3 => "Column",
            Self::Wedge => "Wedge",
            Self::Box => "Box",
            Self::Spread => "Spread",
        }
    }
}

/// Which companions follow the Lead Character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PartyFollowMode {
    /// Everyone follows in formation.
    #[default]
    FollowAll,
    /// Members marked as held stay put; the rest follow.
    HoldSelected,
    /// Only the Lead Character moves.
    SoloLeader,
}

impl PartyFollowMode {
    /// Whether a companion with the given hold mark follows the lead.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::formation::PartyFollowMode;
    ///
    /// assert!(PartyFollowMode::FollowAll.follows(true));
    /// assert!(!PartyFollowMode::HoldSelected.follows(true));
    /// assert!(!PartyFollowMode::SoloLeader.follows(false));
    /// ```
    #[must_use]
    pub const fn follows(self, held: bool) -> bool {
        match self {
            Self::FollowAll => true,
            Self::HoldSelected => !held,
            Self::SoloLeader => false,
        }
    }

    /// Player-facing name.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::formation::PartyFollowMode;
    ///
    /// assert_eq!(PartyFollowMode::SoloLeader.label(), "Solo");
    /// ```
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::FollowAll => "Grouped",
            Self::HoldSelected => "Hold",
            Self::SoloLeader => "Solo",
        }
    }
}
