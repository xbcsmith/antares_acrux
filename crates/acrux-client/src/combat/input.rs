// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Combat hotkeys and clicks, translated into combat commands.
//!
//! | Input | Command |
//! | --- | --- |
//! | Left click ground | `Move` |
//! | Left click hostile | `Attack` |
//! | `Z` | `Dash` |
//! | `X` | `Disengage` |
//! | `Enter` | `EndTurn` |
//! | `B` | `Flee` |
//! | `1` to `9` | Aim the nth known spell; click to cast |
//! | `Shift` + `1` to `9` | Use the nth backpack item |
//! | `Esc` or right click | Cancel aiming |
//!
//! `Z`, `X`, `Enter`, and `B` are the default keys; the key map sets them.

use super::hotbar::{HotbarState, with_metamagic};
use super::hud::RibbonPressed;
use super::{CombatView, Targeting, known_spells};
use crate::hud::portraits::PortraitPressed;
use crate::input::{DRAG_THRESHOLD_PX, PointerProbe, PointerTarget};
use crate::screens::SpellSelected;
use crate::session::{
    ClientSettings, GameSession, InteractableEntity, SimCommand, UiPointerState, key_code,
};
use acrux_domain::config::KeyMap;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::magic::SpellTarget;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::GameCommand;
use acrux_protocol::combat::{CombatCommand, SpellAim};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

const DIGITS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// A command bound to a hotkey in `map`, or `None`.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::hotkey_command;
/// use acrux_domain::config::KeyMap;
/// use acrux_protocol::combat::CombatCommand;
/// use bevy::prelude::KeyCode;
///
/// let map = KeyMap::default();
/// assert_eq!(hotkey_command(KeyCode::KeyZ, &map), Some(CombatCommand::Dash));
/// assert_eq!(hotkey_command(KeyCode::KeyQ, &map), None);
/// ```
#[must_use]
pub fn hotkey_command(key: KeyCode, map: &KeyMap) -> Option<CombatCommand> {
    [
        (map.combat_dash, CombatCommand::Dash),
        (map.combat_disengage, CombatCommand::Disengage),
        (map.combat_end_turn, CombatCommand::EndTurn),
        (map.combat_flee, CombatCommand::Flee),
    ]
    .into_iter()
    .find(|(bound, _)| key_code(*bound) == key)
    .map(|(_, command)| command)
}

/// The command a click issues, given what is under the cursor.
///
/// A hostile becomes an `Attack` (or the aim of a pending spell) and open
/// ground becomes a `Move` (or the aim point of a pending spell). Returns
/// `None` when the click means nothing, such as a spell with no target.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::click_command;
/// use acrux_protocol::combat::CombatCommand;
/// use acrux_domain::types::EntityUid;
/// use bevy::prelude::Vec3;
///
/// let ground = Some(Vec3::new(1.0, 0.0, 2.0));
/// assert!(matches!(
///     click_command(None, ground, None),
///     Some(CombatCommand::Move { .. })
/// ));
/// let foe = EntityUid::new();
/// assert_eq!(
///     click_command(Some(foe), None, None),
///     Some(CombatCommand::Attack { target_uid: foe })
/// );
/// assert_eq!(click_command(None, None, None), None);
/// ```
#[must_use]
pub fn click_command(
    hostile: Option<acrux_domain::types::EntityUid>,
    ground: Option<Vec3>,
    spell: Option<&acrux_domain::types::ContentId>,
) -> Option<CombatCommand> {
    let at = ground.map(|p| WorldPos::from_xyz(p.x, p.y, p.z));
    match (spell, hostile, at) {
        (Some(spell_id), Some(uid), _) => Some(CombatCommand::CastSpell {
            spell_id: spell_id.clone(),
            aim: SpellAim::Entity(uid),
            metamagic: Vec::new(),
        }),
        (Some(spell_id), None, Some(point)) => Some(CombatCommand::CastSpell {
            spell_id: spell_id.clone(),
            aim: SpellAim::Point(point),
            metamagic: Vec::new(),
        }),
        (None, Some(target_uid), _) => Some(CombatCommand::Attack { target_uid }),
        (None, None, Some(target)) => Some(CombatCommand::Move { target }),
        (Some(_), None, None) | (None, None, None) => None,
    }
}

