// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Procedural actor cloth-wind, ground weathering, and snow accumulation material
//! extension for Bevy 0.20.1.

use crate::terrain_material::srgb_array_to_linear_vec4;
use crate::wind::{BuildingSettings, WindFieldShaderUniform, WindSettings};
use bevy::asset::uuid_handle;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

/// Embedded handle for `assets/shaders/actor_surface.wesl`.
pub const ACTOR_SURFACE_SHADER_HANDLE: Handle<Shader> =
    uuid_handle!("c4a7f18e-91b2-4d63-8c15-2e7094a63f48");

/// Embedded WESL virtual asset path for [`ACTOR_SURFACE_SHADER_HANDLE`].
pub const ACTOR_SURFACE_SHADER_PATH: &str = "embedded://acrux_client/actor_surface.wesl";

/// Raw actor surface shader source embedded at compile time.
pub const ACTOR_SURFACE_SHADER_SOURCE: &str = include_str!("../assets/shaders/actor_surface.wesl");

/// Complete PBR actor material combining [`StandardMaterial`] and [`ActorSurfaceExtension`].
pub type ActorSurfaceMaterial = ExtendedMaterial<StandardMaterial, ActorSurfaceExtension>;

/// 64-byte GPU uniform buffer uploaded to `@group(constants::MATERIAL_BIND_GROUP) @binding(100)`.
#[derive(ShaderType, Reflect, Clone, Copy, Debug, PartialEq)]
pub struct ActorSurfaceUniform {
    /// Shared wind field parameters (bytes `0..32`).
    pub wind: WindFieldShaderUniform,
    /// Linear lower-boot/hem weathering RGBA color (bytes `32..48`).
    pub ground_weathering_color: Vec4,
    /// Packed controls: `(ground_weathering_strength, ground_weathering_height_m, snow_coverage, 0.0)` (bytes `48..64`).
    pub surface_params: Vec4,
}

impl Default for ActorSurfaceUniform {
    fn default() -> Self {
        Self {
            wind: WindFieldShaderUniform::default(),
            ground_weathering_color: Vec4::new(0.04, 0.11, 0.02, 1.0),
            surface_params: Vec4::new(0.25, 0.85, 0.0, 0.0),
        }
    }
}

/// Bevy [`MaterialExtension`] driving cloth/tendril wind sway, unflipped open-sheet
/// normals, lower-boot/hem weathering over `UV_1.x`, and upward-facing snow accumulation.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct ActorSurfaceExtension {
    /// Packed wind field, ground weathering color, height band, and snow coverage uniform.
    #[uniform(100)]
    pub params: ActorSurfaceUniform,
}

impl MaterialExtension for ActorSurfaceExtension {
    fn vertex_shader() -> ShaderRef {
        ACTOR_SURFACE_SHADER_HANDLE.into()
    }

    fn fragment_shader() -> ShaderRef {
        ACTOR_SURFACE_SHADER_HANDLE.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        ACTOR_SURFACE_SHADER_HANDLE.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        ACTOR_SURFACE_SHADER_HANDLE.into()
    }
}

/// Builds the embedded [`Shader`] asset for [`ACTOR_SURFACE_SHADER_HANDLE`].
///
/// # Examples
///
/// ```
/// use acrux_client::actor_material::{ACTOR_SURFACE_SHADER_PATH, create_actor_surface_shader};
///
/// let shader = create_actor_surface_shader();
/// assert!(!shader.imports.is_empty());
/// assert_eq!(ACTOR_SURFACE_SHADER_PATH, "embedded://acrux_client/actor_surface.wesl");
/// ```
#[must_use]
pub fn create_actor_surface_shader() -> Shader {
    Shader::from_wesl(ACTOR_SURFACE_SHADER_SOURCE, ACTOR_SURFACE_SHADER_PATH)
}

/// Synchronizes global wind, weathering color/height, and snow coverage into every
/// active [`ActorSurfaceMaterial`] while preserving each actor's per-material
/// `surface_params.x` (`ground_weathering_strength`).
pub fn sync_actor_surface_materials(
    wind: Option<Res<WindSettings>>,
    building_settings: Option<Res<BuildingSettings>>,
    mut actor_materials: Option<ResMut<Assets<ActorSurfaceMaterial>>>,
) {
    let Some(ref mut mats) = actor_materials else {
        return;
    };
    let desired_wind = wind
        .as_deref()
        .map(|w| WindFieldShaderUniform::from_field(w.to_uniform()));
    let desired_env = building_settings.as_deref().map(|b| {
        (
            srgb_array_to_linear_vec4(b.ground_weathering_color),
            b.ground_weathering_height_m,
            b.snow_coverage,
        )
    });
    if desired_wind.is_none() && desired_env.is_none() {
        return;
    }

    // Collect only stale asset IDs first so Assets<ActorSurfaceMaterial> is not
    // marked changed on idle frames.
    let stale_ids: Vec<AssetId<ActorSurfaceMaterial>> = mats
        .iter()
        .filter_map(|(id, mat)| {
            let wind_stale = desired_wind.is_some_and(|w| mat.extension.params.wind != w);
            let env_stale = desired_env.is_some_and(|(color, height, snow)| {
                mat.extension.params.ground_weathering_color != color
                    || (mat.extension.params.surface_params.y - height).abs() > 1e-6
                    || (mat.extension.params.surface_params.z - snow).abs() > 1e-6
            });
            (wind_stale || env_stale).then_some(id)
        })
        .collect();

    for id in stale_ids {
        let Some(mut mat) = mats.get_mut(id) else {
            continue;
        };
        if let Some(w) = desired_wind {
            mat.extension.params.wind = w;
        }
        if let Some((color, height, snow)) = desired_env {
            mat.extension.params.ground_weathering_color = color;
            mat.extension.params.surface_params.y = height;
            mat.extension.params.surface_params.z = snow;
        }
    }
}

