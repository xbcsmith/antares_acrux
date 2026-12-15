// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Day/night sky gradient, sun lighting, and procedural celestial meshes.
//!
//! Drives [`ClearColor`], [`GlobalAmbientLight`], directional sunlight, sun
//! disc(s), upper-hemisphere star field, and drifting clouds from [`SkyClock`].
//! All pure math and mesh builders are unit-testable without a GPU, and
//! [`SkyPlugin`] runs cleanly under headless [`MinimalPlugins`].

mod meshes;

pub use meshes::{build_cloud_layer_mesh, build_star_field_mesh, build_sun_disc_mesh};

use acrux_domain::areas::SkyConfig;
use acrux_domain::types::GameTime;
use bevy::light::{GlobalAmbientLight, NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use bevy::render::RenderApp;
use std::f32::consts::TAU;

/// Fallback sky clear color used for indoor/dungeon areas.
pub const INDOOR_SKY_COLOR: [f32; 4] = [0.04, 0.035, 0.03, 1.0];
/// Base indoor ambient light brightness (cd/m^2).
pub const INDOOR_AMBIENT_BRIGHTNESS: f32 = 120.0;
/// Minimum outdoor nighttime ambient light brightness (cd/m^2).
pub const OUTDOOR_NIGHT_AMBIENT: f32 = 85.0;
/// Peak outdoor midday ambient light brightness (cd/m^2).
pub const OUTDOOR_DAY_AMBIENT: f32 = 520.0;
/// Distance from the world origin where celestial sun discs orbit.
pub const SUN_ORBIT_RADIUS: f32 = 180.0;
/// Radius of the procedural upper-hemisphere star dome.
pub const STAR_DOME_RADIUS: f32 = 220.0;
/// Default altitude of the drifting procedural cloud layer.
pub const CLOUD_LAYER_HEIGHT: f32 = 75.0;

/// Resource tracking in-game time-of-day, progression speed, and active [`SkyConfig`].
#[derive(Resource, Clone, Debug)]
pub struct SkyClock {
    /// Current in-game calendar day, hour, and minute.
    pub time: GameTime,
    /// In-game minutes elapsed per real-world second (`0.0` pauses the clock).
    pub time_scale_minutes_per_sec: f32,
    /// Whether the active area is outdoors (controls sky, sun, stars, clouds).
    pub is_outdoor: bool,
    /// Active outdoor sky palette and celestial parameters.
    pub config: SkyConfig,
    /// Sub-minute fractional accumulator preserved between frames.
    fractional_minutes: f32,
}

impl Default for SkyClock {
    fn default() -> Self {
        Self {
            time: GameTime::default(),
            time_scale_minutes_per_sec: 1.0,
            is_outdoor: true,
            config: SkyConfig::default(),
            fractional_minutes: 0.0,
        }
    }
}

impl SkyClock {
    /// Advances the internal clock by `delta_secs` real-world seconds.
    pub fn tick_seconds(&mut self, delta_secs: f32) {
        if delta_secs <= 0.0 || self.time_scale_minutes_per_sec <= 0.0 {
            return;
        }
        self.fractional_minutes += delta_secs * self.time_scale_minutes_per_sec;
        let whole = self.fractional_minutes.floor();
        if whole >= 1.0 {
            self.time.advance_minutes(whole as u32);
            self.fractional_minutes -= whole;
        }
    }
}

/// Marker component for the primary outdoor directional sun light entity.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct SkySunLight;

/// Marker component for a visual sun disc entity (`index = 0` primary, `1` binary companion).
#[derive(Component, Debug, Clone, Copy)]
pub struct SkySunDisc {
    /// Zero-based sun index (`0..2`).
    pub index: u8,
}

/// Marker component for the procedural star field dome entity.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct SkyStarField;

/// Marker component for the drifting procedural cloud layer entity.
#[derive(Component, Debug, Clone, Copy)]
pub struct SkyCloudLayer {
    /// Horizontal drift speed in meters per second along XZ.
    pub drift_velocity: Vec2,
}

impl Default for SkyCloudLayer {
    fn default() -> Self {
        Self {
            drift_velocity: Vec2::new(1.4, 0.5),
        }
    }
}

/// Marker resource inserted when [`RenderApp`] is present so celestial meshes can spawn safely.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct SkyRenderWorldAvailable;

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp_rgba(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] + (b[0] - a[0]) * t).clamp(0.0, 1.0),
        (a[1] + (b[1] - a[1]) * t).clamp(0.0, 1.0),
        (a[2] + (b[2] - a[2]) * t).clamp(0.0, 1.0),
        (a[3] + (b[3] - a[3]) * t).clamp(0.0, 1.0),
    ]
}