/// What the player clicked while aiming a spell, in the 3D world or HUD.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpellClick {
    /// A hostile monster.
    Hostile(EntityUid),
    /// A party member (3D avatar, portrait strip, or initiative ribbon).
    Ally(EntityUid),
    /// A point on walkable ground.
    Ground(Vec3),
}

/// Resolves a click while aiming a spell into [`CombatCommand::CastSpell`], or
/// `None` when the clicked target does not match the spell's [`SpellTarget`].
///
/// Area-of-effect spells (`has_aoe == true`) accept either a creature or a
/// ground point. Single-target ally spells accept only party members, enemy
/// spells accept only hostiles, caster spells accept the caster, and party
/// spells cast centered on the caster.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::{SpellClick, spell_click_command};
/// use acrux_domain::magic::SpellTarget;
/// use acrux_domain::types::{ContentId, EntityUid};
/// use acrux_protocol::combat::{CombatCommand, SpellAim};
///
/// let heal = ContentId::new("heal_wounds")?;
/// let (caster, ally, foe) = (EntityUid::new(), EntityUid::new(), EntityUid::new());
/// assert_eq!(
///     spell_click_command(&heal, SpellTarget::Ally, false, caster, SpellClick::Ally(ally)),
///     Some(CombatCommand::CastSpell {
///         spell_id: heal.clone(),
///         aim: SpellAim::Entity(ally),
///         metamagic: Vec::new(),
///     })
/// );
/// assert_eq!(
///     spell_click_command(&heal, SpellTarget::Ally, false, caster, SpellClick::Hostile(foe)),
///     None
/// );
/// # Ok::<(), acrux_domain::types::ContentIdError>(())
/// ```
#[must_use]
pub fn spell_click_command(
    spell_id: &ContentId,
    target: SpellTarget,
    has_aoe: bool,
    caster: EntityUid,
    click: SpellClick,
) -> Option<CombatCommand> {
    let aim = if has_aoe {
        match click {
            SpellClick::Hostile(uid) | SpellClick::Ally(uid) => SpellAim::Entity(uid),
            SpellClick::Ground(point) => {
                SpellAim::Point(WorldPos::from_xyz(point.x, point.y, point.z))
            }
        }
    } else {
        match (target, click) {
            (SpellTarget::Ally, SpellClick::Ally(uid)) => SpellAim::Entity(uid),
            (SpellTarget::Enemy, SpellClick::Hostile(uid)) => SpellAim::Entity(uid),
            (SpellTarget::Caster, SpellClick::Ally(uid)) if uid == caster => {
                SpellAim::Entity(caster)
            }
            (SpellTarget::Party, SpellClick::Ally(_) | SpellClick::Ground(_)) => {
                SpellAim::Entity(caster)
            }
            (SpellTarget::Point, SpellClick::Ground(point)) => {
                SpellAim::Point(WorldPos::from_xyz(point.x, point.y, point.z))
            }
            _ => return None,
        }
    };
    Some(CombatCommand::CastSpell {
        spell_id: spell_id.clone(),
        aim,
        metamagic: Vec::new(),
    })
}

fn dispatch_spell_click(
    click: SpellClick,
    caster: EntityUid,
    targeting: &mut Targeting,
    hotbar: &mut HotbarState,
    out: &mut MessageWriter<SimCommand>,
) -> bool {
    let Targeting::Spell {
        spell_id,
        target,
        shape,
        ..
    } = targeting
    else {
        return false;
    };
    let Some(command) = spell_click_command(spell_id, *target, shape.is_some(), caster, click)
    else {
        return false;
    };
    *targeting = Targeting::None;
    out.write(SimCommand(GameCommand::Combat(with_metamagic(
        command,
        &hotbar.metamagic,
    ))));
    hotbar.metamagic.clear();
    true
}

