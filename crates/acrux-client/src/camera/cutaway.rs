// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Alpha cutaway of geometry hiding party avatars from the tactical camera.
//!
//! GLB materials are shared between instances, so they are never modified.
//! Instead each occluding mesh is pointed at a cached translucent clone and
//! pointed back when it stops occluding.

use crate::building_material::BuildingWeatheringMaterial;
use crate::foliage_material::FoliageWindMaterial;
use crate::session::{CameraState, ClientSettings, MainCamera, Occluder, PartyAvatar};
use acrux_domain::config::CameraMode;
use bevy::ecs::system::SystemParam;
use bevy::math::Affine3A;
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};

/// Height above an avatar's feet that must stay visible.
pub const AVATAR_CHEST_HEIGHT_M: f32 = 0.9;
/// A face counts as facing the camera when within 60 degrees of it.
const FACING_COSINE: f32 = 0.5;

/// Whether a box hides, or nearly hides, an avatar's chest from the camera.
///
/// The box spans `-half.x..half.x`, `0..2 * half.y`, `-half.z..half.z` in the
/// space mapped to the world by `box_to_world`. The sight line is widened
/// sideways (never vertically or in depth) by `radius` meters. Boxes that end
/// below the chest, such as floors, and boxes behind the avatar never count.
///
/// # Examples
///
/// ```
/// use acrux_client::camera::cutaway::box_hides;
/// use bevy::math::{Affine3A, Vec3};
///
/// let camera = Vec3::new(0.0, 10.0, 10.0);
/// let chest = Vec3::new(0.0, 0.9, 0.0);
/// let wall = Affine3A::from_translation(Vec3::new(0.0, 0.0, 2.0));
/// assert!(box_hides(camera, chest, &wall, Vec3::new(2.0, 2.0, 0.3), 1.5));
///
/// let floor = Affine3A::IDENTITY;
/// assert!(!box_hides(camera, chest, &floor, Vec3::new(2.0, 0.15, 2.0), 1.5));
/// ```
#[must_use]
pub fn box_hides(
    camera: Vec3,
    chest: Vec3,
    box_to_world: &Affine3A,
    half: Vec3,
    radius: f32,
) -> bool {
    if box_to_world.matrix3.determinant().abs() < 1e-9 {
        return false;
    }
    let center = Vec3::new(0.0, half.y, 0.0);
    let matrix = box_to_world.matrix3;
    let world_center = box_to_world.transform_point3(center);
    let top = world_center.y
        + (matrix.x_axis.y * half.x).abs()
        + (matrix.y_axis.y * half.y).abs()
        + (matrix.z_axis.y * half.z).abs();
    if top <= chest.y {
        return false;
    }

    let world_to_box = box_to_world.inverse();
    let local_chest = world_to_box.transform_point3(chest) - center;
    let local_camera = world_to_box.transform_point3(camera) - center;
    let to_camera = (camera - chest).with_y(0.0).normalize_or_zero();

    // The avatar stands in front of a side face that looks at the camera.
    let behind = [(0, Vec3::X), (2, Vec3::Z)].into_iter().any(|(i, axis)| {
        [1.0_f32, -1.0].into_iter().any(|sign| {
            let normal = box_to_world
                .transform_vector3(axis * sign)
                .with_y(0.0)
                .normalize_or_zero();
            sign * local_chest[i] > half[i]
                && sign * (local_camera[i] - local_chest[i]) >= 0.0
                && normal.dot(to_camera) > FACING_COSINE
        })
    });
    if behind {
        return false;
    }

    let side = Vec3::new(-to_camera.z, 0.0, to_camera.x) * radius.max(0.0);
    parallelogram_hits_box(
        (local_camera + local_chest) * 0.5,
        (local_chest - local_camera) * 0.5,
        world_to_box.transform_vector3(side),
        half,
    )
}