/// Smoothly interpolates the outdoor sky RGBA color across night -> dawn -> day -> dusk -> night.
#[must_use]
pub fn sky_color_for_time(config: &SkyConfig, time: GameTime) -> [f32; 4] {
    let h = time.fractional_hour();
    if h < 4.5 {
        config.night_sky_color
    } else if h < 6.5 {
        lerp_rgba(
            config.night_sky_color,
            config.dusk_dawn_sky_color,
            smoothstep(4.5, 6.5, h),
        )
    } else if h < 8.5 {
        lerp_rgba(
            config.dusk_dawn_sky_color,
            config.day_sky_color,
            smoothstep(6.5, 8.5, h),
        )
    } else if h < 16.5 {
        config.day_sky_color
    } else if h < 18.5 {
        lerp_rgba(
            config.day_sky_color,
            config.dusk_dawn_sky_color,
            smoothstep(16.5, 18.5, h),
        )
    } else if h < 20.5 {
        lerp_rgba(
            config.dusk_dawn_sky_color,
            config.night_sky_color,
            smoothstep(18.5, 20.5, h),
        )
    } else {
        config.night_sky_color
    }
}

/// Computes the unit direction vector pointing from the world origin toward the sun.
#[must_use]
pub fn sun_direction_for_time(time: GameTime) -> Vec3 {
    let angle = ((time.fractional_hour() - 6.0) / 24.0) * TAU;
    Vec3::new(angle.cos(), angle.sin(), 0.52).normalize()
}

/// Computes global ambient light brightness (cd/m^2) for the given [`GameTime`] and area type.
#[must_use]
pub fn ambient_brightness_for_time(time: GameTime, is_outdoor: bool) -> f32 {
    if !is_outdoor {
        return INDOOR_AMBIENT_BRIGHTNESS;
    }
    let daylight = smoothstep(-0.15, 0.35, sun_direction_for_time(time).y);
    OUTDOOR_NIGHT_AMBIENT + (OUTDOOR_DAY_AMBIENT - OUTDOOR_NIGHT_AMBIENT) * daylight
}

/// System advancing [`SkyClock`] each frame using [`Time`].
pub fn advance_sky_clock(time: Res<Time>, mut clock: ResMut<SkyClock>) {
    clock.tick_seconds(time.delta_secs());
}

/// System updating [`ClearColor`], [`GlobalAmbientLight`], and [`SkySunLight`] from [`SkyClock`].
pub fn sync_sky_lighting(
    clock: Res<SkyClock>,
    clear_color: Option<ResMut<ClearColor>>,
    ambient: Option<ResMut<GlobalAmbientLight>>,
    mut suns: Query<(&mut Transform, &mut DirectionalLight), With<SkySunLight>>,
) {
    let rgba = if clock.is_outdoor {
        sky_color_for_time(&clock.config, clock.time)
    } else {
        INDOOR_SKY_COLOR
    };

    if let Some(mut clear) = clear_color {
        clear.0 = Color::srgba(rgba[0], rgba[1], rgba[2], rgba[3]);
    }
    if let Some(mut ambient_light) = ambient {
        ambient_light.brightness = ambient_brightness_for_time(clock.time, clock.is_outdoor);
        ambient_light.color = Color::srgb(
            (rgba[0] * 0.55 + 0.45).clamp(0.0, 1.0),
            (rgba[1] * 0.55 + 0.45).clamp(0.0, 1.0),
            (rgba[2] * 0.55 + 0.45).clamp(0.0, 1.0),
        );
    }

    let sun_dir = sun_direction_for_time(clock.time);
    let sun_above = smoothstep(-0.08, 0.25, sun_dir.y);
    let illuminance = if clock.is_outdoor {
        2_000.0 + 28_000.0 * sun_above
    } else {
        0.0
    };
    let sun_color = Color::srgb(1.0, 0.72 + 0.26 * sun_above, 0.48 + 0.48 * sun_above);

    for (mut tf, mut light) in &mut suns {
        tf.translation = sun_dir * SUN_ORBIT_RADIUS;
        tf.look_at(Vec3::ZERO, Vec3::Y);
        light.illuminance = illuminance;
        light.color = sun_color;
    }
}

