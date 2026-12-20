// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shared wind clock, GPU wind uniforms, and outdoor environment settings.
//!
//! Coordinates wind motion across instanced grass, foliage wind shaders, and
//! cloth/actor surfaces via the embedded `wind_common.wesl` library.

use crate::foliage_material::TreeSettings;
use crate::grass::GrassWindSettings;
use crate::screens::ScreenState;
use acrux_domain::areas::{BuildingConfig, WindConfig};
use bevy::asset::uuid_handle;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_resource::ShaderType;
use bytemuck::{Pod, Zeroable};

/// Embedded handle for `assets/shaders/wind_common.wesl`.
pub const WIND_COMMON_SHADER_HANDLE: Handle<Shader> =
    uuid_handle!("7c81e3a4-52b9-4e18-9d04-6a17c92f5b10");

/// Embedded WESL virtual asset path for [`WIND_COMMON_SHADER_HANDLE`].
pub const WIND_COMMON_SHADER_PATH: &str = "embedded://acrux_client/wind_common.wesl";

/// Raw shared WESL wind library source embedded at compile time.
pub const WIND_COMMON_SHADER_SOURCE: &str = include_str!("../assets/shaders/wind_common.wesl");

/// Normalizes a 2D XZ direction vector, falling back to `[1.0, 0.0]` when degenerate.
#[must_use]
pub fn normalize_wind_direction(direction: [f32; 2]) -> [f32; 2] {
    let dir = Vec2::from_array(direction);
    if dir.is_finite() && dir.length_squared() > 1e-6 {
        dir.normalize().to_array()
    } else {
        [1.0, 0.0]
    }
}

/// Tightly packed 32-byte `bytemuck`-compatible wind uniform matching `WindField`
/// in `wind_common.wesl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable, Reflect)]
pub struct WindFieldUniform {
    /// Normalized horizontal XZ wind direction (`[1.0, 0.0]` fallback).
    pub direction: [f32; 2],
    /// Wave oscillation speed multiplier.
    pub speed: f32,
    /// Base displacement strength (`0.0` when disabled).
    pub strength: f32,
    /// Traveling gust wave intensity.
    pub gust_strength: f32,
    /// Traveling gust spatial frequency.
    pub gust_frequency: f32,
    /// High-frequency curl/turbulence intensity.
    pub turbulence: f32,
    /// Accumulated pause-aware wind clock in seconds.
    pub elapsed_time: f32,
}

impl Default for WindFieldUniform {
    fn default() -> Self {
        let cfg = WindConfig::default();
        Self {
            direction: normalize_wind_direction(cfg.direction),
            speed: cfg.speed,
            strength: if cfg.enabled { cfg.strength } else { 0.0 },
            gust_strength: cfg.gust_strength,
            gust_frequency: cfg.gust_frequency,
            turbulence: cfg.turbulence,
            elapsed_time: 0.0,
        }
    }
}

/// Exact 32-byte `encase` [`ShaderType`] mirror of [`WindFieldUniform`] for
/// `MaterialExtension` uniform buffers (`Vec2` satisfies WGSL uniform alignment).
#[derive(ShaderType, Reflect, Clone, Copy, Debug, PartialEq)]
pub struct WindFieldShaderUniform {
    /// Normalized horizontal XZ wind direction.
    pub direction: Vec2,
    /// Wave oscillation speed multiplier.
    pub speed: f32,
    /// Base displacement strength (`0.0` when disabled).
    pub strength: f32,
    /// Traveling gust wave intensity.
    pub gust_strength: f32,
    /// Traveling gust spatial frequency.
    pub gust_frequency: f32,
    /// High-frequency curl/turbulence intensity.
    pub turbulence: f32,
    /// Accumulated pause-aware wind clock in seconds.
    pub elapsed_time: f32,
}

impl Default for WindFieldShaderUniform {
    fn default() -> Self {
        Self::from_field(WindFieldUniform::default())
    }
}

