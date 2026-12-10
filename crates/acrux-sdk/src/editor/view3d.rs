// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Orbit camera projection and cursor picking for the editor's 3D viewports.

/// Vertical field of view in degrees.
const FOV_Y_DEG: f32 = 50.0;
/// Geometry nearer than this is not drawn.
pub const NEAR_M: f32 = 0.2;
/// Farthest distance a cursor ray is marched.
const PICK_RANGE_M: f32 = 600.0;

type Vec3 = [f32; 3];

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn along(origin: Vec3, dir: Vec3, t: f32) -> Vec3 {
    [
        origin[0] + dir[0] * t,
        origin[1] + dir[1] * t,
        origin[2] + dir[2] * t,
    ]
}

/// Unit vector, or `+Y` for a degenerate input.
#[must_use]
pub fn normalize(v: Vec3) -> Vec3 {
    let len = dot(v, v).sqrt();
    if len > 1e-9 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Lambert brightness of a triangle under a fixed key light, in `[0.35, 1.0]`.
#[must_use]
pub fn shade([a, b, c]: [Vec3; 3]) -> f32 {
    let normal = normalize(cross(sub(b, a), sub(c, a)));
    let light = normalize([0.4, 1.0, 0.25]);
    0.35 + 0.65 * dot(normal, light).abs()
}

/// A camera circling a target point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitCamera {
    /// Point looked at.
    pub target: Vec3,
    /// Heading around `+Y` in degrees.
    pub yaw_deg: f32,
    /// Downward tilt in degrees.
    pub pitch_deg: f32,
    /// Distance from the target in meters.
    pub distance: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: [0.0; 3],
            yaw_deg: 35.0,
            pitch_deg: 45.0,
            distance: 45.0,
        }
    }
}

impl OrbitCamera {
    /// Forward, right, and up unit vectors.
    fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let (ys, yc) = self.yaw_deg.to_radians().sin_cos();
        let (ps, pc) = self.pitch_deg.to_radians().sin_cos();
        let forward = [-ys * pc, -ps, -yc * pc];
        let right = [yc, 0.0, -ys];
        (forward, right, cross(right, forward))
    }

    /// Camera position.
    #[must_use]
    pub fn eye(&self) -> Vec3 {
        along(self.target, self.basis().0, -self.distance)
    }

    fn focal(size: [f32; 2]) -> f32 {
        size[1] / (2.0 * (FOV_Y_DEG.to_radians() / 2.0).tan())
    }

    /// Screen position inside a viewport of `size` pixels, and view depth.
    /// `None` when the point is behind the near plane.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sdk::editor::view3d::OrbitCamera;
    ///
    /// let camera = OrbitCamera::default();
    /// let [x, y, _] = camera.project(camera.target, [800.0, 600.0]).unwrap_or_default();
    /// assert!((x - 400.0).abs() < 0.01 && (y - 300.0).abs() < 0.01);
    /// ```
    #[must_use]
    pub fn project(&self, point: Vec3, size: [f32; 2]) -> Option<Vec3> {
        let (forward, right, up) = self.basis();
        let relative = sub(point, self.eye());
        let depth = dot(relative, forward);
        (depth >= NEAR_M).then(|| {
            let scale = Self::focal(size) / depth;
            [
                size[0] / 2.0 + dot(relative, right) * scale,
                size[1] / 2.0 - dot(relative, up) * scale,
                depth,
            ]
        })
    }

    /// World ray through a viewport pixel: origin and unit direction.
    #[must_use]
    pub fn ray(&self, screen: [f32; 2], size: [f32; 2]) -> (Vec3, Vec3) {
        let (forward, right, up) = self.basis();
        let focal = Self::focal(size);
        let x = (screen[0] - size[0] / 2.0) / focal;
        let y = (size[1] / 2.0 - screen[1]) / focal;
        let dir = normalize([
            forward[0] + right[0] * x + up[0] * y,
            forward[1] + right[1] * x + up[1] * y,
            forward[2] + right[2] * x + up[2] * y,
        ]);
        (self.eye(), dir)
    }

    /// Rotates by a drag in pixels.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw_deg = (self.yaw_deg - dx * 0.4).rem_euclid(360.0);
        self.pitch_deg = (self.pitch_deg + dy * 0.4).clamp(8.0, 89.0);
    }

    /// Slides the target across the ground by a drag in pixels.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let (ys, yc) = self.yaw_deg.to_radians().sin_cos();
        let speed = self.distance * 0.0015;
        self.target[0] += (-dx * yc - dy * ys) * speed;
        self.target[2] += (dx * ys - dy * yc) * speed;
    }

    /// Multiplies the distance, within sensible bounds.
    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor).clamp(3.0, 250.0);
    }
}

/// Where a ray meets the horizontal plane at height `y`.
#[must_use]
pub fn pick_plane((origin, dir): (Vec3, Vec3), y: f32) -> Option<Vec3> {
    if dir[1].abs() < 1e-5 {
        return None;
    }
    let t = (y - origin[1]) / dir[1];
    (t > 0.0 && t <= PICK_RANGE_M).then(|| along(origin, dir, t))
}

/// Where a ray first meets the surface `height(x, z)`.
#[must_use]
pub fn pick_ground((origin, dir): (Vec3, Vec3), height: impl Fn(f32, f32) -> f32) -> Option<Vec3> {
    const STEP_M: f32 = 0.5;
    let above = |p: Vec3| p[1] - height(p[0], p[2]);
    let mut previous = 0.0;
    let mut t = STEP_M;
    while t <= PICK_RANGE_M {
        if above(along(origin, dir, t)) <= 0.0 {
            let (mut low, mut high) = (previous, t);
            for _ in 0..24 {
                let mid = (low + high) / 2.0;
                if above(along(origin, dir, mid)) > 0.0 {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            let hit = along(origin, dir, high);
            return Some([hit[0], height(hit[0], hit[2]), hit[2]]);
        }
        previous = t;
        t += STEP_M;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pick_under_a_projected_point_returns_that_point() {
        let camera = OrbitCamera::default();
        let size = [800.0, 600.0];
        let slope = |x: f32, _z: f32| x * 0.25;
        for [x, z] in [[0.0, 0.0], [6.0, -4.0], [-9.0, 7.0]] {
            let point = [x, slope(x, z), z];
            let screen = camera.project(point, size);
            assert!(screen.is_some(), "{point:?} is in view");
            let [sx, sy, _] = screen.unwrap_or_default();
            let hit = pick_ground(camera.ray([sx, sy], size), slope).unwrap_or_default();
            for axis in 0..3 {
                assert!(
                    (hit[axis] - point[axis]).abs() < 0.05,
                    "{hit:?} vs {point:?}"
                );
            }
        }
        let behind = camera.eye().map(|v| v * 3.0);
        assert!(camera.project(behind, size).is_none());
    }
}