/// System spawning and updating outdoor sun discs, star dome, and drifting cloud plane.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_sky_celestials(
    mut commands: Commands,
    time: Res<Time>,
    clock: Res<SkyClock>,
    render_available: Option<Res<SkyRenderWorldAvailable>>,
    mut meshes: Option<ResMut<Assets<Mesh>>>,
    mut materials: Option<ResMut<Assets<StandardMaterial>>>,
    sun_lights: Query<Entity, With<SkySunLight>>,
    mut sun_discs: Query<
        (&SkySunDisc, &mut Transform, &mut Visibility),
        (Without<SkyStarField>, Without<SkyCloudLayer>),
    >,
    mut star_fields: Query<
        &mut Visibility,
        (
            With<SkyStarField>,
            Without<SkySunDisc>,
            Without<SkyCloudLayer>,
        ),
    >,
    mut cloud_layers: Query<
        (&SkyCloudLayer, &mut Transform, &mut Visibility),
        (Without<SkySunDisc>, Without<SkyStarField>),
    >,
) {
    let sun_dir = sun_direction_for_time(clock.time);
    if clock.is_outdoor && sun_lights.iter().next().is_none() {
        commands.spawn((
            SkySunLight,
            DirectionalLight {
                illuminance: 20_000.0,
                shadow_maps_enabled: true,
                ..default()
            },
            Transform::from_translation(sun_dir * SUN_ORBIT_RADIUS).looking_at(Vec3::ZERO, Vec3::Y),
        ));
    }

    let existing_suns = sun_discs.iter().count();
    for (disc, mut tf, mut vis) in &mut sun_discs {
        let dir = Quat::from_rotation_y(f32::from(disc.index) * 0.22) * sun_dir;
        tf.translation = dir * SUN_ORBIT_RADIUS;
        tf.look_at(Vec3::ZERO, Vec3::Y);
        *vis = if clock.is_outdoor && dir.y > -0.12 && disc.index < clock.config.sun_count {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    let star_vis = if clock.is_outdoor && sun_dir.y < 0.12 && clock.config.star_density > 0.01 {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    let has_stars = star_fields.iter().next().is_some();
    for mut vis in &mut star_fields {
        *vis = star_vis;
    }

    let has_clouds = cloud_layers.iter().next().is_some();
    let dt = time.delta_secs();
    let cloud_vis = if clock.is_outdoor && clock.config.cloud_coverage > 0.01 {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for (layer, mut tf, mut vis) in &mut cloud_layers {
        tf.translation.x =
            (tf.translation.x + layer.drift_velocity.x * dt).rem_euclid(120.0) - 60.0;
        tf.translation.z =
            (tf.translation.z + layer.drift_velocity.y * dt).rem_euclid(120.0) - 60.0;
        *vis = cloud_vis;
    }

    if render_available.is_none() || !clock.is_outdoor {
        return;
    }
    let (Some(meshes), Some(materials)) = (meshes.as_deref_mut(), materials.as_deref_mut()) else {
        return;
    };

    let target_suns = clock.config.sun_count.min(2) as usize;
    if existing_suns < target_suns {
        let disc_mesh = meshes.add(build_sun_disc_mesh(8.5));
        let disc_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.94, 0.76),
            emissive: LinearRgba::rgb(4.0, 3.2, 2.0),
            unlit: true,
            cull_mode: None,
            ..default()
        });
        for idx in existing_suns..target_suns {
            commands.spawn((
                SkySunDisc { index: idx as u8 },
                Mesh3d(disc_mesh.clone()),
                MeshMaterial3d(disc_mat.clone()),
                Transform::from_translation(sun_dir * SUN_ORBIT_RADIUS)
                    .looking_at(Vec3::ZERO, Vec3::Y),
                NotShadowCaster,
                NotShadowReceiver,
            ));
        }
    }

    if !has_stars && clock.config.star_density > 0.01 {
        let star_mesh = meshes.add(build_star_field_mesh(
            0xA57A_0001,
            clock.config.star_density,
            STAR_DOME_RADIUS,
        ));
        let star_mat = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            emissive: LinearRgba::rgb(2.2, 2.2, 2.5),
            unlit: true,
            cull_mode: None,
            ..default()
        });
        commands.spawn((
            SkyStarField,
            Mesh3d(star_mesh),
            MeshMaterial3d(star_mat),
            Transform::IDENTITY,
            star_vis,
            NotShadowCaster,
            NotShadowReceiver,
        ));
    }

    if !has_clouds && clock.config.cloud_coverage > 0.01 {
        let cloud_mesh = meshes.add(build_cloud_layer_mesh(
            0xC10D_0001,
            clock.config.cloud_coverage,
            CLOUD_LAYER_HEIGHT,
        ));
        let cloud_mat = materials.add(StandardMaterial {
            base_color: Color::srgba(0.95, 0.96, 0.98, 0.72),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        });
        commands.spawn((
            SkyCloudLayer::default(),
            Mesh3d(cloud_mesh),
            MeshMaterial3d(cloud_mat),
            Transform::IDENTITY,
            NotShadowCaster,
            NotShadowReceiver,
        ));
    }
}

