// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Combat rules exercised through the public command interface.

use crate::movement::MovementWorld;
use crate::{ActorSpawn, FlatGround, SimInteractable, Simulation};
use acrux_domain::conditions::{ActiveCondition, ConditionDuration};
use acrux_domain::interaction::{ActorKind, InteractableKind};
use acrux_domain::inventory::{EquipSlot, InventorySlot};
use acrux_domain::party::PartyDefinition;
use acrux_domain::rules::RulesContent;
use acrux_domain::stats::AttributePair16;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::combat::{CombatCommand, CombatEvent, CombatOutcome, SpellAim};
use acrux_protocol::{GameCommand, GameEvent};
use std::path::Path;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Open ground with an optional slope (`y = slope * z`) and a low wall that
/// blocks sight to anything lower than `wall_height`.
#[derive(Clone, Copy)]
struct Ground {
    slope: f32,
    wall_height: f32,
}

impl MovementWorld for Ground {
    fn resolve_step(&self, _from: WorldPos, x: f32, z: f32) -> Option<WorldPos> {
        Some(WorldPos::from_xyz(x, self.slope * z, z))
    }

    fn has_line_of_sight(&self, _from: WorldPos, to: WorldPos) -> bool {
        to.y() > self.wall_height
    }
}

const FLAT: Ground = Ground {
    slope: 0.0,
    wall_height: -1.0,
};

fn id(slug: &str) -> Result<ContentId, Box<dyn std::error::Error>> {
    Ok(ContentId::new(slug)?)
}

fn data_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data")
}

struct Scene {
    sim: Simulation,
    party: Vec<EntityUid>,
    foes: Vec<EntityUid>,
}

/// The six test heroes at the origin and one goblin per position, unstarted.
fn scene(goblins: &[WorldPos]) -> Result<Scene, Box<dyn std::error::Error>> {
    let mut sim = Simulation::new(11);
    sim.set_rules(RulesContent::load_from_dir(&data_dir())?);
    let def = PartyDefinition::load_from_file(&data_dir().join("characters.ron"))?;
    sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)?;
    let party: Vec<EntityUid> = sim
        .party()
        .ok_or("no party")?
        .members()
        .iter()
        .map(|m| m.uid)
        .collect();
    let mut foes = Vec::new();
    for position in goblins {
        let uid = sim.register_interactable(SimInteractable {
            name: "Goblin".to_string(),
            kind: InteractableKind::Monster,
            position: *position,
            radius_m: 1.0,
        });
        sim.register_actor(
            uid,
            ActorSpawn {
                kind: ActorKind::Monster,
                position: *position,
                yaw_rad: 0.0,
                profile: Default::default(),
                route: Vec::new(),
                triggers: Vec::new(),
            },
        );
        assert!(sim.bind_monster(uid, id("goblin")?));
        foes.push(uid);
    }
    Ok(Scene { sim, party, foes })
}

impl Scene {
    fn put(&mut self, uid: EntityUid, x: f32, y: f32, z: f32) {
        self.sim.set_position(uid, WorldPos::from_xyz(x, y, z));
    }

    /// Starts the encounter with `hostiles`, then hands `uid` a fresh turn.
    fn start_with_turn(&mut self, hostiles: &[EntityUid], uid: EntityUid) {
        self.sim.step(GameCommand::Combat(CombatCommand::Start {
            hostiles: hostiles.to_vec(),
        }));
        self.give_turn(uid);
    }

    fn give_turn(&mut self, uid: EntityUid) {
        if let Some(encounter) = self.sim.combat.encounter.as_mut()
            && let Some(index) = encounter.order.iter().position(|e| e.uid == uid)
        {
            encounter.current = index;
        }
        self.sim.begin_turn(&mut Vec::new());
    }

    fn run(&mut self, world: &dyn MovementWorld, command: CombatCommand) -> Vec<GameEvent> {
        self.sim
            .step_with_world(GameCommand::Combat(command), world)
    }
}

fn combat_events(events: &[GameEvent]) -> Vec<&CombatEvent> {
    events
        .iter()
        .filter_map(|e| match e {
            GameEvent::Combat(c) => Some(c),
            _ => None,
        })
        .collect()
}