/// Separating-axis test of a parallelogram against an origin-centered box.
fn parallelogram_hits_box(center: Vec3, u: Vec3, v: Vec3, half: Vec3) -> bool {
    let box_axes = [Vec3::X, Vec3::Y, Vec3::Z];
    let axes = box_axes
        .into_iter()
        .chain([u.cross(v)])
        .chain(box_axes.into_iter().map(|a| u.cross(a)))
        .chain(box_axes.into_iter().map(|a| v.cross(a)));
    for axis in axes {
        let reach = axis.abs().dot(half) + axis.dot(u).abs() + axis.dot(v).abs();
        if axis.dot(center).abs() > reach {
            return false;
        }
    }
    true
}

/// Material asset capable of producing a translucent cutaway clone.
pub trait CutawayMaterial: Asset + bevy::pbr::Material {
    /// Returns a cloned material blended at the supplied opacity multiplier.
    #[must_use]
    fn faded_copy(&self, alpha: f32) -> Self;
}

impl CutawayMaterial for StandardMaterial {
    fn faded_copy(&self, alpha: f32) -> Self {
        let mut clone = self.clone();
        clone.base_color = clone
            .base_color
            .with_alpha(clone.base_color.alpha() * alpha);
        clone.alpha_mode = AlphaMode::Blend;
        clone
    }
}

impl CutawayMaterial for FoliageWindMaterial {
    fn faded_copy(&self, alpha: f32) -> Self {
        let mut clone = self.clone();
        clone.base.base_color = clone
            .base
            .base_color
            .with_alpha(clone.base.base_color.alpha() * alpha);
        clone.base.alpha_mode = AlphaMode::Blend;
        clone
    }
}

impl CutawayMaterial for BuildingWeatheringMaterial {
    fn faded_copy(&self, alpha: f32) -> Self {
        let mut clone = self.clone();
        clone.base.base_color = clone
            .base
            .base_color
            .with_alpha(clone.base.base_color.alpha() * alpha);
        clone.base.alpha_mode = AlphaMode::Blend;
        clone
    }
}

/// Marks a [`StandardMaterial`] mesh currently drawn with a translucent clone.
#[derive(Component, Debug, Clone)]
pub struct CutawayOriginal {
    /// Occluder responsible for the swap.
    pub owner: Entity,
    /// Material to restore.
    pub original: Handle<StandardMaterial>,
    /// Translucent clone that replaced it.
    pub faded: Handle<StandardMaterial>,
}

/// Marks a custom-material mesh currently drawn with a translucent clone.
#[derive(Component, Debug, Clone)]
pub struct CutawayOriginalFor<M: Asset> {
    /// Occluder responsible for the swap.
    pub owner: Entity,
    /// Material to restore.
    pub original: Handle<M>,
    /// Translucent clone that replaced it.
    pub faded: Handle<M>,
}

/// Translucent clones keyed by the material they were made from.
#[derive(Resource, Debug)]
pub struct CutawayCache<M: Asset = StandardMaterial>(HashMap<AssetId<M>, Handle<M>>);

impl<M: Asset> Default for CutawayCache<M> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<M: CutawayMaterial> CutawayCache<M> {
    fn faded(
        &mut self,
        materials: &mut Assets<M>,
        original: &Handle<M>,
        alpha: f32,
    ) -> Option<Handle<M>> {
        if let Some(handle) = self.0.get(&original.id()) {
            return Some(handle.clone());
        }
        // A material that has not finished loading is retried next frame.
        let clone = materials.get(original)?.faded_copy(alpha);
        let handle = materials.add(clone);
        // Forget clones of materials that were unloaded with their area.
        self.0.retain(|id, _| materials.get(*id).is_some());
        self.0.insert(original.id(), handle.clone());
        Some(handle)
    }
}

#[derive(SystemParam)]
pub(crate) struct StandardCutawayPass<'w, 's> {
    cache: ResMut<'w, CutawayCache<StandardMaterial>>,
    materials: Option<ResMut<'w, Assets<StandardMaterial>>>,
    opaque: Query<'w, 's, &'static MeshMaterial3d<StandardMaterial>, Without<CutawayOriginal>>,
    swapped: Query<
        'w,
        's,
        (
            Entity,
            &'static MeshMaterial3d<StandardMaterial>,
            &'static CutawayOriginal,
        ),
    >,
}

