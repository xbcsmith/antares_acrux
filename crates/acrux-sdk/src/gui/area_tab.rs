// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The 3D Area, Terrain, and WFC editor: live preview, brush and placement
//! tools, drawing overlays, and the walkability preview.

use super::area_marks::{lifted, marks};
use super::area_panels;
use super::viewport;
use crate::editor::EditorProject;
use crate::editor::area::{self, Placement};
use crate::editor::document::{DocKey, Table};
use crate::editor::preview::{self, AreaPreview, MeshLibrary, Surface};
use crate::editor::view3d::{OrbitCamera, pick_ground, pick_plane};
use egui::{PointerButton, Rect};
use serde_json::Value;

/// Width of the area list, tool, and asset column.
const LEFT_WIDTH: f32 = 230.0;
/// Width of the properties column.
const RIGHT_WIDTH: f32 = 340.0;
/// Clicks within this many pixels select a placement.
const SELECT_RADIUS_PX: f32 = 16.0;

/// What a click in the viewport does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Select and drag placed objects; set the playtest cursor.
    Select,
    /// Paint `FlattenCircle` stamps.
    Flatten,
    /// Lay `RoadSpline` control points.
    Road,
    /// Pin or unpin WFC cells.
    Pin,
    /// Place the chosen `.glb` asset.
    Place,
    /// Drop waypoints.
    Waypoint,
    /// Draw an actor's patrol route.
    Patrol,
    /// Draw trigger volumes with two clicks.
    Trigger,
}

impl Tool {
    /// Every tool with its button label.
    pub const ALL: [(Self, &'static str); 8] = [
        (Self::Select, "Select / move"),
        (Self::Flatten, "Flatten pad"),
        (Self::Road, "Road spline"),
        (Self::Pin, "Pin WFC cell"),
        (Self::Place, "Place asset"),
        (Self::Waypoint, "Waypoint"),
        (Self::Patrol, "Patrol route"),
        (Self::Trigger, "Trigger volume"),
    ];
}

/// Brush settings.
#[derive(Debug, Clone)]
pub struct Brush {
    pub(super) radius: f32,
    pub(super) falloff: f32,
    pub(super) road_width: f32,
    /// Road stamp being extended.
    pub(super) road: Option<usize>,
    pub(super) piece: String,
    pub(super) room: String,
    pub(super) rotation: u8,
    pub(super) level: u32,
    pub(super) unpin: bool,
    pub(super) actor: String,
    pub(super) sphere: bool,
    pub(super) height: f32,
    /// First corner or center of the trigger being drawn.
    pub(super) anchor: Option<[f32; 3]>,
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            radius: 5.0,
            falloff: 3.0,
            road_width: 3.0,
            road: None,
            piece: String::new(),
            room: "room".to_string(),
            rotation: 0,
            level: 0,
            unpin: false,
            actor: String::new(),
            sphere: true,
            height: 3.0,
            anchor: None,
        }
    }
}

/// The inputs a preview was built from.
#[derive(PartialEq)]
struct Source {
    area: Option<Value>,
    models: Option<Value>,
    stronghold: Option<Value>,
    center: [f32; 2],
    radius: u32,
}

/// Editor state kept between frames.
pub struct AreaState {
    pub(super) selected: Option<String>,
    pub(super) new_id: String,
    pub(super) tool: Tool,
    pub(super) brush: Brush,
    pub(super) asset: String,
    pub(super) selection: Option<Placement>,
    pub(super) cursor: Option<[f32; 3]>,
    pub(super) show_nav: bool,
    pub(super) camera: OrbitCamera,
    /// Preview terrain center `[x, z]`.
    pub(super) center: [f32; 2],
    library: MeshLibrary,
    source: Option<Source>,
    pub(super) preview: Option<Result<AreaPreview, String>>,
    pub(super) nav: Option<Result<Vec<Vec<[f32; 3]>>, String>>,
    dragging: bool,
}

impl Default for AreaState {
    fn default() -> Self {
        Self {
            selected: None,
            new_id: String::new(),
            tool: Tool::Select,
            brush: Brush::default(),
            asset: String::new(),
            selection: None,
            cursor: None,
            show_nav: false,
            camera: OrbitCamera::default(),
            center: [0.0, 0.0],
            library: MeshLibrary::default(),
            source: None,
            preview: None,
            nav: None,
            dragging: false,
        }
    }
}

impl AreaState {
    /// Switches the edited area and resets everything tied to the old one.
    pub fn open(&mut self, area_id: &str) {
        self.selected = Some(area_id.to_string());
        self.selection = None;
        self.cursor = None;
        self.brush.road = None;
        self.brush.anchor = None;
        self.center = [0.0, 0.0];
        self.source = None;
    }

