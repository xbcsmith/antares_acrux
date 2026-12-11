// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Active ability hotbar: the current combatant's feat maneuvers and
//! metamagic toggles along the bottom of the screen.
//!
//! | Input | Effect |
//! | --- | --- |
//! | `F1` to `F5` (`controls.keys.maneuver_hotbar`) | Use the nth maneuver. Over a hostile it attacks at once; otherwise click a hostile next. A stance toggles. |
//! | Click a maneuver button | Same, always aiming first (the cursor is on the bar) |
//! | Click a metamagic button | Toggle it for the next spell cast |
//! | `Esc` or right click | Cancel aiming |
//!
//! In combat the hotbar keys take priority over `select_member`, which shares
//! `F1` to `F5` by default. Cooldowns count down per round as in the
//! simulation: set from the maneuver's profile when it is used, one fewer at
//! every round start, cleared when an encounter starts or ends.

use super::hud::ABOVE_PORTRAITS_PX;
use super::{CombatView, TurnBar};
use crate::hud::HudPanel;
use crate::input::{PointerProbe, PointerTarget};
use crate::session::{
    ClientSettings, GameSession, InteractableEntity, SimCommand, SimEvent, key_code,
};
use acrux_domain::config::InputKey;
use acrux_domain::feats::{KnownManeuver, ManeuverKind, Metamagic};
use acrux_domain::interaction::InteractableKind;
use acrux_domain::tactics::ActionCost;
use acrux_domain::types::EntityUid;
use acrux_protocol::GameCommand;
use acrux_protocol::GameEvent;
use acrux_protocol::combat::{CombatCommand, CombatEvent};
use bevy::picking::events::PointerPress;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::text::FontSize;

/// Most maneuvers the bar shows (one per hotbar key).
pub const HOTBAR_SLOTS: usize = 5;

const SLOT_READY: Color = Color::srgb(0.16, 0.24, 0.38);
const SLOT_ACTIVE: Color = Color::srgb(0.55, 0.42, 0.12);
const SLOT_OFF: Color = Color::srgb(0.18, 0.18, 0.2);
const PANEL_BACKGROUND: Color = Color::srgba(0.07, 0.07, 0.09, 0.86);
const TEXT_COLOR: Color = Color::srgb(0.92, 0.90, 0.84);

/// Client-side ability state for the running encounter.
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct HotbarState {
    /// Rounds left before a combatant may use a maneuver again.
    pub cooldowns: Vec<(EntityUid, ManeuverKind, u8)>,
    /// Stances currently on.
    pub stances: Vec<(EntityUid, ManeuverKind)>,
    /// Metamagic that applies to the next spell cast.
    pub metamagic: Vec<Metamagic>,
    /// A maneuver waiting for a hostile to be clicked.
    pub aiming: Option<ManeuverKind>,
}

impl HotbarState {
    /// Folds one combat event into the state.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::combat::hotbar::HotbarState;
    /// use acrux_domain::feats::ManeuverKind;
    /// use acrux_domain::types::EntityUid;
    /// use acrux_protocol::combat::CombatEvent;
    ///
    /// let uid = EntityUid::new();
    /// let mut state = HotbarState::default();
    /// state.apply(&CombatEvent::ManeuverUsed {
    ///     uid,
    ///     maneuver: ManeuverKind::Knockdown,
    ///     target: None,
    /// });
    /// assert_eq!(state.cooldown(uid, ManeuverKind::Knockdown), 3);
    /// state.apply(&CombatEvent::RoundStarted { round: 2 });
    /// assert_eq!(state.cooldown(uid, ManeuverKind::Knockdown), 2);
    /// ```
    pub fn apply(&mut self, event: &CombatEvent) {
        match event {
            CombatEvent::Started { .. } | CombatEvent::Ended { .. } => *self = Self::default(),
            CombatEvent::RoundStarted { .. } => {
                for (_, _, rounds) in &mut self.cooldowns {
                    *rounds = rounds.saturating_sub(1);
                }
                self.cooldowns.retain(|(_, _, rounds)| *rounds > 0);
            }
            CombatEvent::TurnStarted { .. } => {
                self.aiming = None;
                self.metamagic.clear();
            }
            CombatEvent::ManeuverUsed { uid, maneuver, .. } => {
                self.aiming = None;
                let rounds = maneuver.profile().cooldown_rounds;
                self.cooldowns
                    .retain(|(u, k, _)| !(u == uid && k == maneuver));
                if rounds > 0 {
                    self.cooldowns.push((*uid, *maneuver, rounds));
                }
            }
            CombatEvent::StanceChanged {
                uid,
                maneuver,
                active,
            } => {
                self.stances.retain(|(u, k)| !(u == uid && k == maneuver));
                if *active {
                    self.stances.push((*uid, *maneuver));
                }
            }
            _ => {}
        }
    }