impl StandardCutawayPass<'_, '_> {
    fn apply(
        &mut self,
        commands: &mut Commands,
        children: &Query<&Children>,
        occluding: &HashSet<Entity>,
        alpha: f32,
    ) {
        let Some(ref mut materials) = self.materials else {
            return;
        };
        for (entity, material, cutaway) in &self.swapped {
            if occluding.contains(&cutaway.owner) {
                continue;
            }
            let mut entity = commands.entity(entity);
            // Leave the material alone if something else has replaced it since.
            if material.0 == cutaway.faded {
                entity.try_insert(MeshMaterial3d(cutaway.original.clone()));
            }
            entity.try_remove::<CutawayOriginal>();
        }
        // Revisited every frame so meshes that load late are faded too.
        for &owner in occluding {
            for entity in std::iter::once(owner).chain(children.iter_descendants(owner)) {
                let Ok(material) = self.opaque.get(entity) else {
                    continue;
                };
                let Some(faded) = self.cache.faded(materials, &material.0, alpha) else {
                    continue;
                };
                commands.entity(entity).try_insert((
                    CutawayOriginal {
                        owner,
                        original: material.0.clone(),
                        faded: faded.clone(),
                    },
                    MeshMaterial3d(faded),
                ));
            }
        }
    }
}

#[derive(SystemParam)]
pub(crate) struct CutawayPass<'w, 's, M: CutawayMaterial> {
    cache: ResMut<'w, CutawayCache<M>>,
    materials: Option<ResMut<'w, Assets<M>>>,
    opaque: Query<'w, 's, &'static MeshMaterial3d<M>, Without<CutawayOriginalFor<M>>>,
    swapped: Query<
        'w,
        's,
        (
            Entity,
            &'static MeshMaterial3d<M>,
            &'static CutawayOriginalFor<M>,
        ),
    >,
}

impl<M: CutawayMaterial> CutawayPass<'_, '_, M> {
    fn apply(
        &mut self,
        commands: &mut Commands,
        children: &Query<&Children>,
        occluding: &HashSet<Entity>,
        alpha: f32,
    ) {
        let Some(ref mut materials) = self.materials else {
            return;
        };
        for (entity, material, cutaway) in &self.swapped {
            if occluding.contains(&cutaway.owner) {
                continue;
            }
            let mut entity = commands.entity(entity);
            if material.0 == cutaway.faded {
                entity.try_insert(MeshMaterial3d(cutaway.original.clone()));
            }
            entity.try_remove::<CutawayOriginalFor<M>>();
        }
        for &owner in occluding {
            for entity in std::iter::once(owner).chain(children.iter_descendants(owner)) {
                let Ok(material) = self.opaque.get(entity) else {
                    continue;
                };
                let Some(faded) = self.cache.faded(materials, &material.0, alpha) else {
                    continue;
                };
                commands.entity(entity).try_insert((
                    CutawayOriginalFor {
                        owner,
                        original: material.0.clone(),
                        faded: faded.clone(),
                    },
                    MeshMaterial3d(faded),
                ));
            }
        }
    }
}

