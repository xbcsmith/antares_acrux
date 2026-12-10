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
    let def = PartyDefinition::load_from_file(&data_dir().join("party.ron"))?;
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
mod feats {
    use super::*;
    use acrux_domain::feats::{FeatDatabase, ManeuverKind, Metamagic};
    use rand::SeedableRng;

    const FEATS: &str = r#"[
        (id: "power", name: "Power Attack", maneuver: Some(PowerAttack)),
        (id: "knock", name: "Knockdown", maneuver: Some(Knockdown),
            maneuver_condition: Some("slowed")),
        (id: "cleave", name: "Cleave", maneuver: Some(Cleave)),
        (id: "sneak", name: "Sneak Attack", maneuver: Some(SneakAttack)),
        (id: "stance", name: "Defensive Stance", maneuver: Some(DefensiveStance)),
        (id: "keen", name: "Keen", passive: [AttackBonus(2), ArmorClass(1), Damage(3),
            Initiative(2), MovementM(1.0)]),
        (id: "empower", name: "Empower", metamagic: Some(Empower)),
        (id: "quicken", name: "Quicken", metamagic: Some(Quicken)),
    ]"#;

    /// Party index 0 is Roland, 3 is Ilvara. Everyone starts far from the foes.
    fn feat_scene(
        goblins: &[WorldPos],
        seed: u64,
        grants: &[(usize, &str)],
    ) -> Result<Scene, Box<dyn std::error::Error>> {
        let mut s = scene(goblins)?;
        let mut rules = (*s.sim.rules).clone();
        rules.feats = FeatDatabase::from_ron(FEATS)?;
        s.sim.set_rules(rules);
        s.sim.rng = rand_chacha::ChaCha8Rng::seed_from_u64(seed);
        for (index, feat) in grants {
            let uid = s.party[*index];
            let sheet = s
                .sim
                .party
                .as_mut()
                .and_then(|p| p.members_mut().iter_mut().find(|m| m.uid == uid))
                .and_then(|m| m.sheet.as_mut())
                .ok_or("no sheet")?;
            sheet.feats.insert(id(feat)?);
        }
        Ok(s)
    }

    fn park(s: &mut Scene, keep: &[usize]) {
        for (i, uid) in s.party.clone().into_iter().enumerate() {
            if !keep.contains(&i) {
                s.put(uid, 80.0 + i as f32 * 3.0, 0.0, 80.0);
            }
        }
    }

    /// `(target, natural, total, hit, damage)` of every attack in `events`.
    fn attacks(events: &[GameEvent]) -> Vec<(EntityUid, u8, i32, bool, u32)> {
        combat_events(events)
            .into_iter()
            .filter_map(|e| match e {
                CombatEvent::AttackResolved {
                    target,
                    natural,
                    total,
                    hit,
                    damage,
                    ..
                } => Some((*target, *natural, *total, *hit, *damage)),
                _ => None,
            })
            .collect()
    }

    fn rejection(events: &[GameEvent]) -> Option<&str> {
        events.iter().find_map(|e| match e {
            GameEvent::CommandRejected { reason } => Some(reason.as_str()),
            _ => None,
        })
    }

    fn maneuver(kind: ManeuverKind, target: EntityUid) -> CombatCommand {
        CombatCommand::UseManeuver {
            maneuver: kind,
            target_uid: Some(target),
        }
    }

    /// One duel: Roland next to a goblin, same seed, optionally with a condition
    /// on the goblin, running `command`.
    fn duel(
        seed: u64,
        slowed: bool,
        command: impl Fn(EntityUid) -> CombatCommand,
    ) -> Result<Vec<GameEvent>, Box<dyn std::error::Error>> {
        let mut s = feat_scene(
            &[WorldPos::from_xyz(1.0, 0.0, 0.0)],
            seed,
            &[(0, "power"), (0, "sneak")],
        )?;
        let (roland, goblin) = (s.party[0], s.foes[0]);
        s.start_with_turn(&[goblin], roland);
        park(&mut s, &[0]);
        s.put(roland, 0.0, 0.0, 0.0);
        s.put(goblin, 1.0, 0.0, 0.0);
        if slowed && let Some(list) = s.sim.conditions_mut(goblin) {
            list.push(ActiveCondition {
                condition_id: id("slowed")?,
                duration: ConditionDuration::Rounds(2),
            });
        }
        Ok(s.run(&FLAT, command(goblin)))
    }

    #[test]
    fn test_use_maneuver_power_attack_trades_accuracy_for_damage() -> TestResult {
        let mut compared = 0;
        for seed in 1..=30 {
            let plain = attacks(&duel(seed, false, |t| CombatCommand::Attack {
                target_uid: t,
            })?);
            let power = attacks(&duel(seed, false, |t| {
                maneuver(ManeuverKind::PowerAttack, t)
            })?);
            let (Some(a), Some(b)) = (plain.first(), power.first()) else {
                return Err("no attack".into());
            };
            assert_eq!((b.1, b.2), (a.1, a.2 - 2), "seed {seed}: -2 to hit");
            if a.3 && b.3 {
                assert_eq!(b.4, a.4 + 4, "seed {seed}: +4 damage");
                compared += 1;
            }
        }
        assert!(compared > 0, "some seed must hit both times");
        Ok(())
    }

    #[test]
    fn test_use_maneuver_sneak_attack_needs_flank_or_condition() -> TestResult {
        // (wren position, goblin afflicted, expect allowed)
        let cases = [
            (None, false, false),
            (Some((2.0, 0.0)), false, true),
            (Some((0.0, 1.0)), false, false),
            (None, true, true),
        ];
        for (wren, afflicted, allowed) in cases {
            let mut s = feat_scene(&[WorldPos::from_xyz(1.0, 0.0, 0.0)], 3, &[(0, "sneak")])?;
            let (roland, goblin) = (s.party[0], s.foes[0]);
            s.start_with_turn(&[goblin], roland);
            park(&mut s, &[0]);
            s.put(roland, 0.0, 0.0, 0.0);
            s.put(goblin, 1.0, 0.0, 0.0);
            if let Some((x, z)) = wren {
                s.put(s.party[1], x, 0.0, z);
            }
            if afflicted && let Some(list) = s.sim.conditions_mut(goblin) {
                list.push(ActiveCondition {
                    condition_id: id("slowed")?,
                    duration: ConditionDuration::Rounds(2),
                });
            }
            let events = s.run(&FLAT, maneuver(ManeuverKind::SneakAttack, goblin));
            assert_eq!(
                rejection(&events).is_none(),
                allowed,
                "wren {wren:?} afflicted {afflicted}: {events:?}"
            );
        }
        // The extra 2d6 shows up in damage against the same dice.
        let mut compared = 0;
        for seed in 1..=30 {
            let plain = attacks(&duel(seed, true, |t| CombatCommand::Attack {
                target_uid: t,
            })?);
            let sneak = attacks(&duel(seed, true, |t| {
                maneuver(ManeuverKind::SneakAttack, t)
            })?);
            let (Some(a), Some(b)) = (plain.first(), sneak.first()) else {
                return Err("no attack".into());
            };
            if a.3 && b.3 {
                assert!(b.4 >= a.4 + 2, "seed {seed}: {} vs {}", b.4, a.4);
                compared += 1;
            }
        }
        assert!(compared > 0);
        Ok(())
    }

    #[test]
    fn test_use_maneuver_knockdown_applies_condition_and_cools_down() -> TestResult {
        let mut hits = 0;
        for seed in 1..=20 {
            let mut s = feat_scene(&[WorldPos::from_xyz(1.0, 0.0, 0.0)], seed, &[(0, "knock")])?;
            let (roland, goblin) = (s.party[0], s.foes[0]);
            s.start_with_turn(&[goblin], roland);
            park(&mut s, &[0]);
            s.put(roland, 0.0, 0.0, 0.0);
            s.put(goblin, 1.0, 0.0, 0.0);
            let first = s.run(&FLAT, maneuver(ManeuverKind::Knockdown, goblin));
            let hit = attacks(&first).first().is_some_and(|a| a.3);
            let slowed = combat_events(&first).iter().any(|e| {
                matches!(e, CombatEvent::ConditionChanged { uid, applied: true, .. } if *uid == goblin)
            });
            assert_eq!(slowed, hit, "seed {seed}: condition follows the hit");
            hits += i32::from(hit);

            s.give_turn(roland);
            let again = s.run(&FLAT, maneuver(ManeuverKind::Knockdown, goblin));
            assert!(
                rejection(&again).is_some_and(|r| r.contains("cooldown")),
                "seed {seed}: {again:?}"
            );
            for _ in 0..3 {
                s.sim.combat.maneuvers.tick_round();
            }
            s.give_turn(roland);
            let third = s.run(&FLAT, maneuver(ManeuverKind::Knockdown, goblin));
            assert!(rejection(&third).is_none(), "seed {seed}: {third:?}");
        }
        assert!(hits > 0);
        Ok(())
    }

    #[test]
    fn test_use_maneuver_cleave_also_strikes_adjacent_enemy() -> TestResult {
        let at = |x, z| WorldPos::from_xyz(x, 0.0, z);
        let mut s = feat_scene(
            &[at(1.0, 0.0), at(1.0, 1.0), at(30.0, 0.0)],
            4,
            &[(0, "cleave")],
        )?;
        let (roland, foes) = (s.party[0], s.foes.clone());
        s.start_with_turn(&foes, roland);
        park(&mut s, &[0]);
        s.put(roland, 0.0, 0.0, 0.0);
        s.put(foes[0], 1.0, 0.0, 0.0);
        s.put(foes[1], 1.0, 0.0, 1.0);
        s.put(foes[2], 30.0, 0.0, 0.0);
        let events = s.run(&FLAT, maneuver(ManeuverKind::Cleave, foes[0]));
        let targets: Vec<EntityUid> = attacks(&events).iter().map(|a| a.0).collect();
        assert_eq!(targets, vec![foes[0], foes[1]], "{events:?}");
        Ok(())
    }

    #[test]
    fn test_toggle_stance_changes_armor_class_and_attack() -> TestResult {
        let mut s = feat_scene(&[WorldPos::from_xyz(1.0, 0.0, 0.0)], 4, &[(0, "stance")])?;
        let (roland, goblin) = (s.party[0], s.foes[0]);
        s.start_with_turn(&[goblin], roland);
        let state = |s: &Scene| -> Result<(i32, i32), Box<dyn std::error::Error>> {
            Ok((
                s.sim.combatant(roland).ok_or("view")?.armor_class,
                s.sim.party_attack(roland).ok_or("attack")?.attack_bonus,
            ))
        };
        let toggle = CombatCommand::ToggleStance {
            maneuver: ManeuverKind::DefensiveStance,
        };
        let (ac, atk) = state(&s)?;
        s.run(&FLAT, toggle.clone());
        assert_eq!(state(&s)?, (ac + 4, atk - 4));
        assert!(
            s.sim
                .turn_resources(roland)
                .is_some_and(|t| !t.bonus_action)
        );
        s.run(&FLAT, toggle);
        assert_eq!(state(&s)?, (ac, atk));
        Ok(())
    }

    #[test]
    fn test_unknown_maneuver_is_refused() -> TestResult {
        let mut s = feat_scene(&[WorldPos::from_xyz(1.0, 0.0, 0.0)], 4, &[])?;
        let (roland, goblin) = (s.party[0], s.foes[0]);
        s.start_with_turn(&[goblin], roland);
        let events = s.run(&FLAT, maneuver(ManeuverKind::PowerAttack, goblin));
        assert!(rejection(&events).is_some_and(|r| r.contains("does not know")));
        Ok(())
    }

    #[test]
    fn test_passive_feat_bonuses_raise_attack_armor_damage_and_movement() -> TestResult {
        let mut s = feat_scene(&[WorldPos::from_xyz(1.0, 0.0, 0.0)], 4, &[])?;
        let roland = s.party[0];
        let read = |s: &Scene| -> Result<(i32, i32, i32, f32), Box<dyn std::error::Error>> {
            let view = s.sim.combatant(roland).ok_or("view")?;
            let attack = s.sim.party_attack(roland).ok_or("attack")?;
            Ok((
                attack.attack_bonus,
                attack.damage_bonus,
                view.armor_class,
                view.movement_base_m,
            ))
        };
        let before = read(&s)?;
        s.sim
            .party
            .as_mut()
            .and_then(|p| p.members_mut().first_mut())
            .and_then(|m| m.sheet.as_mut())
            .ok_or("sheet")?
            .feats
            .insert(id("keen")?);
        let after = read(&s)?;
        assert_eq!(
            (after.0 - before.0, after.1 - before.1, after.2 - before.2),
            (2, 3, 1)
        );
        assert!((after.3 - before.3 - 1.0).abs() < 1e-4);
        assert_eq!(s.sim.feat_initiative(roland), 2);
        Ok(())
    }

    #[test]
    fn test_cast_spell_with_metamagic_charges_points_scales_and_quickens() -> TestResult {
        let ilvara_cast = |meta: Vec<Metamagic>, grants: &[(usize, &str)]| {
            let mut s = feat_scene(&[WorldPos::from_xyz(3.0, 0.0, 0.0)], 9, grants)?;
            let (ilvara, goblin) = (s.party[3], s.foes[0]);
            if let Some(sheet) = s
                .sim
                .party
                .as_mut()
                .and_then(|p| p.members_mut().iter_mut().find(|m| m.uid == ilvara))
                .and_then(|m| m.sheet.as_mut())
            {
                sheet.sp = AttributePair16::new(30);
            }
            s.start_with_turn(&[goblin], ilvara);
            park(&mut s, &[3]);
            s.put(ilvara, 0.0, 0.0, 0.0);
            s.put(goblin, 3.0, 0.0, 0.0);
            let events = s.run(
                &FLAT,
                CombatCommand::CastSpell {
                    spell_id: id("fire_bolt")?,
                    aim: SpellAim::Entity(goblin),
                    metamagic: meta,
                },
            );
            let sp = s
                .sim
                .party()
                .and_then(|p| p.member(ilvara))
                .and_then(|m| m.sheet.as_ref())
                .map_or(0, |sh| sh.sp.current);
            let turn = s.sim.turn_resources(ilvara).ok_or("turn")?;
            let damage = combat_events(&events).iter().find_map(|e| match e {
                CombatEvent::SpellCast { results, .. } => results
                    .iter()
                    .flat_map(|(_, r)| r.iter())
                    .find_map(|r| match r {
                        acrux_protocol::combat::EffectResult::Damage(n) => Some(*n),
                        _ => None,
                    }),
                _ => None,
            });
            Ok::<_, Box<dyn std::error::Error>>((events, sp, turn, damage))
        };
        let both = [(3, "empower"), (3, "quicken")];
        let (_, base_sp, base_turn, base_damage) = ilvara_cast(Vec::new(), &both)?;
        assert_eq!(
            (base_sp, base_turn.action, base_turn.bonus_action),
            (28, false, true)
        );

        let (_, sp, turn, damage) = ilvara_cast(vec![Metamagic::Empower], &both)?;
        assert_eq!(sp, 30 - 5, "fire bolt 2 plus 3 for Empower");
        assert_eq!(damage, base_damage.map(|d| d * 150 / 100));
        assert!(!turn.action);

        let (_, sp, turn, _) = ilvara_cast(vec![Metamagic::Quicken], &both)?;
        assert_eq!(sp, 30 - 6, "fire bolt 2 plus 4 for Quicken");
        assert_eq!((turn.action, turn.bonus_action), (true, false));

        let (events, sp, _, _) = ilvara_cast(vec![Metamagic::Empower], &[])?;
        assert!(rejection(&events).is_some_and(|r| r.contains("does not know")));
        assert_eq!(sp, 30, "nothing is charged for a refused cast");
        Ok(())
    }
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
