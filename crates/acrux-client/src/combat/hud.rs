// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Combat interface built from `bevy_ui` nodes: initiative ribbon, turn
//! resource bar, hint line, overhead plates, and floating numbers.

use super::numbers::FloatingNumber;
use super::{CombatView, Targeting, known_spells};
use crate::hud::HudPanel;
use crate::session::{ClientSettings, GameSession, MainCamera};
use acrux_domain::magic::SpellTarget;
use acrux_domain::types::EntityUid;
use bevy::picking::Pickable;
use bevy::picking::events::PointerPress;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::text::FontSize;

const PANEL_BACKGROUND: Color = Color::srgba(0.07, 0.07, 0.09, 0.86);
const TEXT_COLOR: Color = Color::srgb(0.92, 0.90, 0.84);
const MUTED_TEXT_COLOR: Color = Color::srgb(0.66, 0.64, 0.58);
const ACCENT_COLOR: Color = Color::srgb(0.98, 0.80, 0.28);
const ALLY_TARGET_BORDER: Color = Color::srgb(0.30, 0.90, 0.42);
const FOE_TARGET_BORDER: Color = Color::srgb(0.95, 0.35, 0.25);
const PARTY_CARD: Color = Color::srgb(0.16, 0.24, 0.38);
const FOE_CARD: Color = Color::srgb(0.38, 0.16, 0.16);
const OUT_CARD: Color = Color::srgb(0.18, 0.18, 0.18);
const PIP_ON: Color = Color::srgb(0.35, 0.80, 0.45);
const PIP_OFF: Color = Color::srgb(0.22, 0.22, 0.24);
const PLATE_WIDTH_PX: f32 = 104.0;
const PLATE_RISE_M: f32 = 2.2;
const FLOAT_LIFETIME_SECS: f32 = 1.4;
const FLOAT_RISE_MPS: f32 = 0.9;

/// Root of the initiative ribbon.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct RibbonRoot;

/// Clickable combatant card on the initiative ribbon.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct RibbonCard {
    uid: EntityUid,
    is_party: bool,
}

/// An initiative ribbon card was pressed with the primary mouse button.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RibbonPressed {
    pub uid: EntityUid,
    pub is_party: bool,
}

/// Root of the turn resource bar.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct TurnBarRoot;

/// Which resource a pip shows.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pip {
    Action,
    Bonus,
    Reaction,
}

/// The filled part of the movement bar.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct MoveFill;

/// The movement readout, such as `7.5 / 9.0 m`.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct MoveText;

/// The round, turn, and hotkey line.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct HintText;

/// Overhead plate of one combatant.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct OverheadPlate(EntityUid);

/// The plate's name, HP, and condition text.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct PlateText(EntityUid);

/// The plate's HP bar fill.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct PlateFill(EntityUid);

/// A damage number rising from a combatant.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct FloatingText {
    target: EntityUid,
    age: f32,
    rgb: [f32; 3],
    last_world: Option<Vec3>,
}

