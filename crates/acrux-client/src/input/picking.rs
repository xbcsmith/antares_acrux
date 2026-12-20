// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Casting the cursor ray into the world and classifying what it hits.

use crate::area_loader::{AreaStructureEntity, WfcPieceEntity};
use crate::building_material::BuildingWeatheringMaterial;
use crate::camera::cutaway::{CutawayOriginal, CutawayOriginalFor};
use crate::combat::Targeting;
use crate::foliage_material::FoliageWindMaterial;
use crate::session::{InteractableEntity, MainCamera, PartyAvatar, UiPointerState};
use crate::sky::{SkyCloudLayer, SkyStarField, SkySunDisc};
use crate::terrain_render::{TerrainChunkEntity, TerrainGrassEntity, TerrainScatterProp};
use acrux_domain::types::EntityUid;
use bevy::ecs::system::SystemParam;
use bevy::picking::Pickable;
use bevy::picking::mesh_picking::ray_cast::{MeshRayCast, MeshRayCastSettings, RayCastVisibility};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// Smallest upward component of a unit normal that counts as walkable ground
/// (a slope of about 50 degrees).
pub const MIN_GROUND_NORMAL_Y: f32 = 0.64;

/// Fallback bounding box half-extents for picking a [`PartyAvatar`] in 3D.
pub(super) const PARTY_AVATAR_HALF_EXTENTS: Vec3 = Vec3::new(0.45, 0.95, 0.45);

/// What lies under the cursor.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum PointerTarget {
    /// Sky, outside the window, or over the interface.
    #[default]
    Nothing,
    /// Something that can be interacted with.
    Interactable {
        /// Root entity carrying [`InteractableEntity`].
        entity: Entity,
        /// Simulation identifier.
        uid: EntityUid,
    },
    /// A party member's avatar, picked while aiming an ally-targeted spell.
    PartyMember {
        /// Root entity carrying [`PartyAvatar`].
        entity: Entity,
        /// Simulation identifier.
        uid: EntityUid,
    },
    /// Walkable ground at this world point.
    Ground(Vec3),
    /// Geometry that is neither interactable nor ground, such as a wall.
    Obstacle,
}

/// The cursor's target this frame.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct PointerProbe(pub PointerTarget);

/// Whether a surface with this normal faces upward enough to walk on.
///
/// # Examples
///
/// ```
/// use acrux_client::input::is_ground_normal;
/// use bevy::math::Vec3;
///
/// assert!(is_ground_normal(Vec3::Y));
/// assert!(!is_ground_normal(Vec3::X));
/// assert!(!is_ground_normal(Vec3::NEG_Y));
/// ```
#[must_use]
pub fn is_ground_normal(normal: Vec3) -> bool {
    normal.normalize_or_zero().y >= MIN_GROUND_NORMAL_Y
}

/// Distance along `ray` to where it enters a box resting on the origin of
/// `transform`. `None` when it misses or starts inside.
fn ray_box_distance(ray: Ray3d, transform: &GlobalTransform, half: Vec3) -> Option<f32> {
    let to_local = transform.affine().inverse();
    let origin = to_local.transform_point3(ray.origin) - Vec3::new(0.0, half.y, 0.0);
    // Left unnormalized so the parameter stays in world units.
    let direction = to_local.transform_vector3(*ray.direction);
    let mut enter = f32::NEG_INFINITY;
    let mut exit = f32::INFINITY;
    for axis in 0..3 {
        let (o, d, h) = (origin[axis], direction[axis], half[axis]);
        if d.abs() < 1e-8 {
            if o.abs() > h {
                return None;
            }
            continue;
        }
        let (a, b) = ((-h - o) / d, (h - o) / d);
        enter = enter.max(a.min(b));
        exit = exit.min(a.max(b));
    }
    (enter > 0.0 && enter <= exit).then_some(enter)
}

/// Roots whose upward faces can be walked on.
type GroundRoots = Or<(
    With<TerrainChunkEntity>,
    With<WfcPieceEntity>,
    With<AreaStructureEntity>,
)>;

type CutawayMarkers = Or<(
    With<CutawayOriginal>,
    With<CutawayOriginalFor<FoliageWindMaterial>>,
    With<CutawayOriginalFor<BuildingWeatheringMaterial>>,
)>;

/// Read-only view of the world used to interpret ray hits.
#[derive(SystemParam)]
pub(super) struct PickScene<'w, 's> {
    parents: Query<'w, 's, &'static ChildOf>,
    avatars: Query<
        'w,
        's,
        (
            Entity,
            &'static PartyAvatar,
            Option<&'static GlobalTransform>,
            Option<&'static InheritedVisibility>,
        ),
    >,
    interactables: Query<'w, 's, &'static InteractableEntity>,
    bounds: Query<
        'w,
        's,
        (
            Entity,
            &'static InteractableEntity,
            &'static GlobalTransform,
            Option<&'static InheritedVisibility>,
        ),
    >,
    props: Query<'w, 's, (), With<TerrainScatterProp>>,
    ground: Query<'w, 's, (), GroundRoots>,
    pickables: Query<'w, 's, &'static Pickable>,
    cut_away: Query<'w, 's, (), CutawayMarkers>,
}

impl PickScene<'_, '_> {
    fn lineage(&self, entity: Entity) -> impl Iterator<Item = Entity> {
        std::iter::once(entity).chain(self.parents.iter_ancestors(entity))
    }

    /// Whether the ray passes straight through this mesh.
    fn is_see_through(&self, entity: Entity, include_party: bool) -> bool {
        self.pickables.get(entity).is_ok_and(|p| !p.is_hoverable)
            || (!include_party && self.lineage(entity).any(|e| self.avatars.contains(e)))
    }

