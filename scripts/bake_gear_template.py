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
from mathutils import Quaternion, Vector
from mathutils.bvhtree import BVHTree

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
        (0.112, 0.120, 0.115),
        (0.0, 0.0, 0.945),
        ["head"],
        humanoid_baker.ZONE_BOOTS_TRIM,
    ),
    "shoulders": (
        "width",
        (0.350, 0.165, 0.165),
        (0.0, 0.010, 0.775),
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
    "tunic": (
        "height",
        (0.270, 0.195, 0.440),
        (0.0, 0.0, 0.630),
        ["hips", "spine", "chest"],
        humanoid_baker.ZONE_UPPER_OUTFIT,
    ),
    "sleeved_tunic": (
        "height",
        (0.340, 0.195, 0.480),
        (0.0, 0.0, 0.625),
        [
            "hips",
            "spine",
            "chest",
            "upper_arm_l",
            "forearm_l",
            "upper_arm_r",
            "forearm_r",
        ],
        humanoid_baker.ZONE_UPPER_OUTFIT,
    ),
    "robe": (
        "height",
        (0.320, 0.200, 0.780),
        (0.0, 0.0, 0.455),
        [
            "hips",
            "spine",
            "chest",
            "upper_arm_l",
            "forearm_l",
            "upper_arm_r",
            "forearm_r",
            "thigh_l",
            "thigh_r",
            "shin_l",
            "shin_r",
        ],
        humanoid_baker.ZONE_UPPER_OUTFIT,
    ),
    "back": (
        "height",
        (0.300, 0.160, 0.660),
        (0.0, 0.0, 0.545),
        ["back", "chest", "spine", "hips"],
        humanoid_baker.ZONE_UPPER_OUTFIT,
    ),
    "hands": (
        "width",
        (0.620, 0.100, 0.120),
        (0.0, 0.0, 0.560),
        ["forearm_l", "hand_l", "forearm_r", "hand_r"],
        humanoid_baker.ZONE_BOOTS_TRIM,
    ),
    "waist": (
        "height",
        (0.240, 0.175, 0.046),
        (0.0, 0.0, 0.565),
        ["hips", "spine"],
        humanoid_baker.ZONE_BOOTS_TRIM,
    ),
    "legs": (
        "height",
        (0.240, 0.155, 0.500),
        (0.0, 0.0, 0.315),
        ["hips", "spine", "thigh_l", "thigh_r", "shin_l", "shin_r"],
        humanoid_baker.ZONE_LOWER_OUTFIT,
    ),
    "feet": (
        "height",
        (0.220, 0.155, 0.245),
        (0.0, -0.015, 0.1225),
        ["shin_l", "foot_l", "shin_r", "foot_r"],
        humanoid_baker.ZONE_BOOTS_TRIM,
    ),
    "thigh_boots": (
        "height",
        (0.220, 0.155, 0.365),
        (0.0, -0.010, 0.1825),
        ["thigh_l", "shin_l", "foot_l", "thigh_r", "shin_r", "foot_r"],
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
        "--depth-scale",
        type=float,
        default=1.0,
        help="Extra front-to-back depth scale multiplier (useful for chest armor clearance)",
    )
    parser.add_argument(
        "--no-symmetry",
        action="store_true",
        help="Disable X-symmetry during collapse decimation (prevents tearing on asymmetric meshes)",
    )
    parser.add_argument(
        "--open-front-cloak",
        action="store_true",
        help="For 360-degree poncho cloaks (slot=back), center collar on neck and carve a V-lapel front opening below the clasp so arms and torso stay unobstructed",
    )
    parser.add_argument(
        "--body-clearance",
        type=float,
        default=0.0,
        help="When --reference-body is supplied, push gear vertices at least this distance (unit-height) outside the body surface",
    )
    parser.add_argument(
        "--clearance-glb",
        default="",
        help="Optional comma-separated preview .glb path(s) of underlying garments to enforce +0.004 outer layering clearance against",
    )
    parser.add_argument(
        "--conform-torso",
        action="store_true",
        help="Strip hidden inner-cavity faces of a hollow torso shell and align horizontal slices to --reference-body torso",
    )
    parser.add_argument(
        "--conform-legs",
        action="store_true",
        help="Solidify + voxel-fuse hollow pants/boots and align left/right leg slices to --reference-body legs",
    )
    parser.add_argument(
        "--conform-gloves",
        action="store_true",
        help="Mount a two-island upright glove pair onto --reference-body A-pose forearms and hands",
    )
    parser.add_argument(
        "--conform-waist",
        action="store_true",
        help="Conform a waist belt tightly around --reference-body waist slice and solidify/voxel-fuse",
    )
    parser.add_argument(
        "--trim-sleeves-at-wrist",
        action="store_true",
        help="Trim oversized robe/tunic sleeves 2.5 cm proximal to the wrist joints so hands stay uncovered",
    )
    parser.add_argument(
        "--arm-lift-deg",
        type=float,
        default=0.0,
        help="Rotate outer arm/sleeve/pauldron regions outward around shoulder pivots (degrees) to match A-pose bind arms",
    )
    parser.add_argument(
        "--voxel-fuse",
        action="store_true",
        help="Run Solidify + Voxel Remesh to fuse thin double-walled hollow armor scans before decimation",
    )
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
        "--socket-local",
        action="store_true",
        help="For .ahmt output, bake in socket-local meters around (0,0,0) with a single root bone (for embedded procedural gear templates)",
    )
    parser.add_argument(
        "--auto-upright",
        action="store_true",
        help="Align the mesh's longest principal axis upright along Blender +Z before fitting",
    )
    parser.add_argument(
        "--flip-vertical",
        action="store_true",
        help="Flip the mesh 180 deg around Blender X before fitting (turns hilt-up weapons into hilt-down, tip-up)",
    )
    parser.add_argument(
        "--sharp-tailored",
        action="store_true",
        help="Skip voxel-remesh puffiness, fit bodice/sleeves/waist tightly (4-7 mm), and transfer exact body surface bone weights",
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
        tx = max(sh.x * 3.15, 0.31)
        ay = sh.y
        az = sh.z + 0.012
    elif slot == "chest":
        az = 0.5 * (landmarks["hips"].z + landmarks["neck"].z)
        tz = max(landmarks["neck"].z - landmarks["hips"].z - 0.04, 0.22)
        ay = landmarks["chest"].y
    elif slot == "tunic":
        top_z = landmarks["neck"].z - 0.015
        bot_z = landmarks["hips"].z - 0.075
        tz = max(top_z - bot_z, 0.40)
        az = 0.5 * (top_z + bot_z)
        ay = landmarks["chest"].y
    elif slot == "sleeved_tunic":
        top_z = landmarks["neck"].z + 0.010
        bot_z = landmarks["hips"].z - 0.115
        tz = max(top_z - bot_z, 0.45)
        az = 0.5 * (top_z + bot_z)
        ay = landmarks["chest"].y
    elif slot == "legs":
        top_z = landmarks["z_waist"] - 0.045
        bot_z = landmarks["z_ankle"] + 0.015
        tz = max(top_z - bot_z, 0.46)
        az = 0.5 * (top_z + bot_z)
        ay = landmarks["hips"].y
    elif slot == "waist":
        az = landmarks["z_waist"] - 0.055
        ay = landmarks["spine"].y
    elif slot == "back":
        # Center collar on neck XY (not shifted behind the back!) and drape down from neck+0.015.
        ay = landmarks["neck"].y
        az = (landmarks["neck"].z + 0.015) - tz * 0.50
    elif slot in ("feet", "thigh_boots"):
        az = tz * 0.5
        ay = landmarks["foot_l"].y - 0.020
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
        rad = math.radians(yaw_deg)
        cos_z = math.cos(rad)
        sin_z = math.sin(rad)
        for v in gear_obj.data.vertices:
            x, y = v.co.x, v.co.y
            v.co.x = cos_z * x - sin_z * y
            v.co.y = sin_z * x + cos_z * y
        gear_obj.data.update()

    bm = bmesh.new()
    bm.from_mesh(gear_obj.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(gear_obj.data)
    bm.free()
    gear_obj.data.update()
    return gear_obj


def align_mesh_upright(gear_obj):
    """Rotates gear_obj so its principal (longest) axis aligns with Blender +Z."""
    verts = gear_obj.data.vertices
    if len(verts) < 3:
        return
    # Sample up to 4000 vertices for fast covariance power iteration.
    step = max(1, len(verts) // 4000)
    pts = [verts[i].co for i in range(0, len(verts), step)]
    n = float(len(pts))
    mean = sum(pts, Vector((0.0, 0.0, 0.0))) / n
    cxx = cxy = cxz = cyy = cyz = czz = 0.0
    for p in pts:
        d = p - mean
        cxx += d.x * d.x
        cxy += d.x * d.y
        cxz += d.x * d.z
        cyy += d.y * d.y
        cyz += d.y * d.z
        czz += d.z * d.z
    v = Vector((0.3, 0.5, 0.8)).normalized()
    for _ in range(24):
        nv = Vector((
            cxx * v.x + cxy * v.y + cxz * v.z,
            cxy * v.x + cyy * v.y + cyz * v.z,
            cxz * v.x + cyz * v.y + czz * v.z,
        ))
        if nv.length < 1e-10:
            return
        v = nv.normalized()
    if v.z < 0.0:
        v = -v
    q = v.rotation_difference(Vector((0.0, 0.0, 1.0)))
    for vert in verts:
        vert.co = q @ (vert.co - mean) + mean
    gear_obj.data.update()


def fit_gear_to_slot(
    gear_obj,
    slot,
    landmarks,
    scale_adjust,
    depth_scale,
    offset_acrux,
    grip_ratio,
    for_socket_glb,
    ref_height_m,
):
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
            # Head bone sits at skull base (~0.91H), so shift helmet/hat up onto crown (+0.055 * ref_height_m).
            local_anchor = Vector((0.0, 0.0, 0.055 * ref_height_m))
            for v in verts:
                v.co = local_anchor + (v.co - center) * scale + off_bl
        else:
            for v in verts:
                v.co = (v.co - center) * scale + off_bl
    else:
        # For slot=back, center XY on the top collar ring (top 14% of mesh) so asymmetric
        # back billow does not pull the neck hole behind the character's throat.
        collar_cx = center.x
        collar_cy = center.y
        if slot == "back":
            top_band = [v.co for v in verts if v.co.z >= max_v.z - ext.z * 0.14]
            if top_band:
                collar_cx = 0.5 * (min(p.x for p in top_band) + max(p.x for p in top_band))
                collar_cy = 0.5 * (min(p.y for p in top_band) + max(p.y for p in top_band))

        # Place skinned .ahmt gear in unit-height root space aligned with canonical humanoid landmarks.
        for v in verts:
            if slot == "back":
                rel = Vector((
                    (v.co.x - collar_cx) * scale,
                    (v.co.y - collar_cy) * scale * depth_scale,
                    (v.co.z - max_v.z) * scale + 0.5 * target_size.z,
                ))
            else:
                rel = (v.co - center) * scale
                rel.y *= depth_scale
                if slot in ("feet", "thigh_boots"):
                    rel.z = (v.co.z - min_v.z) * scale - anchor.z
            v.co = anchor + rel + off_bl

    gear_obj.data.update()
    mode_label = "socket-GLB (meters)" if for_socket_glb else "skinned-AHMT (unit-height)"
    print(
        f"  Slot '{slot}' [{mode_label}]: raw ext=({ext.x:.3f},{ext.y:.3f},{ext.z:.3f}) -> "
        f"uniform scale={scale:.4f}"
    )
    return allowed_bones, zone_id


def carve_open_front_cloak(gear_obj, landmarks):
    """Opens the front curtain of a 360-deg poncho cloak below the collar clasp (+Y is back, -Y is front)."""
    z_neck = landmarks["neck"].z
    z_clasp = z_neck - 0.045
    z_open_full = z_neck - 0.165

    bm = bmesh.new()
    bm.from_mesh(gear_obj.data)
    bm.faces.ensure_lookup_table()

    to_delete = []
    for f in bm.faces:
        c = f.calc_center_median()
        if c.z >= z_clasp:
            # Keep the full 360-deg neck collar and throat clasp intact.
            continue
        if c.z >= z_open_full:
            # Smooth V-lapel opening from throat clasp out across the chest/shoulders.
            t = (z_clasp - c.z) / max(z_clasp - z_open_full, 1e-4)
            half_gap_x = 0.018 + t * 0.185
            y_limit = -0.045 + t * 0.055
            if c.y < y_limit and abs(c.x) < half_gap_x:
                to_delete.append(f)
        else:
            # Below armpits, keep only the back cape and side drape behind the coronal midline.
            if c.y < 0.008:
                to_delete.append(f)

    if to_delete:
        bmesh.ops.delete(bm, geom=to_delete, context="FACES")
        loose_verts = [v for v in bm.verts if not v.link_faces]
        if loose_verts:
            bmesh.ops.delete(bm, geom=loose_verts, context="VERTS")

    # Gently billow the lower back cape backward (+Y) so it clears hips and calves cleanly.
    for v in bm.verts:
        if v.co.z < z_clasp and v.co.y > -0.01:
            drop = min(1.0, (z_clasp - v.co.z) / 0.55)
            v.co.y += 0.038 * (drop ** 1.15)

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(gear_obj.data)
    bm.free()
    gear_obj.data.update()


def solidify_and_voxel_fuse(gear_obj, thickness=0.0060, voxel_size=0.0033):
    """Thickens ultra-thin (<2mm) hollow scans above Nyquist and voxel-fuses into one watertight manifold shell."""
    bpy.ops.object.select_all(action="DESELECT")
    gear_obj.select_set(True)
    bpy.context.view_layer.objects.active = gear_obj
    sol = gear_obj.modifiers.new(name="ThickenShell", type="SOLIDIFY")
    sol.thickness = thickness
    sol.offset = 0.6
    bpy.ops.object.modifier_apply(modifier=sol.name)
    rem = gear_obj.modifiers.new(name="VoxelFuse", type="REMESH")
    rem.mode = "VOXEL"
    rem.voxel_size = voxel_size
    rem.use_smooth_shade = True
    bpy.ops.object.modifier_apply(modifier=rem.name)
    print(
        f"  Solidified + Voxel-fused shell: {len(gear_obj.data.vertices)} verts, "
        f"{len(gear_obj.data.polygons)} polys"
    )


def sleeve_torso_sep_x(z):
    """Unit-height X boundary separating a relaxed hanging sleeve from the torso/skirt."""
    if z < 0.525:
        return 0.30
    if z <= 0.66:
        return 0.116 + ((z - 0.525) / 0.135) * (0.092 - 0.116)
    if z <= 0.74:
        return 0.092 + ((z - 0.66) / 0.080) * (0.096 - 0.092)
    return 0.096


def strip_inner_torso_shell_and_conform(
    gear_obj, ref_body_obj, has_sleeves=False, sharp_tailored=False
):
    """Aligns horizontal torso slices to the reference body's torso centerline and girth
    (before sleeve lift and voxel-fusing so sleeves never weld to the ribcage or skew width)."""
    verts = gear_obj.data.vertices
    if len(verts) < 10 or ref_body_obj is None:
        return

    g_verts = gear_obj.data.vertices
    zs = [v.co.z for v in g_verts]
    z_min, z_max = min(zs), max(zs)
    z_span = max(z_max - z_min, 1e-4)
    n_bands = 18 if sharp_tailored else 14

    # Exclude A-pose upper arms above z=0.63 (|x|<0.102) while keeping full hips below z=0.63 (|x|<0.130).
    body_pts = [
        v.co
        for v in ref_body_obj.data.vertices
        if abs(v.co.x) < (0.102 if v.co.z >= 0.63 else 0.130)
    ]
    b_cy_list, b_hx_list, b_hy_list = [], [], []
    g_cx_list, g_cy_list, g_hx_list, g_hy_list = [], [], [], []

    for bi in range(n_bands):
        zc = z_min + ((bi + 0.5) / n_bands) * z_span
        x_cap = sleeve_torso_sep_x(zc) if has_sleeves else 0.250
        band_half = 0.026 if sharp_tailored else 0.036
        b_sl = [p for p in body_pts if abs(p.z - zc) <= band_half]
        g_sl = [v.co for v in g_verts if abs(v.co.z - zc) <= band_half and abs(v.co.x) < x_cap]
        if b_sl:
            b_cy_list.append(0.5 * (min(p.y for p in b_sl) + max(p.y for p in b_sl)))
            b_hx_list.append(0.5 * (max(p.x for p in b_sl) - min(p.x for p in b_sl)))
            b_hy_list.append(0.5 * (max(p.y for p in b_sl) - min(p.y for p in b_sl)))
        else:
            b_cy_list.append(0.0)
            b_hx_list.append(0.100)
            b_hy_list.append(0.070)
        if g_sl:
            g_cx_list.append(0.5 * (min(p.x for p in g_sl) + max(p.x for p in g_sl)))
            g_cy_list.append(0.5 * (min(p.y for p in g_sl) + max(p.y for p in g_sl)))
            g_hx_list.append(max(0.5 * (max(p.x for p in g_sl) - min(p.x for p in g_sl)), 0.065))
            g_hy_list.append(max(0.5 * (max(p.y for p in g_sl) - min(p.y for p in g_sl)), 0.052))
        else:
            g_cx_list.append(0.0)
            g_cy_list.append(0.0)
            g_hx_list.append(0.105)
            g_hy_list.append(0.080)

    for v in g_verts:
        z = v.co.z
        ft = max(0.0, min(float(n_bands - 1), ((z - z_min) / z_span) * n_bands - 0.5))
        i0 = int(math.floor(ft))
        i1 = min(n_bands - 1, i0 + 1)
        a = ft - i0
        b_cy = b_cy_list[i0] * (1.0 - a) + b_cy_list[i1] * a
        b_hx = b_hx_list[i0] * (1.0 - a) + b_hx_list[i1] * a
        b_hy = b_hy_list[i0] * (1.0 - a) + b_hy_list[i1] * a
        g_cx = g_cx_list[i0] * (1.0 - a) + g_cx_list[i1] * a
        g_cy = g_cy_list[i0] * (1.0 - a) + g_cy_list[i1] * a
        g_hx = g_hx_list[i0] * (1.0 - a) + g_hx_list[i1] * a
        g_hy = g_hy_list[i0] * (1.0 - a) + g_hy_list[i1] * a

        if sharp_tailored:
            # Cinch bodice tightly around waist/bust/chest while letting split coat-tails clear pants cleanly.
            margin = 0.0046 if z >= 0.53 else 0.0115
            min_s = 0.76 if z >= 0.53 else 0.92
            sx_core = min(1.18, max(min_s, (b_hx + margin) / g_hx))
            sy_core = min(1.18, max(min_s, (b_hy + margin) / g_hy))
        else:
            margin = 0.0165 if has_sleeves else 0.012
            sx_core = min(1.22, max(0.94, (b_hx + margin) / g_hx))
            sy_core = min(1.25, max(0.90, (b_hy + margin) / g_hy))
        x_sep = sleeve_torso_sep_x(z) if has_sleeves else 0.30
        rel_x = v.co.x - g_cx
        if has_sleeves and abs(rel_x) > x_sep:
            sign = 1.0 if rel_x >= 0.0 else -1.0
            # Keep natural sleeve tube cross-section while shifting cleanly with the shoulder seam
            # and un-pitching Y into the reference body's coronal plane.
            v.co.x = sign * (x_sep * sx_core + (abs(rel_x) - x_sep))
            v.co.y = b_cy + (v.co.y - g_cy)
        else:
            v.co.x = rel_x * sx_core
            v.co.y = b_cy + (v.co.y - g_cy) * sy_core

    gear_obj.data.update()


def lift_outer_arms_to_apose(
    gear_obj, landmarks, ref_body_obj, lift_deg, is_sleeved=False, sharp_tailored=False
):
    """Rotates outer sleeve or pauldron regions outward around the shoulder pivots so
    relaxed-pose garments match the reference humanoid's 45-deg A-pose bind arms."""
    if abs(lift_deg) < 1e-4:
        return
    sh_l = landmarks["upper_arm_l"]
    x_sh = max(abs(sh_l.x), 0.088)
    z_sh = sh_l.z

    for v in gear_obj.data.vertices:
        z = v.co.z
        ax = abs(v.co.x)
        if is_sleeved:
            # Never rotate skirt vertices below z = 0.525.
            if z < 0.525:
                continue
            x_sep = sleeve_torso_sep_x(z)
            if z <= 0.725:
                # Across the air gap between torso and free hanging sleeve, transition sharply inside the gap
                # so the entire free sleeve rotates rigidly with zero shear distortion.
                u = min(1.0, max(0.0, (ax - (x_sep - 0.004)) / 0.010))
            else:
                # Smoothly bend across the shoulder cap seam above the armpit.
                u = min(1.0, max(0.0, (ax - 0.086) / 0.036))
            if u <= 0.0:
                continue
            w = u * u * (3.0 - 2.0 * u)
            pivot_x = (1.0 if v.co.x >= 0.0 else -1.0) * (x_sh * 0.94)
            pivot_z = z_sh + 0.006
        else:
            z_cut = landmarks["hips"].z - 0.02
            if ax <= x_sh * 0.90 or z <= z_cut:
                continue
            u = min(1.0, max(0.0, (ax - x_sh * 0.90) / (x_sh * 0.28)))
            w = u * u * (3.0 - 2.0 * u)
            pivot_x = (1.0 if v.co.x >= 0.0 else -1.0) * (x_sh * 0.94)
            pivot_z = z_sh + 0.012

        sign = 1.0 if v.co.x >= 0.0 else -1.0
        theta = -sign * math.radians(lift_deg) * w
        cos_t = math.cos(theta)
        sin_t = math.sin(theta)
        dx = v.co.x - pivot_x
        dz = v.co.z - pivot_z
        v.co.x = pivot_x + (dx * cos_t + dz * sin_t)
        v.co.z = pivot_z + (-dx * sin_t + dz * cos_t)

    # For sleeved tunics, center each lifted sleeve onto the reference body's actual A-pose arm mesh.
    if is_sleeved and ref_body_obj is not None:
        wr_l = landmarks["hand_l"]
        g_verts = gear_obj.data.vertices
        b_verts = ref_body_obj.data.vertices
        for sign in (1.0, -1.0):
            p_sh = Vector((sign * sh_l.x, sh_l.y, sh_l.z))
            p_wr = Vector((sign * wr_l.x, wr_l.y, wr_l.z))
            arm_dir = p_wr - p_sh
            arm_len = max(arm_dir.length, 1e-4)
            arm_u = arm_dir / arm_len
            sl_verts = [v for v in g_verts if sign * v.co.x > x_sh * 1.02 and v.co.z > 0.56]
            b_arm = [v.co for v in b_verts if sign * v.co.x > x_sh * 1.02 and v.co.z > 0.54]
            if not sl_verts or not b_arm:
                continue
            n_st = 9 if sharp_tailored else 7
            st_dy = [0.0] * n_st
            st_dz = [0.0] * n_st
            st_sr = [1.0] * n_st
            st_gc = [Vector((0.0, 0.0, 0.0))] * n_st
            for si in range(n_st):
                t0 = (si / n_st) * arm_len
                t1 = ((si + 1) / n_st) * arm_len
                g_band = [
                    v.co for v in sl_verts if t0 - 0.022 <= (v.co - p_sh).dot(arm_u) <= t1 + 0.022
                ]
                b_band = [
                    p for p in b_arm if t0 - 0.022 <= (p - p_sh).dot(arm_u) <= t1 + 0.022
                ]
                if g_band and b_band:
                    g_cy = 0.5 * (min(p.y for p in g_band) + max(p.y for p in g_band))
                    g_cz = 0.5 * (min(p.z for p in g_band) + max(p.z for p in g_band))
                    b_cy = 0.5 * (min(p.y for p in b_band) + max(p.y for p in b_band))
                    b_cz = 0.5 * (min(p.z for p in b_band) + max(p.z for p in b_band))
                    st_dy[si] = b_cy - g_cy
                    st_dz[si] = (b_cz - g_cz) * (0.95 if sharp_tailored else 0.85)
                    st_gc[si] = Vector((0.0, b_cy, b_cz))
                    if sharp_tailored:
                        g_rad = max(
                            max(
                                math.hypot(p.y - g_cy, p.z - g_cz)
                                for p in g_band
                            ),
                            0.020,
                        )
                        b_rad = max(
                            max(
                                math.hypot(p.y - b_cy, p.z - b_cz)
                                for p in b_band
                            ),
                            0.018,
                        )
                        st_sr[si] = min(1.08, max(0.68, (b_rad + 0.0040) / g_rad))
            for v in sl_verts:
                proj = max(0.0, min(arm_len, (v.co - p_sh).dot(arm_u)))
                ft = max(0.0, min(float(n_st - 1), (proj / arm_len) * n_st - 0.5))
                i0 = int(math.floor(ft))
                i1 = min(n_st - 1, i0 + 1)
                a = ft - i0
                blend = min(1.0, (abs(v.co.x) - x_sh * 1.02) / 0.035)
                v.co.y += (st_dy[i0] * (1.0 - a) + st_dy[i1] * a) * blend
                v.co.z += (st_dz[i0] * (1.0 - a) + st_dz[i1] * a) * blend
                if sharp_tailored:
                    sr = 1.0 + ((st_sr[i0] * (1.0 - a) + st_sr[i1] * a) - 1.0) * blend
                    cy = st_gc[i0].y * (1.0 - a) + st_gc[i1].y * a
                    cz = st_gc[i0].z * (1.0 - a) + st_gc[i1].z * a
                    v.co.y = cy + (v.co.y - cy) * sr
                    v.co.z = cz + (v.co.z - cz) * sr

    gear_obj.data.update()


def conform_leg_slices(gear_obj, landmarks, ref_body_obj, is_boots=False, margin=0.007):
    """Aligns pelvis + left/right leg slices onto the reference body's legs BEFORE
    solidify + voxel-fusing so close-standing boots never weld together down the midline."""
    if ref_body_obj is None or len(gear_obj.data.vertices) < 10:
        return

    # Decimate raw scan to ~25k tris first so slice alignment on raw vertices is instant,
    # then separate/align legs, THEN solidify + voxel-fuse so left and right boots stay separate.
    if len(gear_obj.data.polygons) > 30000:
        bpy.ops.object.select_all(action="DESELECT")
        gear_obj.select_set(True)
        bpy.context.view_layer.objects.active = gear_obj
        pre = gear_obj.modifiers.new(name="PreThin", type="DECIMATE")
        pre.ratio = 25000.0 / float(len(gear_obj.data.polygons))
        bpy.ops.object.modifier_apply(modifier=pre.name)

    # For boots, sever any scan-bridge triangles straddling the x=0 midline so shifting
    # left and right boots apart onto the humanoid's wider leg centers never stretches faces across x=0.
    if is_boots:
        xs_raw = [v.co.x for v in gear_obj.data.vertices]
        x_mid = 0.5 * (min(xs_raw) + max(xs_raw))
        bm = bmesh.new()
        bm.from_mesh(gear_obj.data)
        bm.faces.ensure_lookup_table()
        bridge_faces = []
        for f in bm.faces:
            fxs = [v.co.x - x_mid for v in f.verts]
            if (min(fxs) < 0.0025 and max(fxs) > -0.0025) or abs(sum(fxs) / len(fxs)) < 0.0035:
                bridge_faces.append(f)
        if bridge_faces:
            bmesh.ops.delete(bm, geom=bridge_faces, context="FACES")
            loose = [v for v in bm.verts if not v.link_faces]
            if loose:
                bmesh.ops.delete(bm, geom=loose, context="VERTS")
            bm.to_mesh(gear_obj.data)
            gear_obj.data.update()
        bm.free()
        for v in gear_obj.data.vertices:
            v.co.x -= x_mid
        gear_obj.data.update()

    g_verts = gear_obj.data.vertices
    zs = [v.co.z for v in g_verts]
    z_min, z_max = min(zs), max(zs)
    z_span = max(z_max - z_min, 1e-4)
    z_crotch = landmarks["z_crotch"] - 0.015
    z_foot_preserve = 0.082 if is_boots else -1.0

    # Exclude A-pose hands/arms (|x| >= 0.165) from leg/hip reference points.
    body_pts = [v.co for v in ref_body_obj.data.vertices if abs(v.co.x) < 0.165]
    n_bands = 14

    def slice_stats(pts, default_cx, default_hx, default_hy):
        if not pts:
            return default_cx, 0.0, default_hx, default_hy
        mn_x, mx_x = min(p.x for p in pts), max(p.x for p in pts)
        mn_y, mx_y = min(p.y for p in pts), max(p.y for p in pts)
        return (
            0.5 * (mn_x + mx_x),
            0.5 * (mn_y + mx_y),
            max(0.5 * (mx_x - mn_x), 0.025),
            max(0.5 * (mx_y - mn_y), 0.025),
        )

    # Precompute pelvis stats + per-side (left +X, right -X) leg stats across bands.
    pelvis_b, pelvis_g = [], []
    leg_b = {1: [], -1: []}
    leg_g = {1: [], -1: []}
    for bi in range(n_bands):
        zc = z_min + ((bi + 0.5) / n_bands) * z_span
        b_sl = [p for p in body_pts if abs(p.z - zc) <= 0.032]
        g_sl = [v.co for v in g_verts if abs(v.co.z - zc) <= 0.032]
        pelvis_b.append(slice_stats(b_sl, 0.0, 0.11, 0.075))
        pelvis_g.append(slice_stats(g_sl, 0.0, 0.11, 0.075))
        for side in (1, -1):
            b_side = [p for p in b_sl if side * p.x > 0.004]
            g_side = [p for p in g_sl if side * p.x > 0.004]
            def_cx = side * 0.058
            leg_b[side].append(slice_stats(b_side, def_cx, 0.048, 0.050))
            leg_g[side].append(slice_stats(g_side, def_cx, 0.048, 0.050))

    ankle_dy = {1: 0.0, -1: 0.0}
    for side in (1, -1):
        # Find band closest to z = 0.09 for smooth ankle-to-foot carry.
        bi_ank = max(0, min(n_bands - 1, int(((0.09 - z_min) / z_span) * n_bands)))
        ankle_dy[side] = leg_b[side][bi_ank][1] - leg_g[side][bi_ank][1]

    for v in g_verts:
        z = v.co.z
        ft = max(0.0, min(float(n_bands - 1), ((z - z_min) / z_span) * n_bands - 0.5))
        i0 = int(math.floor(ft))
        i1 = min(n_bands - 1, i0 + 1)
        a = ft - i0

        if not is_boots and z >= z_crotch:
            bcx = pelvis_b[i0][0] * (1.0 - a) + pelvis_b[i1][0] * a
            bcy = pelvis_b[i0][1] * (1.0 - a) + pelvis_b[i1][1] * a
            bhx = pelvis_b[i0][2] * (1.0 - a) + pelvis_b[i1][2] * a
            bhy = pelvis_b[i0][3] * (1.0 - a) + pelvis_b[i1][3] * a
            gcx = pelvis_g[i0][0] * (1.0 - a) + pelvis_g[i1][0] * a
            gcy = pelvis_g[i0][1] * (1.0 - a) + pelvis_g[i1][1] * a
            ghx = pelvis_g[i0][2] * (1.0 - a) + pelvis_g[i1][2] * a
            ghy = pelvis_g[i0][3] * (1.0 - a) + pelvis_g[i1][3] * a
            sx = max(0.95, (bhx + margin) / ghx)
            sy = max(0.95, (bhy + margin) / ghy)
            v.co.x = bcx + (v.co.x - gcx) * sx
            v.co.y = bcy + (v.co.y - gcy) * sy
        else:
            side = 1 if v.co.x >= 0.0 else -1
            lb = leg_b[side]
            lg = leg_g[side]
            bcx = lb[i0][0] * (1.0 - a) + lb[i1][0] * a
            bcy = lb[i0][1] * (1.0 - a) + lb[i1][1] * a
            bhx = lb[i0][2] * (1.0 - a) + lb[i1][2] * a
            bhy = lb[i0][3] * (1.0 - a) + lb[i1][3] * a
            gcx = lg[i0][0] * (1.0 - a) + lg[i1][0] * a
            gcy = lg[i0][1] * (1.0 - a) + lg[i1][1] * a
            ghx = lg[i0][2] * (1.0 - a) + lg[i1][2] * a
            ghy = lg[i0][3] * (1.0 - a) + lg[i1][3] * a
            sx = max(0.92, (bhx + margin) / ghx)
            if z < z_foot_preserve:
                # Preserve sculpted boot toe/heel shape below the ankle while centering X on the foot.
                foot_t = max(0.0, min(1.0, z / max(z_foot_preserve, 1e-4)))
                sy_shin = max(0.92, (bhy + margin) / ghy)
                v.co.x = bcx + (v.co.x - gcx) * sx
                y_shin = bcy + (v.co.y - gcy) * sy_shin
                y_foot = v.co.y + ankle_dy[side]
                v.co.y = y_foot * (1.0 - foot_t) + y_shin * foot_t
            else:
                sy = max(0.92, (bhy + margin) / ghy)
                v.co.x = bcx + (v.co.x - gcx) * sx
                v.co.y = bcy + (v.co.y - gcy) * sy

    if is_boots:
        min_z_now = min(v.co.z for v in g_verts)
        for v in g_verts:
            v.co.z = max(0.0, v.co.z - min_z_now)

    gear_obj.data.update()
    solidify_and_voxel_fuse(gear_obj, thickness=0.0052, voxel_size=0.0031)


def trim_sleeves_at_wrist(gear_obj, landmarks):
    """Deletes sleeve geometry extending past the wrist joint so hands stay uncovered."""
    bm = bmesh.new()
    bm.from_mesh(gear_obj.data)
    bm.faces.ensure_lookup_table()
    to_del = []
    # Keep torso/skirt inside |x| < 0.148 untouched; trim all outer sleeve geometry cleanly
    # along the forearm wrist plane (including hanging bell cuffs) with no Z-cutoff notch.
    skirt_half_x = 0.148
    for side, sign in (("l", 1.0), ("r", -1.0)):
        el = landmarks[f"forearm_{side}"]
        wr = landmarks[f"hand_{side}"]
        axis = (wr - el)
        arm_len = max(axis.length, 1e-4)
        u = axis / arm_len
        # Stop sleeve cuff 2.0 cm proximal to wrist joint along forearm axis so forearm stays
        # covered while hands remain completely uncovered.
        max_proj = arm_len - 0.020
        for f in bm.faces:
            c = f.calc_center_median()
            if c.x * sign < skirt_half_x or c.z < 0.22:
                continue
            proj = (c - el).dot(u)
            if proj > max_proj:
                to_del.append(f)
    if to_del:
        unique_del = list(set(to_del))
        bmesh.ops.delete(bm, geom=unique_del, context="FACES")
        loose = [v for v in bm.verts if not v.link_faces]
        if loose:
            bmesh.ops.delete(bm, geom=loose, context="VERTS")
        # Drop any disconnected hanging sleeve-tip islands separated by the cut.
        bm.verts.ensure_lookup_table()
        vis = set()
        islands = []
        for v in bm.verts:
            if v.index in vis:
                continue
            st = [v]
            vis.add(v.index)
            comp = []
            while st:
                cur = st.pop()
                comp.append(cur)
                for e in cur.link_edges:
                    nb = e.other_vert(cur)
                    if nb.index not in vis:
                        vis.add(nb.index)
                        st.append(nb)
            islands.append(comp)
        if len(islands) > 1:
            islands.sort(key=len, reverse=True)
            drop_verts = [v for comp in islands[1:] for v in comp]
            if drop_verts:
                bmesh.ops.delete(bm, geom=drop_verts, context="VERTS")
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.to_mesh(gear_obj.data)
        gear_obj.data.update()
        print(f"  Trimmed {len(unique_del)} sleeve-tip faces proximal to wrist joints")
    bm.free()


def conform_gloves_to_hands(gear_obj, landmarks, ref_body_obj):
    """Mounts a two-island upright glove pair (island x<0 = left hand, island x>0 = right hand,
    fingers +Z, palm +Y, inner thumbs) onto the reference body's A-pose forearms and hands."""
    bm = bmesh.new()
    bm.from_mesh(gear_obj.data)
    bm.verts.ensure_lookup_table()
    vis = set()
    islands = []
    for v in bm.verts:
        if v.index in vis:
            continue
        st = [v]
        vis.add(v.index)
        idxs = []
        while st:
            cur = st.pop()
            idxs.append(cur.index)
            for e in cur.link_edges:
                nb = e.other_vert(cur)
                if nb.index not in vis:
                    vis.add(nb.index)
                    st.append(nb)
        islands.append(idxs)
    bm.free()

    islands.sort(key=len, reverse=True)
    if len(islands) < 2:
        raise RuntimeError(f"Expected 2 glove islands for --conform-gloves, found {len(islands)}")
    two = islands[:2]
    # Island with smaller mean X is the left hand (back facing -Y, thumb on +X); larger mean X is right hand.
    two.sort(key=lambda idxs: sum(gear_obj.data.vertices[i].co.x for i in idxs) / len(idxs))
    left_idxs, right_idxs = two[0], two[1]

    verts = gear_obj.data.vertices
    for side, sign, idxs in (("l", 1.0, left_idxs), ("r", -1.0, right_idxs)):
        el = landmarks[f"forearm_{side}"]
        wr = landmarks[f"hand_{side}"]
        tip = landmarks[f"hand_tip_{side}"]
        # Measure actual body hand tip extent along forearm->hand axis for exact finger coverage.
        axis_raw = tip - el
        e_finger = axis_raw.normalized()
        body_hand_pts = [
            v.co for v in ref_body_obj.data.vertices if v.co.x * sign >= abs(wr.x) - 0.015 and v.co.z > 0.42
        ]
        if body_hand_pts:
            tip_proj = max((p - wr).dot(e_finger) for p in body_hand_pts) + 0.013
        else:
            tip_proj = (tip - wr).length + 0.014

        # In A-pose, thumb points forward (-Y); orthogonalize against e_finger.
        fwd = Vector((0.0, -1.0, 0.0))
        e_thumb = (fwd - e_finger * fwd.dot(e_finger)).normalized()
        if side == "l":
            # Left glove local: +X = thumb, +Y = palm (down-inward), +Z = fingers.
            e_x = e_thumb
            e_y = e_finger.cross(e_x).normalized()
            if e_y.z > 0.0:
                e_y = -e_y
                e_x = e_y.cross(e_finger).normalized()
        else:
            # Right glove local: -X = thumb (+X = pinky), +Y = palm (down-inward), +Z = fingers.
            e_x = -e_thumb
            e_y = e_finger.cross(e_x).normalized()
            if e_y.z > 0.0:
                e_y = -e_y
                e_x = e_y.cross(e_finger).normalized()

        pts = [verts[i].co.copy() for i in idxs]
        zs = [p.z for p in pts]
        zmin, zmax = min(zs), max(zs)
        zspan = max(zmax - zmin, 1e-4)
        # Wrist seam sits at ~48% up the gauntlet from cuff bottom to fingertip.
        z_wrist_raw = zmin + 0.48 * zspan
        hand_len_raw = max(zmax - z_wrist_raw, 1e-4)
        scale_len = tip_proj / hand_len_raw

        # Center X/Y of the wrist ring on the raw glove.
        wrist_ring = [p for p in pts if abs(p.z - z_wrist_raw) <= 0.08 * zspan]
        if wrist_ring:
            cx = 0.5 * (min(p.x for p in wrist_ring) + max(p.x for p in wrist_ring))
            cy = 0.5 * (min(p.y for p in wrist_ring) + max(p.y for p in wrist_ring))
        else:
            cx = sum(p.x for p in pts) / len(pts)
            cy = sum(p.y for p in pts) / len(pts)

        # Keep gloves sleek and form-fitting while cleanly enclosing palms, thumbs, and wrists.
        scale_width = scale_len * 1.05
        scale_thick = scale_len * 1.14
        for i in idxs:
            p = verts[i].co
            lx = (p.x - cx) * scale_width
            ly = (p.y - cy) * scale_thick
            lz = (p.z - z_wrist_raw) * scale_len
            verts[i].co = wr + e_x * lx + e_y * ly + e_finger * lz

    gear_obj.data.update()
    print(f"  Conformed 2 glove islands ({len(left_idxs)}L / {len(right_idxs)}R verts) onto A-pose hands")


def conform_waist_belt(gear_obj, landmarks, ref_body_obj, margin=0.0175, sharp_tailored=False):
    """Conforms an upright oval belt ring tightly around the reference body's waist cross-section
    while preserving the sculpted buckle and side pouch."""
    if ref_body_obj is None:
        return
    if len(gear_obj.data.polygons) > 30000:
        bpy.ops.object.select_all(action="DESELECT")
        gear_obj.select_set(True)
        bpy.context.view_layer.objects.active = gear_obj
        pre = gear_obj.modifiers.new(name="PreThinBelt", type="DECIMATE")
        pre.ratio = 25000.0 / float(len(gear_obj.data.polygons))
        bpy.ops.object.modifier_apply(modifier=pre.name)

    z_belt = landmarks["z_waist"] - 0.055
    body_sl = [
        v.co
        for v in ref_body_obj.data.vertices
        if abs(v.co.z - z_belt) <= 0.045 and abs(v.co.x) < 0.145
    ]
    if not body_sl:
        return
    b_cx = 0.5 * (min(p.x for p in body_sl) + max(p.x for p in body_sl))
    b_cy = 0.5 * (min(p.y for p in body_sl) + max(p.y for p in body_sl))
    b_hx = max(0.5 * (max(p.x for p in body_sl) - min(p.x for p in body_sl)), 0.065)
    b_hy = max(0.5 * (max(p.y for p in body_sl) - min(p.y for p in body_sl)), 0.050)

    # Measure inner ring radius of the belt (excluding protruding front buckle/side pouch via 75th percentile).
    g_verts = gear_obj.data.vertices
    xs = [v.co.x for v in g_verts]
    ys = [v.co.y for v in g_verts]
    g_cx = 0.5 * (min(xs) + max(xs))
    g_cy = 0.5 * (min(ys) + max(ys))
    abs_x = sorted(abs(v.co.x - g_cx) for v in g_verts)
    abs_y = sorted(abs(v.co.y - g_cy) for v in g_verts)
    g_hx = max(abs_x[int(len(abs_x) * 0.78)], 0.05)
    g_hy = max(abs_y[int(len(abs_y) * 0.78)], 0.05)

    eff_margin = 0.0072 if sharp_tailored else margin
    sx = (b_hx + eff_margin) / g_hx
    sy = (b_hy + eff_margin) / g_hy
    for v in g_verts:
        v.co.x = b_cx + (v.co.x - g_cx) * sx
        v.co.y = b_cy + (v.co.y - g_cy) * sy
    gear_obj.data.update()
    if sharp_tailored:
        solidify_and_voxel_fuse(gear_obj, thickness=0.0018, voxel_size=0.0016)
    else:
        solidify_and_voxel_fuse(gear_obj, thickness=0.0022, voxel_size=0.0018)


def enforce_body_clearance(gear_obj, ref_body_obj, clearance):
    """Pushes any gear vertex closer than `clearance` outside `ref_body_obj` surface."""
    if ref_body_obj is None or clearance <= 0.0:
        return
    bm_body = bmesh.new()
    bm_body.from_mesh(ref_body_obj.data)
    bvh = BVHTree.FromBMesh(bm_body)
    pushed = 0
    for v in gear_obj.data.vertices:
        loc, nrm, _, dist = bvh.find_nearest(v.co)
        if loc is None or nrm is None or dist > 0.055:
            continue
        signed = (v.co - loc).dot(nrm)
        if signed < clearance:
            v.co = loc + nrm * clearance
            pushed += 1
    bm_body.free()
    if pushed:
        bm = bmesh.new()
        bm.from_mesh(gear_obj.data)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.to_mesh(gear_obj.data)
        bm.free()
        gear_obj.data.update()
        print(f"  Enforced body clearance ({clearance:.4f}) on {gear_obj.name}: pushed {pushed} verts")


def transfer_body_weights_to_gear(mesh_obj, ref_body_obj, arm_obj, allowed_bones):
    """Transfers exact nearest-surface bone weights from the already-weighted reference body
    onto `mesh_obj`, keeping only `allowed_bones` and isolating torso/skirt from arm bones."""
    if ref_body_obj is None or not ref_body_obj.vertex_groups:
        assign_gear_weights(mesh_obj, arm_obj, allowed_bones)
        return

    mesh_obj.vertex_groups.clear()
    for vg in ref_body_obj.vertex_groups:
        mesh_obj.vertex_groups.new(name=vg.name)

    bpy.ops.object.select_all(action="DESELECT")
    mesh_obj.select_set(True)
    bpy.context.view_layer.objects.active = mesh_obj
    dt = mesh_obj.modifiers.new(name="TransferBodyWeights", type="DATA_TRANSFER")
    dt.object = ref_body_obj
    dt.use_vert_data = True
    dt.data_types_verts = {"VGROUP_WEIGHTS"}
    dt.vert_mapping = "POLYINTERP_NEAREST"
    bpy.ops.object.modifier_apply(modifier=dt.name)

    allowed_set = set(allowed_bones)
    arm_bones = {
        "upper_arm_l",
        "forearm_l",
        "hand_l",
        "upper_arm_r",
        "forearm_r",
        "hand_r",
    }
    is_arm_only_slot = allowed_set.issubset(arm_bones | {"chest"}) and ("hips" not in allowed_set)
    vg_by_idx = {vg.index: vg.name for vg in mesh_obj.vertex_groups}

    # Filter transferred weights to allowed_bones + isolate torso core/skirt from arm lowering.
    filtered = []
    for v in mesh_obj.data.vertices:
        in_torso_core = (not is_arm_only_slot) and (
            abs(v.co.x) < 0.105
            or (v.co.z < 0.635 and abs(v.co.x) < 0.155)
            or (v.co.z < 0.560 and abs(v.co.x) < 0.240)
        )
        pairs = []
        for g in v.groups:
            bname = vg_by_idx.get(g.group)
            if bname not in allowed_set or g.weight <= 1e-5:
                continue
            if in_torso_core and bname in arm_bones:
                continue
            pairs.append((bname, float(g.weight)))
        if not pairs:
            fallback = "hips" if "hips" in allowed_set else allowed_bones[0]
            pairs = [(fallback, 1.0)]
        total = sum(w for _, w in pairs)
        filtered.append([(bn, w / total) for bn, w in pairs])

    mesh_obj.vertex_groups.clear()
    for bname in allowed_bones:
        mesh_obj.vertex_groups.new(name=bname)
    for vi, pairs in enumerate(filtered):
        for bname, w in pairs:
            mesh_obj.vertex_groups[bname].add([vi], w, "REPLACE")
    print(f"  Transferred exact surface body weights onto {mesh_obj.name}")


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

    is_arm_only_slot = set(allowed_bones).issubset(
        {"upper_arm_l", "forearm_l", "hand_l", "upper_arm_r", "forearm_r", "hand_r", "chest"}
    ) and ("hips" not in allowed_bones)

    for v in mesh_obj.data.vertices:
        in_torso_core = (not is_arm_only_slot) and (
            abs(v.co.x) < 0.108 or (v.co.z < 0.635 and abs(v.co.x) < 0.145)
        )
        scored = []
        for bname, a, b in segments:
            if bname.endswith("_l") and v.co.x < -0.015:
                continue
            if bname.endswith("_r") and v.co.x > 0.015:
                continue
            if in_torso_core and bname in (
                "upper_arm_l",
                "forearm_l",
                "hand_l",
                "upper_arm_r",
                "forearm_r",
                "hand_r",
            ):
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
    if args.auto_upright:
        align_mesh_upright(gear_src)
    if args.flip_vertical:
        for v in gear_src.data.vertices:
            v.co.y = -v.co.y
            v.co.z = -v.co.z
        gear_src.data.update()
    use_socket_space = is_glb_out or args.socket_local
    allowed_bones, zone_id = fit_gear_to_slot(
        gear_src,
        args.slot,
        landmarks,
        args.scale_adjust,
        args.depth_scale,
        offset_vals,
        args.grip_ratio,
        for_socket_glb=use_socket_space,
        ref_height_m=ref_height,
    )
    if args.open_front_cloak and args.slot == "back":
        carve_open_front_cloak(gear_src, landmarks)
    if args.trim_sleeves_at_wrist:
        trim_sleeves_at_wrist(gear_src, landmarks)
    # Pre-thin ultra-dense 400k-tri scans once before slice conforming / arm posing.
    if (args.conform_torso or abs(args.arm_lift_deg) > 1e-4) and len(gear_src.data.polygons) > 30000:
        bpy.ops.object.select_all(action="DESELECT")
        gear_src.select_set(True)
        bpy.context.view_layer.objects.active = gear_src
        pre = gear_src.modifiers.new(name="PreThinTorso", type="DECIMATE")
        pre.ratio = 25000.0 / float(len(gear_src.data.polygons))
        bpy.ops.object.modifier_apply(modifier=pre.name)

    # 1. Conform torso slices (and un-pitch forward scan tilt) BEFORE lifting sleeves.
    if args.conform_torso:
        strip_inner_torso_shell_and_conform(
            gear_src,
            ref_body_obj,
            has_sleeves=(args.slot in ("sleeved_tunic", "robe")),
            sharp_tailored=args.sharp_tailored,
        )
    # 2. Lift relaxed sleeves/pauldrons to A-pose BEFORE solidify + voxel-fusing.
    if abs(args.arm_lift_deg) > 1e-4:
        lift_outer_arms_to_apose(
            gear_src,
            landmarks,
            ref_body_obj,
            args.arm_lift_deg,
            is_sleeved=(args.slot == "sleeved_tunic"),
            sharp_tailored=args.sharp_tailored,
        )
    # 3. Solidify + voxel-fuse hollow torso/leg/pauldron/belt shells after posing.
    #    In --sharp-tailored mode, use an ultra-thin fine leather fuse (2.2 mm shell, 2.0 mm voxels)
    #    so double-walled scans become 100% watertight without losing crisp collars, belts, or waistlines.
    if args.conform_torso:
        if args.sharp_tailored:
            solidify_and_voxel_fuse(gear_src, thickness=0.0024, voxel_size=0.0021)
        else:
            solidify_and_voxel_fuse(gear_src, thickness=0.0058, voxel_size=0.0033)
    if args.conform_legs:
        is_boots = args.slot in ("feet", "thigh_boots")
        if args.slot == "thigh_boots":
            leg_margin = 0.0150
        elif args.slot == "feet":
            leg_margin = 0.0135
        else:
            leg_margin = 0.0085
        conform_leg_slices(gear_src, landmarks, ref_body_obj, is_boots=is_boots, margin=leg_margin)
    if args.conform_gloves:
        conform_gloves_to_hands(gear_src, landmarks, ref_body_obj)
    if args.conform_waist:
        conform_waist_belt(
            gear_src, landmarks, ref_body_obj, sharp_tailored=args.sharp_tailored
        )
    if (
        args.voxel_fuse
        and not args.sharp_tailored
        and not args.conform_torso
        and not args.conform_legs
        and not args.conform_waist
    ):
        solidify_and_voxel_fuse(gear_src, thickness=0.0058, voxel_size=0.0033)

    use_sym = not args.no_symmetry
    lod0_obj = humanoid_baker.duplicate_and_decimate(
        gear_src, "gear_lod0", args.lod0_tris, use_symmetry=use_sym
    )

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

    if args.socket_local:
        lod1_obj = humanoid_baker.duplicate_and_decimate(
            gear_src, "gear_lod1", args.lod1_tris, use_symmetry=use_sym
        )
        bpy.data.objects.remove(gear_src, do_unlink=True)
        for obj in (lod0_obj, lod1_obj):
            obj.vertex_groups.clear()
            vg = obj.vertex_groups.new(name="root")
            vg.add([v.index for v in obj.data.vertices], 1.0, "REPLACE")
        bone_records = [
            (
                "root",
                -1,
                Vector((0.0, 0.0, 0.0)),
                Quaternion((1.0, 0.0, 0.0, 0.0)),
                Quaternion((1.0, 0.0, 0.0, 0.0)),
            )
        ]
        lod0_data = extract_gear_lod(lod0_obj, humanoid_baker.ZONE_SKIN)
        lod1_data = extract_gear_lod(lod1_obj, humanoid_baker.ZONE_SKIN)
        humanoid_baker.write_ahmt(args.output, ref_height, bone_records, [lod0_data, lod1_data])
        return

    arm_obj = humanoid_baker.build_armature(landmarks)
    bone_records = humanoid_baker.compute_acrux_bones(landmarks)

    lod1_obj = humanoid_baker.duplicate_and_decimate(
        gear_src, "gear_lod1", args.lod1_tris, use_symmetry=use_sym
    )
    bpy.data.objects.remove(gear_src, do_unlink=True)

    enforce_body_clearance(lod0_obj, ref_body_obj, args.body_clearance)
    enforce_body_clearance(lod1_obj, ref_body_obj, args.body_clearance)

    if args.clearance_glb:
        for glb_p in [p.strip() for p in args.clearance_glb.split(",") if p.strip()]:
            before = set(bpy.context.scene.objects)
            bpy.ops.import_scene.gltf(filepath=glb_p)
            added = [o for o in bpy.context.scene.objects if o not in before]
            for o in added:
                if o.type == "MESH" and "gear_lod0" in o.name:
                    enforce_body_clearance(lod0_obj, o, 0.0042)
                    enforce_body_clearance(lod1_obj, o, 0.0042)
            for o in added:
                if o.name in bpy.data.objects:
                    bpy.data.objects.remove(o, do_unlink=True)

    if args.sharp_tailored and ref_body_obj is not None:
        humanoid_baker.bind_with_auto_weights(ref_body_obj, arm_obj, landmarks)
        transfer_body_weights_to_gear(lod0_obj, ref_body_obj, arm_obj, allowed_bones)
        transfer_body_weights_to_gear(lod1_obj, ref_body_obj, arm_obj, allowed_bones)
    else:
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