#[allow(clippy::too_many_arguments)]
pub(super) fn combat_input(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    view: Res<CombatView>,
    session: Res<GameSession>,
    settings: Res<ClientSettings>,
    probe: Res<PointerProbe>,
    ui: Res<UiPointerState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    entities: Query<&InteractableEntity>,
    mut targeting: ResMut<Targeting>,
    mut hotbar: ResMut<HotbarState>,
    mut press: Local<Option<(Vec2, bool)>>,
    mut out: MessageWriter<SimCommand>,
) {
    if !view.active {
        *press = None;
        return;
    }
    let mut send = |command: CombatCommand| {
        out.write(SimCommand(GameCommand::Combat(command)));
    };
    if keys.just_pressed(KeyCode::Escape) || buttons.just_pressed(MouseButton::Right) {
        *targeting = Targeting::None;
        hotbar.aiming = None;
    }
    if !view.is_party_turn() {
        return;
    }
    let Some(uid) = view.current else {
        return;
    };
    let map = &settings.0.controls.keys;
    for key in keys.get_just_pressed() {
        if let Some(command) = hotkey_command(*key, map) {
            *targeting = Targeting::None;
            send(command);
        }
    }
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    for (index, key) in DIGITS.into_iter().enumerate() {
        if !keys.just_pressed(key) {
            continue;
        }
        if shift {
            send(CombatCommand::UseItem {
                inventory_index: index,
                target_uid: None,
            });
        } else if let Some(spell_id) = known_spells(&session, uid).get(index)
            && let Some(spell) = session.0.rules().spells.get(spell_id)
        {
            *targeting = Targeting::Spell {
                spell_id: spell_id.clone(),
                target: spell.target,
                shape: spell.aoe_shape,
                range_m: spell.range_m,
            };
            hotbar.aiming = None;
        }
    }

    let cursor = windows.single().ok().and_then(Window::cursor_position);
    if buttons.just_pressed(MouseButton::Left)
        && let Some(at) = cursor
    {
        *press = Some((at, ui.over_ui));
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let Some((start, over_ui)) = press.take() else {
        return;
    };
    if over_ui || ui.over_ui || cursor.is_none_or(|now| start.distance(now) > DRAG_THRESHOLD_PX) {
        return;
    }
    if matches!(&*targeting, Targeting::Spell { .. }) {
        let click = match probe.0 {
            PointerTarget::PartyMember { uid: ally, .. } => Some(SpellClick::Ally(ally)),
            PointerTarget::Interactable { entity, uid: foe }
                if entities
                    .get(entity)
                    .is_ok_and(|e| e.kind == InteractableKind::Monster) =>
            {
                Some(SpellClick::Hostile(foe))
            }
            PointerTarget::Ground(point) => Some(SpellClick::Ground(point)),
            _ => None,
        };
        if let Some(click) = click {
            dispatch_spell_click(click, uid, &mut targeting, &mut hotbar, &mut out);
        }
        return;
    }
    let (hostile, ground) = match probe.0 {
        PointerTarget::Interactable { entity, uid }
            if entities
                .get(entity)
                .is_ok_and(|e| e.kind == InteractableKind::Monster) =>
        {
            (Some(uid), None)
        }
        PointerTarget::Ground(point) => (None, Some(point)),
        _ => (None, None),
    };
    if let (Some(maneuver), Some(target)) = (hotbar.aiming, hostile) {
        // A hotbar maneuver is waiting for its target.
        hotbar.aiming = None;
        send(CombatCommand::UseManeuver {
            maneuver,
            target_uid: Some(target),
        });
    } else if let Some(command) = click_command(hostile, ground, None) {
        send(command);
    }
}

/// Casts an aimed spell when a combatant card on the initiative ribbon is clicked.
pub(super) fn combat_ui_target_clicks(
    mut ribbon: MessageReader<RibbonPressed>,
    view: Res<CombatView>,
    mut targeting: ResMut<Targeting>,
    mut hotbar: ResMut<HotbarState>,
    mut out: MessageWriter<SimCommand>,
) {
    if !view.is_party_turn() {
        ribbon.clear();
        return;
    }
    let Some(caster) = view.current else {
        ribbon.clear();
        return;
    };
    for &RibbonPressed { uid, is_party } in ribbon.read() {
        let click = if is_party {
            SpellClick::Ally(uid)
        } else {
            SpellClick::Hostile(uid)
        };
        dispatch_spell_click(click, caster, &mut targeting, &mut hotbar, &mut out);
    }
}

/// Casts an aimed ally, caster, or party spell when a party portrait is clicked.
pub(super) fn combat_portrait_target_clicks(
    mut portraits: MessageReader<PortraitPressed>,
    view: Res<CombatView>,
    mut targeting: ResMut<Targeting>,
    mut hotbar: ResMut<HotbarState>,
    mut out: MessageWriter<SimCommand>,
) {
    if !view.is_party_turn() {
        portraits.clear();
        return;
    }
    let Some(caster) = view.current else {
        portraits.clear();
        return;
    };
    for &PortraitPressed(uid) in portraits.read() {
        dispatch_spell_click(
            SpellClick::Ally(uid),
            caster,
            &mut targeting,
            &mut hotbar,
            &mut out,
        );
    }
}

/// Whether a spellbook pick may start aiming: it must be the caster's own
/// party turn and the spell one they know.
const fn spell_pick_allowed(casters_turn: bool, knows_spell: bool) -> bool {
    casters_turn && knows_spell
}

/// Whether a spellbook pick may start aiming: it must be the caster's own
///
/// A pick counts only while it is the caster's party turn, so a stray pick
/// from another member or outside combat is dropped.
pub(super) fn apply_spell_selection(
    mut picks: MessageReader<SpellSelected>,
    view: Res<CombatView>,
    session: Res<GameSession>,
    mut targeting: ResMut<Targeting>,
) {
    for pick in picks.read() {
        let knows = known_spells(&session, pick.caster).contains(&pick.spell_id);
        let turn = view.active && view.is_party_turn() && view.current == Some(pick.caster);
        if !spell_pick_allowed(turn, knows) {
            continue;
        }
        if let Some(spell) = session.0.rules().spells.get(&pick.spell_id) {
            *targeting = Targeting::Spell {
                spell_id: pick.spell_id.clone(),
                target: spell.target,
                shape: spell.aoe_shape,
                range_m: spell.range_m,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::config::InputKey;
    use acrux_domain::types::{ContentId, EntityUid};

    #[test]
    fn test_hotkey_command_follows_remapped_keys() {
        let map = KeyMap {
            combat_dash: InputKey::Q,
            combat_flee: InputKey::Space,
            ..KeyMap::default()
        };
        let cases = [
            (KeyCode::KeyQ, Some(CombatCommand::Dash)),
            (KeyCode::KeyZ, None),
            (KeyCode::Space, Some(CombatCommand::Flee)),
            (KeyCode::Enter, Some(CombatCommand::EndTurn)),
        ];
        for (key, expected) in cases {
            assert_eq!(hotkey_command(key, &map), expected, "{key:?}");
        }
    }

    #[test]
    fn test_spell_pick_allowed_requires_turn_and_known_spell() {
        for (turn, knows, expected) in [
            (true, true, true),
            (true, false, false),
            (false, true, false),
            (false, false, false),
        ] {
            assert_eq!(spell_pick_allowed(turn, knows), expected, "{turn} {knows}");
        }
    }

    #[test]
    fn test_click_command_with_targets_and_spells_picks_the_right_command() {
        let foe = EntityUid::new();
        let ground = Some(Vec3::new(1.0, 0.0, 1.0));
        let Ok(spell) = ContentId::new("fireball") else {
            panic!("valid id");
        };
        let kind = |c: Option<CombatCommand>| match c {
            Some(CombatCommand::Move { .. }) => "move",
            Some(CombatCommand::Attack { .. }) => "attack",
            Some(CombatCommand::CastSpell {
                aim: SpellAim::Entity(_),
                ..
            }) => "cast_entity",
            Some(CombatCommand::CastSpell {
                aim: SpellAim::Point(_),
                ..
            }) => "cast_point",
            Some(_) => "other",
            None => "none",
        };
        let cases = [
            (click_command(None, ground, None), "move"),
            (click_command(Some(foe), None, None), "attack"),
            (click_command(Some(foe), None, Some(&spell)), "cast_entity"),
            (click_command(None, ground, Some(&spell)), "cast_point"),
            (click_command(None, None, Some(&spell)), "none"),
            (click_command(None, None, None), "none"),
        ];
        for (command, expected) in cases {
            assert_eq!(kind(command), expected);
        }
    }

    #[test]
    fn test_spell_click_command_filters_targets_by_spell_target_and_aoe() {
        let (caster, ally, foe) = (EntityUid::new(), EntityUid::new(), EntityUid::new());
        let ground = Vec3::new(2.0, 0.0, 3.0);
        let Ok(spell) = ContentId::new("heal_wounds") else {
            panic!("valid id");
        };
        let cases = [
            // Ally spell accepts allies (including self), rejects monsters and ground.
            (
                SpellTarget::Ally,
                false,
                SpellClick::Ally(ally),
                Some(SpellAim::Entity(ally)),
            ),
            (
                SpellTarget::Ally,
                false,
                SpellClick::Ally(caster),
                Some(SpellAim::Entity(caster)),
            ),
            (SpellTarget::Ally, false, SpellClick::Hostile(foe), None),
            (SpellTarget::Ally, false, SpellClick::Ground(ground), None),
            // Enemy spell accepts monsters, rejects allies and ground.
            (
                SpellTarget::Enemy,
                false,
                SpellClick::Hostile(foe),
                Some(SpellAim::Entity(foe)),
            ),
            (SpellTarget::Enemy, false, SpellClick::Ally(ally), None),
            (SpellTarget::Enemy, false, SpellClick::Ground(ground), None),
            // Caster spell accepts only the caster.
            (
                SpellTarget::Caster,
                false,
                SpellClick::Ally(caster),
                Some(SpellAim::Entity(caster)),
            ),
            (SpellTarget::Caster, false, SpellClick::Ally(ally), None),
            // Party spell centers on the caster when clicking any ally or ground.
            (
                SpellTarget::Party,
                false,
                SpellClick::Ally(ally),
                Some(SpellAim::Entity(caster)),
            ),
            (
                SpellTarget::Party,
                false,
                SpellClick::Ground(ground),
                Some(SpellAim::Entity(caster)),
            ),
            (SpellTarget::Party, false, SpellClick::Hostile(foe), None),
            // Non-AoE point spell (e.g. leap) accepts only ground.
            (
                SpellTarget::Point,
                false,
                SpellClick::Ground(ground),
                Some(SpellAim::Point(WorldPos::from_xyz(2.0, 0.0, 3.0))),
            ),
            (SpellTarget::Point, false, SpellClick::Hostile(foe), None),
            // AoE spell accepts ground, hostile, or ally.
            (
                SpellTarget::Point,
                true,
                SpellClick::Hostile(foe),
                Some(SpellAim::Entity(foe)),
            ),
            (
                SpellTarget::Point,
                true,
                SpellClick::Ally(ally),
                Some(SpellAim::Entity(ally)),
            ),
            (
                SpellTarget::Point,
                true,
                SpellClick::Ground(ground),
                Some(SpellAim::Point(WorldPos::from_xyz(2.0, 0.0, 3.0))),
            ),
        ];
        for (target, has_aoe, click, expected_aim) in cases {
            let actual = spell_click_command(&spell, target, has_aoe, caster, click).map(|c| {
                let CombatCommand::CastSpell { aim, .. } = c else {
                    panic!("expected CastSpell");
                };
                aim
            });
            assert_eq!(actual, expected_aim, "{target:?} aoe={has_aoe} {click:?}");
        }
    }

    #[test]
    fn test_portrait_press_while_aiming_heal_casts_on_ally_instead_of_switching_lead() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        crate::session::ensure_session(&mut app);
        app.init_resource::<CombatView>()
            .init_resource::<Targeting>()
            .init_resource::<HotbarState>()
            .add_message::<PortraitPressed>()
            .add_systems(
                Update,
                (
                    crate::hud::portraits::handle_portrait_presses,
                    combat_portrait_target_clicks
                        .after(crate::hud::portraits::handle_portrait_presses),
                ),
            );

        let (caster, ally) = (EntityUid::new(), EntityUid::new());
        let Ok(heal) = ContentId::new("heal_wounds") else {
            panic!("valid id");
        };
        {
            let mut view = app.world_mut().resource_mut::<CombatView>();
            view.active = true;
            view.current = Some(caster);
            view.order = vec![
                super::super::RibbonEntry {
                    uid: caster,
                    name: "Cleric".into(),
                    initiative: 12,
                    is_party: true,
                    out: false,
                },
                super::super::RibbonEntry {
                    uid: ally,
                    name: "Knight".into(),
                    initiative: 10,
                    is_party: true,
                    out: false,
                },
            ];
        }
        *app.world_mut().resource_mut::<Targeting>() = Targeting::Spell {
            spell_id: heal.clone(),
            target: SpellTarget::Ally,
            shape: None,
            range_m: 1.5,
        };
        app.world_mut().write_message(PortraitPressed(ally));
        app.update();

        assert_eq!(*app.world().resource::<Targeting>(), Targeting::None);
        let sent: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<SimCommand>>()
            .drain()
            .map(|m| m.0)
            .collect();
        assert_eq!(
            sent,
            vec![GameCommand::Combat(CombatCommand::CastSpell {
                spell_id: heal,
                aim: SpellAim::Entity(ally),
                metamagic: Vec::new(),
            })]
        );
    }
}
