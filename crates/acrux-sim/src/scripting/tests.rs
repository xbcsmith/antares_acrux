// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Hook dispatch exercised through the public command interface.

// Test setup failures should panic loudly; there is nothing to recover to.
#![allow(clippy::expect_used)]

use super::*;
use crate::{ActorSpawn, DoorState, SimInteractable, SimTrigger, SimWaypoint};
use acrux_domain::areas::TriggerShape;
use acrux_domain::dialogue::DialogueCondition;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::party::PartyDefinition;
use acrux_domain::resources::RestDuration;
use acrux_domain::rules::RulesContent;
use acrux_domain::stronghold::StrongholdDefinition;
use acrux_domain::types::WorldPos;
use acrux_protocol::GameCommand;
use acrux_protocol::ScriptNotice;
use acrux_protocol::combat::{CombatCommand, CombatEvent};
use acrux_protocol::economy::EconomyCommand;
use acrux_protocol::script::ServiceKind;
use acrux_protocol::stronghold::StrongholdEvent;
use acrux_script::ScriptLibrary;
use std::collections::BTreeMap;

fn id(slug: &str) -> ContentId {
    ContentId::new(slug).expect("test slug is valid")
}

fn rules(imp_spawn_script: &str) -> RulesContent {
    RulesContent {
        classes: acrux_domain::classes::ClassDatabase::from_ron(
            r#"[(id: "knight", name: "Knight", hit_die: 10)]"#,
        )
        .expect("classes"),
        races: acrux_domain::races::RaceDatabase::from_ron(r#"[(id: "human", name: "Human")]"#)
            .expect("races"),
        items: acrux_domain::items::ItemDatabase::from_ron(
            r#"[
            (id: "ration", name: "Ration", item_type: Consumable((effect: IsFood(1))), base_cost: 2),
            (id: "potion", name: "Potion", item_type: Consumable((effect: HealHp(10))), base_cost: 20,
             scripts: { OnUsed: "probe" }),
            ]"#,
        )
        .expect("items"),
        quests: acrux_domain::quest::QuestDatabase::from_ron_str(
            r#"[(id: "q", name: "Q", stages: [(name: "A", objectives: [TalkToNpc(npc_id: "elder")])])]"#,
        )
        .expect("quests"),
        monsters: acrux_domain::combat::monster::MonsterDatabase::from_ron_str(&format!(
            r#"[(id: "imp", name: "Imp", model_id: "imp", level: 1, max_hp: 5, armor_class: 10,
                attacks: [(name: "Claw", damage: (count: 1, sides: 4, bonus: 0), attack_bonus: 0)],
                scripts: {{ OnSpawn: "{imp_spawn_script}" }})]"#
        ))
        .expect("monsters"),
        ..RulesContent::default()
    }
}

fn library(scripts: &[(&str, &str)]) -> ScriptLibrary {
    let mut library = ScriptLibrary::new();
    for (name, source) in scripts {
        library.compile(id(name), source).expect("script compiles");
    }
    library
}

/// A script that records every hook it receives as a flag named after it.
fn probe_source() -> String {
    ScriptHook::ALL
        .iter()
        .map(|h| {
            let name = h.function_name();
            format!("fn {name}(ctx, event) {{ ctx.set_flag(\"{name}\", true); }}\n")
        })
        .collect()
}

struct Fx {
    sim: Simulation,
    lead: EntityUid,
}

