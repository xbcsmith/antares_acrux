// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Deterministic 3D Wave Function Collapse (WFC) dungeon and interior layout
//! generation backed by `bevy_procedural_tilemaps`.

use acrux_domain::areas::DungeonWfcConfig;
use acrux_domain::types::ContentId;
use bevy_procedural_tilemaps::proc_gen::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Maps piece ID slugs to `(model_index, allow_rotations)`.
type PieceLookup<'a> = BTreeMap<&'a str, (usize, bool)>;

/// Single pre-constrained cell `(grid_position, (model_index, rotation))`.
type PinnedNode = (CartesianPosition, (usize, ModelRotation));

/// Errors produced while validating or solving a [`DungeonWfcConfig`].
#[derive(Error, Debug, Clone, PartialEq)]
pub enum WfcError {
    /// No architectural kit pieces were provided in `kit_registry`.
    #[error("WFC kit_registry cannot be empty")]
    EmptyKitRegistry,
    /// One or more grid dimensions in `grid_bounds` was zero.
    #[error("invalid WFC grid_bounds {0:?}: all dimensions must be > 0")]
    InvalidGridBounds([u32; 3]),
    /// Horizontal tile spacing must be finite and strictly positive.
    #[error("invalid WFC tile_size_m {0}: must be finite and > 0.0")]
    InvalidTileSize(f32),
    /// Vertical floor-to-floor height must be finite and strictly positive.
    #[error("invalid WFC level_height_m {0}: must be finite and > 0.0")]
    InvalidLevelHeight(f32),
    /// A kit piece had a non-positive or non-finite selection weight.
    #[error("invalid weight {weight} for WFC piece '{piece_id}': must be finite and > 0.0")]
    InvalidPieceWeight {
        /// Offending kit piece identifier.
        piece_id: String,
        /// Invalid weight value.
        weight: f32,
    },
    /// Two kit pieces shared the same [`ContentId`].
    #[error("duplicate WFC kit piece id '{0}'")]
    DuplicatePieceId(String),
    /// A pinned room referenced a piece ID absent from `kit_registry`.
    #[error("pinned room '{room}' references unknown piece '{piece_id}'")]
    UnknownPinnedPiece {
        /// Authored pinned room name.
        room: String,
        /// Unknown piece identifier.
        piece_id: String,
    },
    /// A pinned cell coordinate lay outside `grid_bounds`.
    #[error("pinned room '{room}' cell {grid_pos:?} is outside grid_bounds {grid_bounds:?}")]
    PinnedCellOutOfBounds {
        /// Authored pinned room name.
        room: String,
        /// Out-of-bounds cell coordinate.
        grid_pos: [u32; 3],
        /// Configured grid dimensions.
        grid_bounds: [u32; 3],
    },
    /// A pinned cell requested a non-zero rotation for a non-rotatable kit piece.
    #[error(
        "pinned room '{room}' requests rotation step {rotation_steps} on non-rotatable piece '{piece_id}'"
    )]
    InvalidPinnedRotation {
        /// Authored pinned room name.
        room: String,
        /// Kit piece identifier.
        piece_id: String,
        /// Requested rotation quarter-turn step (`0..4`).
        rotation_steps: u8,
    },
    /// Failed to compile socket adjacency rules.
    #[error("WFC rules build failed: {0}")]
    RulesBuild(String),
    /// Failed to initialize the WFC generator (e.g., conflicting pinned rooms).
    #[error("WFC generator build failed: {0}")]
    GeneratorBuild(String),
    /// Solver reached a contradiction after exhausting `max_retries`.
    #[error("WFC solver contradiction: {0}")]
    Contradiction(String),
    /// Solver emitted a model index that did not map back to `kit_registry`.
    #[error("WFC internal error: unknown model index {0}")]
    InternalModelLookup(usize),
}

