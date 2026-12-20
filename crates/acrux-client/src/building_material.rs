// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! World-space building weathering, ground moss/grime, and snow material
//! extension for Bevy 0.20.1.

use bevy::asset::uuid_handle;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

/// Embedded handle for `assets/shaders/building_weathering.wesl`.
pub const BUILDING_WEATHERING_SHADER_HANDLE: Handle<Shader> =
    uuid_handle!("e15c82b4-7a3d-4c91-8f20-3b64e9a15d72");

/// Embedded WESL virtual asset path for [`BUILDING_WEATHERING_SHADER_HANDLE`].
pub const BUILDING_WEATHERING_SHADER_PATH: &str =
    "embedded://acrux_client/building_weathering.wesl";

/// Raw building weathering shader source embedded at compile time.
pub const BUILDING_WEATHERING_SHADER_SOURCE: &str =
    include_str!("../assets/shaders/building_weathering.wesl");

/// Complete PBR building material combining [`StandardMaterial`] and [`BuildingWeatheringExtension`].
pub type BuildingWeatheringMaterial =
    ExtendedMaterial<StandardMaterial, BuildingWeatheringExtension>;

/// 48-byte GPU uniform buffer uploaded to `@group(constants::MATERIAL_BIND_GROUP) @binding(100)`.
#[derive(ShaderType, Reflect, Clone, Copy, Debug, PartialEq)]
pub struct BuildingWeatheringUniform {
    /// Linear lower-wall moss, sand, or grime RGBA color (bytes `0..16`).
    pub ground_weathering_color: Vec4,
    /// Packed controls: `(weathering, ground_weathering_height_m, snow_coverage, 0.0)` (bytes `16..32`).
    pub weather_params: Vec4,
    /// Linear surface tint RGBA multiplier (bytes `32..48`).
    pub surface_tint: Vec4,
}

impl Default for BuildingWeatheringUniform {
    fn default() -> Self {
        Self {
            ground_weathering_color: Vec4::new(0.04, 0.11, 0.02, 1.0),
            weather_params: Vec4::new(0.25, 0.85, 0.0, 0.0),
            surface_tint: Vec4::ONE,
        }
    }
}

/// Bevy [`MaterialExtension`] blending world-space noise weathering, ground contact
/// moss/grime over `UV_1.x`, and upward-facing snow accumulation.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct BuildingWeatheringExtension {
    /// Packed weathering colors, height band, snow coverage, and surface tint uniform.
    #[uniform(100)]
    pub params: BuildingWeatheringUniform,
}

impl MaterialExtension for BuildingWeatheringExtension {
    fn fragment_shader() -> ShaderRef {
        BUILDING_WEATHERING_SHADER_HANDLE.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        BUILDING_WEATHERING_SHADER_HANDLE.into()
    }
}

/// Builds the embedded [`Shader`] asset for [`BUILDING_WEATHERING_SHADER_HANDLE`].
#[must_use]
pub fn create_building_weathering_shader() -> Shader {
    Shader::from_wesl(
        BUILDING_WEATHERING_SHADER_SOURCE,
        BUILDING_WEATHERING_SHADER_PATH,
    )
}

/// Plugin registering the embedded building weathering shader and [`BuildingWeatheringMaterial`].
///
/// Safe to add in headless [`MinimalPlugins`] applications: GPU [`MaterialPlugin`]
/// registration is gated on [`RenderApp`].
pub struct BuildingMaterialPlugin;

impl Plugin for BuildingMaterialPlugin {
    fn build(&self, app: &mut App) {
        if let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>()
            && let Err(err) = shaders.insert(
                &BUILDING_WEATHERING_SHADER_HANDLE,
                create_building_weathering_shader(),
            )
        {
            tracing::warn!("Failed to register embedded building_weathering shader: {err}");
        }

        if app.get_sub_app(RenderApp).is_some() {
            app.add_plugins(MaterialPlugin::<BuildingWeatheringMaterial>::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wind::create_wind_common_shader;

    #[test]
    fn test_building_weathering_uniform_size_and_wesl_parses() {
        assert_eq!(std::mem::size_of::<BuildingWeatheringUniform>(), 48);

        let shader = create_building_weathering_shader();
        let wind_shader = create_wind_common_shader();
        assert!(
            shader.imports.contains(&wind_shader.import_path),
            "building_weathering.wesl must import acrux_client::wind_common, got {:?}",
            shader.imports
        );
        assert!(matches!(
            BuildingWeatheringExtension::fragment_shader(),
            ShaderRef::Handle(h) if h == BUILDING_WEATHERING_SHADER_HANDLE
        ));
        assert!(matches!(
            BuildingWeatheringExtension::deferred_fragment_shader(),
            ShaderRef::Handle(h) if h == BUILDING_WEATHERING_SHADER_HANDLE
        ));
    }
}
