// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! A software-rendered 3D viewport on the egui painter: flat-shaded triangles
//! sorted back to front, with lines and labels drawn over them.

use crate::editor::preview::PreviewMesh;
use crate::editor::view3d::{OrbitCamera, shade};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, Vec2};

/// Overlay drawn above the geometry.
#[derive(Debug, Clone)]
pub enum Mark {
    /// A connected line through world points.
    Line(Vec<[f32; 3]>, Color32),
    /// A dot with a label.
    Point([f32; 3], Color32, String),
    /// A translucent filled polygon.
    Polygon(Vec<[f32; 3]>, Color32),
}

/// The points of a horizontal circle, closed.
#[must_use]
pub fn circle(center: [f32; 3], radius: f32) -> Vec<[f32; 3]> {
    (0..=32)
        .map(|i| {
            let (sin, cos) = (i as f32 / 32.0 * std::f32::consts::TAU).sin_cos();
            [
                center[0] + cos * radius,
                center[1],
                center[2] + sin * radius,
            ]
        })
        .collect()
}

fn color([r, g, b]: [f32; 3], light: f32, alpha: u8) -> Color32 {
    let byte = |v: f32| (v * light * 255.0).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(byte(r), byte(g), byte(b), alpha)
}

/// Screen position of a world point inside `rect`.
#[must_use]
pub fn to_screen(camera: &OrbitCamera, rect: Rect, point: [f32; 3]) -> Option<Pos2> {
    camera
        .project(point, [rect.width(), rect.height()])
        .map(|[x, y, _]| rect.min + Vec2::new(x, y))
}

/// Allocates the viewport and handles camera input: right-drag orbits,
/// middle-drag (or shift + right-drag) pans, and the wheel zooms.
pub fn allocate(ui: &mut egui::Ui, camera: &mut OrbitCamera, size: Vec2) -> (Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let delta = response.drag_delta();
    let shift = ui.input(|i| i.modifiers.shift);
    if response.dragged_by(egui::PointerButton::Middle)
        || (shift && response.dragged_by(egui::PointerButton::Secondary))
    {
        camera.pan(delta.x, delta.y);
    } else if response.dragged_by(egui::PointerButton::Secondary) {
        camera.orbit(delta.x, delta.y);
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta().y);
        if scroll != 0.0 {
            camera.zoom((-scroll * 0.002).exp());
        }
    }
    (rect, response)
}

/// Draws `meshes` (each with an opacity) and then `marks`.
pub fn paint(
    ui: &egui::Ui,
    rect: Rect,
    camera: &OrbitCamera,
    meshes: &[(&PreviewMesh, u8)],
    marks: &[Mark],
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(28, 32, 40));
    let size = [rect.width(), rect.height()];

    // Painter's algorithm: collect every visible triangle, farthest first.
    let mut triangles: Vec<(f32, [Pos2; 3], Color32)> = Vec::new();
    for (mesh, alpha) in meshes {
        let projected: Vec<Option<[f32; 3]>> = mesh
            .positions
            .iter()
            .map(|&p| camera.project(p, size))
            .collect();
        for corners in &mesh.triangles {
            let [a, b, c] = corners.map(|i| i as usize);
            let (Some(Some(pa)), Some(Some(pb)), Some(Some(pc))) =
                (projected.get(a), projected.get(b), projected.get(c))
            else {
                continue;
            };
            let screen = [pa, pb, pc].map(|p| rect.min + Vec2::new(p[0], p[1]));
            if Rect::from_points(&screen).intersects(rect) {
                let light = shade([mesh.positions[a], mesh.positions[b], mesh.positions[c]]);
                triangles.push((
                    pa[2] + pb[2] + pc[2],
                    screen,
                    color(mesh.colors[a], light, *alpha),
                ));
            }
        }
    }
    triangles.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut batch = egui::Mesh::default();
    for (_, corners, fill) in triangles {
        let first = batch.vertices.len() as u32;
        for corner in corners {
            batch.colored_vertex(corner, fill);
        }
        batch.add_triangle(first, first + 1, first + 2);
    }
    painter.add(Shape::mesh(batch));

    for mark in marks {
        match mark {
            Mark::Line(points, tint) => {
                for pair in points.windows(2) {
                    if let (Some(a), Some(b)) = (
                        to_screen(camera, rect, pair[0]),
                        to_screen(camera, rect, pair[1]),
                    ) {
                        painter.line_segment([a, b], Stroke::new(2.0, *tint));
                    }
                }
            }
            Mark::Point(point, tint, text) => {
                if let Some(at) = to_screen(camera, rect, *point) {
                    painter.circle_filled(at, 5.0, *tint);
                    painter.text(
                        at + Vec2::new(7.0, -7.0),
                        Align2::LEFT_BOTTOM,
                        text,
                        FontId::proportional(11.0),
                        Color32::WHITE,
                    );
                }
            }
            Mark::Polygon(points, tint) => {
                let screen: Option<Vec<Pos2>> =
                    points.iter().map(|&p| to_screen(camera, rect, p)).collect();
                if let Some(screen) = screen {
                    // A plain fan and separate edges: egui's feathered polygon
                    // outline spikes on the slivers a NavMesh contains.
                    let mut fan = egui::Mesh::default();
                    for &corner in &screen {
                        fan.colored_vertex(corner, *tint);
                    }
                    for i in 2..screen.len() as u32 {
                        fan.add_triangle(0, i - 1, i);
                    }
                    painter.add(Shape::mesh(fan));
                    let edge = Stroke::new(1.0, tint.gamma_multiply(2.0));
                    for (i, &from) in screen.iter().enumerate() {
                        painter.line_segment([from, screen[(i + 1) % screen.len()]], edge);
                    }
                }
            }
        }
    }
}