impl WindFieldShaderUniform {
    /// Converts a `bytemuck`-compatible [`WindFieldUniform`] into an `encase` uniform.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::wind::{WindFieldShaderUniform, WindFieldUniform};
    ///
    /// let raw = WindFieldUniform::default();
    /// let gpu = WindFieldShaderUniform::from_field(raw);
    /// assert_eq!(gpu.direction.x, raw.direction[0]);
    /// assert_eq!(gpu.strength, raw.strength);
    /// ```
    #[must_use]
    pub const fn from_field(field: WindFieldUniform) -> Self {
        Self {
            direction: Vec2::new(field.direction[0], field.direction[1]),
            speed: field.speed,
            strength: field.strength,
            gust_strength: field.gust_strength,
            gust_frequency: field.gust_frequency,
            turbulence: field.turbulence,
            elapsed_time: field.elapsed_time,
        }
    }
}

impl From<WindFieldUniform> for WindFieldShaderUniform {
    fn from(field: WindFieldUniform) -> Self {
        Self::from_field(field)
    }
}

/// Main-world resource storing the active area's wind field and pause-aware clock,
/// extracted into [`RenderApp`].
#[derive(Resource, ExtractResource, Clone, Debug)]
#[extract_app(RenderApp)]
pub struct WindSettings {
    /// Whether wind motion and clock accumulation are enabled.
    pub enabled: bool,
    /// Horizontal XZ wind direction vector.
    pub direction: [f32; 2],
    /// Base displacement strength.
    pub strength: f32,
    /// Wave oscillation speed multiplier.
    pub speed: f32,
    /// Traveling gust wave intensity.
    pub gust_strength: f32,
    /// Traveling gust spatial frequency.
    pub gust_frequency: f32,
    /// High-frequency curl/turbulence intensity.
    pub turbulence: f32,
    /// Accumulated wind simulation time in seconds.
    pub elapsed_time: f32,
}

impl Default for WindSettings {
    fn default() -> Self {
        let cfg = WindConfig::default();
        Self {
            enabled: cfg.enabled,
            direction: normalize_wind_direction(cfg.direction),
            strength: cfg.strength,
            speed: cfg.speed,
            gust_strength: cfg.gust_strength,
            gust_frequency: cfg.gust_frequency,
            turbulence: cfg.turbulence,
            elapsed_time: 0.0,
        }
    }
}

impl WindSettings {
    /// Updates wind settings in-place from an area's [`WindConfig`].
    pub fn apply_wind_config(&mut self, config: &WindConfig) {
        self.enabled = config.enabled;
        self.direction = normalize_wind_direction(config.direction);
        self.strength = config.strength.max(0.0);
        self.speed = config.speed.max(0.0);
        self.gust_strength = config.gust_strength.max(0.0);
        self.gust_frequency = config.gust_frequency.max(0.01);
        self.turbulence = config.turbulence.max(0.0);
    }

    /// Disables wind motion and pauses the wind clock (used for indoor areas).
    pub fn disable(&mut self) {
        self.enabled = false;
    }

    /// Packs these settings into a 32-byte [`WindFieldUniform`].
    ///
    /// Normalizes [`Self::direction`] with a `[1.0, 0.0]` fallback and zeroes
    /// [`WindFieldUniform::strength`] when [`Self::enabled`] is `false`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::wind::WindSettings;
    ///
    /// let mut settings = WindSettings::default();
    /// settings.direction = [3.0, 4.0];
    /// let u = settings.to_uniform();
    /// assert!((u.direction[0] - 0.6).abs() < 1e-6);
    /// assert!((u.direction[1] - 0.8).abs() < 1e-6);
    /// settings.disable();
    /// assert_eq!(settings.to_uniform().strength, 0.0);
    /// ```
    #[must_use]
    pub fn to_uniform(&self) -> WindFieldUniform {
        WindFieldUniform {
            direction: normalize_wind_direction(self.direction),
            speed: self.speed.max(0.0),
            strength: if self.enabled {
                self.strength.max(0.0)
            } else {
                0.0
            },
            gust_strength: self.gust_strength.max(0.0),
            gust_frequency: self.gust_frequency.max(0.01),
            turbulence: self.turbulence.max(0.0),
            elapsed_time: self.elapsed_time,
        }
    }
}