    /// Rounds before `uid` may use `kind` again; zero when ready.
    #[must_use]
    pub fn cooldown(&self, uid: EntityUid, kind: ManeuverKind) -> u8 {
        self.cooldowns
            .iter()
            .find(|(u, k, _)| *u == uid && *k == kind)
            .map_or(0, |(_, _, rounds)| *rounds)
    }

    /// Whether the stance is on for `uid`.
    #[must_use]
    pub fn stance_on(&self, uid: EntityUid, kind: ManeuverKind) -> bool {
        self.stances.iter().any(|(u, k)| *u == uid && *k == kind)
    }

    /// Switches a metamagic on or off for the next cast.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::combat::hotbar::HotbarState;
    /// use acrux_domain::feats::Metamagic;
    ///
    /// let mut state = HotbarState::default();
    /// state.toggle_metamagic(Metamagic::Widen);
    /// assert_eq!(state.metamagic, [Metamagic::Widen]);
    /// state.toggle_metamagic(Metamagic::Widen);
    /// assert!(state.metamagic.is_empty());
    /// ```
    pub fn toggle_metamagic(&mut self, metamagic: Metamagic) {
        if let Some(index) = self.metamagic.iter().position(|m| *m == metamagic) {
            self.metamagic.remove(index);
        } else {
            self.metamagic.push(metamagic);
        }
    }
}

/// Display name of a maneuver.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::hotbar::maneuver_label;
/// use acrux_domain::feats::ManeuverKind;
///
/// assert_eq!(maneuver_label(ManeuverKind::PowerAttack), "Power Attack");
/// ```
#[must_use]
pub const fn maneuver_label(kind: ManeuverKind) -> &'static str {
    match kind {
        ManeuverKind::PowerAttack => "Power Attack",
        ManeuverKind::Knockdown => "Knockdown",
        ManeuverKind::Cleave => "Cleave",
        ManeuverKind::SneakAttack => "Sneak Attack",
        ManeuverKind::DefensiveStance => "Defensive Stance",
    }
}

/// Display name of a metamagic.
#[must_use]
pub const fn metamagic_label(metamagic: Metamagic) -> &'static str {
    match metamagic {
        Metamagic::Extend => "Extend",
        Metamagic::Empower => "Empower",
        Metamagic::Widen => "Widen",
        Metamagic::Quicken => "Quicken",
    }
}

/// Whether a maneuver is a stance (toggled, not aimed).
#[must_use]
pub const fn is_stance(kind: ManeuverKind) -> bool {
    matches!(kind, ManeuverKind::DefensiveStance)
}

/// One button of the maneuver bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotView {
    /// Position on the bar, from 0.
    pub index: usize,
    /// Maneuver.
    pub kind: ManeuverKind,
    /// Key label, such as `F1`.
    pub key: String,
    /// Rounds of cooldown left.
    pub cooldown: u8,
    /// A stance that is on.
    pub active: bool,
    /// Can be used now: off cooldown and its turn resource is free.
    pub available: bool,
}

/// Whether a maneuver can be used now.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::TurnBar;
/// use acrux_client::combat::hotbar::slot_available;
/// use acrux_domain::feats::ManeuverKind;
///
/// let spent = TurnBar { action: false, ..TurnBar::default() };
/// assert!(!slot_available(ManeuverKind::Cleave, 0, Some(&spent)));
/// assert!(!slot_available(ManeuverKind::Cleave, 1, None));
/// // Free maneuvers need no resource.
/// assert!(slot_available(ManeuverKind::PowerAttack, 0, Some(&spent)));
/// ```
#[must_use]
pub fn slot_available(kind: ManeuverKind, cooldown: u8, bar: Option<&TurnBar>) -> bool {
    if cooldown > 0 {
        return false;
    }
    match kind.profile().action_cost {
        ActionCost::Free => true,
        ActionCost::Action => bar.is_some_and(|b| b.action),
        ActionCost::BonusAction => bar.is_some_and(|b| b.bonus_action),
        ActionCost::Reaction => bar.is_some_and(|b| b.reaction),
    }
}