/// Plugin registering the embedded actor surface shader, [`ActorSurfaceMaterial`],
/// and [`sync_actor_surface_materials`].
///
/// Safe to add in headless [`MinimalPlugins`] applications: GPU [`MaterialPlugin`]
/// registration is gated on [`RenderApp`].
pub struct ActorMaterialPlugin;

impl Plugin for ActorMaterialPlugin {
    fn build(&self, app: &mut App) {
        if let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>()
            && let Err(err) =
                shaders.insert(&ACTOR_SURFACE_SHADER_HANDLE, create_actor_surface_shader())
        {
            tracing::warn!("Failed to register embedded actor_surface shader: {err}");
        }

        if app.get_sub_app(RenderApp).is_some() {
            app.add_plugins(MaterialPlugin::<ActorSurfaceMaterial>::default());
        }

        app.add_systems(Update, sync_actor_surface_materials);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wind::create_wind_common_shader;

    #[test]
    fn test_actor_surface_uniform_size_and_wesl_parses() {
        assert_eq!(std::mem::size_of::<ActorSurfaceUniform>(), 64);

        let shader = create_actor_surface_shader();
        let wind_shader = create_wind_common_shader();
        assert!(
            shader.imports.contains(&wind_shader.import_path),
            "actor_surface.wesl must import acrux_client::wind_common, got {:?}",
            shader.imports
        );
        assert!(matches!(
            ActorSurfaceExtension::vertex_shader(),
            ShaderRef::Handle(h) if h == ACTOR_SURFACE_SHADER_HANDLE
        ));
        assert!(matches!(
            ActorSurfaceExtension::fragment_shader(),
            ShaderRef::Handle(h) if h == ACTOR_SURFACE_SHADER_HANDLE
        ));
        assert!(matches!(
            ActorSurfaceExtension::prepass_vertex_shader(),
            ShaderRef::Handle(h) if h == ACTOR_SURFACE_SHADER_HANDLE
        ));
        assert!(matches!(
            ActorSurfaceExtension::deferred_fragment_shader(),
            ShaderRef::Handle(h) if h == ACTOR_SURFACE_SHADER_HANDLE
        ));

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), ActorMaterialPlugin));
        app.init_resource::<WindSettings>();
        app.init_resource::<BuildingSettings>();
        app.init_asset::<ActorSurfaceMaterial>();

        let mat_handle = app
            .world_mut()
            .resource_mut::<Assets<ActorSurfaceMaterial>>()
            .add(ExtendedMaterial {
                base: StandardMaterial::default(),
                extension: ActorSurfaceExtension {
                    params: ActorSurfaceUniform {
                        surface_params: Vec4::new(0.73, 0.5, 0.0, 0.0),
                        ..ActorSurfaceUniform::default()
                    },
                },
            });

        {
            let mut wind = app.world_mut().resource_mut::<WindSettings>();
            wind.strength = 0.6;
            wind.elapsed_time = 2.5;
        }
        {
            let mut building = app.world_mut().resource_mut::<BuildingSettings>();
            building.ground_weathering_color = [0.2, 0.1, 0.05, 1.0];
            building.ground_weathering_height_m = 1.4;
            building.snow_coverage = 0.65;
        }

        app.update();

        let mats = app.world().resource::<Assets<ActorSurfaceMaterial>>();
        let Some(mat) = mats.get(&mat_handle) else {
            panic!("actor surface material missing");
        };
        assert!((mat.extension.params.surface_params.x - 0.73).abs() < 1e-6);
        assert!((mat.extension.params.surface_params.y - 1.4).abs() < 1e-6);
        assert!((mat.extension.params.surface_params.z - 0.65).abs() < 1e-6);
        assert_eq!(
            mat.extension.params.ground_weathering_color,
            srgb_array_to_linear_vec4([0.2, 0.1, 0.05, 1.0])
        );
        assert!((mat.extension.params.wind.strength - 0.6).abs() < 1e-6);
        assert!((mat.extension.params.wind.elapsed_time - 2.5).abs() < 1e-6);
    }
}