impl Fx {
    fn new(seed: u64, imp_spawn: &str, scripts: &[(&str, &str)]) -> Self {
        let def: PartyDefinition = ron::from_str(
            r#"(members: [
            (id: "roland", name: "Roland", model_id: "hero", starting_gold: 10,
             class_id: Some("knight"), race_id: Some("human"))])"#,
        )
        .expect("party");
        let mut sim = Simulation::new(seed);
        sim.set_rules(rules(imp_spawn));
        sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)
            .expect("party spawns");
        sim.set_script_library(library(scripts));
        let at = |x, z| SimWaypoint {
            position: WorldPos::from_xyz(x, 0.0, z),
            yaw_rad: 0.0,
        };
        sim.set_area_markers(
            BTreeMap::from([(id("spawn_pt"), at(5.0, 5.0))]),
            vec![SimTrigger {
                id: id("plate"),
                position: WorldPos::from_xyz(0.0, 0.0, 50.0),
                shape: TriggerShape::Sphere { radius: 2.0 },
            }],
        );
        let lead = sim.party().expect("spawned").lead_member_uid();
        if let Some(sheet) = sim
            .party
            .as_mut()
            .and_then(|p| p.members_mut()[0].sheet.as_mut())
        {
            sheet.inventory.add(id("ration"), 0).expect("room");
        }
        Self { sim, lead }
    }

    fn probed() -> Self {
        Self::new(1, "probe", &[("probe", &probe_source())])
    }

    fn step(&mut self, command: GameCommand) -> Vec<GameEvent> {
        self.sim.step(command)
    }

    fn bind(&mut self, subject: ScriptSubject, hook: ScriptHook) -> Vec<GameEvent> {
        self.sim
            .bind_scripts(subject, ScriptBindings::new([(hook, id("probe"))]))
    }

    fn move_lead(&mut self, x: f32, z: f32) {
        let target = WorldPos::from_xyz(x, 0.0, z);
        self.step(GameCommand::MoveEntity {
            entity_uid: self.lead,
            target,
        });
        self.step(GameCommand::Advance { delta_secs: 0.05 });
    }

    fn door(&mut self, locked: bool, tag: &str) -> EntityUid {
        let uid = self.sim.register_interactable(SimInteractable {
            name: "Gate".to_string(),
            kind: InteractableKind::Door,
            position: WorldPos::ZERO,
            radius_m: 2.0,
        });
        assert!(self.sim.register_door(
            uid,
            DoorState {
                open: false,
                locked
            }
        ));
        self.sim.set_tag(uid, id(tag));
        uid
    }

    fn actor(&mut self, kind: ActorKind, tag: &str) -> EntityUid {
        let uid = self.sim.register_interactable(SimInteractable {
            name: "Guard".to_string(),
            kind: kind.into(),
            position: WorldPos::ZERO,
            radius_m: 2.0,
        });
        assert!(self.sim.register_actor(
            uid,
            ActorSpawn {
                kind,
                position: WorldPos::ZERO,
                yaw_rad: 0.0,
                profile: Default::default(),
                route: Vec::new(),
                triggers: vec![id("plate")],
            },
        ));
        self.sim.set_tag(uid, id(tag));
        uid
    }

    fn flag(&self, name: &str) -> bool {
        self.sim.flags().get(name)
    }
}

fn failures(events: &[GameEvent]) -> Vec<(&ContentId, Option<ScriptHook>, &str)> {
    events
        .iter()
        .filter_map(|e| match e {
            GameEvent::Script(ScriptNotice::Failed {
                script,
                hook,
                message,
            }) => Some((script, *hook, message.as_str())),
            _ => None,
        })
        .collect()
}