/// Single architectural `.glb` kit piece placed by the WFC solver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WfcPlacedPiece {
    /// Kit piece identifier from [`DungeonWfcConfig::kit_registry`].
    pub piece_id: ContentId,
    /// Model identifier from `models.ron` to instantiate.
    pub model_id: ContentId,
    /// Discrete 3D grid cell coordinates `[x, y, z]`.
    pub grid_pos: [u32; 3],
    /// World-space placement position `[x * tile_size_m, y * level_height_m, z * tile_size_m]`.
    pub world_pos: [f32; 3],
    /// Counter-clockwise Y-axis quarter-turn rotation step (`0..4`).
    pub rotation_steps: u8,
    /// Counter-clockwise Y-axis rotation in radians.
    pub rotation_y_rad: f32,
}

/// Complete deterministic 3D WFC dungeon layout ready for mesh/collider spawning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WfcDungeonLayout {
    /// Deterministic 64-bit seed used to generate this layout.
    pub seed: u64,
    /// 3D grid dimensions `[size_x, size_y, size_z]`.
    pub grid_bounds: [u32; 3],
    /// Horizontal tile spacing in meters.
    pub tile_size_m: f32,
    /// Vertical floor-to-floor spacing in meters.
    pub level_height_m: f32,
    /// Placed kit pieces covering every cell of the 3D grid.
    pub pieces: Vec<WfcPlacedPiece>,
}

/// Generates a deterministic 3D dungeon layout from a [`DungeonWfcConfig`] using
/// `bevy_procedural_tilemaps` Wave Function Collapse.
///
/// Every distinct socket name is automatically connected to itself across all
/// Y-axis rotations, and every pair in [`DungeonWfcConfig::socket_connections`]
/// is connected bidirectionally. Any [`acrux_domain::areas::PinnedRoom`] cells
/// are constrained before propagation begins.
///
/// # Errors
///
/// Returns [`WfcError`] if the configuration is invalid, pinned rooms conflict,
/// or the solver hits a contradiction after exhausting `max_retries`.
///
/// # Examples
///
/// ```
/// use acrux_domain::areas::{DungeonKitPiece, DungeonPieceSockets, DungeonWfcConfig};
/// use acrux_domain::types::ContentId;
/// use acrux_terrain::wfc_dungeon::generate_wfc_dungeon;
///
/// let Ok(piece_id) = ContentId::new("hall_floor") else { panic!("valid id"); };
/// let Ok(model_id) = ContentId::new("crypt_floor") else { panic!("valid id"); };
/// let cfg = DungeonWfcConfig {
///     seed: 42,
///     tile_size_m: 4.0,
///     level_height_m: 4.0,
///     grid_bounds: [3, 1, 3],
///     max_retries: 32,
///     kit_registry: vec![DungeonKitPiece {
///         id: piece_id,
///         model_id,
///         sockets: DungeonPieceSockets {
///             x_pos: "open".to_string(),
///             x_neg: "open".to_string(),
///             z_pos: "open".to_string(),
///             z_neg: "open".to_string(),
///             y_pos: "air".to_string(),
///             y_neg: "solid".to_string(),
///         },
///         weight: 1.0,
///         allow_rotations: true,
///     }],
///     socket_connections: Vec::new(),
///     pinned_rooms: Vec::new(),
/// };
/// let Ok(layout) = generate_wfc_dungeon(&cfg) else { panic!("solvable dungeon"); };
/// assert_eq!(layout.pieces.len(), 9);
/// ```
pub fn generate_wfc_dungeon(config: &DungeonWfcConfig) -> Result<WfcDungeonLayout, WfcError> {
    validate_config(config)?;

    let (sockets, socket_map) = build_sockets(config);
    let (models, piece_lookup) = build_models(config, &socket_map)?;
    let rules = RulesBuilder::new_cartesian_3d(models, sockets)
        .build()
        .map_err(|e| WfcError::RulesBuild(e.to_string()))?;

    let [sx, sy, sz] = config.grid_bounds;
    let grid = CartesianGrid::new_cartesian_3d(sx, sy, sz, false, false, false);
    let initial_nodes = collect_pinned_nodes(config, &piece_lookup)?;

    let mut builder = GeneratorBuilder::new()
        .with_rules(rules)
        .with_grid(grid)
        .with_rng(RngMode::Seeded(config.seed))
        .with_max_retry_count(config.max_retries);

    if !initial_nodes.is_empty() {
        builder = builder
            .with_initial_nodes(initial_nodes)
            .map_err(|e| WfcError::GeneratorBuild(e.to_string()))?;
    }

    let mut generator = builder
        .build()
        .map_err(|e| WfcError::GeneratorBuild(e.to_string()))?;

    let (_gen_info, grid_data) = generator
        .generate_grid()
        .map_err(|e| WfcError::Contradiction(e.to_string()))?;

    let total_cells = (sx as usize)
        .saturating_mul(sy as usize)
        .saturating_mul(sz as usize);
    let mut pieces = Vec::with_capacity(total_cells);

    for idx in grid_data.indexes() {
        let pos = grid_data.grid().pos_from_index(idx);
        let instance = grid_data.get(idx);
        let piece = config
            .kit_registry
            .get(instance.model_index)
            .ok_or(WfcError::InternalModelLookup(instance.model_index))?;

        pieces.push(WfcPlacedPiece {
            piece_id: piece.id.clone(),
            model_id: piece.model_id.clone(),
            grid_pos: [pos.x, pos.y, pos.z],
            world_pos: [
                pos.x as f32 * config.tile_size_m,
                pos.y as f32 * config.level_height_m,
                pos.z as f32 * config.tile_size_m,
            ],
            rotation_steps: instance.rotation.index(),
            rotation_y_rad: instance.rotation.rad(),
        });
    }

    Ok(WfcDungeonLayout {
        seed: config.seed,
        grid_bounds: config.grid_bounds,
        tile_size_m: config.tile_size_m,
        level_height_m: config.level_height_m,
        pieces,
    })
}

