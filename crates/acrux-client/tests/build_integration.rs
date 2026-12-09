// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Drives the creation wizard and the ability hotbar through their view
//! models against the test campaign, without a window.

#![allow(clippy::expect_used)] // Integration test over checked-in fixtures.

use acrux_client::combat::TurnBar;
use acrux_client::combat::hotbar::{HotbarIntent, HotbarState, intent_for, slot_views};
use acrux_client::screens::{CreationEdit, ScreenAction, ScreenState};
use acrux_domain::config::InputKey;
use acrux_domain::feats::{FeatDatabase, ManeuverKind};
use acrux_domain::party::PartyDefinition;
use acrux_domain::rules::RulesContent;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::combat::CombatCommand;
use acrux_protocol::{GameCommand, GameEvent};
use acrux_sim::{FlatGround, Simulation};
use std::path::PathBuf;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data")
}

fn id(slug: &str) -> ContentId {
    ContentId::new(slug).expect("valid slug")
}

/// Runs a command and feeds the events back to the screens, as the plugin
/// does, until no follow-up command remains.
fn run(sim: &mut Simulation, state: &mut ScreenState, command: GameCommand) -> Vec<GameEvent> {
    let mut all = Vec::new();
    let mut queue = vec![command];
    while let Some(command) = queue.pop() {
        for event in sim.step(command) {
            state.observe(&event);
            queue.extend(state.observe_build(&event));
            all.push(event);
        }
    }
    all
}

#[test]
fn test_wizard_creates_member_and_hotbar_sends_maneuver_command() {
    let mut rules = RulesContent::load_from_dir(&data_dir()).expect("rules load");
    rules.feats = FeatDatabase::from_ron(
        r#"[(id: "brawler", name: "Brawler", maneuver: Some(PowerAttack)),
            (id: "veteran", name: "Veteran", prerequisites: [MinLevel(5)])]"#,
    )
    .expect("feats parse");
    // A party with room for one more member.
    let definition: PartyDefinition = ron::from_str(
        r#"(members: [(id: "a", name: "Ada", model_id: "hero",
            class_id: Some("knight"), race_id: Some("human"))])"#,
    )
    .expect("party parses");
    let mut sim = Simulation::new(3);
    sim.set_rules(rules);
    sim.spawn_party(&definition, WorldPos::ZERO, 0.0, &FlatGround)
        .expect("party spawns");
    let before = sim.party().expect("party").members().len();

    // Walk the wizard: name, race, class, alignment, points, feat.
    let mut state = ScreenState::default();
    let edit = |state: &mut ScreenState, e: CreationEdit| {
        let party = sim.party().expect("party").clone();
        state.apply(ScreenAction::Creation(e), &party, false);
    };
    edit(&mut state, CreationEdit::SetName("Nova Reed".into()));
    edit(&mut state, CreationEdit::SetRace(id("human")));
    edit(&mut state, CreationEdit::SetClass(id("knight")));
    edit(&mut state, CreationEdit::Adjust(0, true));
    edit(&mut state, CreationEdit::SetFeat(Some(id("brawler"))));
    let party = sim.party().expect("party").clone();
    let outcome = state.apply(ScreenAction::CreateCharacter, &party, false);
    assert_eq!(outcome.commands.len(), 1);
    for command in outcome.commands {
        run(&mut sim, &mut state, command);
    }

    let party = sim.party().expect("party");
    assert_eq!(party.members().len(), before + 1);
    let member = party.members().last().expect("new member");
    assert_eq!(member.name, "Nova Reed");
    assert_eq!(member.id.as_str(), "nova_reed");
    let sheet = member.sheet.as_ref().expect("sheet");
    assert!(
        sheet.feats.contains(&id("brawler")),
        "feat taken after creation"
    );
    assert_eq!(
        state.creation,
        acrux_client::screens::CreationDraft::default()
    );

    // The hotbar offers the maneuver and a hover over a hostile sends it.
    let uid = member.uid;
    let known = sim.rules().feats.maneuvers_known(sheet);
    let keys = [
        InputKey::F1,
        InputKey::F2,
        InputKey::F3,
        InputKey::F4,
        InputKey::F5,
    ];
    let bar = TurnBar {
        action: true,
        bonus_action: true,
        reaction: true,
        ..TurnBar::default()
    };
    let slots = slot_views(&known, uid, &HotbarState::default(), Some(&bar), &keys);
    assert_eq!(slots.len(), 1);
    assert!(slots[0].available);
    let foe = EntityUid::new();
    assert_eq!(
        intent_for(slots[0].kind, Some(foe)),
        HotbarIntent::Send(CombatCommand::UseManeuver {
            maneuver: ManeuverKind::PowerAttack,
            target_uid: Some(foe),
        })
    );
}