fn barks(events: &[GameEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            GameEvent::Script(ScriptNotice::Bark { text, .. }) => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn load(fx: &mut Fx, area: &str) -> Vec<GameEvent> {
    fx.step(GameCommand::LoadArea { area_id: id(area) })
}

fn interact(fx: &mut Fx, uid: EntityUid) -> Vec<GameEvent> {
    fx.step(GameCommand::Interact { target_uid: uid })
}

fn area(name: &str) -> ScriptSubject {
    ScriptSubject::Area(id(name))
}

type Scenario = fn(&mut Fx) -> Vec<GameEvent>;

#[test]
fn test_dispatch_non_combat_hooks_fire_from_their_real_trigger() {
    use ScriptHook as H;
    let scenarios: [(&str, H, Scenario); 13] = [
        ("area enter", H::OnAreaEnter, |fx| {
            fx.bind(area("village"), H::OnAreaEnter);
            load(fx, "village")
        }),
        ("area exit", H::OnAreaExit, |fx| {
            fx.bind(area("village"), H::OnAreaExit);
            load(fx, "village");
            load(fx, "crypt")
        }),
        ("trigger enter", H::OnTriggerEnter, |fx| {
            fx.bind(ScriptSubject::Trigger(id("plate")), H::OnTriggerEnter);
            fx.move_lead(0.0, 50.0);
            Vec::new()
        }),
        ("trigger exit", H::OnTriggerExit, |fx| {
            fx.bind(ScriptSubject::Trigger(id("plate")), H::OnTriggerExit);
            fx.move_lead(0.0, 50.0);
            fx.move_lead(0.0, 0.0);
            Vec::new()
        }),
        ("heartbeat", H::OnHeartbeat, |fx| {
            let uid = fx.actor(ActorKind::Npc, "guard");
            fx.bind(ScriptSubject::Entity(uid), H::OnHeartbeat);
            let mut events = Vec::new();
            for _ in 0..25 {
                events.extend(fx.step(GameCommand::Advance { delta_secs: 0.25 }));
            }
            events
        }),
        ("spawn", H::OnSpawn, |fx| {
            let uid = fx.actor(ActorKind::Npc, "guard");
            fx.bind(ScriptSubject::Entity(uid), H::OnSpawn)
        }),
        ("perception", H::OnPerception, |fx| {
            let uid = fx.actor(ActorKind::Monster, "guard");
            fx.bind(ScriptSubject::Entity(uid), H::OnPerception);
            fx.move_lead(0.0, 50.0);
            Vec::new()
        }),
        ("dialogue start", H::OnDialogueStart, |fx| {
            let uid = fx.actor(ActorKind::Npc, "guard");
            fx.bind(ScriptSubject::Entity(uid), H::OnDialogueStart);
            interact(fx, uid)
        }),
        ("used door", H::OnUsed, |fx| {
            let uid = fx.door(false, "gate");
            fx.bind(ScriptSubject::Entity(uid), H::OnUsed);
            interact(fx, uid)
        }),
        ("used item", H::OnUsed, |fx| {
            if let Some(sheet) = fx
                .sim
                .party
                .as_mut()
                .and_then(|p| p.members_mut()[0].sheet.as_mut())
            {
                sheet.inventory.add(id("potion"), 0).expect("room");
            }
            let (member, index) = {
                let member = fx
                    .sim
                    .party()
                    .and_then(|p| p.member(fx.lead))
                    .expect("lead");
                let sheet = member.sheet.as_ref().expect("sheet");
                (
                    member.uid,
                    sheet.inventory.position(&id("potion")).expect("potion"),
                )
            };
            fx.step(GameCommand::Economy(EconomyCommand::UseItem {
                member,
                inventory_index: index,
                target: member,
            }))
        }),
        ("lock tamper", H::OnLockTamper, |fx| {
            let uid = fx.door(true, "gate");
            fx.bind(ScriptSubject::Entity(uid), H::OnLockTamper);
            interact(fx, uid)
        }),
        ("rest", H::OnRest, |fx| {
            fx.bind(area("village"), H::OnRest);
            load(fx, "village");
            fx.step(GameCommand::Economy(EconomyCommand::Rest {
                duration: RestDuration::Short,
            }))
        }),
        ("area bindings survive clear_area", H::OnAreaEnter, |fx| {
            fx.bind(area("village"), H::OnAreaEnter);
            fx.sim.clear_area();
            load(fx, "village")
        }),
    ];
    for (label, hook, scenario) in scenarios {
        let mut fx = Fx::probed();
        let events = scenario(&mut fx);
        assert!(
            failures(&events).is_empty(),
            "{label}: {:?}",
            failures(&events)
        );
        assert!(
            fx.flag(hook.function_name()),
            "{label}: {hook:?} did not fire"
        );
    }
}

fn data_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data")
}

#[test]
fn test_dispatch_combat_hooks_fire_from_a_real_fight() {
    let mut sim = Simulation::new(11);
    sim.set_rules(RulesContent::load_from_dir(&data_dir()).expect("rules"));
    let def = PartyDefinition::load_from_file(&data_dir().join("characters.ron")).expect("party");
    sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)
        .expect("party spawns");
    sim.set_script_library(library(&[("probe", &probe_source())]));
    let roland = sim.party().expect("spawned").members()[0].uid;
    let goblin = sim.register_interactable(SimInteractable {
        name: "Goblin".to_string(),
        kind: InteractableKind::Monster,
        position: WorldPos::from_xyz(1.0, 0.0, 0.0),
        radius_m: 1.0,
    });
    sim.register_actor(
        goblin,
        ActorSpawn {
            kind: ActorKind::Monster,
            position: WorldPos::from_xyz(1.0, 0.0, 0.0),
            yaw_rad: 0.0,
            profile: Default::default(),
            route: Vec::new(),
            triggers: Vec::new(),
        },
    );
    assert!(sim.bind_monster(goblin, id("goblin")));
    let probe = |hook| ScriptBindings::new([(hook, id("probe"))]);
    sim.bind_scripts(ScriptSubject::Entity(goblin), probe(ScriptHook::OnDamaged));
    sim.bind_scripts(ScriptSubject::Entity(goblin), probe(ScriptHook::OnDeath));
    sim.register_area_scripts(id("crypt"), probe(ScriptHook::OnCombatRoundEnd));
    sim.step(GameCommand::LoadArea {
        area_id: id("crypt"),
    });

    sim.step(GameCommand::Combat(CombatCommand::Start {
        hostiles: vec![goblin],
    }));
    // Play out round one so the first round-end hook fires.
    for _ in 0..30 {
        if sim.combat_round() != Some(1) {
            break;
        }
        sim.step(GameCommand::Combat(CombatCommand::EndTurn));
    }
    assert!(sim.flags().get("on_combat_round_end"), "round end");

    // Wound the goblin badly, then strike on Roland's own fresh turns.
    sim.combat.monsters.get_mut(&goblin).expect("bound").hp = 1;
    let mut ended = false;
    for _ in 0..80 {
        let Some(encounter) = sim.combat.encounter.as_mut() else {
            break;
        };
        if let Some(index) = encounter.order.iter().position(|e| e.uid == roland) {
            encounter.current = index;
        }
        sim.begin_turn(&mut Vec::new());
        sim.set_position(roland, WorldPos::ZERO);
        sim.set_position(goblin, WorldPos::from_xyz(1.0, 0.0, 0.0));
        let events = sim.step(GameCommand::Combat(CombatCommand::Attack {
            target_uid: goblin,
        }));
        ended |= events
            .iter()
            .any(|e| matches!(e, GameEvent::Combat(CombatEvent::Ended { .. })));
        if ended {
            break;
        }
    }
    assert!(ended, "fight never ended");
    assert!(sim.flags().get("on_damaged"), "damaged");
    assert!(sim.flags().get("on_death"), "death");
}

