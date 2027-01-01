// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Party portrait strip with Lead Character highlight and click selection.

use super::{
    ACCENT_COLOR, MUTED_TEXT_COLOR, PANEL_BORDER, SCREEN_MARGIN_PX, TEXT_COLOR, label, panel,
    set_text,
};
use crate::combat::{CombatView, Targeting};
use crate::input::formation::toggle_member_hold;
use crate::session::{ClientSettings, GameSession, SimCommand, SnapCameraToLead};
use acrux_domain::formation::PartyFollowMode;
use acrux_domain::magic::SpellTarget;
use acrux_domain::tactics::STANDARD_REACH_M;
use acrux_domain::types::EntityUid;
use acrux_protocol::GameCommand;
use bevy::picking::events::PointerPress;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;

const ENTRY_WIDTH_PX: f32 = 100.0;
const SWATCH_HEIGHT_PX: f32 = 44.0;
/// Height of the portrait image frame in pixels.
pub const PORTRAIT_HEIGHT_PX: f32 = 64.0;
const LEAD_BACKGROUND: Color = Color::srgb(0.27, 0.22, 0.10);
const ENTRY_BACKGROUND: Color = Color::srgb(0.12, 0.12, 0.15);
const HP_COLOR: Color = Color::srgb(0.30, 0.72, 0.34);
const HP_LOW_COLOR: Color = Color::srgb(0.82, 0.26, 0.20);
const HELD_BORDER: Color = Color::srgb(0.35, 0.62, 0.95);
const TARGET_ALLY_BORDER: Color = Color::srgb(0.30, 0.90, 0.42);

/// A portrait was pressed with the primary pointer button.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortraitPressed(pub EntityUid);

/// Member identifiers the strip was last built for.
#[derive(Resource, Debug, Default)]
pub struct PortraitRoster(pub Vec<EntityUid>);

/// Container of the portrait entries.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct PortraitStrip;

/// One party member's portrait entry.
#[derive(Component, Debug, Clone, Copy)]
pub struct PortraitEntry {
    /// Runtime member identifier.
    pub uid: EntityUid,
    /// Zero-based party slot.
    pub slot: usize,
}

/// Filled part of a member's hit point bar.
#[derive(Component, Debug, Clone, Copy)]
pub struct HpFill(pub EntityUid);

/// Hit point text of a member.
#[derive(Component, Debug, Clone, Copy)]
pub struct HpText(pub EntityUid);

/// Fraction of hit points remaining, in `[0.0, 1.0]`.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::portraits::hp_fraction;
///
/// assert_eq!(hp_fraction(5, 20), 0.25);
/// assert_eq!(hp_fraction(30, 20), 1.0);
/// assert_eq!(hp_fraction(0, 0), 0.0);
/// ```
#[must_use]
pub fn hp_fraction(hp: u32, max_hp: u32) -> f32 {
    if max_hp == 0 {
        0.0
    } else {
        (hp as f32 / max_hp as f32).clamp(0.0, 1.0)
    }
}

/// Returns `true` when pressing `uid` at `now_secs` completes a double click
/// started by `previous` within `window_secs`.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::portraits::is_double_click;
/// use acrux_domain::types::EntityUid;
///
/// let uid = EntityUid::new();
/// assert!(is_double_click(Some((uid, 1.0)), uid, 1.2, 0.35));
/// assert!(!is_double_click(Some((uid, 1.0)), uid, 2.0, 0.35));
/// assert!(!is_double_click(None, uid, 1.0, 0.35));
/// ```
#[must_use]
pub fn is_double_click(
    previous: Option<(EntityUid, f64)>,
    uid: EntityUid,
    now_secs: f64,
    window_secs: f32,
) -> bool {
    previous.is_some_and(|(last, at)| last == uid && now_secs - at <= f64::from(window_secs))
}

pub(super) fn spawn(root: &mut ChildSpawnerCommands) {
    root.spawn((
        PortraitStrip,
        panel(Node {
            left: Val::Px(SCREEN_MARGIN_PX),
            bottom: Val::Px(SCREEN_MARGIN_PX),
            display: Display::None,
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(6.0),
            ..default()
        }),
    ));
}

fn on_portrait_press(
    mut press: On<PointerPress>,
    entries: Query<&PortraitEntry>,
    mut pressed: MessageWriter<PortraitPressed>,
) {
    if press.button != PointerButton::Primary {
        return;
    }
    if let Ok(entry) = entries.get(press.entity) {
        pressed.write(PortraitPressed(entry.uid));
        press.propagate(false);
    }
}