/// Builds the deterministic [`SocketCollection`] and name-to-socket lookup map.
fn build_sockets(config: &DungeonWfcConfig) -> (SocketCollection, BTreeMap<String, Socket>) {
    let mut names = BTreeSet::new();
    for piece in &config.kit_registry {
        let s = &piece.sockets;
        for name in [&s.x_pos, &s.x_neg, &s.z_pos, &s.z_neg, &s.y_pos, &s.y_neg] {
            names.insert(name.clone());
        }
    }
    for (a, b) in &config.socket_connections {
        names.insert(a.clone());
        names.insert(b.clone());
    }

    let mut sockets = SocketCollection::new();
    let mut map = BTreeMap::new();
    for name in names {
        let sock = sockets.create();
        sockets.add_rotated_connection(sock, vec![sock]);
        map.insert(name, sock);
    }
    for (a, b) in &config.socket_connections {
        if let (Some(&sa), Some(&sb)) = (map.get(a), map.get(b)) {
            sockets.add_rotated_connection(sa, vec![sb]);
        }
    }
    (sockets, map)
}

/// Registers every [`acrux_domain::areas::DungeonKitPiece`] into a 3D [`ModelCollection`].
fn build_models<'a>(
    config: &'a DungeonWfcConfig,
    socket_map: &BTreeMap<String, Socket>,
) -> Result<(ModelCollection<Cartesian3D>, PieceLookup<'a>), WfcError> {
    let mut models = ModelCollection::<Cartesian3D>::new();
    let mut lookup = BTreeMap::new();

    for piece in &config.kit_registry {
        if lookup.contains_key(piece.id.as_str()) {
            return Err(WfcError::DuplicatePieceId(piece.id.to_string()));
        }
        let s = &piece.sockets;
        let model = models.create(SocketsCartesian3D::Simple {
            x_pos: lookup_socket(socket_map, &s.x_pos)?,
            x_neg: lookup_socket(socket_map, &s.x_neg)?,
            z_pos: lookup_socket(socket_map, &s.z_pos)?,
            z_neg: lookup_socket(socket_map, &s.z_neg)?,
            y_pos: lookup_socket(socket_map, &s.y_pos)?,
            y_neg: lookup_socket(socket_map, &s.y_neg)?,
        });
        model.with_weight(piece.weight);
        if piece.allow_rotations {
            model.with_all_rotations();
        } else {
            model.with_rotation(ModelRotation::Rot0);
        }
        lookup.insert(piece.id.as_str(), (model.index(), piece.allow_rotations));
    }

    Ok((models, lookup))
}

