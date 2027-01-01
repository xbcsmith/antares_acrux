// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Keeps area and avatar visuals in step with the simulation.

use std::collections::BTreeMap;

use acrux_domain::interaction::InteractableKind;
use acrux_domain::models::EquipmentSocket;
use acrux_domain::types::ContentId;
use bevy::prelude::*;

use crate::area_loader::AreaActorEntity;
use crate::combat_anim::CombatPose;
use crate::gltf_avatar::AvatarEquipment;
use crate::session::{GameSession, InteractableEntity, PartyAvatar};

/// Removes the visuals of monsters the simulation no longer knows, such as one
/// a script took away, and of picked up ground items. A slain monster's body
/// stays, because the simulation keeps it as an interactable.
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

/// Turns the visual of a monster that fell into a searchable body: the
/// simulation keeps it as an interactable of another kind and name.
pub(super) fn sync_body_visuals(
    session: Res<GameSession>,
    mut visuals: Query<&mut InteractableEntity>,
) {
    for mut visual in &mut visuals {
        if visual.kind != InteractableKind::Monster {
            continue;
        }
        if let Some(body) = session
            .0
            .interactable(visual.uid)
            .filter(|i| i.kind == InteractableKind::Body)
        {
            visual.kind = InteractableKind::Body;
            visual.name.clone_from(&body.name);
        }
    }
}

/// Dresses each avatar in what its member currently wears and toggles main-hand
/// weapons between `"back_weapon"` (sheathed out of combat) and `"hand_r"`
/// (drawn in combat) for both party avatars and armed area actors.
#[allow(clippy::type_complexity)]
pub(super) fn sync_equipment_models(
    session: Res<GameSession>,
    mut avatars: Query<(&PartyAvatar, &mut AvatarEquipment)>,
    mut area_actors: Query<&mut AvatarEquipment, (With<AreaActorEntity>, Without<PartyAvatar>)>,
) {
    let items = &session.0.rules().items;
    let weapons_drawn = session.0.combat_active();
    for (avatar, mut equipment) in &mut avatars {
        let Some(member) = session.0.party().and_then(|p| p.member(avatar.uid)) else {
            continue;
        };
        let worn: BTreeMap<EquipmentSocket, ContentId> = member
            .visible_equipment_with_stance(items, weapons_drawn)
            .into_iter()
            .map(|(socket, model)| (EquipmentSocket::from_key(&socket), model))
            .collect();
        // Only write on change, so the socket system stays idle otherwise.
        if equipment.equipped != worn {
            equipment.equipped = worn;
        }
    }

    let back_socket = EquipmentSocket::Custom("back_weapon".to_string());
    for mut equipment in &mut area_actors {
        if weapons_drawn {
            if let Some(model) = equipment.equipped.remove(&back_socket) {
                equipment.equipped.insert(EquipmentSocket::HandR, model);
            }
        } else if let Some(model) = equipment.equipped.remove(&EquipmentSocket::HandR) {
            equipment.equipped.insert(back_socket.clone(), model);
        }
    }
}
