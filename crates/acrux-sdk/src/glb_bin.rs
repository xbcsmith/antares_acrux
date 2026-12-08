// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Low-level GLTF 2.0 binary chunk packing and box mesh geometry helpers.

use serde_json::{Value, json};

const GLB_MAGIC: u32 = 0x4654_6C67; // "glTF"
const GLB_VERSION: u32 = 2;
const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

pub(crate) const TARGET_ARRAY_BUFFER: u32 = 34962;
pub(crate) const TARGET_ELEMENT_ARRAY_BUFFER: u32 = 34963;

const COMP_UNSIGNED_SHORT: u32 = 5123;
const COMP_FLOAT: u32 = 5126;

#[derive(Default)]
pub(crate) struct BinBuilder {
    pub(crate) bytes: Vec<u8>,
    pub(crate) buffer_views: Vec<Value>,
    pub(crate) accessors: Vec<Value>,
}

impl BinBuilder {
    fn align4(&mut self) {
        while !self.bytes.len().is_multiple_of(4) {
            self.bytes.push(0);
        }
    }

    fn push_view(&mut self, data: &[u8], target: Option<u32>) -> usize {
        self.align4();
        let offset = self.bytes.len();
        self.bytes.extend_from_slice(data);
        let mut view = json!({
            "buffer": 0,
            "byteOffset": offset,
            "byteLength": data.len(),
        });
        if let Some(t) = target {
            view["target"] = json!(t);
        }
        let idx = self.buffer_views.len();
        self.buffer_views.push(view);
        idx
    }

    pub(crate) fn push_scalar_u16(&mut self, values: &[u16], target: Option<u32>) -> usize {
        let mut raw = Vec::with_capacity(values.len() * 2);
        for &v in values {
            raw.extend_from_slice(&v.to_le_bytes());
        }
        let bv = self.push_view(&raw, target);
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMP_UNSIGNED_SHORT,
            "count": values.len(),
            "type": "SCALAR",
        }));
        idx
    }

    pub(crate) fn push_scalar_f32(&mut self, values: &[f32], with_bounds: bool) -> usize {
        let mut raw = Vec::with_capacity(values.len() * 4);
        let mut min_v = f32::INFINITY;
        let mut max_v = f32::NEG_INFINITY;
        for &v in values {
            min_v = min_v.min(v);
            max_v = max_v.max(v);
            raw.extend_from_slice(&v.to_le_bytes());
        }
        let bv = self.push_view(&raw, None);
        let mut acc = json!({
            "bufferView": bv,
            "componentType": COMP_FLOAT,
            "count": values.len(),
            "type": "SCALAR",
        });
        if with_bounds && !values.is_empty() {
            acc["min"] = json!([min_v]);
            acc["max"] = json!([max_v]);
        }
        let idx = self.accessors.len();
        self.accessors.push(acc);
        idx
    }

    pub(crate) fn push_vec2(&mut self, values: &[[f32; 2]], target: Option<u32>) -> usize {
        let mut raw = Vec::with_capacity(values.len() * 8);
        for v in values {
            raw.extend_from_slice(&v[0].to_le_bytes());
            raw.extend_from_slice(&v[1].to_le_bytes());
        }
        let bv = self.push_view(&raw, target);
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMP_FLOAT,
            "count": values.len(),
            "type": "VEC2",
        }));
        idx
    }

    pub(crate) fn push_vec3(
        &mut self,
        values: &[[f32; 3]],
        target: Option<u32>,
        with_bounds: bool,
    ) -> usize {
        let mut raw = Vec::with_capacity(values.len() * 12);
        let mut min_v = [f32::INFINITY; 3];
        let mut max_v = [f32::NEG_INFINITY; 3];
        for v in values {
            for axis in 0..3 {
                min_v[axis] = min_v[axis].min(v[axis]);
                max_v[axis] = max_v[axis].max(v[axis]);
                raw.extend_from_slice(&v[axis].to_le_bytes());
            }
        }
        let bv = self.push_view(&raw, target);
        let mut acc = json!({
            "bufferView": bv,
            "componentType": COMP_FLOAT,
            "count": values.len(),
            "type": "VEC3",
        });
        if with_bounds && !values.is_empty() {
            acc["min"] = json!(min_v);
            acc["max"] = json!(max_v);
        }
        let idx = self.accessors.len();
        self.accessors.push(acc);
        idx
    }

    pub(crate) fn push_vec4_f32(&mut self, values: &[[f32; 4]], target: Option<u32>) -> usize {
        let mut raw = Vec::with_capacity(values.len() * 16);
        for v in values {
            for &c in v {
                raw.extend_from_slice(&c.to_le_bytes());
            }
        }
        let bv = self.push_view(&raw, target);
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMP_FLOAT,
            "count": values.len(),
            "type": "VEC4",
        }));
        idx
    }

    pub(crate) fn push_vec4_u16(&mut self, values: &[[u16; 4]], target: Option<u32>) -> usize {
        let mut raw = Vec::with_capacity(values.len() * 8);
        for v in values {
            for &c in v {
                raw.extend_from_slice(&c.to_le_bytes());
            }
        }
        let bv = self.push_view(&raw, target);
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMP_UNSIGNED_SHORT,
            "count": values.len(),
            "type": "VEC4",
        }));
        idx
    }

    pub(crate) fn push_mat4(&mut self, values: &[[f32; 16]]) -> usize {
        let mut raw = Vec::with_capacity(values.len() * 64);
        for mat in values {
            for &c in mat {
                raw.extend_from_slice(&c.to_le_bytes());
            }
        }
        let bv = self.push_view(&raw, None);
        let idx = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMP_FLOAT,
            "count": values.len(),
            "type": "MAT4",
        }));
        idx
    }
}