fn equip(scene: &mut Scene, uid: EntityUid, item: &str) -> TestResult {
    let item_id = id(item)?;
    let party = scene.sim.party.as_mut().ok_or("no party")?;
    let sheet = party
        .members_mut()
        .iter_mut()
        .find(|m| m.uid == uid)
        .and_then(|m| m.sheet.as_mut())
        .ok_or("no sheet")?;
    sheet.equipment.put(
        EquipSlot::Weapon,
        InventorySlot {
            item_id,
            charges: 0,
        },
    );
    Ok(())
}

#[test]
fn test_move_with_slope_and_budget_deducts_and_truncates() -> TestResult {
    // (ground, target z, expect cut short)
    let cases = [
        (FLAT, 6.0, false),
        (FLAT, 20.0, true),
        (Ground { slope: 1.0, ..FLAT }, 6.0, true),
    ];
    for (ground, z, cut_short) in cases {
        let mut s = scene(&[WorldPos::from_xyz(60.0, 0.0, 0.0)])?;
        let (roland, goblin) = (s.party[0], s.foes[0]);
        s.start_with_turn(&[goblin], roland);
        s.put(roland, 0.0, 0.0, 0.0);
        s.put(goblin, 60.0, 0.0, 0.0);
        let events = s.run(
            &ground,
            CombatCommand::Move {
                target: WorldPos::from_xyz(0.0, ground.slope * z, z),
            },
        );
        let moved = combat_events(&events)
            .into_iter()
            .find_map(|e| match e {
                CombatEvent::Moved {
                    spent_m, truncated, ..
                } => Some((*spent_m, *truncated)),
                _ => None,
            })
            .ok_or("no Moved event")?;
        assert_eq!(moved.1, cut_short, "slope {} z {z}", ground.slope);
        assert!(moved.0 <= 9.0 + 1e-3, "spent {} over budget", moved.0);
        let left = s.sim.turn_resources(roland).ok_or("no turn")?;
        assert!((left.remaining_movement_m() - (9.0 - moved.0)).abs() < 1e-3);
    }
    Ok(())
}

#[test]
fn test_move_away_from_melee_provokes_unless_disengaged() -> TestResult {
    for (disengage, expect_attack) in [(false, true), (true, false)] {
        let mut s = scene(&[WorldPos::from_xyz(1.0, 0.0, 0.0)])?;
        let (roland, goblin) = (s.party[0], s.foes[0]);
        s.start_with_turn(&[goblin], roland);
        s.put(roland, 0.0, 0.0, 0.0);
        s.put(goblin, 1.0, 0.0, 0.0);
        if disengage {
            s.run(&FLAT, CombatCommand::Disengage);
        }
        let events = s.run(
            &FLAT,
            CombatCommand::Move {
                target: WorldPos::from_xyz(-6.0, 0.0, 0.0),
            },
        );
        let provoked = combat_events(&events).iter().any(
            |e| matches!(e, CombatEvent::OpportunityAttack { attacker, .. } if *attacker == goblin),
        );
        assert_eq!(provoked, expect_attack, "disengage {disengage}");
        let reaction = s.sim.turn_resources(goblin).is_some_and(|t| t.reaction);
        assert_eq!(
            reaction, !expect_attack,
            "reaction spent only when it struck"
        );
    }
    Ok(())
}

#[test]
fn test_attack_with_cover_and_elevation_reports_modifiers() -> TestResult {
    // (wall height, attacker y, expected cover bonus, expected elevation bonus, rejected)
    let cases = [
        (-1.0, 3.0, 0, 2, false),
        (-1.0, 1.0, 0, 0, false),
        (0.6, 0.0, 2, 0, false),
        (10.0, 0.0, 0, 0, true),
    ];
    for (wall_height, y, cover, elevation, rejected) in cases {
        let ground = Ground {
            slope: 0.0,
            wall_height,
        };
        let mut s = scene(&[WorldPos::from_xyz(6.0, 0.0, 0.0)])?;
        let (wren, goblin) = (s.party[1], s.foes[0]);
        equip(&mut s, wren, "short_bow")?;
        s.start_with_turn(&[goblin], wren);
        s.put(wren, 0.0, y, 0.0);
        s.put(goblin, 6.0, 0.0, 0.0);
        let events = s.run(&ground, CombatCommand::Attack { target_uid: goblin });
        let resolved = combat_events(&events).into_iter().find_map(|e| match e {
            CombatEvent::AttackResolved {
                cover_bonus,
                elevation_bonus,
                ..
            } => Some((*cover_bonus, *elevation_bonus)),
            _ => None,
        });
        if rejected {
            assert!(resolved.is_none(), "walled-off target was attacked");
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, GameEvent::CommandRejected { .. }))
            );
        } else {
            assert_eq!(
                resolved,
                Some((cover, elevation)),
                "wall {wall_height} y {y}"
            );
        }
    }
    Ok(())
}