    /// Rebuilds the preview when anything it shows has changed.
    fn refresh(&mut self, project: &EditorProject, radius: u32) {
        let Some(area_id) = self.selected.clone() else {
            return;
        };
        let source = Source {
            area: project.value(&DocKey::Area(area_id.clone())).cloned(),
            models: project.value(&DocKey::Table(Table::Models)).cloned(),
            stronghold: project.value(&DocKey::Table(Table::Stronghold)).cloned(),
            center: self.center,
            radius,
        };
        if self.source.as_ref() == Some(&source) {
            return;
        }
        // Frame the area the first time it is shown.
        let first = self.source.is_none();
        self.preview = Some(preview::build(
            project,
            &area_id,
            self.center,
            radius,
            &mut self.library,
        ));
        if first && let Some(Ok(built)) = &self.preview {
            self.camera.target = built.focus;
        }
        self.source = Some(source);
        self.nav = None;
    }
}

/// What the tab asks the application to do.
#[derive(Default)]
pub struct AreaOutcome {
    /// Status bar message.
    pub status: Option<String>,
    /// Playtest this area from this position.
    pub playtest: Option<(String, [f32; 3])>,
}

/// Applies `edit` to the open area as one document change.
pub(super) fn edit(
    project: &mut EditorProject,
    area_id: &str,
    coalesce: Option<&str>,
    edit: impl FnOnce(&mut Value) -> Result<(), crate::editor::EditorError>,
) -> Option<String> {
    let key = DocKey::Area(area_id.to_string());
    let mut value = project.value(&key)?.clone();
    match edit(&mut value) {
        Ok(()) => {
            project.set(key, value, coalesce);
            None
        }
        Err(err) => Some(err.to_string()),
    }
}

/// Draws the tab.
pub fn show(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut AreaState,
    radius: u32,
    coalesce: Option<&str>,
) -> AreaOutcome {
    let mut outcome = AreaOutcome::default();
    if state
        .selected
        .as_ref()
        .is_none_or(|id| project.value(&DocKey::Area(id.clone())).is_none())
    {
        match project.area_ids().first() {
            Some(first) => state.open(first),
            None => {
                state.selected = None;
                state.preview = None;
            }
        }
    }

    let available = ui.available_size();
    let height = available.y;
    let separators = 2.0 * (1.0 + 2.0 * ui.spacing().item_spacing.x);
    let center_width = (available.x - LEFT_WIDTH - RIGHT_WIDTH - separators).max(260.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(LEFT_WIDTH, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("area_left")
                    .auto_shrink([true, false])
                    .show(ui, |ui| {
                        area_panels::left(ui, project, state, &mut outcome);
                    });
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(center_width, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.vertical(|ui| {
                    state.refresh(project, radius);
                    center(ui, project, state, &mut outcome);
                });
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(RIGHT_WIDTH, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("area_right")
                    .auto_shrink([true, false])
                    .show(ui, |ui| {
                        area_panels::right(ui, project, state, coalesce, &mut outcome);
                    });
            },
        );
    });
    outcome
}

/// The ground point under a viewport position.
fn ground_at(
    camera: &OrbitCamera,
    surface: &Surface,
    level: u32,
    rect: Rect,
    pointer: egui::Pos2,
) -> Option<[f32; 3]> {
    let ray = camera.ray(
        [pointer.x - rect.min.x, pointer.y - rect.min.y],
        [rect.width(), rect.height()],
    );
    match surface {
        Surface::Terrain(sampler, _) => pick_ground(ray, |x, z| sampler.sample_height(x, z)),
        Surface::Dungeon { level_m, .. } => pick_plane(ray, level as f32 * level_m),
    }
}

