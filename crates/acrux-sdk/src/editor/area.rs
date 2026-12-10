// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The area editor's tools, as pure edits of an area value: terrain stamps, WFC
//! pinning, `.glb` placement, waypoints, patrol routes, and trigger volumes.

use super::EditorError;
use super::document::record_id;
use super::schema::world::STAMP;
use super::schema::{Shape, Variant, variant_name};
use serde_json::{Value, json};

/// World coordinates are stored with centimeter precision.
fn round(v: f32) -> f64 {
    (f64::from(v) * 100.0).round() / 100.0
}

fn point3([x, y, z]: [f32; 3]) -> Value {
    json!([round(x), round(y), round(z)])
}

fn list<'a>(parent: &'a mut Value, field: &str) -> Result<&'a mut Vec<Value>, EditorError> {
    parent
        .get_mut(field)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| EditorError::Missing(format!("list '{field}'")))
}

fn generator<'a>(area: &'a mut Value, name: &str) -> Result<&'a mut Value, EditorError> {
    area.get_mut("generator")
        .and_then(|g| g.get_mut(name))
        .ok_or_else(|| EditorError::Missing(format!("{name} generator")))
}

/// Whether the area uses the outdoor heightmap generator.
#[must_use]
pub fn is_outdoor_generator(area: &Value) -> bool {
    area.get("generator").and_then(variant_name) == Some("Outdoor")
}

/// `prefix_1`, `prefix_2`, ... not yet used by any entry of `field`.
#[must_use]
pub fn unused_id(area: &Value, field: &str, prefix: &str) -> String {
    let taken: Vec<&str> = area
        .get(field)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(record_id)
        .collect();
    (1..)
        .map(|n| format!("{prefix}_{n}"))
        .find(|id| !taken.contains(&id.as_str()))
        .unwrap_or_else(|| prefix.to_string())
}

/// Paints a circular flattened pad.
///
/// # Errors
///
/// Returns [`EditorError`] for a non-outdoor area.
pub fn add_flatten_circle(
    area: &mut Value,
    [x, elevation, z]: [f32; 3],
    radius: f32,
    falloff: f32,
) -> Result<(), EditorError> {
    let outdoor = generator(area, "Outdoor")?;
    list(outdoor, "stamps")?.push(json!({"FlattenCircle": {
        "center": [round(x), round(z)],
        "radius": round(radius),
        "falloff": round(falloff),
        "target_elevation": round(elevation),
    }}));
    Ok(())
}

/// Adds a point to road spline `stamp`, or starts a new road when `stamp` is
/// `None` or not a road. Returns the road's stamp index.
///
/// # Errors
///
/// Returns [`EditorError`] for a non-outdoor area.
pub fn add_road_point(
    area: &mut Value,
    stamp: Option<usize>,
    point: [f32; 3],
    width: f32,
) -> Result<usize, EditorError> {
    let outdoor = generator(area, "Outdoor")?;
    let stamps = list(outdoor, "stamps")?;
    if let Some(index) = stamp
        && let Some(points) = stamps
            .get_mut(index)
            .and_then(|s| s.get_mut("RoadSpline"))
            .and_then(|r| r.get_mut("control_points"))
            .and_then(Value::as_array_mut)
    {
        points.push(point3(point));
        return Ok(index);
    }
    let mut road = match &STAMP {
        Shape::Enum(variants) => variants
            .iter()
            .find(|v| v.name == "RoadSpline")
            .map(Variant::default_value),
        _ => None,
    }
    .ok_or_else(|| EditorError::Missing("road stamp shape".to_string()))?;
    road["RoadSpline"]["width"] = json!(round(width));
    road["RoadSpline"]["control_points"] = Value::Array(vec![point3(point)]);
    stamps.push(road);
    Ok(stamps.len() - 1)
}

/// Pins `piece_id` at a WFC grid cell in room `room`, replacing any pin there.
///
/// # Errors
///
/// Returns [`EditorError`] for a non-dungeon area or a cell outside the grid.
pub fn pin_cell(
    area: &mut Value,
    room: &str,
    cell: [u32; 3],
    piece_id: &str,
    rotation_steps: u8,
) -> Result<(), EditorError> {
    let dungeon = generator(area, "DungeonWfc")?;
    let inside = dungeon
        .get("grid_bounds")
        .and_then(Value::as_array)
        .is_some_and(|bounds| {
            bounds.len() == 3
                && bounds
                    .iter()
                    .zip(cell)
                    .all(|(b, c)| b.as_u64().is_some_and(|b| u64::from(c) < b))
        });
    if !inside {
        return Err(EditorError::Missing(format!("grid cell {cell:?}")));
    }
    unpin(dungeon, cell)?;
    let rooms = list(dungeon, "pinned_rooms")?;
    let pin = json!({"grid_pos": cell, "piece_id": piece_id, "rotation_steps": rotation_steps % 4});
    match rooms.iter_mut().find(|r| r["name"] == room) {
        Some(existing) => list(existing, "cells")?.push(pin),
        None => rooms.push(json!({"name": room, "cells": [pin]})),
    }
    Ok(())
}