/// Fades occluders between the camera and the party in Isometric mode.
#[allow(clippy::too_many_arguments)]
pub(crate) fn update_cutaway(
    mut commands: Commands,
    settings: Res<ClientSettings>,
    state: Res<CameraState>,
    cameras: Query<&Transform, With<MainCamera>>,
    avatars: Query<&Transform, With<PartyAvatar>>,
    occluders: Query<(Entity, &Occluder, &GlobalTransform)>,
    children: Query<&Children>,
    mut standard: StandardCutawayPass,
    mut foliage: CutawayPass<FoliageWindMaterial>,
    mut building: CutawayPass<BuildingWeatheringMaterial>,
) {
    let config = &settings.0.camera.isometric;

    let mut occluding = HashSet::new();
    if state.mode == CameraMode::Isometric
        && let Some(camera) = cameras.iter().next()
    {
        let chests: Vec<Vec3> = avatars
            .iter()
            .map(|a| a.translation + Vec3::Y * AVATAR_CHEST_HEIGHT_M)
            .collect();
        for (entity, occluder, transform) in &occluders {
            let box_to_world = transform.affine();
            let hides = chests.iter().any(|&chest| {
                box_hides(
                    camera.translation,
                    chest,
                    &box_to_world,
                    occluder.half_extents,
                    config.cutaway_radius_m,
                )
            });
            if hides {
                occluding.insert(entity);
            }
        }
    }

    standard.apply(&mut commands, &children, &occluding, config.cutaway_alpha);
    foliage.apply(&mut commands, &children, &occluding, config.cutaway_alpha);
    building.apply(&mut commands, &children, &occluding, config.cutaway_alpha);
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAMERA: Vec3 = Vec3::new(0.0, 10.0, 10.0);
    const CHEST: Vec3 = Vec3::new(0.0, 0.9, 0.0);
    const WALL: Vec3 = Vec3::new(2.0, 2.0, 0.3);
    const PILLAR: Vec3 = Vec3::new(0.45, 2.0, 0.45);

    fn at(x: f32, y: f32, z: f32) -> Affine3A {
        Affine3A::from_translation(Vec3::new(x, y, z))
    }

    fn hides(placement: Affine3A, half: Vec3) -> bool {
        box_hides(CAMERA, CHEST, &placement, half, 1.5)
    }

    #[test]
    fn test_box_hides_wall_between_camera_and_avatar() {
        assert!(hides(at(0.0, 0.0, 1.0), WALL));
    }

    #[test]
    fn test_box_hides_ignores_wall_behind_avatar() {
        assert!(!hides(at(0.0, 0.0, -0.8), WALL));
    }

    #[test]
    fn test_box_hides_ignores_walls_behind_at_diagonal_yaw() {
        let camera = Vec3::new(7.0, 10.0, 7.0);
        for (placement, half) in [
            (at(0.0, 0.0, -0.8), WALL),
            (at(-0.8, 0.0, 0.0), Vec3::new(0.3, 2.0, 2.0)),
        ] {
            assert!(!box_hides(camera, CHEST, &placement, half, 1.5));
        }
    }

    #[test]
    fn test_box_hides_floor_under_and_around_avatar_never_counts() {
        let floor = Vec3::new(2.0, 0.15, 2.0);
        for x in [-4.0, 0.0, 4.0] {
            for z in [-4.0, 0.0, 4.0, 8.0] {
                assert!(!hides(at(x, -0.3, z), floor), "floor at {x},{z}");
            }
        }
    }

    #[test]
    fn test_box_hides_uses_horizontal_radius() {
        assert!(hides(at(1.5, 0.0, 2.0), PILLAR));
        assert!(!hides(at(3.0, 0.0, 2.0), PILLAR));
        assert!(!box_hides(CAMERA, CHEST, &at(1.5, 0.0, 2.0), PILLAR, 0.0));
    }

    #[test]
    fn test_box_hides_when_avatar_is_inside_the_box() {
        assert!(hides(at(0.0, 0.0, 0.0), Vec3::splat(2.0)));
    }

    #[test]
    fn test_box_hides_honors_rotation_and_scale() {
        let turned = Affine3A::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(0.0, 0.0, 2.0),
        );
        assert!(hides(turned, Vec3::new(0.15, 1.0, 1.0)));
    }

    #[test]
    fn test_box_hides_ignores_degenerate_scale() {
        let flat = Affine3A::from_scale(Vec3::new(1.0, 0.0, 1.0));
        assert!(!hides(flat, WALL));
    }

    #[test]
    fn test_update_cutaway_swaps_and_restores_shared_material() {
        let mut app = App::new();
        app.insert_resource(ClientSettings::default())
            .insert_resource(CameraState {
                mode: CameraMode::Isometric,
                ..default()
            })
            .init_resource::<CutawayCache<StandardMaterial>>()
            .init_resource::<CutawayCache<FoliageWindMaterial>>()
            .init_resource::<CutawayCache<BuildingWeatheringMaterial>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<FoliageWindMaterial>>()
            .init_resource::<Assets<BuildingWeatheringMaterial>>()
            .add_systems(Update, update_cutaway);
        let original = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        let original_foliage = app
            .world_mut()
            .resource_mut::<Assets<FoliageWindMaterial>>()
            .add(FoliageWindMaterial {
                base: StandardMaterial {
                    alpha_mode: AlphaMode::Mask(0.45),
                    ..default()
                },
                extension: Default::default(),
            });
        let original_building = app
            .world_mut()
            .resource_mut::<Assets<BuildingWeatheringMaterial>>()
            .add(BuildingWeatheringMaterial {
                base: StandardMaterial::default(),
                extension: Default::default(),
            });
        let world = app.world_mut();
        world.spawn((MainCamera, Transform::from_translation(CAMERA)));
        world.spawn((
            PartyAvatar {
                uid: acrux_domain::types::EntityUid::new(),
                slot: 0,
            },
            Transform::default(),
        ));
        let owner = world
            .spawn((
                Occluder { half_extents: WALL },
                GlobalTransform::from_xyz(0.0, 0.0, 1.0),
            ))
            .id();
        // Spawned after the occluder, like a late-loading GLB scene.
        let bystander = world.spawn(MeshMaterial3d(original.clone())).id();
        app.update();
        let mesh = app
            .world_mut()
            .spawn((MeshMaterial3d(original.clone()), ChildOf(owner)))
            .id();
        let foliage_mesh = app
            .world_mut()
            .spawn((MeshMaterial3d(original_foliage.clone()), ChildOf(owner)))
            .id();
        let building_mesh = app
            .world_mut()
            .spawn((MeshMaterial3d(original_building.clone()), ChildOf(owner)))
            .id();
        app.update();

        let current = |app: &App, entity: Entity| {
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(entity)
                .map(|m| m.0.clone())
        };
        assert_ne!(current(&app, mesh), Some(original.clone()));
        assert_eq!(current(&app, bystander), Some(original.clone()));
        let faded_foliage = app
            .world()
            .get::<MeshMaterial3d<FoliageWindMaterial>>(foliage_mesh)
            .map(|m| m.0.clone());
        assert_ne!(faded_foliage, Some(original_foliage.clone()));
        if let Some(ref handle) = faded_foliage
            && let Some(mat) = app
                .world()
                .resource::<Assets<FoliageWindMaterial>>()
                .get(handle)
        {
            assert_eq!(mat.base.alpha_mode, AlphaMode::Blend);
            assert!(mat.base.base_color.alpha() < 1.0);
        }
        let faded_building = app
            .world()
            .get::<MeshMaterial3d<BuildingWeatheringMaterial>>(building_mesh)
            .map(|m| m.0.clone());
        assert_ne!(faded_building, Some(original_building.clone()));
        if let Some(ref handle) = faded_building
            && let Some(mat) = app
                .world()
                .resource::<Assets<BuildingWeatheringMaterial>>()
                .get(handle)
        {
            assert_eq!(mat.base.alpha_mode, AlphaMode::Blend);
            assert!(mat.base.base_color.alpha() < 1.0);
        }

        app.world_mut().resource_mut::<CameraState>().mode = CameraMode::ThirdPerson;
        app.update();
        assert_eq!(current(&app, mesh), Some(original.clone()));
        assert!(app.world().get::<CutawayOriginal>(mesh).is_none());
        assert_eq!(
            app.world()
                .get::<MeshMaterial3d<FoliageWindMaterial>>(foliage_mesh)
                .map(|m| m.0.clone()),
            Some(original_foliage)
        );
        assert!(
            app.world()
                .get::<CutawayOriginalFor<FoliageWindMaterial>>(foliage_mesh)
                .is_none()
        );
        assert_eq!(
            app.world()
                .get::<MeshMaterial3d<BuildingWeatheringMaterial>>(building_mesh)
                .map(|m| m.0.clone()),
            Some(original_building)
        );
        assert!(
            app.world()
                .get::<CutawayOriginalFor<BuildingWeatheringMaterial>>(building_mesh)
                .is_none()
        );
    }
}