/// Turns portrait presses into lead selection and, on double click, a camera
/// snap. With Shift held, the press toggles that member's hold instead.
///
/// While aiming an ally, caster, or party spell on a party turn, portrait
/// presses are left to combat spell targeting instead of switching the lead.
#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_portrait_presses(
    mut pressed: MessageReader<PortraitPressed>,
    session: Res<GameSession>,
    combat: Option<Res<CombatView>>,
    targeting: Option<Res<Targeting>>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    settings: Res<ClientSettings>,
    time: Res<Time<Real>>,
    mut previous: Local<Option<(EntityUid, f64)>>,
    mut commands: MessageWriter<SimCommand>,
    mut snaps: MessageWriter<SnapCameraToLead>,
) {
    let aiming_ally = combat.as_deref().is_some_and(CombatView::is_party_turn)
        && targeting.as_deref().is_some_and(Targeting::targets_ally);
    if aiming_ally {
        pressed.clear();
        return;
    }
    let shift = keys.is_some_and(|k| k.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]));
    for &PortraitPressed(uid) in pressed.read() {
        if shift {
            commands.write_batch(
                toggle_member_hold(&session.0, uid)
                    .into_iter()
                    .map(SimCommand),
            );
            *previous = None;
            continue;
        }
        let now = time.elapsed_secs_f64();
        commands.write(SimCommand(GameCommand::SetLeadMember { entity_uid: uid }));
        if is_double_click(*previous, uid, now, settings.0.controls.double_tap_secs) {
            snaps.write(SnapCameraToLead);
            *previous = None;
        } else {
            *previous = Some((uid, now));
        }
    }
}