fn unpin(dungeon: &mut Value, cell: [u32; 3]) -> Result<(), EditorError> {
    let rooms = list(dungeon, "pinned_rooms")?;
    for room in rooms.iter_mut() {
        list(room, "cells")?.retain(|c| c["grid_pos"] != json!(cell));
    }
    rooms.retain(|r| r["cells"].as_array().is_some_and(|c| !c.is_empty()));
    Ok(())
}

/// Removes the pin at a WFC grid cell, if any.
///
/// # Errors
///
/// Returns [`EditorError`] for a non-dungeon area.
pub fn unpin_cell(area: &mut Value, cell: [u32; 3]) -> Result<(), EditorError> {
    unpin(generator(area, "DungeonWfc")?, cell)
}

/// Places a `.glb` model as a static structure and returns its id.
///
/// # Errors
///
/// Returns [`EditorError`] if the area has no structure list.
pub fn place_structure(
    area: &mut Value,
    model_id: &str,
    position: [f32; 3],
) -> Result<String, EditorError> {
    let id = unused_id(area, "placed_structures", model_id);
    let snap = is_outdoor_generator(area);
    list(area, "placed_structures")?.push(json!({
        "id": id, "model_id": model_id, "position": point3(position),
        "yaw_deg": 0.0, "scale": [1.0, 1.0, 1.0], "snap_to_terrain": snap,
    }));
    Ok(id)
}

/// Drops a waypoint and returns its id.
///
/// # Errors
///
/// Returns [`EditorError`] if the area has no waypoint list.
pub fn add_waypoint(area: &mut Value, position: [f32; 3]) -> Result<String, EditorError> {
    let id = unused_id(area, "waypoints", "waypoint");
    list(area, "waypoints")?.push(json!({
        "id": id, "position": point3(position), "yaw_deg": 0.0, "tags": [],
    }));
    Ok(id)
}

/// Draws one leg of an actor's patrol: drops a waypoint at `position` and
/// appends it to the actor's route, switching the actor to `Patrol`.
///
/// # Errors
///
/// Returns [`EditorError`] if the actor does not exist.
pub fn add_patrol_point(
    area: &mut Value,
    actor_id: &str,
    position: [f32; 3],
) -> Result<String, EditorError> {
    if !list(area, "actors")?
        .iter()
        .any(|a| record_id(a) == Some(actor_id))
    {
        return Err(EditorError::Missing(format!("actor '{actor_id}'")));
    }
    let waypoint = add_waypoint(area, position)?;
    let actor = list(area, "actors")?
        .iter_mut()
        .find(|a| record_id(a) == Some(actor_id))
        .ok_or_else(|| EditorError::Missing(format!("actor '{actor_id}'")))?;
    let behavior = &mut actor["ai_profile"]["behavior"];
    if variant_name(behavior) != Some("Patrol") {
        *behavior = json!({"Patrol": {
            "waypoint_ids": [], "route_mode": "Loop", "pause_seconds": 2.0,
        }});
    }
    list(&mut behavior["Patrol"], "waypoint_ids")?.push(Value::from(waypoint.clone()));
    Ok(waypoint)
}

/// Draws a trigger volume spanning `from` to `to`: a sphere of that radius, or
/// a box with those footprint corners and `height` meters tall. Returns its id.
///
/// # Errors
///
/// Returns [`EditorError`] if the area has no trigger list.
pub fn add_trigger(
    area: &mut Value,
    from: [f32; 3],
    to: [f32; 3],
    sphere: bool,
    height: f32,
) -> Result<String, EditorError> {
    const MIN_EXTENT: f32 = 0.5;
    let id = unused_id(area, "triggers", "trigger");
    let (position, shape) = if sphere {
        let radius = ((to[0] - from[0]).powi(2) + (to[2] - from[2]).powi(2))
            .sqrt()
            .max(MIN_EXTENT);
        (from, json!({"Sphere": {"radius": round(radius)}}))
    } else {
        let half = |a: f32, b: f32| ((b - a).abs() / 2.0).max(MIN_EXTENT);
        let center = [(from[0] + to[0]) / 2.0, from[1], (from[2] + to[2]) / 2.0];
        (
            center,
            json!({"Box": {"half_extents": [
                round(half(from[0], to[0])),
                round(height / 2.0),
                round(half(from[2], to[2])),
            ]}}),
        )
    };
    list(area, "triggers")?.push(json!({
        "id": id, "position": point3(position), "shape": shape, "scripts": {},
    }));
    Ok(id)
}

/// Area fields whose entries have a position, and so can be selected and moved.
pub const PLACEABLE_FIELDS: [&str; 6] = [
    "placed_structures",
    "actors",
    "interactables",
    "waypoints",
    "triggers",
    "lights",
];

/// A positioned entry of an area: its list field and index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// One of [`PLACEABLE_FIELDS`].
    pub field: &'static str,
    /// Index within that list.
    pub index: usize,
}