/// Validates and converts all pinned room cells into WFC initial node constraints.
fn collect_pinned_nodes(
    config: &DungeonWfcConfig,
    piece_lookup: &PieceLookup<'_>,
) -> Result<Vec<PinnedNode>, WfcError> {
    let [sx, sy, sz] = config.grid_bounds;
    let mut initial_nodes = Vec::new();
    for room in &config.pinned_rooms {
        for cell in &room.cells {
            if cell.grid_pos[0] >= sx || cell.grid_pos[1] >= sy || cell.grid_pos[2] >= sz {
                return Err(WfcError::PinnedCellOutOfBounds {
                    room: room.name.clone(),
                    grid_pos: cell.grid_pos,
                    grid_bounds: config.grid_bounds,
                });
            }
            let Some(&(model_index, allow_rotations)) = piece_lookup.get(cell.piece_id.as_str())
            else {
                return Err(WfcError::UnknownPinnedPiece {
                    room: room.name.clone(),
                    piece_id: cell.piece_id.to_string(),
                });
            };
            let rotation = rotation_from_steps(cell.rotation_steps);
            if !allow_rotations && rotation != ModelRotation::Rot0 {
                return Err(WfcError::InvalidPinnedRotation {
                    room: room.name.clone(),
                    piece_id: cell.piece_id.to_string(),
                    rotation_steps: cell.rotation_steps % 4,
                });
            }
            initial_nodes.push((
                CartesianPosition::new(cell.grid_pos[0], cell.grid_pos[1], cell.grid_pos[2]),
                (model_index, rotation),
            ));
        }
    }
    Ok(initial_nodes)
}

/// Validates basic bounds and kit invariants on a [`DungeonWfcConfig`].
fn validate_config(config: &DungeonWfcConfig) -> Result<(), WfcError> {
    if config.kit_registry.is_empty() {
        return Err(WfcError::EmptyKitRegistry);
    }
    if config.grid_bounds[0] == 0 || config.grid_bounds[1] == 0 || config.grid_bounds[2] == 0 {
        return Err(WfcError::InvalidGridBounds(config.grid_bounds));
    }
    if !config.tile_size_m.is_finite() || config.tile_size_m <= 0.0 {
        return Err(WfcError::InvalidTileSize(config.tile_size_m));
    }
    if !config.level_height_m.is_finite() || config.level_height_m <= 0.0 {
        return Err(WfcError::InvalidLevelHeight(config.level_height_m));
    }
    for piece in &config.kit_registry {
        if !piece.weight.is_finite() || piece.weight <= 0.0 {
            return Err(WfcError::InvalidPieceWeight {
                piece_id: piece.id.to_string(),
                weight: piece.weight,
            });
        }
    }
    Ok(())
}

/// Looks up a previously created socket in `socket_map`.
fn lookup_socket(socket_map: &BTreeMap<String, Socket>, name: &str) -> Result<Socket, WfcError> {
    socket_map
        .get(name)
        .copied()
        .ok_or_else(|| WfcError::RulesBuild(format!("missing socket '{name}'")))
}