#[test]
fn test_dispatch_failing_script_with_various_faults_reports_and_carries_on() {
    let cases = [
        ("runaway loop", "fn on_used(ctx, event) { loop {} }"),
        (
            "runtime error",
            r#"fn on_used(ctx, event) { throw "boom"; }"#,
        ),
        ("missing function", "fn other(ctx, event) {}"),
    ];
    for (label, source) in cases {
        let mut fx = Fx::new(1, "probe", &[("probe", source)]);
        let door = fx.door(false, "gate");
        fx.bind(ScriptSubject::Entity(door), ScriptHook::OnUsed);
        let events = interact(&mut fx, door);
        let found = failures(&events);
        assert_eq!(found.len(), 1, "{label}: {events:?}");
        assert_eq!(found[0].1, Some(ScriptHook::OnUsed), "{label}");
        let before = fx.sim.time;
        for _ in 0..240 {
            fx.step(GameCommand::Advance { delta_secs: 0.25 });
        }
        assert_ne!(fx.sim.time, before, "{label}: simulation stalled");
    }
    // A hook bound to a script the library never loaded.
    let mut fx = Fx::new(1, "probe", &[]);
    let door = fx.door(false, "gate");
    fx.bind(ScriptSubject::Entity(door), ScriptHook::OnUsed);
    assert_eq!(failures(&interact(&mut fx, door)).len(), 1);
}

const EFFECTS: &str = r#"
fn act(ctx) {
    ctx.bark("guard", "hello");
    ctx.set_flag("done", true);
    ctx.give_item("potion", 2);
    ctx.give_gold(7);
    ctx.start_quest("q");
    ctx.set_door_locked("gate", true);
    ctx.despawn_actor("guard");
    ctx.spawn_actor("imp", "spawn_pt", "imp1");
    ctx.give_item("ghost", 1);
    ctx.set_flag("after_failure", true);
}
"#;

