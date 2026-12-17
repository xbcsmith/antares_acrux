// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Headless NavMesh pathing over slopes, stairs, doorways, and tile seams.

use acrux_domain::types::WorldPos;
use acrux_nav::{NavConfig, NavGeometry, NavWorld, TileCoord, bake};

fn baked(geometry: &NavGeometry) -> NavWorld {
    match bake(geometry, NavConfig::default()) {
        Ok(world) => world,
        Err(err) => panic!("bake failed: {err}"),
    }
}

fn floor(geometry: &mut NavGeometry, area: [f32; 4], top: f32) {
    let [x0, z0, x1, z1] = area;
    geometry.add_cuboid(
        WorldPos::from_xyz((x0 + x1) / 2.0, top - 0.25, (z0 + z1) / 2.0),
        [(x1 - x0) / 2.0, 0.25, (z1 - z0) / 2.0],
        0.0,
    );
}

fn reaches(world: &NavWorld, from: [f32; 3], to: [f32; 3]) -> bool {
    let to = WorldPos(to);
    world
        .find_path(WorldPos(from), to)
        .is_some_and(|path| path.last().is_some_and(|end| end.distance(to) < 0.5))
}

#[test]
fn test_find_path_over_ramp_depends_on_slope() {
    for (degrees, expected) in [(20.0_f32, true), (38.0, true), (50.0, false), (60.0, false)] {
        let rise = 3.0;
        let top = 6.0 + rise / degrees.to_radians().tan();
        let mut geometry = NavGeometry::default();
        floor(&mut geometry, [0.0, 0.0, 6.0, 6.0], 0.0);
        geometry.add_mesh(
            &[
                [6.0, 0.0, 0.0],
                [6.0, 0.0, 6.0],
                [top, rise, 0.0],
                [top, rise, 6.0],
            ],
            &[[0, 1, 2], [2, 1, 3]],
        );
        floor(&mut geometry, [top, 0.0, top + 5.0, 6.0], rise);
        let world = baked(&geometry);
        assert_eq!(
            reaches(&world, [2.0, 0.0, 3.0], [top + 3.0, rise, 3.0]),
            expected,
            "{degrees} degree ramp"
        );
    }
}

#[test]
fn test_find_path_up_stairs_depends_on_step_height() {
    for (step, expected) in [(0.25_f32, true), (0.45, true), (0.6, false), (0.8, false)] {
        let mut geometry = NavGeometry::default();
        floor(&mut geometry, [0.0, 0.0, 6.0, 5.0], 0.0);
        for i in 1..=4 {
            let (x, height) = (6.0 + 0.6 * (i - 1) as f32, step * i as f32);
            floor(&mut geometry, [x, 0.0, x + 0.6, 5.0], height);
        }
        let landing = step * 4.0;
        floor(&mut geometry, [8.4, 0.0, 13.0, 5.0], landing);
        let world = baked(&geometry);
        assert_eq!(
            reaches(&world, [2.0, 0.0, 2.5], [11.0, landing, 2.5]),
            expected,
            "{step} m steps"
        );
    }
}

#[test]
fn test_find_path_through_doorway_depends_on_door() {
    for (closed, expected) in [(true, false), (false, true)] {
        let mut geometry = NavGeometry::default();
        floor(&mut geometry, [0.0, 0.0, 12.0, 10.0], 0.0);
        // A wall at x = 6 with a two meter doorway in the middle.
        for z in [2.0, 8.0] {
            geometry.add_cuboid(WorldPos::from_xyz(6.0, 1.5, z), [0.3, 1.5, 2.0], 0.0);
        }
        if closed {
            geometry.add_cuboid(WorldPos::from_xyz(6.0, 1.25, 5.0), [0.15, 1.25, 1.0], 0.0);
        }
        let world = baked(&geometry);
        assert_eq!(
            reaches(&world, [2.0, 0.0, 5.0], [10.0, 0.0, 5.0]),
            expected,
            "door closed: {closed}"
        );
    }
}

#[test]
fn test_find_path_crosses_every_tile_seam_on_hills() {
    let height = |x: f32, z: f32| 1.8 * (x * 0.3).sin() * (z * 0.23).cos() + 0.07 * x;
    let mut geometry = NavGeometry::default();
    geometry.add_heightfield([-32.0, -32.0, 32.0, 32.0], 1.0, height);
    let world = baked(&geometry);

    let center = |c: TileCoord| {
        let [x0, z0, x1, z1] = NavConfig::default().tile_bounds(c);
        // Keep clear of the outer edge of the terrain.
        let (x, z) = ((x0 + x1) / 2.0, (z0 + z1) / 2.0);
        [x, height(x, z), z]
    };
    for x in -2..2 {
        for z in -2..2 {
            let here = TileCoord { x, z };
            for next in [TileCoord { x: x + 1, z }, TileCoord { x, z: z + 1 }] {
                if next.x < 2 && next.z < 2 {
                    assert!(
                        reaches(&world, center(here), center(next)),
                        "no path from {here:?} to {next:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn test_find_path_across_uneven_seam_goes_straight() {
    // Two obstacles beside the x = 16 seam make Recast split one side's border
    // edge where the other keeps it straight, leaving a 7 cm gap in height.
    let height = |x: f32, z: f32| 1.4039 * (x * 0.6289).sin() * (z * 0.33718).cos() + 0.07 * x;
    let mut geometry = NavGeometry::default();
    geometry.add_heightfield([0.0, 0.0, 32.0, 16.0], 1.0, height);
    for (x, z, half, yaw) in [
        (14.7296, 2.0832, [0.2135, 2.1722, 0.3121], 1.4588),
        (15.0112, 6.2528, [0.6217, 0.983, 0.4159], 1.1916),
    ] {
        geometry.add_cuboid(WorldPos::from_xyz(x, height(x, z), z), half, yaw);
    }
    let world = baked(&geometry);

    let from = WorldPos::from_xyz(15.0, height(15.0, 3.5), 3.5);
    let to = WorldPos::from_xyz(17.0, height(17.0, 3.5), 3.5);
    let walked = world.find_path(from, to).map(|path| {
        path.iter()
            .fold((from, 0.0), |(last, sum), &next| {
                (next, sum + last.distance_xz(next))
            })
            .1
    });
    assert!(
        walked.is_some_and(|length| length < 2.5),
        "expected a straight crossing, walked {walked:?}"
    );
}