/// The bar for combatant `uid`: up to [`HOTBAR_SLOTS`] maneuvers in order.
#[must_use]
pub fn slot_views(
    known: &[KnownManeuver],
    uid: EntityUid,
    state: &HotbarState,
    bar: Option<&TurnBar>,
    keys: &[InputKey; HOTBAR_SLOTS],
) -> Vec<SlotView> {
    known
        .iter()
        .zip(keys)
        .enumerate()
        .map(|(index, (maneuver, key))| {
            let cooldown = state.cooldown(uid, maneuver.kind);
            SlotView {
                index,
                kind: maneuver.kind,
                key: format!("{key:?}"),
                cooldown,
                active: state.stance_on(uid, maneuver.kind),
                available: slot_available(maneuver.kind, cooldown, bar),
            }
        })
        .collect()
}

/// The slot whose key was just pressed, using `pressed` to ask about a key.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::hotbar::key_slot;
/// use acrux_domain::config::InputKey;
///
/// let keys = [InputKey::F1, InputKey::F2, InputKey::F3, InputKey::F4, InputKey::F5];
/// assert_eq!(key_slot(&keys, |k| k == InputKey::F3), Some(2));
/// assert_eq!(key_slot(&keys, |_| false), None);
/// ```
#[must_use]
pub fn key_slot(
    keys: &[InputKey; HOTBAR_SLOTS],
    pressed: impl Fn(InputKey) -> bool,
) -> Option<usize> {
    keys.iter().position(|k| pressed(*k))
}

/// What using a maneuver does.
#[derive(Debug, Clone, PartialEq)]
pub enum HotbarIntent {
    /// Send this command now.
    Send(CombatCommand),
    /// Wait for a hostile to be clicked.
    Aim(ManeuverKind),
}

/// The intent for using `kind`, given the hostile under the cursor if any.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::hotbar::{HotbarIntent, intent_for};
/// use acrux_domain::feats::ManeuverKind;
/// use acrux_domain::types::EntityUid;
/// use acrux_protocol::combat::CombatCommand;
///
/// let foe = EntityUid::new();
/// assert_eq!(
///     intent_for(ManeuverKind::Cleave, Some(foe)),
///     HotbarIntent::Send(CombatCommand::UseManeuver {
///         maneuver: ManeuverKind::Cleave,
///         target_uid: Some(foe),
///     })
/// );
/// assert_eq!(intent_for(ManeuverKind::Cleave, None), HotbarIntent::Aim(ManeuverKind::Cleave));
/// assert!(matches!(
///     intent_for(ManeuverKind::DefensiveStance, None),
///     HotbarIntent::Send(CombatCommand::ToggleStance { .. })
/// ));
/// ```
#[must_use]
pub fn intent_for(kind: ManeuverKind, hovered_hostile: Option<EntityUid>) -> HotbarIntent {
    if is_stance(kind) {
        return HotbarIntent::Send(CombatCommand::ToggleStance { maneuver: kind });
    }
    match hovered_hostile {
        Some(target) => HotbarIntent::Send(CombatCommand::UseManeuver {
            maneuver: kind,
            target_uid: Some(target),
        }),
        None => HotbarIntent::Aim(kind),
    }
}

/// Adds the enabled metamagic to a spell cast; other commands are unchanged.
///
/// # Examples
///
/// ```
/// use acrux_client::combat::hotbar::with_metamagic;
/// use acrux_domain::feats::Metamagic;
/// use acrux_protocol::combat::CombatCommand;
///
/// assert_eq!(with_metamagic(CombatCommand::Dash, &[Metamagic::Widen]), CombatCommand::Dash);
/// ```
#[must_use]
pub fn with_metamagic(command: CombatCommand, enabled: &[Metamagic]) -> CombatCommand {
    match command {
        CombatCommand::CastSpell { spell_id, aim, .. } => CombatCommand::CastSpell {
            spell_id,
            aim,
            metamagic: enabled.to_vec(),
        },
        other => other,
    }
}