#[test]
fn test_run_dialogue_script_applies_every_effect_and_survives_a_bad_command() {
    let mut fx = Fx::new(
        1,
        "probe",
        &[("probe", &probe_source()), ("effects", EFFECTS)],
    );
    let door = fx.door(false, "gate");
    let guard = fx.actor(ActorKind::Npc, "guard");
    let events = fx.sim.run_dialogue_script(&id("effects"), "act");

    assert!(fx.flag("done") && fx.flag("after_failure"));
    let potions = fx
        .sim
        .party()
        .and_then(|p| p.member(fx.lead))
        .and_then(|m| m.sheet.as_ref())
        .map(|s| {
            s.inventory
                .items
                .iter()
                .filter(|i| i.item_id == id("potion"))
                .count()
        });
    assert_eq!(potions, Some(2));
    assert_eq!(fx.sim.party().map(|p| p.gold), Some(17));
    assert!(fx.sim.quest_log().is_active(&id("q")));
    assert_eq!(fx.sim.door_state(door).map(|d| d.locked), Some(true));
    assert!(fx.sim.actor(guard).is_none());
    assert!(fx.sim.uid_for_tag(&id("guard")).is_none());
    let imp = fx.sim.uid_for_tag(&id("imp1")).expect("imp tagged");
    assert!(
        fx.sim
            .actor(imp)
            .is_some_and(|a| a.kind == ActorKind::Monster)
    );
    assert!(fx.flag("on_spawn"), "spawned imp fires its OnSpawn");
    assert_eq!(barks(&events), ["hello"]);
    let found = failures(&events);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].2.contains("ghost"));
}

#[test]
fn test_dispatch_hook_reads_stronghold_tier_and_announces_a_siege() {
    const HERALD: &str = r#"
    fn on_used(ctx, event) {
        ctx.bark("x", `${ctx.stronghold_tier()} ${ctx.stronghold_tier("gate")}`);
        ctx.trigger_siege("raid");
        ctx.trigger_siege();
    }"#;
    let mut fx = Fx::new(1, "probe", &[("probe", HERALD)]);
    let mut rules = fx.sim.rules().clone();
    rules.stronghold = Some(
        StrongholdDefinition::from_ron(
            r#"(id: "keep", name: "Keep", kind: "keep", hub_area: "hub",
            building_slots: [(id: "gate", name: "Gate", position: ((0.0, 0.0, 9.0)),
                ruined_model_id: "ruin",
                tiers: [(name: "Timber Gate", model_id: "t1", gold_cost: 100)])],
            sieges: [(id: "raid", name: "Raid", strength: 10, warning_days: 2,
                attackers: [(monster_id: "imp", position: ((0.0, 0.0, 14.0)))])])"#,
        )
        .expect("stronghold"),
    );
    fx.sim.set_rules(rules);
    fx.sim.stronghold.tiers.insert(id("gate"), 1);
    let door = fx.door(false, "gate");
    fx.bind(ScriptSubject::Entity(door), ScriptHook::OnUsed);

    let events = interact(&mut fx, door);

    assert_eq!(barks(&events), ["1 1"]);
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::Stronghold(StrongholdEvent::SiegeAnnounced { siege_id, .. })
            if *siege_id == id("raid")
    )));
    // The second trigger is refused and reported like any bad command.
    let found = failures(&events);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].2.contains("already under way"));
}