    /// Interprets a mesh hit by the nearest meaningful ancestor.
    fn classify(
        &self,
        entity: Entity,
        point: Vec3,
        normal: Vec3,
        include_party: bool,
    ) -> PointerTarget {
        for candidate in self.lineage(entity) {
            if include_party && let Ok((_, avatar, ..)) = self.avatars.get(candidate) {
                return PointerTarget::PartyMember {
                    entity: candidate,
                    uid: avatar.uid,
                };
            }
            if let Ok(interactable) = self.interactables.get(candidate) {
                return PointerTarget::Interactable {
                    entity: candidate,
                    uid: interactable.uid,
                };
            }
            // Scatter props are children of terrain chunks but are not ground.
            if self.props.contains(candidate) {
                return PointerTarget::Obstacle;
            }
            if self.ground.contains(candidate) && is_ground_normal(normal) {
                return PointerTarget::Ground(point);
            }
        }
        PointerTarget::Obstacle
    }

    /// Nearest party avatar whose bounds the ray enters before `limit`.
    fn party_bounds_hit(&self, ray: Ray3d, limit: f32) -> Option<PointerTarget> {
        self.avatars
            .iter()
            .filter(|(.., visibility)| visibility.is_none_or(|v| v.get()))
            .filter_map(|(entity, avatar, transform, _)| {
                let transform = transform?;
                let distance = ray_box_distance(ray, transform, PARTY_AVATAR_HALF_EXTENTS)?;
                (distance < limit).then_some((distance, entity, avatar.uid))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, entity, uid)| PointerTarget::PartyMember { entity, uid })
    }

    /// Nearest interactable whose bounds the ray enters before `limit`.
    ///
    /// Mesh ray casts test the bind pose of skinned meshes, so the bounds make
    /// animated actors and tiny items reliably clickable.
    fn bounds_hit(&self, ray: Ray3d, limit: f32) -> Option<PointerTarget> {
        self.bounds
            .iter()
            .filter(|(.., visibility)| visibility.is_none_or(|v| v.get()))
            .filter_map(|(entity, interactable, transform, _)| {
                let distance = ray_box_distance(ray, transform, interactable.half_extents)?;
                (distance < limit).then_some((distance, entity, interactable.uid))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, entity, uid)| PointerTarget::Interactable { entity, uid })
    }
}

/// Nearest mesh hit, optionally looking through cut-away geometry.
fn mesh_hit(
    ray_cast: &mut MeshRayCast,
    scene: &PickScene,
    ray: Ray3d,
    visibility: RayCastVisibility,
    through_cutaway: bool,
    include_party: bool,
) -> Option<(PointerTarget, f32)> {
    let filter = |entity| {
        !(scene.is_see_through(entity, include_party)
            || through_cutaway && scene.cut_away.contains(entity))
    };
    let settings = MeshRayCastSettings::default()
        .with_filter(&filter)
        .with_visibility(visibility);
    ray_cast
        .cast_ray(ray, &settings)
        .first()
        .map(|(entity, hit)| {
            (
                scene.classify(*entity, hit.point, hit.normal, include_party),
                hit.distance,
            )
        })
}

/// Casts `ray` and returns what the player would be pointing at.
fn cast_pointer(
    ray_cast: &mut MeshRayCast,
    scene: &PickScene,
    ray: Ray3d,
    visibility: RayCastVisibility,
    include_party: bool,
) -> PointerTarget {
    // Faded roofs and walls are click-through, but a faded piece that also holds
    // the floor must stay clickable when there is nothing behind it.
    let (target, distance) = mesh_hit(ray_cast, scene, ray, visibility, true, include_party)
        .or_else(|| mesh_hit(ray_cast, scene, ray, visibility, false, include_party))
        .unwrap_or((PointerTarget::Nothing, f32::INFINITY));
    if matches!(target, PointerTarget::PartyMember { .. }) {
        return target;
    }
    if include_party && let Some(member) = scene.party_bounds_hit(ray, distance) {
        return member;
    }
    if matches!(target, PointerTarget::Interactable { .. }) {
        return target;
    }
    scene.bounds_hit(ray, distance).unwrap_or(target)
}

/// Updates [`PointerProbe`] from the cursor and the [`MainCamera`].
pub(super) fn probe_pointer(
    mut ray_cast: MeshRayCast,
    scene: PickScene,
    ui: Res<UiPointerState>,
    targeting: Option<Res<Targeting>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut probe: ResMut<PointerProbe>,
) {
    let include_party = targeting.as_deref().is_some_and(Targeting::targets_ally);
    let ray = (!ui.over_ui)
        .then(|| {
            let cursor = windows.single().ok()?.cursor_position()?;
            let (camera, transform) = cameras.single().ok()?;
            camera.viewport_to_world(transform, cursor).ok()
        })
        .flatten();
    probe.0 = ray.map_or(PointerTarget::Nothing, |ray| {
        cast_pointer(
            &mut ray_cast,
            &scene,
            ray,
            RayCastVisibility::VisibleInView,
            include_party,
        )
    });
}

/// Makes grass and sky meshes invisible to picking.
#[allow(clippy::type_complexity)]
pub(super) fn ignore_decorative_meshes(
    mut commands: Commands,
    decorations: Query<
        Entity,
        Or<(
            Added<TerrainGrassEntity>,
            Added<SkySunDisc>,
            Added<SkyStarField>,
            Added<SkyCloudLayer>,
        )>,
    >,
) {
    for entity in &decorations {
        commands.entity(entity).try_insert(Pickable::IGNORE);
    }
}

#[cfg(test)]
#[path = "picking_tests.rs"]
mod tests;