#[derive(Default)]
pub(crate) struct MeshBuffers {
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) normals: Vec<[f32; 3]>,
    pub(crate) uvs: Vec<[f32; 2]>,
    pub(crate) joints: Vec<[u16; 4]>,
    pub(crate) weights: Vec<[f32; 4]>,
    pub(crate) indices: Vec<u16>,
}

impl MeshBuffers {
    pub(crate) fn append_box(
        &mut self,
        y_min: f32,
        y_max: f32,
        hx: f32,
        hz: f32,
        joint: Option<u16>,
    ) {
        let (x0, x1, z0, z1) = (-hx, hx, -hz, hz);
        let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
            (
                [
                    [x0, y_min, z1],
                    [x1, y_min, z1],
                    [x1, y_max, z1],
                    [x0, y_max, z1],
                ],
                [0.0, 0.0, 1.0],
            ),
            (
                [
                    [x1, y_min, z0],
                    [x0, y_min, z0],
                    [x0, y_max, z0],
                    [x1, y_max, z0],
                ],
                [0.0, 0.0, -1.0],
            ),
            (
                [
                    [x1, y_min, z1],
                    [x1, y_min, z0],
                    [x1, y_max, z0],
                    [x1, y_max, z1],
                ],
                [1.0, 0.0, 0.0],
            ),
            (
                [
                    [x0, y_min, z0],
                    [x0, y_min, z1],
                    [x0, y_max, z1],
                    [x0, y_max, z0],
                ],
                [-1.0, 0.0, 0.0],
            ),
            (
                [
                    [x0, y_max, z1],
                    [x1, y_max, z1],
                    [x1, y_max, z0],
                    [x0, y_max, z0],
                ],
                [0.0, 1.0, 0.0],
            ),
            (
                [
                    [x0, y_min, z0],
                    [x1, y_min, z0],
                    [x1, y_min, z1],
                    [x0, y_min, z1],
                ],
                [0.0, -1.0, 0.0],
            ),
        ];
        let face_uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];

        for (verts, normal) in faces {
            let base = self.positions.len() as u16;
            for (i, pos) in verts.into_iter().enumerate() {
                self.positions.push(pos);
                self.normals.push(normal);
                self.uvs.push(face_uvs[i]);
                if let Some(j) = joint {
                    self.joints.push([j, 0, 0, 0]);
                    self.weights.push([1.0, 0.0, 0.0, 0.0]);
                }
            }
            self.indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
}

pub(crate) fn pack_glb(mut json_root: Value, mut bin: Vec<u8>) -> Vec<u8> {
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    json_root["buffers"] = json!([{ "byteLength": bin.len() }]);

    let mut json_bytes = serde_json::to_vec(&json_root).unwrap_or_default();
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    out.extend_from_slice(&GLB_VERSION.to_le_bytes());
    out.extend_from_slice(&(total_len as u32).to_le_bytes());

    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&json_bytes);

    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
    out.extend_from_slice(&bin);
    out
}

pub(crate) fn translation_ibm(tx: f32, ty: f32, tz: f32) -> [f32; 16] {
    [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -tx, -ty, -tz, 1.0,
    ]
}

pub(crate) fn quat_x(rad: f32) -> [f32; 4] {
    let half = rad * 0.5;
    [half.sin(), 0.0, 0.0, half.cos()]
}

pub(crate) fn quat_y(rad: f32) -> [f32; 4] {
    let half = rad * 0.5;
    [0.0, half.sin(), 0.0, half.cos()]
}