#[test]
fn test_dispatch_with_seeds_replays_rolls_identically() {
    const ROLLS: &str = r#"
    fn on_used(ctx, event) {
        let s = "";
        for i in 0..32 { s += if ctx.roll_skill_check("perception", 11) { "1" } else { "0" }; }
        ctx.bark("x", s);
    }"#;
    let run = |seed| {
        let mut fx = Fx::new(seed, "probe", &[("probe", ROLLS)]);
        let door = fx.door(false, "gate");
        fx.bind(ScriptSubject::Entity(door), ScriptHook::OnUsed);
        let events = interact(&mut fx, door);
        barks(&events)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    // (seed a, seed b, expect same rolls)
    for (a, b, same) in [(5, 5, true), (5, 6, false)] {
        let (first, second) = (run(a), run(b));
        assert_eq!(first.len(), 1);
        assert_eq!(first == second, same, "seeds {a} and {b}");
    }
}

#[test]
fn test_dispatch_with_self_spawning_scripts_cuts_the_chain_off() {
    // (spawns per hook, expected message fragment)
    let cases = [(1, "deeper than"), (3, "script calls")];
    for (fan_out, expected) in cases {
        let chain = format!(
            r#"fn on_spawn(ctx, event) {{ {} }}"#,
            r#"ctx.spawn_actor("imp", "spawn_pt");"#.repeat(fan_out)
        );
        let mut fx = Fx::new(
            1,
            "chain",
            &[
                ("chain", &chain),
                (
                    "start",
                    "fn act(ctx) { ctx.spawn_actor(\"imp\", \"spawn_pt\"); }",
                ),
            ],
        );
        let events = fx.sim.run_dialogue_script(&id("start"), "act");
        let found = failures(&events);
        assert!(
            found.iter().any(|f| f.2.contains(expected)),
            "fan-out {fan_out}: {found:?}"
        );
        assert!(fx.sim.actor_uids().count() <= MAX_HOOK_CALLS * fan_out + 1);
        fx.step(GameCommand::Advance { delta_secs: 0.25 });
    }
}

#[test]
fn test_script_condition_with_various_scripts_fails_closed() {
    const COND: &str = r#"
    fn ready(ctx) { ctx.get_flag("ready") }
    fn broken(ctx) { throw "no" }
    "#;
    let mut fx = Fx::new(1, "probe", &[("cond", COND)]);
    // (script, function, flag set, script_condition result when it runs)
    let cases = [
        ("cond", "ready", false, Some(false)),
        ("cond", "ready", true, Some(true)),
        ("cond", "broken", true, None),
        ("cond", "absent", true, None),
        ("nowhere", "ready", true, None),
    ];
    for (script, function, flag, expected) in cases {
        fx.sim.flags_mut().set("ready", flag);
        let condition = DialogueCondition::Script {
            script_id: id(script),
            function: function.to_string(),
        };
        let view = SimDialogueContext::new(&fx.sim);
        let label = format!("{script}.{function} flag {flag}");
        assert_eq!(
            fx.sim.script_condition(&id(script), function).ok(),
            expected,
            "{label}"
        );
        assert_eq!(
            condition.evaluate(&view),
            expected.unwrap_or(false),
            "{label}"
        );
    }
}

#[test]
fn test_apply_dialogue_actions_with_mixed_actions_applies_or_rejects() {
    let ping = r#"fn on_event(ctx) { ctx.set_flag("pinged", true); }"#;
    let mut fx = Fx::new(1, "probe", &[("effects", EFFECTS), ("ping", ping)]);
    fx.door(false, "gate");
    fx.actor(ActorKind::Npc, "guard");
    let actions = [
        DialogueAction::TriggerEvent("ping".to_string()),
        DialogueAction::SetFlag {
            flag: "met".to_string(),
            value: true,
        },
        DialogueAction::GiveGold(5),
        DialogueAction::TakeGold(1000),
        DialogueAction::OpenMerchant(id("smith")),
        DialogueAction::Script {
            script_id: id("effects"),
            function: "act".to_string(),
        },
    ];
    let events = fx.sim.apply_dialogue_actions(&actions);
    assert!(fx.flag("met") && fx.flag("done") && fx.flag("pinged"));
    assert_eq!(fx.sim.party().map(|p| p.gold), Some(22));
    let rejections = events
        .iter()
        .filter(|e| matches!(e, GameEvent::CommandRejected { .. }))
        .count();
    assert_eq!(rejections, 1);
}

#[test]
fn test_dialogue_service_actions_emit_expected_service_kind() {
    let mut fx = Fx::new(1, "probe", &[]);
    let cases = [
        (
            "OpenInn",
            DialogueAction::OpenInn(id("innkeeper_mara")),
            id("innkeeper_mara"),
            ServiceKind::Inn,
        ),
        (
            "OpenMerchant",
            DialogueAction::OpenMerchant(id("smith_oren")),
            id("smith_oren"),
            ServiceKind::Merchant,
        ),
        (
            "OpenTemple",
            DialogueAction::OpenTemple(id("priest_halden")),
            id("priest_halden"),
            ServiceKind::Temple,
        ),
        (
            "OpenTraining",
            DialogueAction::OpenTraining(id("master_ilse")),
            id("master_ilse"),
            ServiceKind::Training,
        ),
        (
            "OpenSkillTraining",
            DialogueAction::OpenSkillTraining(id("master_ilse")),
            id("master_ilse"),
            ServiceKind::Training,
        ),
    ];

    for (label, action, expected_npc, expected_service) in cases {
        let events = fx.sim.apply_dialogue_actions(&[action]);
        assert_eq!(
            events,
            vec![GameEvent::Script(ScriptNotice::ServiceRequested {
                npc_id: expected_npc,
                service: expected_service,
            })],
            "{label}"
        );
    }
}