#[test]
fn test_cast_area_spell_hits_only_creatures_inside_shape() -> TestResult {
    let at = |x| WorldPos::from_xyz(x, 0.0, 0.0);
    let mut s = scene(&[at(10.0), at(12.0), at(30.0)])?;
    let (ilvara, foes) = (s.party[3], s.foes.clone());
    {
        let party = s.sim.party.as_mut().ok_or("no party")?;
        let sheet = party
            .members_mut()
            .iter_mut()
            .find(|m| m.uid == ilvara)
            .and_then(|m| m.sheet.as_mut())
            .ok_or("no sheet")?;
        sheet.level = 5;
        sheet.sp = AttributePair16::new(30);
        sheet.known_spells.insert(id("fireball")?);
    }
    s.start_with_turn(&foes, ilvara);
    s.put(ilvara, 0.0, 0.0, 0.0);
    for (uid, x) in foes.iter().zip([10.0, 12.0, 30.0]) {
        s.put(*uid, x, 0.0, 0.0);
    }
    let events = s.run(
        &FLAT,
        CombatCommand::CastSpell {
            spell_id: id("fireball")?,
            aim: SpellAim::Entity(foes[0]),
            metamagic: Vec::new(),
        },
    );
    let hit: Vec<EntityUid> = combat_events(&events)
        .into_iter()
        .find_map(|e| match e {
            CombatEvent::SpellCast { results, .. } => {
                Some(results.iter().map(|(uid, _)| *uid).collect())
            }
            _ => None,
        })
        .ok_or("no SpellCast event")?;
    assert_eq!(hit.len(), 2);
    assert!(hit.contains(&foes[0]) && hit.contains(&foes[1]) && !hit.contains(&foes[2]));
    Ok(())
}

#[test]
fn test_roaming_monster_in_perception_radius_joins_mid_fight() -> TestResult {
    let mut s = scene(&[
        WorldPos::from_xyz(3.0, 0.0, 0.0),
        WorldPos::from_xyz(100.0, 0.0, 0.0),
    ])?;
    let (roland, near, far) = (s.party[0], s.foes[0], s.foes[1]);
    s.start_with_turn(&[near], roland);
    let before = s.sim.combat_order().len();
    let mut out = Vec::new();
    s.sim.check_reinforcements(&mut out);
    assert!(out.is_empty(), "a monster 100 m away should not join");
    s.put(far, 14.0, 0.0, 0.0);
    s.sim.check_reinforcements(&mut out);
    assert!(matches!(out.as_slice(), [CombatEvent::Joined { slot, .. }] if slot.uid == far));
    assert_eq!(s.sim.combat_order().len(), before + 1);
    Ok(())
}

