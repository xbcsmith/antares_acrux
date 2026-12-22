#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""Headless Blender baker for data-driven standalone weapon, shield, and gear .glb assets.

Solves the 1.0-scale gear problem for both socketed campaign .glb loot AND
GPU-skinned campaign .ahmt armor/garments:

- Output ending in `.glb` (socketed loot: `weapon`, `shield`, `head`, `back`):
  Rescales a 1.0-scale standalone mesh into realistic meters (relative to
  `--ref-height-m`, default 1.80 m), places the grip or socket origin at
  `(0, 0, 0)` in bone-socket local space, decimates cleanly to `--lod0-tris`,
  and exports a compact `.glb` ready to drop into `<campaign>/assets/models/`.
- Output ending in `.ahmt` (skinned armor/garments: `head`, `shoulders`,
  `chest`, `back`, `hands`, `legs`, `feet`):
  Rescales the 1.0-scale mesh into canonical unit-height humanoid space anchored
  to `--reference-body` (or canonical landmarks), decimates into LOD0 and LOD1,
  assigns smooth 19-bone Acrux weights + crevice AO, and writes a compact `.ahmt`
  binary ready to drop into `<campaign>/assets/models/`.

Usage:
    # Socketed weapon -> campaign .glb
    /Applications/Blender.app/Contents/MacOS/Blender --background \\
        --python scripts/bake_gear_template.py -- \\
        --input raw/sword_scale1.glb --slot weapon \\
        --output data/my_campaign/assets/models/iron_sword.glb

    # Skinned chest armor -> campaign .ahmt
    /Applications/Blender.app/Contents/MacOS/Blender --background \\
        --python scripts/bake_gear_template.py -- \\
        --input raw/cuirass_scale1.glb --slot chest \\
        --reference-body temp/humanoid_female_5_rigged.glb \\
        --output data/my_campaign/assets/models/steel_cuirass.ahmt