/// Maneuvers and metamagic the current combatant knows, if it is a party
/// member's turn.
fn current_abilities(
    session: &GameSession,
    view: &CombatView,
) -> Option<(EntityUid, Vec<KnownManeuver>, Vec<Metamagic>)> {
    if !view.is_party_turn() {
        return None;
    }
    let uid = view.current?;
    let sheet = session.0.party()?.member(uid)?.sheet.as_ref()?;
    let feats = &session.0.rules().feats;
    Some((
        uid,
        feats.maneuvers_known(sheet),
        feats.metamagic_known(sheet),
    ))
}

/// Root node of the hotbar.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct HotbarRoot;

/// A clickable hotbar button.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HotbarButton {
    /// A maneuver, and whether it can be used now.
    Maneuver(ManeuverKind, bool),
    /// A metamagic toggle.
    Metamagic(Metamagic),
}

pub(super) fn spawn_hotbar(mut commands: Commands) {
    commands.spawn((
        HotbarRoot,
        HudPanel,
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            bottom: Val::Px(ABOVE_PORTRAITS_PX + 76.0),
            left: Val::Percent(50.0),
            margin: UiRect::left(Val::Px(-230.0)),
            width: Val::Px(460.0),
            padding: UiRect::all(Val::Px(6.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(4.0),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            ..default()
        },
        BackgroundColor(PANEL_BACKGROUND),
    ));
}

pub(super) fn ingest_hotbar_events(
    mut events: MessageReader<SimEvent>,
    mut state: ResMut<HotbarState>,
) {
    for SimEvent(event) in events.read() {
        if let GameEvent::Combat(combat) = event {
            state.apply(combat);
        }
    }
}

/// What the bar drew last, so it only rebuilds on change.
type Drawn = (Vec<SlotView>, Vec<(Metamagic, bool)>, Option<ManeuverKind>);

fn text(value: impl Into<String>, size: f32) -> (Text, TextFont, TextColor) {
    (
        Text::new(value),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(TEXT_COLOR),
    )
}

pub(super) fn update_hotbar(
    mut commands: Commands,
    view: Res<CombatView>,
    state: Res<HotbarState>,
    session: Res<GameSession>,
    settings: Res<ClientSettings>,
    mut roots: Query<(Entity, &mut Node), With<HotbarRoot>>,
    mut drawn: Local<Option<Drawn>>,
) {
    let abilities = current_abilities(&session, &view);
    for (root, mut node) in &mut roots {
        let shown = abilities.as_ref().is_some_and(|(_, maneuvers, metamagic)| {
            !maneuvers.is_empty() || !metamagic.is_empty()
        });
        node.display = if shown { Display::Flex } else { Display::None };
        let Some((uid, maneuvers, metamagic)) = abilities.as_ref().filter(|_| shown) else {
            *drawn = None;
            continue;
        };
        let slots = slot_views(
            maneuvers,
            *uid,
            &state,
            view.bars.get(uid),
            &settings.0.controls.keys.maneuver_hotbar,
        );
        let toggles: Vec<(Metamagic, bool)> = metamagic
            .iter()
            .map(|m| (*m, state.metamagic.contains(m)))
            .collect();
        let now: Drawn = (slots, toggles, state.aiming);
        if drawn.as_ref() == Some(&now) {
            continue;
        }
        commands.entity(root).despawn_children();
        let (slots, toggles, aiming) = &now;
        commands.entity(root).with_children(|bar| {
            bar.spawn(Node {
                column_gap: Val::Px(6.0),
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|row| {
                for slot in slots {
                    let color = if slot.active || *aiming == Some(slot.kind) {
                        SLOT_ACTIVE
                    } else if slot.available {
                        SLOT_READY
                    } else {
                        SLOT_OFF
                    };
                    let caption = if slot.cooldown > 0 {
                        format!(
                            "[{}] {} ({})",
                            slot.key,
                            maneuver_label(slot.kind),
                            slot.cooldown
                        )
                    } else {
                        format!("[{}] {}", slot.key, maneuver_label(slot.kind))
                    };
                    row.spawn((
                        Pickable::default(),
                        HotbarButton::Maneuver(slot.kind, slot.available),
                        Node {
                            padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            ..default()
                        },
                        BackgroundColor(color),
                    ))
                    .observe(on_hotbar_press)
                    .with_children(|b| {
                        b.spawn(text(caption, 13.0));
                    });
                }
            });
            if !toggles.is_empty() {
                bar.spawn(Node {
                    column_gap: Val::Px(6.0),
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(text("Metamagic:", 12.0));
                    for (metamagic, on) in toggles {
                        row.spawn((
                            Pickable::default(),
                            HotbarButton::Metamagic(*metamagic),
                            Node {
                                padding: UiRect::axes(Val::Px(8.0), Val::Px(2.0)),
                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                ..default()
                            },
                            BackgroundColor(if *on { SLOT_ACTIVE } else { SLOT_READY }),
                        ))
                        .observe(on_hotbar_press)
                        .with_children(|b| {
                            b.spawn(text(metamagic_label(*metamagic), 12.0));
                        });
                    }
                });
            }
        });
        *drawn = Some(now);
    }
}

/// Applies an intent: send the command or start aiming.
fn run_intent(
    intent: HotbarIntent,
    state: &mut HotbarState,
    targeting: &mut super::Targeting,
    out: &mut MessageWriter<SimCommand>,
) {
    *targeting = super::Targeting::None;
    match intent {
        HotbarIntent::Send(command) => {
            state.aiming = None;
            out.write(SimCommand(GameCommand::Combat(command)));
        }
        HotbarIntent::Aim(kind) => state.aiming = Some(kind),
    }
}

/// Hotbar keys. Runs before the general input so it can take `F1`..`F5` from
/// the party-slot keys during a party turn.
#[allow(clippy::too_many_arguments)]
pub(super) fn hotbar_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    settings: Res<ClientSettings>,
    view: Res<CombatView>,
    session: Res<GameSession>,
    probe: Res<PointerProbe>,
    ui: Res<crate::session::UiPointerState>,
    entities: Query<&InteractableEntity>,
    mut state: ResMut<HotbarState>,
    mut targeting: ResMut<super::Targeting>,
    mut out: MessageWriter<SimCommand>,
) {
    let Some((uid, maneuvers, _)) = current_abilities(&session, &view) else {
        return;
    };
    let bindings = settings.0.controls.keys.maneuver_hotbar;
    let Some(slot) = key_slot(&bindings, |k| keys.just_pressed(key_code(k))) else {
        return;
    };
    // The hotbar owns these keys during a party turn, even for empty slots.
    keys.clear_just_pressed(key_code(bindings[slot]));
    let slots = slot_views(&maneuvers, uid, &state, view.bars.get(&uid), &bindings);
    let Some(slot) = slots.get(slot).filter(|s| s.available) else {
        return;
    };
    let hostile = match probe.0 {
        PointerTarget::Interactable { entity, uid }
            if !ui.over_ui
                && entities
                    .get(entity)
                    .is_ok_and(|e| e.kind == InteractableKind::Monster) =>
        {
            Some(uid)
        }
        _ => None,
    };
    run_intent(
        intent_for(slot.kind, hostile),
        &mut state,
        &mut targeting,
        &mut out,
    );
}

/// A press on a hotbar button.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HotbarPressed(HotbarButton);

fn on_hotbar_press(
    mut press: On<PointerPress>,
    buttons: Query<&HotbarButton>,
    mut pressed: MessageWriter<HotbarPressed>,
) {
    if press.button != PointerButton::Primary {
        return;
    }
    if let Ok(button) = buttons.get(press.entity) {
        pressed.write(HotbarPressed(*button));
        press.propagate(false);
    }
}

/// Applies hotbar button presses.
pub(super) fn hotbar_clicks(
    mut pressed: MessageReader<HotbarPressed>,
    view: Res<CombatView>,
    mut state: ResMut<HotbarState>,
    mut targeting: ResMut<super::Targeting>,
    mut out: MessageWriter<SimCommand>,
) {
    if !view.is_party_turn() {
        return;
    }
    for HotbarPressed(button) in pressed.read() {
        match *button {
            HotbarButton::Maneuver(kind, true) => {
                run_intent(intent_for(kind, None), &mut state, &mut targeting, &mut out);
            }
            HotbarButton::Maneuver(_, false) => {}
            HotbarButton::Metamagic(metamagic) => state.toggle_metamagic(metamagic),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::types::ContentId;

    fn known(kind: ManeuverKind) -> KnownManeuver {
        KnownManeuver {
            feat_id: ContentId::new("feat").unwrap_or_else(|_| panic!("valid id")),
            kind,
            condition: None,
        }
    }

    const KEYS: [InputKey; HOTBAR_SLOTS] = [
        InputKey::F1,
        InputKey::F2,
        InputKey::F3,
        InputKey::F4,
        InputKey::F5,
    ];

    #[test]
    fn test_apply_with_use_round_and_stance_events_tracks_cooldowns_and_stances() {
        let (a, b) = (EntityUid::new(), EntityUid::new());
        let mut state = HotbarState::default();
        let used = |uid, maneuver| CombatEvent::ManeuverUsed {
            uid,
            maneuver,
            target: None,
        };
        state.apply(&used(a, ManeuverKind::Knockdown));
        state.apply(&used(b, ManeuverKind::Cleave));
        // Free maneuvers have no cooldown.
        state.apply(&used(a, ManeuverKind::PowerAttack));
        assert_eq!(state.cooldown(a, ManeuverKind::Knockdown), 3);
        assert_eq!(state.cooldown(a, ManeuverKind::PowerAttack), 0);
        for expected in [(2, 1), (1, 0), (0, 0)] {
            state.apply(&CombatEvent::RoundStarted { round: 2 });
            assert_eq!(
                (
                    state.cooldown(a, ManeuverKind::Knockdown),
                    state.cooldown(b, ManeuverKind::Cleave)
                ),
                expected
            );
        }
        let stance = |active| CombatEvent::StanceChanged {
            uid: a,
            maneuver: ManeuverKind::DefensiveStance,
            active,
        };
        state.apply(&stance(true));
        assert!(state.stance_on(a, ManeuverKind::DefensiveStance));
        assert!(!state.stance_on(b, ManeuverKind::DefensiveStance));
        state.apply(&stance(false));
        assert!(!state.stance_on(a, ManeuverKind::DefensiveStance));
        // An encounter boundary resets everything.
        state.apply(&used(a, ManeuverKind::Knockdown));
        state.toggle_metamagic(Metamagic::Extend);
        state.apply(&CombatEvent::Started {
            encounter_uid: EntityUid::new(),
            order: Vec::new(),
        });
        assert_eq!(state, HotbarState::default());
    }

    #[test]
    fn test_slot_views_with_cooldown_and_spent_resources_marks_availability() {
        let uid = EntityUid::new();
        let mut state = HotbarState::default();
        state.apply(&CombatEvent::ManeuverUsed {
            uid,
            maneuver: ManeuverKind::Cleave,
            target: None,
        });
        let bar = TurnBar {
            action: true,
            bonus_action: false,
            ..TurnBar::default()
        };
        let maneuvers: Vec<_> = [
            ManeuverKind::PowerAttack,
            ManeuverKind::Cleave,
            ManeuverKind::Knockdown,
            ManeuverKind::DefensiveStance,
        ]
        .into_iter()
        .map(known)
        .collect();
        let slots = slot_views(&maneuvers, uid, &state, Some(&bar), &KEYS);
        let summary: Vec<_> = slots
            .iter()
            .map(|s| (s.key.as_str(), s.cooldown, s.available))
            .collect();
        assert_eq!(
            summary,
            [
                ("F1", 0, true),
                ("F2", 2, false),
                ("F3", 0, true),
                ("F4", 0, false),
            ]
        );
        // More maneuvers than keys are dropped.
        let many: Vec<_> = (0..7).map(|_| known(ManeuverKind::PowerAttack)).collect();
        assert_eq!(
            slot_views(&many, uid, &state, None, &KEYS).len(),
            HOTBAR_SLOTS
        );
    }

    #[test]
    fn test_with_metamagic_on_cast_adds_enabled_and_ignores_other_commands() {
        use acrux_protocol::combat::SpellAim;
        let spell = ContentId::new("fireball").unwrap_or_else(|_| panic!("valid id"));
        let cast = CombatCommand::CastSpell {
            spell_id: spell.clone(),
            aim: SpellAim::Entity(EntityUid::new()),
            metamagic: Vec::new(),
        };
        let CombatCommand::CastSpell { metamagic, .. } =
            with_metamagic(cast, &[Metamagic::Widen, Metamagic::Quicken])
        else {
            panic!("still a cast");
        };
        assert_eq!(metamagic, [Metamagic::Widen, Metamagic::Quicken]);
        assert_eq!(
            with_metamagic(CombatCommand::EndTurn, &[Metamagic::Widen]),
            CombatCommand::EndTurn
        );
    }
}