fn label(text: impl Into<String>, size: f32, color: Color) -> (Text, TextFont, TextColor) {
    (
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

fn set_text(text: &mut Mut<Text>, value: &str) {
    if text.0 != value {
        value.clone_into(&mut text.0);
    }
}

/// Clears the exploration status bar along the top edge.
const BELOW_STATUS_BAR_PX: f32 = 52.0;
/// Clears the party portrait strip along the bottom edge.
pub(super) const ABOVE_PORTRAITS_PX: f32 = 150.0;

fn panel_node(node: Node) -> (HudPanel, Node, BackgroundColor) {
    (
        HudPanel,
        Node {
            position_type: PositionType::Absolute,
            padding: UiRect::all(Val::Px(6.0)),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            ..node
        },
        BackgroundColor(PANEL_BACKGROUND),
    )
}

pub(super) fn spawn_combat_hud(mut commands: Commands) {
    commands.spawn((
        RibbonRoot,
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            top: Val::Px(BELOW_STATUS_BAR_PX),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
    ));
    commands
        .spawn((
            TurnBarRoot,
            panel_node(Node {
                display: Display::None,
                bottom: Val::Px(ABOVE_PORTRAITS_PX),
                left: Val::Percent(50.0),
                margin: UiRect::left(Val::Px(-230.0)),
                width: Val::Px(460.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                ..default()
            }),
        ))
        .with_children(|bar| {
            bar.spawn(Node {
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|row| {
                for (pip, name) in [
                    (Pip::Action, "Action"),
                    (Pip::Bonus, "Bonus"),
                    (Pip::Reaction, "Reaction"),
                ] {
                    row.spawn((
                        pip,
                        Node {
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                            border_radius: BorderRadius::all(Val::Px(8.0)),
                            ..default()
                        },
                        BackgroundColor(PIP_ON),
                    ))
                    .with_children(|p| {
                        p.spawn(label(name, 12.0, Color::BLACK));
                    });
                }
                row.spawn((
                    Node {
                        flex_grow: 1.0,
                        height: Val::Px(10.0),
                        ..default()
                    },
                    BackgroundColor(PIP_OFF),
                ))
                .with_children(|track| {
                    track.spawn((
                        MoveFill,
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                        BackgroundColor(ACCENT_COLOR),
                    ));
                });
                row.spawn((MoveText, label("", 13.0, TEXT_COLOR)));
            });
            bar.spawn((HintText, label("", 12.0, MUTED_TEXT_COLOR)));
        });
}

fn on_ribbon_press(
    mut press: On<PointerPress>,
    cards: Query<&RibbonCard>,
    mut pressed: MessageWriter<RibbonPressed>,
) {
    if press.button != PointerButton::Primary {
        return;
    }
    if let Ok(card) = cards.get(press.entity) {
        pressed.write(RibbonPressed {
            uid: card.uid,
            is_party: card.is_party,
        });
        press.propagate(false);
    }
}

pub(super) fn update_ribbon(
    mut commands: Commands,
    view: Res<CombatView>,
    targeting: Res<Targeting>,
    mut roots: Query<(Entity, &mut Node), With<RibbonRoot>>,
) {
    if !view.is_changed() && !targeting.is_changed() {
        return;
    }
    for (root, mut node) in &mut roots {
        node.display = if view.active {
            Display::Flex
        } else {
            Display::None
        };
        commands.entity(root).despawn_children();
        if !view.active {
            continue;
        }
        let caster = view.current;
        commands.entity(root).with_children(|ribbon| {
            for entry in &view.order {
                let current = caster == Some(entry.uid);
                let background = if entry.out {
                    OUT_CARD
                } else if entry.is_party {
                    PARTY_CARD
                } else {
                    FOE_CARD
                };
                let target_border = if !entry.out && view.is_party_turn() {
                    match (&*targeting, caster) {
                        (Targeting::Spell { .. }, Some(caster_uid))
                            if entry.is_party
                                && targeting.accepts_party_member(caster_uid, entry.uid) =>
                        {
                            Some(ALLY_TARGET_BORDER)
                        }
                        (
                            Targeting::Spell {
                                target: SpellTarget::Enemy,
                                ..
                            },
                            _,
                        ) if !entry.is_party => Some(FOE_TARGET_BORDER),
                        _ => None,
                    }
                } else {
                    None
                };
                let border_color = target_border.unwrap_or(if current {
                    ACCENT_COLOR
                } else {
                    MUTED_TEXT_COLOR
                });
                let border_px = if current || target_border.is_some() {
                    3.0
                } else {
                    1.0
                };
                let name: String = entry.name.chars().take(10).collect();
                ribbon
                    .spawn((
                        HudPanel,
                        RibbonCard {
                            uid: entry.uid,
                            is_party: entry.is_party,
                        },
                        Node {
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            width: Val::Px(84.0),
                            margin: UiRect::horizontal(Val::Px(2.0)),
                            padding: UiRect::all(Val::Px(4.0)),
                            border: UiRect::all(Val::Px(border_px)),
                            border_radius: BorderRadius::all(Val::Px(6.0)),
                            ..default()
                        },
                        BackgroundColor(background),
                        BorderColor::all(border_color),
                    ))
                    .observe(on_ribbon_press)
                    .with_children(|card| {
                        card.spawn(label(name, 13.0, TEXT_COLOR));
                        card.spawn(label(
                            format!("Init {}", entry.initiative),
                            11.0,
                            MUTED_TEXT_COLOR,
                        ));
                    });
            }
        });
    }
}

pub(super) fn update_turn_bar(
    view: Res<CombatView>,
    settings: Res<ClientSettings>,
    mut roots: Query<&mut Node, (With<TurnBarRoot>, Without<MoveFill>)>,
    mut pips: Query<(&Pip, &mut BackgroundColor)>,
    mut fills: Query<&mut Node, (With<MoveFill>, Without<TurnBarRoot>)>,
    mut texts: Query<&mut Text, With<MoveText>>,
) {
    let show = view.active;
    for mut node in &mut roots {
        node.display = if show { Display::Flex } else { Display::None };
    }
    if !show {
        return;
    }
    let bar = view
        .current
        .and_then(|uid| view.bars.get(&uid).copied())
        .unwrap_or_default();
    for (pip, mut color) in &mut pips {
        let on = match pip {
            Pip::Action => bar.action,
            Pip::Bonus => bar.bonus_action,
            Pip::Reaction => bar.reaction,
        };
        color.0 = if on { PIP_ON } else { PIP_OFF };
    }
    let fraction = if bar.movement_budget_m > 0.0 {
        (bar.movement_remaining_m / bar.movement_budget_m).clamp(0.0, 1.0)
    } else {
        0.0
    };
    for mut node in &mut fills {
        node.width = Val::Percent(fraction * 100.0);
    }
    let unit = settings.0.display_unit;
    let readout = format!(
        "{} / {}",
        unit.format_distance(bar.movement_remaining_m),
        unit.format_distance(bar.movement_budget_m)
    );
    for mut text in &mut texts {
        set_text(&mut text, &readout);
    }
}

pub(super) fn update_hint(
    view: Res<CombatView>,
    session: Res<GameSession>,
    targeting: Res<Targeting>,
    mut texts: Query<&mut Text, With<HintText>>,
) {
    if !view.active {
        return;
    }
    let Some(uid) = view.current else {
        return;
    };
    let line = if let Targeting::Spell {
        spell_id, target, ..
    } = &*targeting
    {
        let name = session
            .0
            .rules()
            .spells
            .get(spell_id)
            .map_or_else(|| spell_id.to_string(), |s| s.name.clone());
        let prompt = match target {
            SpellTarget::Ally => "click an ally or portrait",
            SpellTarget::Caster => "click caster or portrait",
            SpellTarget::Party => "click an ally, portrait, or ground",
            SpellTarget::Enemy => "click an enemy",
            SpellTarget::Point => "click a target point",
        };
        format!("Aim {name}: {prompt}, Esc or right click to cancel")
    } else if view.is_party_turn() {
        let spells: Vec<String> = known_spells(&session, uid)
            .iter()
            .take(9)
            .enumerate()
            .map(|(i, id)| {
                let name = session
                    .0
                    .rules()
                    .spells
                    .get(id)
                    .map_or_else(|| id.to_string(), |s| s.name.clone());
                format!("{} {name}", i + 1)
            })
            .collect();
        let flee_label = if session.0.can_flee() {
            "B Flee"
        } else {
            "Boss - No Flee"
        };
        format!(
            "Round {} - {} | Z Dash, X Disengage, Enter End turn, {flee_label} | {}",
            view.round,
            view.name(uid),
            if spells.is_empty() {
                "no spells".to_string()
            } else {
                spells.join(", ")
            }
        )
    } else {
        format!("Round {} - {} is acting", view.round, view.name(uid))
    };
    for mut text in &mut texts {
        set_text(&mut text, &line);
    }
}

pub(super) fn sync_plates(
    mut commands: Commands,
    view: Res<CombatView>,
    plates: Query<(Entity, &OverheadPlate)>,
) {
    let wanted: Vec<EntityUid> = if view.active {
        view.order
            .iter()
            .filter(|e| !e.out)
            .map(|e| e.uid)
            .collect()
    } else {
        Vec::new()
    };
    for (entity, plate) in &plates {
        if !wanted.contains(&plate.0) {
            commands.entity(entity).despawn();
        }
    }
    for uid in wanted {
        if plates.iter().any(|(_, p)| p.0 == uid) {
            continue;
        }
        commands
            .spawn((
                OverheadPlate(uid),
                Node {
                    position_type: PositionType::Absolute,
                    display: Display::None,
                    width: Val::Px(PLATE_WIDTH_PX),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|plate| {
                plate.spawn((PlateText(uid), label("", 12.0, TEXT_COLOR)));
                plate
                    .spawn((
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Px(5.0),
                            ..default()
                        },
                        BackgroundColor(PIP_OFF),
                    ))
                    .with_children(|track| {
                        track.spawn((
                            PlateFill(uid),
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Percent(100.0),
                                ..default()
                            },
                            BackgroundColor(PIP_ON),
                        ));
                    });
            });
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_plates(
    view: Res<CombatView>,
    session: Res<GameSession>,
    cameras: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut plates: Query<(&OverheadPlate, &mut Node), Without<PlateFill>>,
    mut texts: Query<(&PlateText, &mut Text)>,
    mut fills: Query<(&PlateFill, &mut Node, &mut BackgroundColor), Without<OverheadPlate>>,
) {
    let Ok((camera, camera_transform)) = cameras.single() else {
        return;
    };
    let health = |uid: EntityUid| {
        session
            .0
            .combatant_health(uid)
            .or_else(|| view.health.get(&uid).copied())
    };
    for (plate, mut node) in &mut plates {
        let screen = session.0.combatant_position(plate.0).and_then(|p| {
            let head = Vec3::new(p.x(), p.y() + PLATE_RISE_M, p.z());
            camera.world_to_viewport(camera_transform, head).ok()
        });
        match screen {
            Some(point) => {
                node.display = Display::Flex;
                node.left = Val::Px(point.x - PLATE_WIDTH_PX * 0.5);
                node.top = Val::Px(point.y);
            }
            None => node.display = Display::None,
        }
    }
    for (plate, mut text) in &mut texts {
        let mut line = view.name(plate.0);
        if let Some((hp, max)) = health(plate.0) {
            line.push_str(&format!(" {hp}/{max}"));
        }
        if let Some(conditions) = view.conditions.get(&plate.0).filter(|c| !c.is_empty()) {
            line.push_str(&format!(" [{}]", conditions.join(", ")));
        }
        set_text(&mut text, &line);
    }
    for (plate, mut node, mut color) in &mut fills {
        let ratio = health(plate.0).map_or(1.0, |(hp, max)| {
            if max == 0 {
                0.0
            } else {
                (hp as f32 / max as f32).clamp(0.0, 1.0)
            }
        });
        node.width = Val::Percent(ratio * 100.0);
        color.0 = Color::srgb(1.0 - ratio * 0.6, 0.25 + ratio * 0.6, 0.25);
    }
}

pub(super) fn spawn_floating(commands: &mut Commands, number: &FloatingNumber) {
    let rgb = number.kind.color();
    let text = match number.tag {
        Some(tag) => format!("{} ({tag})", number.text),
        None => number.text.clone(),
    };
    commands.spawn((
        FloatingText {
            target: number.target,
            age: 0.0,
            rgb,
            last_world: None,
        },
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            ..default()
        },
        Pickable::IGNORE,
        label(text, 18.0, Color::srgb(rgb[0], rgb[1], rgb[2])),
    ));
}

pub(super) fn animate_floating(
    mut commands: Commands,
    time: Res<Time>,
    session: Res<GameSession>,
    cameras: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut numbers: Query<(Entity, &mut FloatingText, &mut Node, &mut TextColor)>,
) {
    let camera = cameras.single().ok();
    for (entity, mut number, mut node, mut color) in &mut numbers {
        number.age += time.delta_secs();
        if number.age >= FLOAT_LIFETIME_SECS {
            commands.entity(entity).despawn();
            continue;
        }
        if let Some(p) = session.0.combatant_position(number.target) {
            number.last_world = Some(Vec3::new(p.x(), p.y() + 1.8, p.z()));
        }
        let (Some((camera, camera_transform)), Some(world)) = (camera, number.last_world) else {
            continue;
        };
        let lifted = world + Vec3::Y * (number.age * FLOAT_RISE_MPS);
        if let Ok(point) = camera.world_to_viewport(camera_transform, lifted) {
            node.display = Display::Flex;
            node.left = Val::Px(point.x - 12.0);
            node.top = Val::Px(point.y);
        }
        let alpha = (1.0 - number.age / FLOAT_LIFETIME_SECS).clamp(0.0, 1.0);
        color.0 = Color::srgba(number.rgb[0], number.rgb[1], number.rgb[2], alpha);
    }
}