#[test]
fn test_exploration_combat_exploration_preserves_party_state() -> TestResult {
    let mut s = scene(&[WorldPos::from_xyz(3.0, 0.0, 0.0)])?;
    let (roland, wren, seraphine, ilvara, goblin) =
        (s.party[0], s.party[1], s.party[2], s.party[3], s.foes[0]);
    equip(&mut s, roland, "iron_longsword")?;
    let burning = ActiveCondition {
        condition_id: id("burning")?,
        duration: ConditionDuration::Rounds(9),
    };
    {
        let party = s.sim.party.as_mut().ok_or("no party")?;
        for member in party.members_mut() {
            if member.uid == wren {
                member.conditions.push(ActiveCondition {
                    condition_id: id("weakened")?,
                    duration: ConditionDuration::UntilRest,
                });
            }
            if member.uid == seraphine {
                member.conditions.push(burning.clone());
            }
            if member.uid == ilvara
                && let Some(sheet) = member.sheet.as_mut()
            {
                sheet.known_spells.insert(id("fire_bolt")?);
            }
        }
    }
    let snapshot = |sim: &Simulation, uid| {
        sim.party().and_then(|p| p.member(uid)).map(|m| {
            (
                m.position,
                m.sheet.as_ref().map(|s| s.inventory.items.len()),
            )
        })
    };
    let (still_a, still_b) = (snapshot(&s.sim, s.party[4]), snapshot(&s.sim, s.party[5]));
    let sp_before = s
        .sim
        .party()
        .and_then(|p| p.member(ilvara))
        .and_then(|m| m.sheet.as_ref())
        .map(|sh| sh.sp.current)
        .ok_or("no sp")?;
    let gold_before = s.sim.party().ok_or("no party")?.gold;

    s.start_with_turn(&[goblin], ilvara);
    s.put(goblin, 3.0, 0.0, 0.0);
    let cast = s.run(
        &FLAT,
        CombatCommand::CastSpell {
            spell_id: id("fire_bolt")?,
            aim: SpellAim::Entity(goblin),
            metamagic: Vec::new(),
        },
    );
    assert!(
        combat_events(&cast)
            .iter()
            .any(|e| matches!(e, CombatEvent::SpellCast { .. }))
    );

    let mut outcome = None;
    for _ in 0..400 {
        let Some(uid) = s.sim.current_combatant() else {
            break;
        };
        let commands = if uid == roland {
            let foe = s.sim.combatant(goblin).map_or(3.0, |g| g.position.x());
            vec![
                CombatCommand::Move {
                    target: WorldPos::from_xyz(foe - 1.0, 0.0, 0.0),
                },
                CombatCommand::Attack { target_uid: goblin },
                CombatCommand::EndTurn,
            ]
        } else {
            vec![CombatCommand::EndTurn]
        };
        for command in commands {
            for event in s.run(&FLAT, command) {
                if let GameEvent::Combat(CombatEvent::Ended { outcome: o, .. }) = event {
                    outcome = Some(o);
                }
            }
        }
        if outcome.is_some() {
            break;
        }
    }
    assert_eq!(outcome, Some(CombatOutcome::Victory));
    assert!(!s.sim.combat_active());

    let party = s.sim.party().ok_or("no party")?;
    assert_eq!(snapshot(&s.sim, s.party[4]), still_a);
    assert_eq!(snapshot(&s.sim, s.party[5]), still_b);
    let sp_after = party
        .member(ilvara)
        .and_then(|m| m.sheet.as_ref())
        .map(|sh| sh.sp.current)
        .ok_or("no sp")?;
    assert_eq!(
        sp_after,
        sp_before - 2,
        "fire bolt costs 2 and nothing refunds it"
    );
    assert!(party.gold >= gold_before);
    let wren_has = |name: &str| {
        party
            .member(wren)
            .is_some_and(|m| m.conditions.iter().any(|c| c.condition_id.as_str() == name))
    };
    assert!(
        wren_has("weakened"),
        "rest-length conditions outlive combat"
    );
    assert!(
        party
            .member(seraphine)
            .is_some_and(|m| m.conditions.is_empty()),
        "round-length conditions end with combat"
    );
    for member in party.members() {
        let sheet_hp = member.sheet.as_ref().map(|s| u32::from(s.hp.current));
        assert_eq!(sheet_hp, Some(member.hp), "{} hp out of sync", member.name);
    }
    Ok(())
}

#[test]
fn test_hostile_monster_starts_combat_during_advance() -> TestResult {
    let mut s = scene(&[WorldPos::from_xyz(2.0, 0.0, 0.0)])?;
    assert!(!s.sim.combat_active());
    // Hostility comes from perception; force it here; the next tick begins the fight.
    let goblin = s.foes[0];
    if let Some(actor) = s.sim.actors.iter_mut().find(|a| a.uid == goblin) {
        actor.awareness.remember(s.party[0], WorldPos::ZERO);
        actor.awareness.alert = acrux_domain::ai::AlertState::Hostile;
    }
    s.sim.step(GameCommand::Advance { delta_secs: 0.1 });
    assert!(s.sim.combat_active());
    assert!(s.sim.combat_order().iter().any(|slot| slot.uid == goblin));
    Ok(())
}

