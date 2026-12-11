// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Keeps area and avatar visuals in step with the simulation.

use std::collections::BTreeMap;

use acrux_domain::interaction::InteractableKind;
use acrux_domain::models::EquipmentSocket;
use acrux_domain::types::ContentId;
use bevy::prelude::*;

use crate::combat_anim::CombatPose;
use crate::gltf_avatar::AvatarEquipment;
use crate::session::{GameSession, InteractableEntity, PartyAvatar};

/// Removes the bodies of monsters the simulation no longer knows, whether they
/// fell in a fight or a script took them away, and picked up ground items.
#[allow(clippy::type_complexity)]
pub(super) fn remove_defeated_monsters(
    mut commands: Commands,
    session: Res<GameSession>,
    visuals: Query<(Entity, &InteractableEntity), Without<CombatPose>>,
) {
    for (entity, visual) in &visuals {
        let removable = matches!(
            visual.kind,
            InteractableKind::Monster | InteractableKind::GroundItem
        );
        if removable && session.0.interactable(visual.uid).is_none() {
            commands.entity(entity).try_despawn();
        }
    }
}

/// Dresses each avatar in what its member currently wears.
pub(super) fn sync_equipment_models(
    session: Res<GameSession>,
    mut avatars: Query<(&PartyAvatar, &mut AvatarEquipment)>,
) {
    let items = &session.0.rules().items;
    for (avatar, mut equipment) in &mut avatars {
        let Some(member) = session.0.party().and_then(|p| p.member(avatar.uid)) else {
            continue;
        };
        let worn: BTreeMap<EquipmentSocket, ContentId> = member
            .visible_equipment(items)
            .into_iter()
            .map(|(socket, model)| (EquipmentSocket::from_key(&socket), model))
            .collect();
        // Only write on change, so the socket system stays idle otherwise.
        if equipment.equipped != worn {
            equipment.equipped = worn;
        }
    }
}