"""

import argparse
import importlib.util
import math
import os
import sys

import bmesh
import bpy
from mathutils import Vector

# Reuse canonical skeleton, decimation, AO, and .ahmt writer from bake_humanoid_template.py.
SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location(
    "bake_humanoid_template", os.path.join(SCRIPT_DIR, "bake_humanoid_template.py")
)
humanoid_baker = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(humanoid_baker)

# Canonical unit-height humanoid slot fit presets in Blender coords (+X left, -Y forward, +Z up).
# Each entry: (fit_mode, target_size_xyz, anchor_xyz, allowed_bones, zone_id)
DEFAULT_SLOTS = {
    "head": (
        "width",
        (0.168, 0.160, 0.135),
        (0.0, 0.0, 0.945),
        ["head"],
        humanoid_baker.ZONE_BOOTS_TRIM,
    ),
    "shoulders": (
        "width",
        (0.320, 0.145, 0.120),
        (0.0, 0.015, 0.780),
        ["upper_arm_l", "upper_arm_r", "chest"],
        humanoid_baker.ZONE_BOOTS_TRIM,
    ),
    "chest": (
        "height",
        (0.240, 0.165, 0.300),
        (0.0, 0.0, 0.680),
        ["hips", "spine", "chest", "upper_arm_l", "upper_arm_r"],
        humanoid_baker.ZONE_UPPER_OUTFIT,
    ),
    "back": (
        "height",
        (0.280, 0.120, 0.540),
        (0.0, 0.085, 0.540),
        ["back", "chest"],
        humanoid_baker.ZONE_UPPER_OUTFIT,
    ),
    "hands": (
        "width",
        (0.620, 0.100, 0.120),
        (0.0, 0.0, 0.560),
        ["forearm_l", "hand_l", "forearm_r", "hand_r"],
        humanoid_baker.ZONE_BOOTS_TRIM,
    ),
    "legs": (
        "height",
        (0.240, 0.155, 0.440),
        (0.0, 0.0, 0.310),
        ["hips", "thigh_l", "thigh_r", "shin_l", "shin_r"],
        humanoid_baker.ZONE_LOWER_OUTFIT,
    ),
    "feet": (
        "height",
        (0.210, 0.145, 0.185),
        (0.0, -0.015, 0.0925),
        ["shin_l", "foot_l", "shin_r", "foot_r"],
        humanoid_baker.ZONE_BOOTS_TRIM,
    ),
    # Socket-local handheld slots (used primarily with .glb output):
    # Target size is in unit-height fraction (~0.53 * 1.80m = 0.95m sword, ~0.38 * 1.80m = 0.68m shield).
    "weapon": (
        "max",
        (0.120, 0.120, 0.530),
        (0.0, 0.0, 0.0),
        ["hand_r"],
        humanoid_baker.ZONE_BOOTS_TRIM,
    ),
    "shield": (
        "height",
        (0.280, 0.080, 0.380),
        (0.0, 0.0, 0.0),
        ["hand_l"],
        humanoid_baker.ZONE_BOOTS_TRIM,
    ),
}


def parse_args():
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []
    parser = argparse.ArgumentParser(
        description="Scale-normalize and bake standalone weapon/gear .glb into campaign .glb or .ahmt"
    )
    parser.add_argument("--input", required=True, help="Input standalone gear/weapon .glb path")
    parser.add_argument(
        "--slot",
        required=True,
        choices=sorted(DEFAULT_SLOTS.keys()),
        help="Target anatomical or socket slot determining scale normalization and origin/rigging",
    )
    parser.add_argument(
        "--output",
        required=True,
        help="Output path ending in .glb (socketed loot) or .ahmt (skinned body-fitted gear)",
    )
    parser.add_argument(
        "--reference-body",
        default="",
        help="Optional reference humanoid .glb to derive exact slot landmarks and debug preview",
    )
    parser.add_argument(
        "--ref-height-m",
        type=float,
        default=1.80,
        help="Reference standing height in meters used when exporting real-world scale .glb",
    )
    parser.add_argument(
        "--grip-ratio",
        type=float,
        default=0.18,
        help="For slot=weapon, fraction along length from pommel to blade tip placed at grip origin (0,0,0)",
    )
    parser.add_argument("--lod0-tris", type=int, default=400, help="Target LOD0 triangle count")
    parser.add_argument("--lod1-tris", type=int, default=160, help="Target LOD1 triangle count (.ahmt)")
    parser.add_argument("--scale-adjust", type=float, default=1.0, help="Extra uniform scale multiplier")
    parser.add_argument(
        "--offset",
        default="0,0,0",
        help="Extra offset in Acrux coords (x,y,z): unit-height for .ahmt, meters for .glb",
    )
    parser.add_argument("--yaw-deg", type=float, default=0.0, help="Optional yaw rotation around up axis (degrees)")
    parser.add_argument(
        "--preserve-textures",
        action="store_true",
        help="Keep original materials/textures when exporting .glb (stripped by default for clay/lightweight output)",
    )
    parser.add_argument(
        "--export-debug-glb",
        default="",
        help="Optional path to export the fitted gear overlaid on the reference body as .glb",
    )
    return parser.parse_args(argv)


def canonical_fallback_landmarks():
    """Unit-height canonical Acrux landmarks used when no --reference-body is provided."""
    return {
        "root": Vector((0.0, 0.0, 0.0)),
        "hips": Vector((0.0, 0.0, 0.48)),
        "spine": Vector((0.0, 0.0, 0.56)),
        "chest": Vector((0.0, 0.0, 0.73)),
        "neck": Vector((0.0, 0.0, 0.87)),
        "head": Vector((0.0, 0.0, 0.91)),
        "back": Vector((0.0, 0.07, 0.80)),
        "upper_arm_l": Vector((0.10, 0.015, 0.77)),
        "forearm_l": Vector((0.20, 0.015, 0.68)),
        "hand_l": Vector((0.29, -0.01, 0.58)),
        "hand_tip_l": Vector((0.35, -0.01, 0.52)),
        "upper_arm_r": Vector((-0.10, 0.015, 0.77)),
        "forearm_r": Vector((-0.20, 0.015, 0.68)),
        "hand_r": Vector((-0.29, -0.01, 0.58)),
        "hand_tip_r": Vector((-0.35, -0.01, 0.52)),
        "thigh_l": Vector((0.06, 0.0, 0.44)),
        "shin_l": Vector((0.06, 0.015, 0.24)),
        "foot_l": Vector((0.06, 0.015, 0.05)),
        "toe_l": Vector((0.06, -0.08, 0.015)),
        "thigh_r": Vector((-0.06, 0.0, 0.44)),
        "shin_r": Vector((-0.06, 0.015, 0.24)),
        "foot_r": Vector((-0.06, 0.015, 0.05)),
        "toe_r": Vector((-0.06, -0.08, 0.015)),
        "z_waist": 0.64,
        "z_crotch": 0.46,
        "z_neck": 0.87,
        "z_ankle": 0.05,
        "z_knee": 0.24,
        "x_wrist": 0.29,
    }


def slot_target_from_landmarks(slot, landmarks):
    fit_mode, target_size, anchor, allowed_bones, zone_id = DEFAULT_SLOTS[slot]
    tx, ty, tz = target_size
    ax, ay, az = anchor
    if slot == "head":
        h_pos = landmarks["head"]
        az = h_pos.z + 0.045
        ay = h_pos.y
    elif slot == "shoulders":
        sh = landmarks["upper_arm_l"]
        tx = max(sh.x * 2.9, 0.26)
        ay = sh.y
        az = sh.z + 0.01
    elif slot == "chest":
        az = 0.5 * (landmarks["hips"].z + landmarks["neck"].z)
        tz = max(landmarks["neck"].z - landmarks["hips"].z - 0.04, 0.22)
        ay = landmarks["chest"].y
    elif slot == "back":
        bk = landmarks["back"]
        ay = bk.y + 0.02
        az = bk.z - tz * 0.48
    elif slot == "feet":
        az = tz * 0.5
        ay = landmarks["foot_l"].y - 0.025
    return fit_mode, Vector((tx, ty, tz)), Vector((ax, ay, az)), allowed_bones, zone_id


def import_gear_mesh(glb_path, yaw_deg, preserve_materials=False):
    existing = set(bpy.context.scene.objects)
    bpy.ops.import_scene.gltf(filepath=glb_path)
    added = [obj for obj in bpy.context.scene.objects if obj not in existing]
    meshes = [obj for obj in added if obj.type == "MESH"]
    if not meshes:
        raise RuntimeError(f"No mesh objects found in {glb_path}")

    bpy.ops.object.select_all(action="DESELECT")
    for obj in meshes:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = meshes[0]
    if len(meshes) > 1:
        bpy.ops.object.join()
    gear_obj = bpy.context.active_object
    gear_obj.name = "gear_source"
    bpy.ops.object.parent_clear(type="CLEAR_KEEP_TRANSFORM")
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)

    for obj in added:
        if obj != gear_obj and obj.name in bpy.data.objects:
            bpy.data.objects.remove(obj, do_unlink=True)

    if not preserve_materials:
        gear_obj.data.materials.clear()
    gear_obj.vertex_groups.clear()

    if abs(yaw_deg) > 1e-4:
        gear_obj.rotation_euler = (0.0, 0.0, math.radians(yaw_deg))
        bpy.ops.object.transform_apply(location=False, rotation=True, scale=False)

    bm = bmesh.new()
    bm.from_mesh(gear_obj.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(gear_obj.data)
    bm.free()
    gear_obj.data.update()
    return gear_obj


def fit_gear_to_slot(gear_obj, slot, landmarks, scale_adjust, offset_acrux, grip_ratio, for_socket_glb, ref_height_m):
    """Rescales an arbitrary (e.g. 1.0-scale) standalone gear mesh to unit-height or meter socket fit."""
    fit_mode, target_size, anchor, allowed_bones, zone_id = slot_target_from_landmarks(slot, landmarks)
    verts = gear_obj.data.vertices
    xs = [v.co.x for v in verts]
    ys = [v.co.y for v in verts]
    zs = [v.co.z for v in verts]
    min_v = Vector((min(xs), min(ys), min(zs)))
    max_v = Vector((max(xs), max(ys), max(zs)))
    ext = max_v - min_v
    center = 0.5 * (min_v + max_v)

    if fit_mode == "width":
        denom = max(ext.x, 1e-5)
        scale = target_size.x / denom
    elif fit_mode == "height":
        denom = max(ext.z, 1e-5)
        scale = target_size.z / denom
    else:
        denom = max(ext.x, ext.y, ext.z, 1e-5)
        scale = max(target_size.x, target_size.y, target_size.z) / denom

    scale *= scale_adjust
    if for_socket_glb:
        scale *= ref_height_m

    # Convert Acrux offset (x, y_up, z_fwd) -> Blender offset (x, -z_fwd, y_up).
    off_bl = Vector((offset_acrux[0], -offset_acrux[2], offset_acrux[1]))

    if for_socket_glb:
        # Place socketed item in local bone-socket space around (0, 0, 0).
        if slot == "weapon":
            # Align longest axis to Blender -Y (Acrux +Z forward from hand grip) or +Z if vertical;
            # seat grip_ratio along the vertical/longest axis at (0, 0, 0).
            grip_z = min_v.z + ext.z * max(0.0, min(1.0, grip_ratio))
            pivot = Vector((center.x, center.y, grip_z))
            for v in verts:
                v.co = (v.co - pivot) * scale + off_bl
        elif slot == "shield":
            # Center shield grip at (0, 0, 0) with back strap slightly offset from forearm.
            pivot = Vector((center.x, max_v.y, center.z))
            for v in verts:
                v.co = (v.co - pivot) * scale + off_bl
        elif slot == "head":
            # Head bone sits at skull base (~0.91H), so shift helmet/hat up onto crown (+0.045 * ref_height_m).
            local_anchor = Vector((0.0, 0.0, 0.045 * ref_height_m))
            for v in verts:
                v.co = local_anchor + (v.co - center) * scale + off_bl
        else:
            for v in verts:
                v.co = (v.co - center) * scale + off_bl
    else:
        # Place skinned .ahmt gear in unit-height root space aligned with canonical humanoid landmarks.
        for v in verts:
            rel = (v.co - center) * scale
            if slot == "feet":
                rel.z = (v.co.z - min_v.z) * scale - anchor.z
            v.co = anchor + rel + off_bl

    gear_obj.data.update()
    mode_label = "socket-GLB (meters)" if for_socket_glb else "skinned-AHMT (unit-height)"
    print(
        f"  Slot '{slot}' [{mode_label}]: raw ext=({ext.x:.3f},{ext.y:.3f},{ext.z:.3f}) -> "
        f"uniform scale={scale:.4f}"
    )
    return allowed_bones, zone_id


def assign_gear_weights(mesh_obj, arm_obj, allowed_bones):
    """Assigns smooth inverse-distance weights restricted to the slot's canonical bones."""
    mesh_obj.vertex_groups.clear()
    for bname in allowed_bones:
        mesh_obj.vertex_groups.new(name=bname)

    if len(allowed_bones) == 1:
        vg = mesh_obj.vertex_groups[allowed_bones[0]]
        vg.add([v.index for v in mesh_obj.data.vertices], 1.0, "REPLACE")
        return

    segments = []
    for bname in allowed_bones:
        bone = arm_obj.data.bones.get(bname)
        if bone is not None:
            segments.append((bname, bone.head_local.copy(), bone.tail_local.copy()))

    def point_seg_dist(p, a, b):
        ab = b - a
        len_sq = ab.length_squared
        if len_sq < 1e-8:
            return (p - a).length
        t = max(0.0, min(1.0, (p - a).dot(ab) / len_sq))
        return (p - (a + ab * t)).length

    for v in mesh_obj.data.vertices:
        scored = []
        for bname, a, b in segments:
            if bname.endswith("_l") and v.co.x < -0.015:
                continue
            if bname.endswith("_r") and v.co.x > 0.015:
                continue
            scored.append((point_seg_dist(v.co, a, b), bname))
        if not scored:
            scored = [(point_seg_dist(v.co, a, b), bname) for bname, a, b in segments]
        scored.sort(key=lambda item: item[0])
        top = scored[:4]
        inv_w = [(bname, 1.0 / ((d + 0.02) ** 2)) for d, bname in top]
        total = sum(w for _, w in inv_w)
        for bname, w in inv_w:
            mesh_obj.vertex_groups[bname].add([v.index], w / total, "REPLACE")