/// Converts quarter-turn steps (`steps % 4`) to a [`ModelRotation`].
#[inline]
const fn rotation_from_steps(steps: u8) -> ModelRotation {
    match steps % 4 {
        0 => ModelRotation::Rot0,
        1 => ModelRotation::Rot90,
        2 => ModelRotation::Rot180,
        _ => ModelRotation::Rot270,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::areas::{DungeonKitPiece, DungeonPieceSockets, PinnedCell, PinnedRoom};

    fn cid(s: &str) -> ContentId {
        let Ok(id) = ContentId::new(s) else {
            panic!("valid test ContentId '{s}'");
        };
        id
    }

    fn piece(id: &str, sides: [&str; 6], weight: f32, rot: bool) -> DungeonKitPiece {
        DungeonKitPiece {
            id: cid(id),
            model_id: cid(id),
            sockets: DungeonPieceSockets {
                x_pos: sides[0].to_string(),
                x_neg: sides[1].to_string(),
                z_pos: sides[2].to_string(),
                z_neg: sides[3].to_string(),
                y_pos: sides[4].to_string(),
                y_neg: sides[5].to_string(),
            },
            weight,
            allow_rotations: rot,
        }
    }

    #[test]
    fn test_wfc_dungeon_determinism_pinned_rooms_and_world_positions() {
        let cfg = DungeonWfcConfig {
            seed: 2026,
            tile_size_m: 4.0,
            level_height_m: 3.5,
            grid_bounds: [4, 2, 4],
            max_retries: 64,
            kit_registry: vec![
                piece(
                    "open_room",
                    ["open", "open", "open", "open", "air", "air"],
                    2.0,
                    true,
                ),
                piece(
                    "corridor_ns",
                    ["wall", "wall", "open", "open", "air", "air"],
                    3.0,
                    true,
                ),
                piece(
                    "corner",
                    ["open", "wall", "open", "wall", "air", "air"],
                    2.0,
                    true,
                ),
                piece(
                    "solid_stone",
                    ["wall", "wall", "wall", "wall", "air", "air"],
                    1.0,
                    false,
                ),
            ],
            socket_connections: Vec::new(),
            pinned_rooms: vec![PinnedRoom {
                name: "entrance_foyer".to_string(),
                cells: vec![
                    PinnedCell {
                        grid_pos: [0, 0, 0],
                        piece_id: cid("open_room"),
                        rotation_steps: 0,
                    },
                    PinnedCell {
                        grid_pos: [1, 0, 0],
                        piece_id: cid("corridor_ns"),
                        rotation_steps: 1,
                    },
                ],
            }],
        };
        let Ok(layout_a) = generate_wfc_dungeon(&cfg) else {
            panic!("first WFC run should succeed");
        };
        let Ok(layout_b) = generate_wfc_dungeon(&cfg) else {
            panic!("second WFC run should succeed");
        };

        assert_eq!(layout_a, layout_b);
        assert_eq!(layout_a.pieces.len(), 32);

        if let Some(p) = layout_a.pieces.iter().find(|p| p.grid_pos == [0, 0, 0]) {
            assert_eq!(p.piece_id.as_str(), "open_room");
            assert_eq!(p.rotation_steps, 0);
            assert_eq!(p.world_pos, [0.0, 0.0, 0.0]);
        } else {
            panic!("missing [0, 0, 0]");
        }
        if let Some(p) = layout_a.pieces.iter().find(|p| p.grid_pos == [1, 0, 0]) {
            assert_eq!(p.piece_id.as_str(), "corridor_ns");
            assert_eq!(p.rotation_steps, 1);
            assert!((p.rotation_y_rad - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
            assert_eq!(p.world_pos, [4.0, 0.0, 0.0]);
        } else {
            panic!("missing [1, 0, 0]");
        }
        if let Some(p) = layout_a.pieces.iter().find(|p| p.grid_pos == [2, 1, 3]) {
            assert_eq!(p.world_pos, [8.0, 3.5, 12.0]);
        } else {
            panic!("missing [2, 1, 3]");
        }
    }
}
