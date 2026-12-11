// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Feat maneuver tests.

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