/// The placement drawn nearest to `pointer`.
fn placement_at(
    camera: &OrbitCamera,
    surface: &Surface,
    area: &Value,
    rect: Rect,
    pointer: egui::Pos2,
) -> Option<Placement> {
    area::placements(area)
        .into_iter()
        .filter_map(|(at, _, position)| {
            let screen = viewport::to_screen(camera, rect, lifted(surface, position))?;
            let distance = screen.distance(pointer);
            (distance <= SELECT_RADIUS_PX).then_some((at, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(at, _)| at)
}

fn center(
    ui: &mut egui::Ui,
    project: &mut EditorProject,
    state: &mut AreaState,
    outcome: &mut AreaOutcome,
) {
    let Some(area_id) = state.selected.clone() else {
        ui.weak("This campaign has no areas. Add one on the left.");
        return;
    };
    ui.weak(
        "Left click: use tool. Right drag: orbit. Middle or Shift+right drag: pan. \
         Wheel: zoom. Drag an asset from the list to place it.",
    );
    let size = egui::vec2(ui.available_width(), ui.available_height().max(200.0));
    let (rect, response) = viewport::allocate(ui, &mut state.camera, size);
    let built = match &state.preview {
        Some(Ok(built)) => built,
        Some(Err(err)) => {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("Preview unavailable: {err}"),
                egui::FontId::proportional(14.0),
                ui.visuals().error_fg_color,
            );
            return;
        }
        None => return,
    };
    let Some(area_value) = project.value(&DocKey::Area(area_id.clone())).cloned() else {
        return;
    };

    if state.show_nav && state.nav.is_none() && !ui.input(|i| i.pointer.any_down()) {
        state.nav = Some(preview::nav_overlay(project, &area_id, &built.surface));
    }
    let marks = marks(&area_value, built, state);
    viewport::paint(
        ui,
        rect,
        &state.camera,
        &[(&built.mesh, 255), (&built.water, 130)],
        &marks,
    );
    for (index, note) in built.notes.iter().enumerate() {
        ui.painter().text(
            rect.left_top() + egui::vec2(8.0, 8.0 + 16.0 * index as f32),
            egui::Align2::LEFT_TOP,
            note,
            egui::FontId::proportional(13.0),
            ui.visuals().warn_fg_color,
        );
    }

    // Collect the interaction first: applying it needs the state mutably.
    let hit_at = |pointer| {
        ground_at(
            &state.camera,
            &built.surface,
            state.brush.level,
            rect,
            pointer,
        )
    };
    let dropped = response.dnd_release_payload::<String>().and_then(|asset| {
        let pointer = ui.input(|i| i.pointer.interact_pos())?;
        Some((asset, hit_at(pointer)?))
    });
    let pointer = response.interact_pointer_pos();
    let hit = pointer.and_then(hit_at);
    let picked =
        pointer.and_then(|p| placement_at(&state.camera, &built.surface, &area_value, rect, p));
    let shift = ui.input(|i| i.modifiers.shift);

    if let Some((asset, position)) = dropped {
        project.seal_history();
        outcome.status = edit(project, &area_id, None, |a| {
            area::place_structure(a, &asset, position).map(|_| ())
        });
        ui.ctx().request_repaint();
        return;
    }
    if response.drag_started_by(PointerButton::Primary) {
        // The press position, not where the pointer is once the drag is seen.
        let origin = ui.input(|i| i.pointer.press_origin());
        let pressed =
            origin.and_then(|p| placement_at(&state.camera, &built.surface, &area_value, rect, p));
        state.dragging = state.tool == Tool::Select && pressed.is_some();
        if state.dragging {
            state.selection = pressed;
            project.seal_history();
        }
    }
    if response.dragged_by(PointerButton::Primary) && !shift {
        if state.dragging {
            if let (Some(at), Some(position)) = (state.selection.clone(), hit) {
                outcome.status = edit(project, &area_id, Some("area_drag"), |a| {
                    area::move_placement(a, &at, position)
                });
                ui.ctx().request_repaint();
            }
        } else {
            let delta = response.drag_delta();
            state.camera.orbit(delta.x, delta.y);
        }
    }
    if response.drag_stopped_by(PointerButton::Primary) {
        state.dragging = false;
        project.seal_history();
    }
    if response.clicked_by(PointerButton::Primary)
        && let Some(position) = hit
    {
        state.cursor = Some(position);
        project.seal_history();
        outcome.status = click(project, state, &area_id, position, picked);
        ui.ctx().request_repaint();
    }
}

/// Runs the current tool at `position`.
fn click(
    project: &mut EditorProject,
    state: &mut AreaState,
    area_id: &str,
    position: [f32; 3],
    picked: Option<Placement>,
) -> Option<String> {
    let brush = state.brush.clone();
    match state.tool {
        Tool::Select => {
            state.selection = picked;
            None
        }
        Tool::Flatten => edit(project, area_id, None, |a| {
            area::add_flatten_circle(a, position, brush.radius, brush.falloff)
        }),
        Tool::Road => {
            let mut road = brush.road;
            let status = edit(project, area_id, None, |a| {
                road = Some(area::add_road_point(
                    a,
                    brush.road,
                    position,
                    brush.road_width,
                )?);
                Ok(())
            });
            state.brush.road = road;
            status
        }
        Tool::Pin => {
            let Some(Ok(AreaPreview {
                surface: Surface::Dungeon { tile_m, .. },
                ..
            })) = &state.preview
            else {
                return Some("Pinning needs a dungeon area".to_string());
            };
            let index = |v: f32| (v / tile_m).round().max(0.0) as u32;
            let cell = [index(position[0]), brush.level, index(position[2])];
            if brush.unpin {
                edit(project, area_id, None, |a| area::unpin_cell(a, cell))
            } else if brush.piece.is_empty() {
                Some("Choose a kit piece to pin".to_string())
            } else {
                edit(project, area_id, None, |a| {
                    area::pin_cell(a, &brush.room, cell, &brush.piece, brush.rotation)
                })
            }
        }
        Tool::Place => {
            if state.asset.is_empty() {
                return Some("Choose an asset to place".to_string());
            }
            let asset = state.asset.clone();
            edit(project, area_id, None, |a| {
                area::place_structure(a, &asset, position).map(|_| ())
            })
        }
        Tool::Waypoint => edit(project, area_id, None, |a| {
            area::add_waypoint(a, position).map(|_| ())
        }),
        Tool::Patrol => edit(project, area_id, None, |a| {
            area::add_patrol_point(a, &brush.actor, position).map(|_| ())
        }),
        Tool::Trigger => match brush.anchor {
            None => {
                state.brush.anchor = Some(position);
                Some("Click again to set the trigger's extent".to_string())
            }
            Some(anchor) => {
                state.brush.anchor = None;
                edit(project, area_id, None, |a| {
                    area::add_trigger(a, anchor, position, brush.sphere, brush.height).map(|_| ())
                })
            }
        },
    }
}