def extract_gear_lod(mesh_obj, zone_id):
    mesh = mesh_obj.data
    ao_vals = humanoid_baker.compute_vertex_ao(mesh_obj)
    vg_by_idx = {vg.index: vg.name for vg in mesh_obj.vertex_groups}

    uv_layer = mesh.uv_layers.active.data if mesh.uv_layers.active else None
    vert_uvs = [[0.0, 0.0] for _ in range(len(mesh.vertices))]
    if uv_layer is not None:
        for poly in mesh.polygons:
            for loop_idx in poly.loop_indices:
                v_idx = mesh.loops[loop_idx].vertex_index
                uv = uv_layer[loop_idx].uv
                vert_uvs[v_idx] = [float(uv.x), float(1.0 - uv.y)]

    vertices = []
    for v in mesh.vertices:
        pairs = []
        for g in v.groups:
            bname = vg_by_idx.get(g.group)
            if bname in humanoid_baker.BONE_INDEX and g.weight > 1e-5:
                pairs.append((humanoid_baker.BONE_INDEX[bname], float(g.weight)))
        if not pairs:
            pairs = [(humanoid_baker.BONE_INDEX["chest"], 1.0)]
        j_idx, j_w = humanoid_baker.quantize_weights(pairs)
        pos = humanoid_baker.bl_to_gltf_vec(v.co)
        nrm = humanoid_baker.bl_to_gltf_vec(v.normal)
        if nrm.length > 1e-6:
            nrm.normalize()
        else:
            nrm = Vector((0.0, 1.0, 0.0))
        vertices.append(
            (
                (pos.x, pos.y, pos.z),
                (nrm.x, nrm.y, nrm.z),
                (vert_uvs[v.index][0], vert_uvs[v.index][1]),
                float(ao_vals[v.index]),
                zone_id,
                j_idx,
                j_w,
            )
        )

    indices = []
    for poly in mesh.polygons:
        if len(poly.vertices) == 3:
            indices.extend([poly.vertices[0], poly.vertices[1], poly.vertices[2]])

    print(f"  {mesh_obj.name}: {len(vertices)} verts, {len(indices)//3} tris, zone={zone_id}")
    return vertices, indices