#[test]
fn test_save_and_load_during_combat_are_refused() -> TestResult {
    use acrux_protocol::{GameEvent, save::SaveCommand, save::SaveEvent};
    let mut s = scene(&[WorldPos::from_xyz(2.0, 0.0, 0.0)])?;
    let dir = tempfile::tempdir()?;
    s.sim.set_save_dir(dir.path().to_path_buf());
    let slot = "quick".to_string();
    let cases = [
        (false, true, "saves outside combat"),
        (true, false, "refused in combat"),
    ];
    for (in_combat, expect_saved, label) in cases {
        if in_combat {
            let (foe, lead) = (s.foes[0], s.party[0]);
            s.start_with_turn(&[foe], lead);
        }
        for command in [
            SaveCommand::Save { slot: slot.clone() },
            SaveCommand::Load { slot: slot.clone() },
        ] {
            let events = s.sim.step(GameCommand::Save(command));
            let ok = events.iter().any(|e| {
                matches!(
                    e,
                    GameEvent::Save(SaveEvent::Saved { .. } | SaveEvent::Loaded { .. })
                )
            });
            assert_eq!(ok, expect_saved, "{label}");
        }
    }
    Ok(())
}

/// Feat maneuvers, passive feat bonuses, and metamagic.
mod feats;

#[test]
fn test_is_down_during_fight_marks_only_the_slain() -> TestResult {
    let mut s = scene(&[
        WorldPos::from_xyz(3.0, 0.0, 0.0),
        WorldPos::from_xyz(4.0, 0.0, 0.0),
    ])?;
    let (roland, slain, standing) = (s.party[0], s.foes[0], s.foes[1]);
    s.start_with_turn(&[slain, standing], roland);
    s.sim.damage(slain, u32::MAX, &mut Vec::new());
    for (uid, expected) in [(slain, true), (standing, false), (roland, false)] {
        assert_eq!(s.sim.is_down(uid), expected);
    }
    // Ending the fight leaves the body lying there.
    s.sim.finish(CombatOutcome::Victory, &mut Vec::new());
    assert!(s.sim.is_down(slain));
    assert!(!s.sim.is_down(roland));
    Ok(())
}

#[test]
fn test_victory_loot_goes_to_party_or_stays_on_the_body_by_campaign_setting() -> TestResult {
    for search in [false, true] {
        let mut s = scene(&[WorldPos::from_xyz(0.5, 0.0, 0.0)])?;
        s.sim.set_search_bodies(search);
        let (roland, goblin) = (s.party[0], s.foes[0]);
        let gold = |s: &Scene| s.sim.party().map_or(0, |p| p.gold);
        let before = gold(&s);
        s.start_with_turn(&[goblin], roland);
        s.sim.combat.monsters.get_mut(&goblin).ok_or("goblin")?.dead = true;
        s.sim.finish(CombatOutcome::Victory, &mut Vec::new());

        // The body stays either way and is searched rather than attacked.
        let kind = s.sim.interactable(goblin).map(|i| i.kind);
        assert_eq!(kind, Some(InteractableKind::Body), "search={search}");
        assert!(s.sim.is_body(goblin));
        assert!(s.sim.container(goblin).is_some());
        // Coin comes with the fight, or only once the body is searched.
        assert_eq!(gold(&s) > before, !search, "search={search}");
        s.sim.step(GameCommand::Interact { target_uid: goblin });
        assert!(gold(&s) > before, "search={search}");
        let paid = gold(&s);
        s.sim.step(GameCommand::Interact { target_uid: goblin });
        assert_eq!(gold(&s), paid, "a body pays once, search={search}");
    }
    Ok(())
}

