// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Viewport overlays for authored content that has no geometry of its own:
//! stamps, waypoints, patrol routes, triggers, the walkability preview, and
//! the playtest cursor.

use super::area_tab::AreaState;
use super::viewport::{self, Mark};
use crate::editor::area;
use crate::editor::preview::{AreaPreview, Surface};
use crate::editor::schema::variant_name;
use egui::Color32;
use serde_json::Value;

/// `position` raised to the surface, so markers are never buried.
pub(super) fn lifted(surface: &Surface, [x, y, z]: [f32; 3]) -> [f32; 3] {
    [x, y.max(surface.height(x, z) + 0.1), z]
}

fn numbers<const N: usize>(value: &Value) -> Option<[f32; N]> {
    serde_json::from_value::<Vec<f32>>(value.clone())
        .ok()?
        .try_into()
        .ok()
}

/// Overlays for authored content that has no geometry of its own.
pub(super) fn marks(area: &Value, built: &AreaPreview, state: &AreaState) -> Vec<Mark> {
    let surface = &built.surface;
    let lift = |p: [f32; 3]| lifted(surface, p);
    let draped = |points: Vec<[f32; 3]>| points.into_iter().map(lift).collect::<Vec<_>>();
    let mut marks = Vec::new();

    if state.show_nav
        && let Some(Ok(polygons)) = &state.nav
    {
        for polygon in polygons {
            let raised = polygon.iter().map(|p| [p[0], p[1] + 0.05, p[2]]).collect();
            marks.push(Mark::Polygon(
                raised,
                Color32::from_rgba_unmultiplied(40, 200, 230, 60),
            ));
        }
    }

    if let Some(stamps) = area["generator"]["Outdoor"]["stamps"].as_array() {
        for stamp in stamps {
            let tint = Color32::from_rgb(230, 190, 60);
            match variant_name(stamp) {
                Some("FlattenCircle") => {
                    let s = &stamp["FlattenCircle"];
                    if let Some([x, z]) = numbers::<2>(&s["center"]) {
                        let radius = s["radius"].as_f64().unwrap_or(1.0) as f32;
                        marks.push(Mark::Line(
                            draped(viewport::circle([x, 0.0, z], radius)),
                            tint,
                        ));
                    }
                }
                Some("FlattenRect") => {
                    let s = &stamp["FlattenRect"];
                    if let (Some([x, z]), Some([hx, hz])) =
                        (numbers::<2>(&s["center"]), numbers::<2>(&s["half_extents"]))
                    {
                        let (sin, cos) = (s["yaw_deg"].as_f64().unwrap_or(0.0) as f32)
                            .to_radians()
                            .sin_cos();
                        let corners = [
                            (-1.0, -1.0),
                            (1.0, -1.0),
                            (1.0, 1.0),
                            (-1.0, 1.0),
                            (-1.0, -1.0),
                        ]
                        .map(|(a, b)| {
                            let (dx, dz) = (a * hx, b * hz);
                            [x + dx * cos + dz * sin, 0.0, z - dx * sin + dz * cos]
                        });
                        marks.push(Mark::Line(draped(corners.to_vec()), tint));
                    }
                }
                Some("RoadSpline") => {
                    let points: Vec<[f32; 3]> = stamp["RoadSpline"]["control_points"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(numbers::<3>)
                        .map(lift)
                        .collect();
                    for point in &points {
                        marks.push(Mark::Point(*point, tint, String::new()));
                    }
                    marks.push(Mark::Line(points, tint));
                }
                _ => {}
            }
        }
    }

    let waypoints: std::collections::BTreeMap<&str, [f32; 3]> = area["waypoints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| Some((w["id"].as_str()?, lift(numbers::<3>(&w["position"])?))))
        .collect();
    for actor in area["actors"].as_array().into_iter().flatten() {
        let patrol = &actor["ai_profile"]["behavior"]["Patrol"];
        let mut route: Vec<[f32; 3]> = patrol["waypoint_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| waypoints.get(id.as_str()?).copied())
            .collect();
        if patrol["route_mode"] == "Loop"
            && let Some(&first) = route.first()
        {
            route.push(first);
        }
        if route.len() > 1 {
            marks.push(Mark::Line(route, Color32::from_rgb(240, 110, 200)));
        }
    }

    for trigger in area["triggers"].as_array().into_iter().flatten() {
        let Some(center) = numbers::<3>(&trigger["position"]) else {
            continue;
        };
        let tint = Color32::from_rgb(110, 220, 110);
        if let Some(radius) = trigger["shape"]["Sphere"]["radius"].as_f64() {
            marks.push(Mark::Line(
                draped(viewport::circle(center, radius as f32)),
                tint,
            ));
        } else if let Some([hx, _, hz]) = numbers::<3>(&trigger["shape"]["Box"]["half_extents"]) {
            let corners = [
                (-1.0, -1.0),
                (1.0, -1.0),
                (1.0, 1.0),
                (-1.0, 1.0),
                (-1.0, -1.0),
            ]
            .map(|(a, b)| [center[0] + a * hx, center[1], center[2] + b * hz]);
            marks.push(Mark::Line(draped(corners.to_vec()), tint));
        }
    }

    for (at, id, position) in area::placements(area) {
        let tint = match at.field {
            "waypoints" => Color32::from_rgb(90, 160, 255),
            "triggers" => Color32::from_rgb(110, 220, 110),
            "actors" => Color32::from_rgb(240, 110, 200),
            "interactables" => Color32::from_rgb(240, 150, 60),
            "lights" => Color32::from_rgb(255, 240, 140),
            _ => Color32::from_gray(170),
        };
        let selected = state.selection.as_ref() == Some(&at);
        let position = lift(position);
        if selected {
            marks.push(Mark::Line(viewport::circle(position, 0.9), Color32::WHITE));
        }
        // Label only what has no model of its own, plus the selection.
        let label = if selected || at.field != "placed_structures" {
            id
        } else {
            String::new()
        };
        marks.push(Mark::Point(position, tint, label));
    }

    if let Some(anchor) = state.brush.anchor {
        marks.push(Mark::Point(lift(anchor), Color32::GREEN, "anchor".into()));
    }
    if let Some([x, y, z]) = state.cursor {
        let y = y + 0.05;
        for (a, b) in [
            ([x - 0.8, y, z], [x + 0.8, y, z]),
            ([x, y, z - 0.8], [x, y, z + 0.8]),
            ([x, y, z], [x, y + 1.8, z]),
        ] {
            marks.push(Mark::Line(vec![a, b], Color32::from_rgb(255, 60, 60)));
        }
    }
    marks
}