/// Plugin advancing [`SkyClock`] and updating sky clear color, ambient/sun light, and celestials.
///
/// Safe under headless [`MinimalPlugins`] tests.
pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SkyClock>();
        if app.get_sub_app(RenderApp).is_some() {
            app.init_resource::<SkyRenderWorldAvailable>();
        }
        app.add_systems(
            Update,
            (advance_sky_clock, sync_sky_lighting, sync_sky_celestials).chain(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hm(hour: u8, minute: u8) -> GameTime {
        GameTime {
            day: 1,
            hour,
            minute,
            second: 0,
        }
    }

    #[test]
    fn test_sky_color_for_time_smooth_cycle_and_bounds() {
        let cfg = SkyConfig::default();
        assert_eq!(sky_color_for_time(&cfg, hm(0, 0)), cfg.night_sky_color);
        assert_eq!(sky_color_for_time(&cfg, hm(12, 0)), cfg.day_sky_color);
        assert_eq!(sky_color_for_time(&cfg, hm(6, 30)), cfg.dusk_dawn_sky_color);

        let mid_dawn = sky_color_for_time(&cfg, hm(5, 30));
        assert_ne!(mid_dawn, cfg.night_sky_color);
        assert_ne!(mid_dawn, cfg.dusk_dawn_sky_color);

        for hour in 0..24 {
            for minute in [0, 30] {
                for ch in sky_color_for_time(&cfg, hm(hour, minute)) {
                    assert!((0.0..=1.0).contains(&ch));
                }
            }
        }
    }

    #[test]
    fn test_sun_direction_and_ambient_brightness() {
        let noon_dir = sun_direction_for_time(hm(12, 0));
        let midnight_dir = sun_direction_for_time(hm(0, 0));
        assert!((noon_dir.length() - 1.0).abs() < 1e-5);
        assert!(noon_dir.y > 0.8);
        assert!(midnight_dir.y < -0.8);

        let noon_amb = ambient_brightness_for_time(hm(12, 0), true);
        let night_amb = ambient_brightness_for_time(hm(0, 0), true);
        let indoor_amb = ambient_brightness_for_time(hm(12, 0), false);
        assert!(noon_amb > night_amb);
        assert!((indoor_amb - INDOOR_AMBIENT_BRIGHTNESS).abs() < 1e-5);
    }

    #[test]
    fn test_celestial_mesh_builders_deterministic_and_valid() {
        assert_eq!(build_sun_disc_mesh(5.0).count_vertices(), 25);

        let stars_a = build_star_field_mesh(42, 0.5, 200.0);
        let stars_b = build_star_field_mesh(42, 0.5, 200.0);
        assert_eq!(stars_a.count_vertices(), stars_b.count_vertices());
        assert!(stars_a.count_vertices() > 0);
        assert_eq!(build_star_field_mesh(42, 0.0, 200.0).count_vertices(), 0);

        assert!(build_cloud_layer_mesh(7, 0.5, 80.0).count_vertices() > 0);
        assert_eq!(build_cloud_layer_mesh(7, 0.0, 80.0).count_vertices(), 0);
    }

    #[test]
    fn test_sky_plugin_headless_updates_clear_color_and_ambient() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.insert_resource(ClearColor(Color::BLACK));
        app.insert_resource(GlobalAmbientLight::default());
        app.add_plugins(SkyPlugin);

        if let Some(mut clock) = app.world_mut().get_resource_mut::<SkyClock>() {
            clock.time = hm(12, 0);
            clock.time_scale_minutes_per_sec = 0.0;
            clock.is_outdoor = true;
        }

        app.update();

        let Some(clear) = app.world().get_resource::<ClearColor>() else {
            panic!("ClearColor must exist");
        };
        let srgba = clear.0.to_srgba();
        let expected = SkyConfig::default().day_sky_color;
        assert!((srgba.red - expected[0]).abs() < 1e-4);
        assert!((srgba.blue - expected[2]).abs() < 1e-4);

        let Some(ambient) = app.world().get_resource::<GlobalAmbientLight>() else {
            panic!("GlobalAmbientLight must exist");
        };
        assert!(ambient.brightness > OUTDOOR_NIGHT_AMBIENT);
    }
}