#[test]
fn test_body_is_remembered_across_area_changes_and_saves_with_what_it_still_carries() -> TestResult
{
    let mut s = scene(&[WorldPos::from_xyz(0.5, 0.0, 0.0)])?;
    s.sim.set_search_bodies(true);
    let (roland, goblin) = (s.party[0], s.foes[0]);
    s.sim.set_actor_key(goblin, "meadow/goblin");
    s.start_with_turn(&[goblin], roland);
    s.sim.combat.monsters.get_mut(&goblin).ok_or("goblin")?.dead = true;
    s.sim.finish(CombatOutcome::Victory, &mut Vec::new());
    // Searching pays the purse, so the saved body no longer carries coin.
    s.sim.step(GameCommand::Interact { target_uid: goblin });
    let saved = s.sim.snapshot();
    let body = saved.bodies.get("meadow/goblin").ok_or("body saved")?;
    assert_eq!((body.gold, body.gems), (0, 0));
    assert_eq!(body.name, "Body of Goblin");

    // Leaving the area and coming back, and loading the save, both bring it back.
    s.sim.clear_area();
    let back = s
        .sim
        .register_area_body("meadow/goblin", 1.0)
        .ok_or("body back")?;
    assert!(s.sim.is_body(back.0));
    assert_eq!(
        s.sim.interactable(back.0).map(|i| i.kind),
        Some(InteractableKind::Body)
    );
    s.sim.restore(saved)?;
    s.sim.clear_area();
    assert!(s.sim.register_area_body("meadow/goblin", 1.0).is_some());
    assert!(s.sim.register_area_body("meadow/elsewhere", 1.0).is_none());
    Ok(())
}

#[test]
fn test_defeated_area_monster_is_remembered_until_an_earlier_save_is_loaded() -> TestResult {
    let mut s = scene(&[WorldPos::from_xyz(3.0, 0.0, 0.0)])?;
    let (roland, goblin) = (s.party[0], s.foes[0]);
    s.sim.set_actor_key(goblin, "meadow/goblin");
    let before = s.sim.snapshot();
    s.start_with_turn(&[goblin], roland);
    s.sim.combat.monsters.get_mut(&goblin).ok_or("goblin")?.dead = true;
    s.sim.finish(CombatOutcome::Victory, &mut Vec::new());
    s.sim.clear_area();
    assert!(s.sim.is_defeated("meadow/goblin"));
    s.sim.restore(before)?;
    assert!(!s.sim.is_defeated("meadow/goblin"));
    Ok(())
}

#[test]
fn test_each_combat_round_spends_the_campaign_seconds() -> TestResult {
    // (seconds per round, rounds to play)
    for (seconds, rounds) in [(0, 2), (6, 2), (30, 3)] {
        let mut s = scene(&[WorldPos::from_xyz(40.0, 0.0, 0.0)])?;
        std::sync::Arc::make_mut(&mut s.sim.rules)
            .levels
            .system
            .time
            .combat_seconds_per_round = seconds;
        let total = |sim: &Simulation| {
            u32::from(sim.time.hour) * 3600
                + u32::from(sim.time.minute) * 60
                + u32::from(sim.time.second)
        };
        let foe = s.foes[0];
        s.sim.step(GameCommand::Combat(CombatCommand::Start {
            hostiles: vec![foe],
        }));
        let start = total(&s.sim);
        let mut started = 0;
        for _ in 0..200 {
            if started == rounds {
                break;
            }
            for event in s.run(&FLAT, CombatCommand::EndTurn) {
                if matches!(event, GameEvent::Combat(CombatEvent::RoundStarted { .. })) {
                    started += 1;
                }
            }
        }
        assert_eq!(started, rounds);
        assert_eq!(total(&s.sim) - start, seconds * rounds, "{seconds}s rounds");
    }
    Ok(())
}