/// Main-world resource mirroring [`BuildingConfig`] for the active area.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct BuildingSettings {
    /// Enables or disables procedural building spawning for this area.
    pub enabled: bool,
    /// Area wall RGBA tint multiplier.
    pub wall_tint: [f32; 4],
    /// Area roof RGBA tint multiplier.
    pub roof_tint: [f32; 4],
    /// World-space surface weathering/grime blend strength.
    pub weathering: f32,
    /// Lower-wall moss/sand/grime weathering RGBA color.
    pub ground_weathering_color: [f32; 4],
    /// Height above ground over which ground weathering fades out.
    pub ground_weathering_height_m: f32,
    /// Snow accumulation blend on upward-facing surfaces.
    pub snow_coverage: f32,
    /// Perimeter grass height boost factor around building foundations.
    pub foundation_overgrowth: f32,
    /// Emissive intensity multiplier for lit window glazing.
    pub window_glow_intensity: f32,
    /// Chebyshev chunk distance at or beyond which `Lod1` is used.
    pub lod1_distance_chunks: u32,
    /// Whether procedural buildings cast shadows.
    pub cast_shadows: bool,
}

impl Default for BuildingSettings {
    fn default() -> Self {
        let cfg = BuildingConfig::default();
        Self {
            enabled: cfg.enabled,
            wall_tint: cfg.wall_tint,
            roof_tint: cfg.roof_tint,
            weathering: cfg.weathering,
            ground_weathering_color: cfg.ground_weathering_color,
            ground_weathering_height_m: cfg.ground_weathering_height_m,
            snow_coverage: cfg.snow_coverage,
            foundation_overgrowth: cfg.foundation_overgrowth,
            window_glow_intensity: cfg.window_glow_intensity,
            lod1_distance_chunks: cfg.lod1_distance_chunks,
            cast_shadows: cfg.cast_shadows,
        }
    }
}

impl BuildingSettings {
    /// Applies all fields from an area's [`BuildingConfig`].
    pub fn apply_building_config(&mut self, config: &BuildingConfig) {
        self.enabled = config.enabled;
        self.wall_tint = config.wall_tint;
        self.roof_tint = config.roof_tint;
        self.weathering = config.weathering.clamp(0.0, 1.0);
        self.ground_weathering_color = config.ground_weathering_color;
        self.ground_weathering_height_m = config.ground_weathering_height_m.clamp(0.0, 4.0);
        self.snow_coverage = config.snow_coverage.clamp(0.0, 1.0);
        self.foundation_overgrowth = config.foundation_overgrowth.clamp(0.0, 2.0);
        self.window_glow_intensity = config.window_glow_intensity.clamp(0.0, 10.0);
        self.lod1_distance_chunks = config.lod1_distance_chunks.max(1);
        self.cast_shadows = config.cast_shadows;
    }

    /// Disables procedural building rendering settings (used for indoor areas).
    pub fn disable(&mut self) {
        self.enabled = false;
    }
}

/// Bundled mutable access to all outdoor procedural environment settings.
#[derive(SystemParam)]
pub struct OutdoorEnvironmentParams<'w> {
    /// Active shared wind field resource.
    pub wind: ResMut<'w, WindSettings>,
    /// Active GPU-instanced grass wind and layer settings.
    pub grass_wind: ResMut<'w, GrassWindSettings>,
    /// Active procedural tree shading and LOD settings.
    pub trees: ResMut<'w, TreeSettings>,
    /// Active procedural building weathering and LOD settings.
    pub buildings: ResMut<'w, BuildingSettings>,
}

/// Advances [`WindSettings::elapsed_time`] unless wind is disabled or game time is frozen.
pub fn advance_wind_clock(
    time: Res<Time>,
    screens: Option<Res<ScreenState>>,
    mut wind: ResMut<WindSettings>,
) {
    if !wind.enabled || screens.as_ref().is_some_and(|s| s.time_frozen()) {
        return;
    }
    wind.elapsed_time += time.delta_secs();
}

/// Builds the embedded [`Shader`] asset for [`WIND_COMMON_SHADER_HANDLE`].
#[must_use]
pub fn create_wind_common_shader() -> Shader {
    Shader::from_wesl(WIND_COMMON_SHADER_SOURCE, WIND_COMMON_SHADER_PATH)
}

/// Plugin registering `wind_common.wesl`, [`WindSettings`], [`BuildingSettings`],
/// and [`advance_wind_clock`].
///
/// Safe to add in headless [`MinimalPlugins`] applications: GPU resource extraction
/// is gated on [`RenderApp`].
pub struct WindPlugin;

