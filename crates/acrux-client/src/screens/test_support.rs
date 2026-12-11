// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Fixtures for unit tests: the checked-in test campaign's rules and party.

#![allow(clippy::expect_used)] // Test fixtures: a missing file should fail loudly.

use acrux_domain::party::{Party, PartyDefinition};
use acrux_domain::rules::RulesContent;
use acrux_domain::types::WorldPos;
use std::path::PathBuf;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data")
}

/// Rules content of `data/test_campaign`.
pub(crate) fn rules() -> RulesContent {
    RulesContent::load_from_dir(&data_dir()).expect("test campaign rules load")
}

/// The test campaign's authored party.
pub(crate) fn test_party_definition() -> PartyDefinition {
    PartyDefinition::load_from_file(&data_dir().join("characters.ron"))
        .expect("test campaign party loads")
}

/// The test campaign party with RPG sheets attached.
pub(crate) fn test_party(rules: &RulesContent) -> Party {
    let definition = test_party_definition();
    let mut party = Party::spawn(&definition, WorldPos::ZERO, 0.0).expect("party spawns");
    party
        .attach_sheets(&definition, rules)
        .expect("sheets attach");
    party
}