/// Recreates the strip whenever the party roster changes.
pub(super) fn rebuild_portraits(
    mut commands: Commands,
    session: Res<GameSession>,
    settings: Res<ClientSettings>,
    asset_server: Option<Res<AssetServer>>,
    images: Option<Res<Assets<Image>>>,
    mut roster: ResMut<PortraitRoster>,
    mut strips: Query<(Entity, &mut Node), With<PortraitStrip>>,
) {
    let members = session.0.party().map_or(&[][..], |p| p.members());
    if roster.0.iter().copied().eq(members.iter().map(|m| m.uid)) {
        return;
    }
    let Ok((strip, mut strip_node)) = strips.single_mut() else {
        return;
    };
    roster.0 = members.iter().map(|m| m.uid).collect();
    strip_node.display = if members.is_empty() {
        Display::None
    } else {
        Display::Flex
    };
    commands.entity(strip).despawn_related::<Children>();

    for (slot, member) in members.iter().enumerate() {
        let key = settings
            .0
            .controls
            .keys
            .select_member
            .get(slot)
            .map_or_else(String::new, |key| format!("{key:?}"));
        let [r, g, b] = member.portrait_color;
        let uid = member.uid;
        let mut entry = commands.spawn((
            ChildOf(strip),
            PortraitEntry { uid, slot },
            Node {
                width: Val::Px(ENTRY_WIDTH_PX),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                padding: UiRect::all(Val::Px(4.0)),
                border: UiRect::all(Val::Px(3.0)),
                border_radius: BorderRadius::all(Val::Px(5.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(ENTRY_BACKGROUND),
            BorderColor::all(PANEL_BORDER),
        ));
        entry.observe(on_portrait_press);
        entry.with_children(|entry| {
            match (
                &member.portrait_path,
                asset_server.as_deref(),
                images.as_deref(),
            ) {
                (Some(path), Some(server), Some(_)) => {
                    let handle: Handle<Image> = server.load(path.clone());
                    entry
                        .spawn((
                            Node {
                                height: Val::Px(PORTRAIT_HEIGHT_PX),
                                width: Val::Percent(100.0),
                                overflow: Overflow::clip(),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(r, g, b)),
                        ))
                        .with_children(|frame| {
                            frame.spawn((
                                ImageNode::new(handle),
                                Node {
                                    width: Val::Percent(100.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                            ));
                            frame
                                .spawn((
                                    Node {
                                        position_type: PositionType::Absolute,
                                        top: Val::Px(2.0),
                                        left: Val::Px(3.0),
                                        padding: UiRect::axes(Val::Px(3.0), Val::Px(1.0)),
                                        border_radius: BorderRadius::all(Val::Px(3.0)),
                                        ..default()
                                    },
                                    BackgroundColor(Color::srgba(0.05, 0.05, 0.08, 0.72)),
                                ))
                                .with_children(|badge| {
                                    badge.spawn(label(key, 11.0, TEXT_COLOR));
                                });
                        });
                }
                _ => {
                    entry
                        .spawn((
                            Node {
                                height: Val::Px(SWATCH_HEIGHT_PX),
                                padding: UiRect::all(Val::Px(2.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(r, g, b)),
                        ))
                        .with_children(|swatch| {
                            swatch.spawn(label(key, 12.0, TEXT_COLOR));
                        });
                }
            }
            entry.spawn(label(member.name.clone(), 13.0, TEXT_COLOR));
            entry
                .spawn((
                    Node {
                        height: Val::Px(7.0),
                        ..default()
                    },
                    BackgroundColor(Color::BLACK),
                ))
                .with_children(|bar| {
                    bar.spawn((
                        HpFill(uid),
                        Node {
                            height: Val::Percent(100.0),
                            ..default()
                        },
                        BackgroundColor(HP_COLOR),
                    ));
                });
            entry.spawn((HpText(uid), label("", 11.0, MUTED_TEXT_COLOR)));
        });
    }
}

/// Keeps the lead highlight, hold marks, spell target highlights, and hit
/// points current.
pub(super) fn update_portraits(
    session: Res<GameSession>,
    combat: Option<Res<CombatView>>,
    targeting: Option<Res<Targeting>>,
    mut entries: Query<(&PortraitEntry, &mut BackgroundColor, &mut BorderColor), Without<HpFill>>,
    mut fills: Query<(&HpFill, &mut Node, &mut BackgroundColor)>,
    mut texts: Query<(&HpText, &mut Text)>,
) {
    let Some(party) = session.0.party() else {
        return;
    };
    let held = |uid| {
        session.0.follow_mode() == PartyFollowMode::HoldSelected
            && uid != party.lead_member_uid()
            && session.0.is_held(uid)
    };
    let spell_target_in_range = |uid: EntityUid| -> bool {
        let Some(view) = combat.as_deref().filter(|v| v.is_party_turn()) else {
            return false;
        };
        let Some(caster) = view.current else {
            return false;
        };
        let Some(aim) = targeting.as_deref() else {
            return false;
        };
        if !aim.accepts_party_member(caster, uid) {
            return false;
        }
        let Targeting::Spell {
            target, range_m, ..
        } = aim
        else {
            return false;
        };
        if *target != SpellTarget::Ally {
            return true;
        }
        let reach = if *range_m > 0.0 {
            *range_m
        } else {
            STANDARD_REACH_M
        };
        match (
            session.0.combatant_position(caster),
            session.0.combatant_position(uid),
        ) {
            (Some(from), Some(to)) => from.distance(to) <= reach + 0.5,
            _ => true,
        }
    };
    for (entry, mut background, mut border) in &mut entries {
        let (fill, edge) = if spell_target_in_range(entry.uid) {
            (
                if entry.uid == party.lead_member_uid() {
                    LEAD_BACKGROUND
                } else {
                    ENTRY_BACKGROUND
                },
                TARGET_ALLY_BORDER,
            )
        } else if entry.uid == party.lead_member_uid() {
            (LEAD_BACKGROUND, ACCENT_COLOR)
        } else if held(entry.uid) {
            (ENTRY_BACKGROUND, HELD_BORDER)
        } else {
            (ENTRY_BACKGROUND, PANEL_BORDER)
        };
        background.set_if_neq(BackgroundColor(fill));
        border.set_if_neq(BorderColor::all(edge));
    }
    for (fill, mut node, mut color) in &mut fills {
        let Some(member) = party.member(fill.0) else {
            continue;
        };
        let fraction = hp_fraction(member.hp, member.max_hp);
        let width = Val::Percent(fraction * 100.0);
        if node.width != width {
            node.width = width;
        }
        color.set_if_neq(BackgroundColor(if fraction < 0.35 {
            HP_LOW_COLOR
        } else {
            HP_COLOR
        }));
    }
    for (hp, mut text) in &mut texts {
        if let Some(member) = party.member(hp.0) {
            let mark = if held(hp.0) { "  HOLD" } else { "" };
            set_text(
                &mut text,
                &format!("HP {}/{}{mark}", member.hp, member.max_hp),
            );
        }
    }
}