impl Plugin for WindPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WindSettings>();
        app.init_resource::<BuildingSettings>();
        app.add_systems(Update, advance_wind_clock);

        if let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>()
            && let Err(err) =
                shaders.insert(&WIND_COMMON_SHADER_HANDLE, create_wind_common_shader())
        {
            tracing::warn!("Failed to register embedded wind_common shader: {err}");
        }

        if app.get_sub_app(RenderApp).is_some() {
            app.add_plugins(ExtractResourcePlugin::<WindSettings>::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building_material::create_building_weathering_shader;
    use crate::foliage_material::create_foliage_wind_shader;
    use crate::screens::Screen;
    use bevy::shader::ShaderImport;
    use std::time::Duration;

    #[test]
    fn test_wind_field_uniform_size_normalization_and_pause_freeze() {
        assert_eq!(std::mem::size_of::<WindFieldUniform>(), 32);
        assert_eq!(std::mem::size_of::<WindFieldShaderUniform>(), 32);

        let cases = [
            ([3.0, 4.0], true, [0.6, 0.8], 0.25),
            ([0.0, 0.0], true, [1.0, 0.0], 0.25),
            ([0.0, 0.0], false, [1.0, 0.0], 0.0),
            ([f32::NAN, 1.0], true, [1.0, 0.0], 0.25),
        ];
        for (dir, enabled, expected_dir, expected_strength) in cases {
            let mut settings = WindSettings::default();
            settings.apply_wind_config(&WindConfig {
                enabled,
                direction: dir,
                strength: 0.25,
                ..WindConfig::default()
            });
            let u = settings.to_uniform();
            assert!((u.direction[0] - expected_dir[0]).abs() < 1e-5);
            assert!((u.direction[1] - expected_dir[1]).abs() < 1e-5);
            assert!((u.strength - expected_strength).abs() < 1e-6);
            let shader_u = WindFieldShaderUniform::from_field(u);
            assert_eq!(shader_u.direction.to_array(), u.direction);
            assert_eq!(shader_u.strength, u.strength);
        }

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(WindPlugin);
        app.init_resource::<ScreenState>();
        app.update();

        let Some(mut time) = app.world_mut().get_resource_mut::<Time>() else {
            panic!("Time resource missing");
        };
        time.advance_by(Duration::from_millis(500));
        app.update();
        let t1 = app.world().resource::<WindSettings>().elapsed_time;
        assert!(t1 > 0.0, "enabled unpaused wind clock must advance");

        app.world_mut()
            .resource_mut::<ScreenState>()
            .open(Screen::Pause);
        let Some(mut time) = app.world_mut().get_resource_mut::<Time>() else {
            panic!("Time resource missing");
        };
        time.advance_by(Duration::from_millis(500));
        app.update();
        let t2 = app.world().resource::<WindSettings>().elapsed_time;
        assert_eq!(t1, t2, "wind clock must freeze while paused");

        app.world_mut()
            .resource_mut::<ScreenState>()
            .stack
            .close(&Screen::Pause);
        app.world_mut().resource_mut::<WindSettings>().disable();
        let Some(mut time) = app.world_mut().get_resource_mut::<Time>() else {
            panic!("Time resource missing");
        };
        time.advance_by(Duration::from_millis(500));
        app.update();
        let t3 = app.world().resource::<WindSettings>().elapsed_time;
        assert_eq!(t2, t3, "wind clock must freeze while disabled");
    }

    #[test]
    fn test_wind_common_shader_import_path_matches_consumers() {
        let common = create_wind_common_shader();
        assert_eq!(
            common.import_path,
            ShaderImport::Custom("acrux_client::wind_common".to_string())
        );

        let foliage = create_foliage_wind_shader();
        assert!(
            foliage.imports.contains(&common.import_path),
            "foliage_wind.wesl must import acrux_client::wind_common, got {:?}",
            foliage.imports
        );

        let building = create_building_weathering_shader();
        assert!(
            building.imports.contains(&common.import_path),
            "building_weathering.wesl must import acrux_client::wind_common, got {:?}",
            building.imports
        );
    }
}