def ensure_default_pbr_material(mesh_obj):
    if mesh_obj.data.materials:
        return
    mat = bpy.data.materials.new(name=f"{mesh_obj.name}_mat")
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    if bsdf is not None:
        bsdf.inputs["Base Color"].default_value = (0.58, 0.56, 0.54, 1.0)
        bsdf.inputs["Metallic"].default_value = 0.55
        bsdf.inputs["Roughness"].default_value = 0.42
    mesh_obj.data.materials.append(mat)


def main():
    args = parse_args()
    humanoid_baker.clear_scene()
    offset_vals = [float(x.strip()) for x in args.offset.split(",")]
    if len(offset_vals) != 3:
        raise RuntimeError("--offset must be three comma-separated floats (x,y,z)")

    is_glb_out = args.output.lower().endswith(".glb")
    print(f"Baking gear {args.input} (slot={args.slot}) -> {args.output}")

    ref_body_obj = None
    ref_height = args.ref_height_m
    if args.reference_body:
        ref_body_obj = humanoid_baker.import_and_join_mesh(args.reference_body)
        ref_height = humanoid_baker.normalize_mesh(ref_body_obj)
        landmarks = humanoid_baker.detect_landmarks(ref_body_obj)
    else:
        landmarks = canonical_fallback_landmarks()

    gear_src = import_gear_mesh(
        args.input, args.yaw_deg, preserve_materials=(is_glb_out and args.preserve_textures)
    )
    allowed_bones, zone_id = fit_gear_to_slot(
        gear_src,
        args.slot,
        landmarks,
        args.scale_adjust,
        offset_vals,
        args.grip_ratio,
        for_socket_glb=is_glb_out,
        ref_height_m=ref_height,
    )

    lod0_obj = humanoid_baker.duplicate_and_decimate(gear_src, "gear_lod0", args.lod0_tris)

    if is_glb_out:
        bpy.data.objects.remove(gear_src, do_unlink=True)
        ensure_default_pbr_material(lod0_obj)
        os.makedirs(os.path.dirname(os.path.abspath(args.output)), exist_ok=True)
        bpy.ops.object.select_all(action="DESELECT")
        lod0_obj.select_set(True)
        bpy.context.view_layer.objects.active = lod0_obj
        bpy.ops.export_scene.gltf(
            filepath=args.output,
            export_format="GLB",
            use_selection=True,
        )
        size = os.path.getsize(args.output)
        print(
            f"Wrote {args.output} ({size:,} bytes, {size/1024:.1f} KB, "
            f"{len(lod0_obj.data.vertices)} verts, {len(lod0_obj.data.polygons)} tris)"
        )
        return

    arm_obj = humanoid_baker.build_armature(landmarks)
    bone_records = humanoid_baker.compute_acrux_bones(landmarks)

    lod1_obj = humanoid_baker.duplicate_and_decimate(gear_src, "gear_lod1", args.lod1_tris)
    bpy.data.objects.remove(gear_src, do_unlink=True)

    assign_gear_weights(lod0_obj, arm_obj, allowed_bones)
    assign_gear_weights(lod1_obj, arm_obj, allowed_bones)

    lod0_data = extract_gear_lod(lod0_obj, zone_id)
    lod1_data = extract_gear_lod(lod1_obj, zone_id)

    humanoid_baker.write_ahmt(args.output, ref_height, bone_records, [lod0_data, lod1_data])

    if args.export_debug_glb:
        bpy.ops.object.select_all(action="DESELECT")
        arm_obj.select_set(True)
        lod0_obj.select_set(True)
        if ref_body_obj is not None:
            ref_body_obj.select_set(True)
        bpy.ops.export_scene.gltf(
            filepath=args.export_debug_glb,
            export_format="GLB",
            use_selection=True,
            export_skins=True,
        )
        print(f"Exported debug fit preview GLB to {args.export_debug_glb}")


if __name__ == "__main__":
    main()