#[test]
fn test_falling_during_own_turn_advances_to_next_living_combatant() -> TestResult {
    // Both paths drop the active party member to 0 HP during their own turn:
    // walking out of melee reach (opportunity attack) and catching themselves
    // in an area spell.
    for self_spell in [false, true] {
        let mut s = scene(&[WorldPos::from_xyz(1.0, 0.0, 0.0)])?;
        let (actor, goblin) = (s.party[3], s.foes[0]);
        if !self_spell {
            // Lower armor and speed so the goblin's opportunity attack lands.
            let party = s.sim.party.as_mut().ok_or("no party")?;
            let sheet = party
                .members_mut()
                .iter_mut()
                .find(|m| m.uid == actor)
                .and_then(|m| m.sheet.as_mut())
                .ok_or("no sheet")?;
            sheet.equipment = Default::default();
            sheet.stats.speed = acrux_domain::stats::AttributePair::new(1);
        } else {
            let party = s.sim.party.as_mut().ok_or("no party")?;
            let sheet = party
                .members_mut()
                .iter_mut()
                .find(|m| m.uid == actor)
                .and_then(|m| m.sheet.as_mut())
                .ok_or("no sheet")?;
            sheet.level = 5;
            sheet.sp = AttributePair16::new(30);
            sheet.known_spells.insert(id("fireball")?);
        }
        s.start_with_turn(&[goblin], actor);
        // Move the rest of the party well away from the goblin / blast.
        for ally in s.party.clone() {
            if ally != actor {
                s.put(ally, 40.0, 0.0, 0.0);
            }
        }
        s.put(actor, 0.0, 0.0, 0.0);
        s.put(goblin, if self_spell { 40.0 } else { 1.0 }, 0.0, 0.0);
        s.sim.set_hit_points(actor, 1);

        let command = if self_spell {
            CombatCommand::CastSpell {
                spell_id: id("fireball")?,
                aim: SpellAim::Point(WorldPos::ZERO),
                metamagic: Vec::new(),
            }
        } else {
            CombatCommand::Move {
                target: WorldPos::from_xyz(-6.0, 0.0, 0.0),
            }
        };
        let events = s.run(&FLAT, command);
        let combat = combat_events(&events);
        assert!(
            combat
                .iter()
                .any(|e| matches!(e, CombatEvent::ActorDied { uid } if *uid == actor)),
            "self_spell={self_spell}: actor should fall"
        );
        assert!(
            combat
                .iter()
                .any(|e| matches!(e, CombatEvent::TurnEnded { uid } if *uid == actor)),
            "self_spell={self_spell}: fallen actor's turn should end"
        );
        assert!(s.sim.combat_active(), "self_spell={self_spell}");
        let next = s.sim.current_combatant().ok_or("next combatant")?;
        assert_ne!(
            next, actor,
            "self_spell={self_spell}: turn must advance off fallen actor"
        );
        assert!(
            s.sim
                .combatant(next)
                .is_some_and(|c| c.is_party && c.alive()),
            "self_spell={self_spell}: next turn must belong to a living party member"
        );
    }
    Ok(())
}

#[test]
fn test_combat_start_clears_party_and_monster_movement_speeds() -> TestResult {
    let mut s = scene(&[WorldPos::from_xyz(12.0, 0.0, 0.0)])?;
    let goblin = s.foes[0];
    let lead = s.party[0];

    // Run the party forward and give the monster a pre-combat speed.
    s.sim.step_with_world(
        GameCommand::SteerLead {
            direction: [1.0, 0.0],
            run: true,
        },
        &FLAT,
    );
    s.sim
        .step_with_world(GameCommand::Advance { delta_secs: 0.25 }, &FLAT);
    assert!(
        s.sim.speed_of(lead) > 0.5,
        "lead should have non-zero speed before combat"
    );
    if let Some(actor) = s.sim.actors.iter_mut().find(|a| a.uid == goblin) {
        actor.speed_mps = 3.0;
    }

    s.run(
        &FLAT,
        CombatCommand::Start {
            hostiles: vec![goblin],
        },
    );
    assert!(s.sim.combat_active());

    for uid in s.party.iter().copied().chain(std::iter::once(goblin)) {
        assert_eq!(
            s.sim.speed_of(uid),
            0.0,
            "combatant {uid:?} should have zero speed once combat begins"
        );
    }

    s.sim
        .step_with_world(GameCommand::Advance { delta_secs: 0.25 }, &FLAT);
    for uid in s.party.iter().copied().chain(std::iter::once(goblin)) {
        assert_eq!(
            s.sim.speed_of(uid),
            0.0,
            "combatant {uid:?} should stay at zero speed while standing in combat"
        );
    }
    Ok(())
}