/// Every positioned entry with its id and position.
#[must_use]
pub fn placements(area: &Value) -> Vec<(Placement, String, [f32; 3])> {
    let mut found = Vec::new();
    for field in PLACEABLE_FIELDS {
        let entries = area.get(field).and_then(Value::as_array);
        for (index, entry) in entries.into_iter().flatten().enumerate() {
            let position: Option<[f32; 3]> = entry
                .get("position")
                .and_then(|p| serde_json::from_value(p.clone()).ok());
            if let Some(position) = position {
                let id = record_id(entry).unwrap_or_default().to_string();
                found.push((Placement { field, index }, id, position));
            }
        }
    }
    found
}

/// Moves a positioned entry.
///
/// # Errors
///
/// Returns [`EditorError`] if the entry does not exist.
pub fn move_placement(
    area: &mut Value,
    at: &Placement,
    position: [f32; 3],
) -> Result<(), EditorError> {
    let entry = list(area, at.field)?
        .get_mut(at.index)
        .ok_or_else(|| EditorError::Missing(format!("{} {}", at.field, at.index)))?;
    entry["position"] = point3(position);
    Ok(())
}

/// Deletes a positioned entry.
///
/// # Errors
///
/// Returns [`EditorError`] if the entry does not exist.
pub fn remove_placement(area: &mut Value, at: &Placement) -> Result<(), EditorError> {
    let entries = list(area, at.field)?;
    if at.index >= entries.len() {
        return Err(EditorError::Missing(format!("{} {}", at.field, at.index)));
    }
    entries.remove(at.index);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::document::render_area;
    use crate::editor::schema::world::AREA_RECORD;

    type Op = fn(&mut Value) -> Result<(), EditorError>;

    #[test]
    fn test_area_tools_on_new_areas_produce_valid_ron_or_refuse() -> Result<(), String> {
        let outdoor = AREA_RECORD.default_value();
        let mut dungeon = outdoor.clone();
        dungeon["generator"] = json!({"DungeonWfc": {
            "seed": 1, "tile_size_m": 4.0, "grid_bounds": [4, 1, 4],
            "kit_registry": [], "pinned_rooms": [],
        }});
        let cases: [(&str, &Value, Op, bool); 8] = [
            (
                "flatten",
                &outdoor,
                |a| add_flatten_circle(a, [1.0, 2.0, 3.0], 5.0, 2.0),
                true,
            ),
            (
                "flatten dungeon",
                &dungeon,
                |a| add_flatten_circle(a, [0.0; 3], 5.0, 2.0),
                false,
            ),
            (
                "road",
                &outdoor,
                |a| {
                    let road = add_road_point(a, None, [0.0; 3], 3.0)?;
                    let same = add_road_point(a, Some(road), [4.0, 0.0, 4.0], 3.0)?;
                    assert_eq!(road, same);
                    Ok(())
                },
                true,
            ),
            (
                "pin, repin, unpin",
                &dungeon,
                |a| {
                    pin_cell(a, "hall", [1, 0, 1], "floor", 0)?;
                    pin_cell(a, "hall", [1, 0, 1], "wall", 5)?;
                    let cells = &a["generator"]["DungeonWfc"]["pinned_rooms"][0]["cells"];
                    assert_eq!(cells.as_array().map(Vec::len), Some(1));
                    assert_eq!(cells[0]["rotation_steps"], 1);
                    unpin_cell(a, [1, 0, 1])
                },
                true,
            ),
            (
                "pin outside",
                &dungeon,
                |a| pin_cell(a, "r", [9, 0, 0], "floor", 0),
                false,
            ),
            (
                "place, move, remove",
                &outdoor,
                |a| {
                    place_structure(a, "oak_tree", [1.0, 0.0, 1.0])?;
                    let id = place_structure(a, "oak_tree", [2.0, 0.0, 2.0])?;
                    assert_eq!(id, "oak_tree_2");
                    let at = Placement {
                        field: "placed_structures",
                        index: 0,
                    };
                    move_placement(a, &at, [7.0, 0.0, 7.0])?;
                    assert_eq!(placements(a)[0].2, [7.0, 0.0, 7.0]);
                    remove_placement(a, &at)
                },
                true,
            ),
            (
                "triggers and waypoint",
                &outdoor,
                |a| {
                    add_waypoint(a, [1.0; 3])?;
                    add_trigger(a, [0.0; 3], [3.0, 0.0, 4.0], true, 3.0)?;
                    assert_eq!(a["triggers"][0]["shape"]["Sphere"]["radius"], 5.0);
                    add_trigger(a, [0.0; 3], [4.0, 0.0, 2.0], false, 3.0).map(|_| ())
                },
                true,
            ),
            (
                "patrol unknown actor",
                &outdoor,
                |a| add_patrol_point(a, "nobody", [0.0; 3]).map(|_| ()),
                false,
            ),
        ];
        for (name, base, op, ok) in cases {
            let mut area = base.clone();
            assert_eq!(op(&mut area).is_ok(), ok, "{name}");
            render_area(&area).map_err(|e| format!("{name}: {e}"))?;
        }
        Ok(())
    }
}
