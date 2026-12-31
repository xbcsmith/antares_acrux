#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""Headless Blender baker for Acrux skinned procedural humanoid templates (.ahmt).

Takes an unrigged or rigged humanoid clay .glb (male/female, any size, A-pose or
T-pose), normalizes orientation (+Y up, +Z forward, feet grounded at Y = 0, unit
height), decimates into LOD0 and LOD1 meshes, detects anatomical landmarks to
build Acrux's canonical 19-bone Biped armature, computes smooth 4-influence skin
weights, bakes vertex-color ambient occlusion, classifies anatomical material
zones (skin, upper outfit, lower outfit, boots/belt trim), and writes a compact
little-endian .ahmt binary template for embedding in acrux-terrain.

Usage:
    /Applications/Blender.app/Contents/MacOS/Blender --background \\
        --python scripts/bake_humanoid_template.py -- \\
        --input temp/humanoid_female_5_rigged.glb \\
        --output crates/acrux-terrain/assets/humanoid_templates/female_regular.ahmt \\
        --lod0-tris 2000 --lod1-tris 700
"""

import argparse
import math
import os
import struct
import sys

import bmesh
import bpy
from mathutils import Matrix, Quaternion, Vector

MAGIC = b"AHMT"
FORMAT_VERSION = 1

# Canonical Acrux Biped skeleton order matching ProceduralModelSpec::expected_bone_names().
CANONICAL_BONES = [
    ("root", None),
    ("hips", "root"),
    ("spine", "hips"),
    ("chest", "spine"),
    ("neck", "chest"),
    ("head", "neck"),
    ("back", "chest"),
    ("upper_arm_l", "chest"),
    ("forearm_l", "upper_arm_l"),
    ("hand_l", "forearm_l"),
    ("upper_arm_r", "chest"),
    ("forearm_r", "upper_arm_r"),
    ("hand_r", "forearm_r"),
    ("thigh_l", "hips"),
    ("shin_l", "thigh_l"),
    ("foot_l", "shin_l"),
    ("thigh_r", "hips"),
    ("shin_r", "thigh_r"),
    ("foot_r", "shin_r"),
]

BONE_INDEX = {name: i for i, (name, _) in enumerate(CANONICAL_BONES)}

# Anatomical material zone IDs written per vertex.
ZONE_SKIN = 0
ZONE_UPPER_OUTFIT = 1
ZONE_LOWER_OUTFIT = 2
ZONE_BOOTS_TRIM = 3


def parse_args():
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []
    parser = argparse.ArgumentParser(description="Bake .glb humanoid into Acrux .ahmt template")
    parser.add_argument("--input", required=True, help="Input humanoid .glb path")
    parser.add_argument("--output", required=True, help="Output .ahmt template path")
    parser.add_argument("--lod0-tris", type=int, default=2000, help="Target LOD0 triangle count")
    parser.add_argument("--lod1-tris", type=int, default=700, help="Target LOD1 triangle count")
    parser.add_argument(
        "--export-debug-glb",
        default="",
        help="Optional path to export the normalized, decimated, rigged LOD0 .glb for inspection",
    )
    return parser.parse_args(argv)


def clear_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def import_and_join_mesh(glb_path):
    bpy.ops.import_scene.gltf(filepath=glb_path)
    meshes = [obj for obj in bpy.context.scene.objects if obj.type == "MESH"]
    if not meshes:
        raise RuntimeError(f"No mesh objects found in {glb_path}")

    bpy.ops.object.select_all(action="DESELECT")
    for obj in meshes:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = meshes[0]
    if len(meshes) > 1:
        bpy.ops.object.join()
    mesh_obj = bpy.context.active_object

    # Unparent from any imported empties/armatures while keeping world transform.
    bpy.ops.object.parent_clear(type="CLEAR_KEEP_TRANSFORM")
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)

    # Remove all other non-mesh objects (imported armatures, cameras, lights, empties).
    for obj in list(bpy.context.scene.objects):
        if obj != mesh_obj:
            bpy.data.objects.remove(obj, do_unlink=True)

    # Strip materials and vertex groups to start clean.
    mesh_obj.data.materials.clear()
    mesh_obj.vertex_groups.clear()

    # Remove loose vertices/edges and duplicate vertices.
    bm = bmesh.new()
    bm.from_mesh(mesh_obj.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh_obj.data)
    bm.free()
    mesh_obj.data.update()
    return mesh_obj


def normalize_mesh(mesh_obj):
    """Centers X/Y, grounds Z=0, enforces -Y forward (glTF +Z), and scales height to 1.0.

    Returns the original reference height in meters.
    """
    verts = mesh_obj.data.vertices
    zs = [v.co.z for v in verts]
    z_min, z_max = min(zs), max(zs)
    ref_height = z_max - z_min
    if ref_height < 1e-4:
        raise RuntimeError("Degenerate mesh height")

    # Detect facing direction from feet (bottom 5% of height).
    # In Blender Z-up, glTF +Z forward corresponds to Blender -Y forward.
    foot_band = [v.co.y for v in verts if v.co.z <= z_min + 0.05 * ref_height]
    if foot_band:
        y_mid_all = sum(v.co.y for v in verts) / len(verts)
        foot_min_y = min(foot_band) - y_mid_all
        foot_max_y = max(foot_band) - y_mid_all
        # If toes stick further toward +Y than -Y, rotate 180 deg around Z so toes face -Y.
        if abs(foot_max_y) > abs(foot_min_y) * 1.05:
            mesh_obj.rotation_euler = (0.0, 0.0, math.pi)
            bpy.context.view_layer.objects.active = mesh_obj
            bpy.ops.object.transform_apply(location=False, rotation=True, scale=False)

    # Compute centering and unit-height normalization.
    verts = mesh_obj.data.vertices
    zs = [v.co.z for v in verts]
    z_min, z_max = min(zs), max(zs)
    ref_height = z_max - z_min

    # Center X using torso/pelvis core vertices so asymmetric hands do not bias center.
    core = [
        v.co
        for v in verts
        if z_min + 0.40 * ref_height <= v.co.z <= z_min + 0.80 * ref_height
        and abs(v.co.x) < 0.18 * ref_height
    ]
    cx = sum(p.x for p in core) / len(core) if core else 0.0
    cy = sum(p.y for p in core) / len(core) if core else 0.0

    inv_h = 1.0 / ref_height
    for v in verts:
        v.co.x = (v.co.x - cx) * inv_h
        v.co.y = (v.co.y - cy) * inv_h
        v.co.z = (v.co.z - z_min) * inv_h
    mesh_obj.data.update()
    return ref_height


def detect_landmarks(mesh_obj):
    """Detects canonical humanoid joint positions in Blender unit-height coordinates.

    Blender coordinates: +X left, -Y forward, +Z up in [0.0, 1.0].
    """
    pts = [v.co.copy() for v in mesh_obj.data.vertices]

    # 1. Crotch height: scan upward from 0.34 to 0.58 for the first slice bridging |x| < 0.018.
    z_crotch = 0.48
    for step in range(34, 59):
        z0 = step * 0.01
        z1 = z0 + 0.012
        sl = [p for p in pts if z0 <= p.z < z1]
        bridge = [p for p in sl if abs(p.x) < 0.018]
        if len(bridge) >= 8:
            z_crotch = z0
            break

    z_hips = min(max(z_crotch + 0.04, 0.46), 0.56)

    # 2. Neck height: narrowest central X width between 0.80 and 0.90.
    best_neck_w = 1e9
    z_neck = 0.855
    for step in range(80, 91):
        z0 = step * 0.01
        z1 = z0 + 0.015
        sl = [p for p in pts if z0 <= p.z < z1 and abs(p.x) < 0.14]
        if len(sl) < 6:
            continue
        w = max(p.x for p in sl) - min(p.x for p in sl)
        if w < best_neck_w:
            best_neck_w = w
            z_neck = z0 + 0.0075

    z_head = min(z_neck + 0.032, 0.91)

    # 3. Waist height: narrowest torso X width between z_hips+0.04 and z_neck-0.10.
    best_waist_w = 1e9
    z_waist = 0.65
    waist_lo = int((z_hips + 0.05) * 100)
    waist_hi = int((z_neck - 0.11) * 100)
    for step in range(waist_lo, max(waist_lo + 1, waist_hi)):
        z0 = step * 0.01
        z1 = z0 + 0.02
        sl = [p for p in pts if z0 <= p.z < z1 and abs(p.x) < 0.14]
        if len(sl) < 6:
            continue
        w = max(p.x for p in sl) - min(p.x for p in sl)
        if w < best_waist_w:
            best_waist_w = w
            z_waist = z0 + 0.01

    z_spine = z_hips + (z_waist - z_hips) * 0.45
    z_chest = z_waist + (z_neck - z_waist) * 0.35

    def mean_y_core(z_center, half_band=0.025, max_x=0.10):
        sl = [p.y for p in pts if abs(p.z - z_center) <= half_band and abs(p.x) <= max_x]
        return sum(sl) / len(sl) if sl else 0.0

    y_hips = mean_y_core(z_hips)
    y_spine = mean_y_core(z_spine)
    y_chest = mean_y_core(z_chest)
    y_neck = mean_y_core(z_neck, 0.02, 0.06)
    y_head = mean_y_core(z_head + 0.03, 0.03, 0.08)

    # Back socket sits just behind the upper chest (+Y is back in Blender).
    upper_chest_y = [
        p.y for p in pts if abs(p.z - (z_neck - 0.08)) <= 0.03 and abs(p.x) <= 0.08
    ]
    y_back = (max(upper_chest_y) + 0.005) if upper_chest_y else (y_chest + 0.065)
    z_back = z_neck - 0.07

    # 4. Legs (symmetric left +X / right -X).
    def leg_center(z_center, half_band=0.025):
        sl = [p for p in pts if abs(p.z - z_center) <= half_band and p.x > 0.01]
        if not sl:
            return 0.055, 0.0
        return sum(p.x for p in sl) / len(sl), sum(p.y for p in sl) / len(sl)

    x_thigh, y_thigh = leg_center(z_crotch - 0.02, 0.03)
    z_thigh = z_crotch + 0.01
    z_knee = z_crotch * 0.55
    x_knee, y_knee = leg_center(z_knee, 0.025)
    z_ankle = 0.048
    x_ankle, y_ankle = leg_center(0.07, 0.025)

    foot_pts = [p for p in pts if p.z <= 0.045 and p.x > 0.01]
    y_toe = min(p.y for p in foot_pts) if foot_pts else (y_ankle - 0.08)

    # 5. Arms (symmetric left +X / right -X, works for A-pose and T-pose).
    upper_pts = [p for p in pts if p.z > 0.35 and p.x > 0.0]
    x_tip = max(p.x for p in upper_pts) if upper_pts else 0.36

    # Shoulder X sits just outside the upper ribcage / inner deltoid.
    x_shoulder = min(max(best_waist_w * 0.78, 0.092), x_tip * 0.33)
    arm_span = max(x_tip - x_shoulder, 0.12)
    x_elbow = x_shoulder + arm_span * 0.37
    x_wrist = x_shoulder + arm_span * 0.71
    x_hand_tip = x_shoulder + arm_span * 0.90

    def arm_sample(x_center, half_band=0.022):
        sl = [p for p in pts if abs(p.x - x_center) <= half_band and p.z > 0.38]
        if not sl:
            return x_center, y_chest, z_neck - 0.06
        # Keep the upper-body arm cluster (filter out hips if x is close to torso).
        z_hi = max(p.z for p in sl)
        arm_sl = [p for p in sl if p.z >= z_hi - 0.13]
        if not arm_sl:
            arm_sl = sl
        return (
            x_center,
            sum(p.y for p in arm_sl) / len(arm_sl),
            sum(p.z for p in arm_sl) / len(arm_sl),
        )

    _, y_sh, z_sh = arm_sample(x_shoulder + 0.015, 0.02)
    # Shoulder joint sits slightly below the deltoid top and aligned with upper chest.
    z_sh = min(z_sh, z_neck - 0.065)
    _, y_el, z_el = arm_sample(x_elbow, 0.022)
    _, y_wr, z_wr = arm_sample(x_wrist, 0.020)
    _, y_ht, z_ht = arm_sample(x_hand_tip, 0.025)

    landmarks = {
        "root": Vector((0.0, 0.0, 0.0)),
        "hips": Vector((0.0, y_hips, z_hips)),
        "spine": Vector((0.0, y_spine, z_spine)),
        "chest": Vector((0.0, y_chest, z_chest)),
        "neck": Vector((0.0, y_neck, z_neck)),
        "head": Vector((0.0, y_head, z_head)),
        "back": Vector((0.0, y_back, z_back)),
        "upper_arm_l": Vector((x_shoulder, y_sh, z_sh)),
        "forearm_l": Vector((x_elbow, y_el, z_el)),
        "hand_l": Vector((x_wrist, y_wr, z_wr)),
        "hand_tip_l": Vector((x_hand_tip, y_ht, z_ht)),
        "upper_arm_r": Vector((-x_shoulder, y_sh, z_sh)),
        "forearm_r": Vector((-x_elbow, y_el, z_el)),
        "hand_r": Vector((-x_wrist, y_wr, z_wr)),
        "hand_tip_r": Vector((-x_hand_tip, y_ht, z_ht)),
        "thigh_l": Vector((x_thigh, y_thigh, z_thigh)),
        "shin_l": Vector((x_knee, y_knee, z_knee)),
        "foot_l": Vector((x_ankle, y_ankle, z_ankle)),
        "toe_l": Vector((x_ankle, y_toe, 0.015)),
        "thigh_r": Vector((-x_thigh, y_thigh, z_thigh)),
        "shin_r": Vector((-x_knee, y_knee, z_knee)),
        "foot_r": Vector((-x_ankle, y_ankle, z_ankle)),
        "toe_r": Vector((-x_ankle, y_toe, 0.015)),
        "z_waist": z_waist,
        "z_crotch": z_crotch,
        "z_neck": z_neck,
        "z_ankle": z_ankle,
        "z_knee": z_knee,
        "x_wrist": x_wrist,
    }
    return landmarks


def build_armature(landmarks):
    arm_data = bpy.data.armatures.new("AcruxBipedArmature")
    arm_obj = bpy.data.objects.new("AcruxBipedArmature", arm_data)
    bpy.context.collection.objects.link(arm_obj)
    bpy.context.view_layer.objects.active = arm_obj
    bpy.ops.object.mode_set(mode="EDIT")

    eb = arm_data.edit_bones
    created = {}

    def add_bone(name, head, tail, parent_name=None, deform=True):
        b = eb.new(name)
        b.head = head.copy()
        delta = tail - head
        if delta.length < 1e-4:
            b.tail = head + Vector((0.0, 0.0, 0.04))
        else:
            b.tail = tail.copy()
        b.use_deform = deform
        if parent_name is not None:
            b.parent = created[parent_name]
        created[name] = b

    add_bone("root", landmarks["root"], landmarks["root"] + Vector((0, 0, 0.06)), None, deform=False)
    add_bone("hips", landmarks["hips"], landmarks["spine"], "root", deform=True)
    add_bone("spine", landmarks["spine"], landmarks["chest"], "hips", deform=True)
    add_bone("chest", landmarks["chest"], landmarks["neck"], "spine", deform=True)
    add_bone("neck", landmarks["neck"], landmarks["head"], "chest", deform=True)
    add_bone("head", landmarks["head"], Vector((0.0, landmarks["head"].y, 1.0)), "neck", deform=True)
    add_bone(
        "back",
        landmarks["back"],
        landmarks["back"] + Vector((0.0, 0.04, 0.0)),
        "chest",
        deform=False,
    )

    for s in ("l", "r"):
        add_bone(f"upper_arm_{s}", landmarks[f"upper_arm_{s}"], landmarks[f"forearm_{s}"], "chest", deform=True)
        add_bone(f"forearm_{s}", landmarks[f"forearm_{s}"], landmarks[f"hand_{s}"], f"upper_arm_{s}", deform=True)
        add_bone(f"hand_{s}", landmarks[f"hand_{s}"], landmarks[f"hand_tip_{s}"], f"forearm_{s}", deform=True)
        add_bone(f"thigh_{s}", landmarks[f"thigh_{s}"], landmarks[f"shin_{s}"], "hips", deform=True)
        add_bone(f"shin_{s}", landmarks[f"shin_{s}"], landmarks[f"foot_{s}"], f"thigh_{s}", deform=True)
        add_bone(f"foot_{s}", landmarks[f"foot_{s}"], landmarks[f"toe_{s}"], f"shin_{s}", deform=True)

    bpy.ops.object.mode_set(mode="OBJECT")
    return arm_obj


def duplicate_and_decimate(src_obj, name, target_tris, use_symmetry=True):
    dup = src_obj.copy()
    dup.data = src_obj.data.copy()
    dup.name = name
    bpy.context.collection.objects.link(dup)

    bpy.ops.object.select_all(action="DESELECT")
    dup.select_set(True)
    bpy.context.view_layer.objects.active = dup

    # Triangulate first so triangle count and decimate ratio are exact.
    tri_mod = dup.modifiers.new(name="Triangulate", type="TRIANGULATE")
    bpy.ops.object.modifier_apply(modifier=tri_mod.name)

    for _ in range(4):
        current_tris = len(dup.data.polygons)
        if current_tris <= int(target_tris * 1.12):
            break
        ratio = max(0.02, min(1.0, float(target_tris) / float(current_tris)))
        dec = dup.modifiers.new(name="Decimate", type="DECIMATE")
        dec.decimate_type = "COLLAPSE"
        dec.ratio = ratio
        dec.use_collapse_triangulate = True
        dec.use_symmetry = use_symmetry
        if use_symmetry:
            dec.symmetry_axis = "X"
        bpy.ops.object.modifier_apply(modifier=dec.name)
        if len(dup.data.polygons) >= current_tris:
            break

    # Clean up degenerate faces and recompute smooth outward normals.
    bm = bmesh.new()
    bm.from_mesh(dup.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(dup.data)
    bm.free()

    for poly in dup.data.polygons:
        poly.use_smooth = True
    dup.data.update()
    return dup


def bisect_clothing_seams(mesh_obj, landmarks):
    """Cuts clean anatomical seam edge loops (boots, waist belt, collar, wrists)
    so material zone transitions follow crisp lines rather than jagged decimated edges.
    """
    bm = bmesh.new()
    bm.from_mesh(mesh_obj.data)
    bm.faces.ensure_lookup_table()
    bm.edges.ensure_lookup_table()
    bm.verts.ensure_lookup_table()

    z_waist = landmarks["z_waist"]
    z_neck = landmarks["z_neck"]
    x_shoulder = landmarks["upper_arm_l"].x
    x_elbow = landmarks["forearm_l"].x
    x_wrist = landmarks["x_wrist"]

    def cut_plane(plane_co, plane_no, face_pred):
        bm.faces.ensure_lookup_table()
        sel_faces = [f for f in bm.faces if face_pred(f.calc_center_median())]
        if not sel_faces:
            return
        geom = list(sel_faces)
        edge_set = set()
        vert_set = set()
        for f in sel_faces:
            for e in f.edges:
                edge_set.add(e)
            for v in f.verts:
                vert_set.add(v)
        geom.extend(edge_set)
        geom.extend(vert_set)
        bmesh.ops.bisect_plane(
            bm,
            geom=geom,
            dist=1e-5,
            plane_co=plane_co,
            plane_no=plane_no,
            clear_inner=False,
            clear_outer=False,
        )

    # 1. Boot cuff horizontal seam (only on lower legs).
    cut_plane(
        Vector((0.0, 0.0, 0.175)),
        Vector((0.0, 0.0, 1.0)),
        lambda c: c.z < 0.28,
    )

    # 2. Waist belt bottom and top horizontal seams (only on torso core, avoiding arms/hands).
    belt_center = z_waist - 0.04
    belt_half = 0.022
    torso_max_x = max(x_shoulder * 1.18, 0.13)
    cut_plane(
        Vector((0.0, 0.0, belt_center - belt_half)),
        Vector((0.0, 0.0, 1.0)),
        lambda c: abs(c.x) <= torso_max_x and 0.42 <= c.z <= 0.76,
    )
    cut_plane(
        Vector((0.0, 0.0, belt_center + belt_half)),
        Vector((0.0, 0.0, 1.0)),
        lambda c: abs(c.x) <= torso_max_x and 0.42 <= c.z <= 0.76,
    )

    # 3. Collar / neckline horizontal seam (only around neck/upper torso).
    cut_plane(
        Vector((0.0, 0.0, z_neck - 0.018)),
        Vector((0.0, 0.0, 1.0)),
        lambda c: abs(c.x) <= 0.12 and c.z >= z_neck - 0.10,
    )

    # 4. Left and right sleeve/wrist cuff seams perpendicular to forearm axis.
    for side, sign in (("l", 1.0), ("r", -1.0)):
        el = landmarks[f"forearm_{side}"]
        wr = landmarks[f"hand_{side}"]
        axis = (wr - el)
        if axis.length > 1e-4:
            axis = axis.normalized()
        else:
            axis = Vector((sign, 0.0, 0.0))
        cut_plane(
            wr - axis * 0.006,
            axis,
            lambda c, s=sign: (c.x * s) >= max(x_elbow * 0.85, x_wrist - 0.08) and c.z > 0.35,
        )

    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh_obj.data)
    bm.free()

    for poly in mesh_obj.data.polygons:
        poly.use_smooth = True
    mesh_obj.data.update()


def bind_with_auto_weights(mesh_obj, arm_obj, landmarks):
    bpy.ops.object.select_all(action="DESELECT")
    mesh_obj.select_set(True)
    arm_obj.select_set(True)
    bpy.context.view_layer.objects.active = arm_obj
    try:
        bpy.ops.object.parent_set(type="ARMATURE_AUTO")
    except RuntimeError as exc:
        print(f"Warning: ARMATURE_AUTO failed ({exc}); using geometric fallback weights")
        bpy.ops.object.parent_set(type="ARMATURE_NAME")

    # Build segment lookup for any vertices that bone heat missed.
    deform_segments = []
    for bone in arm_obj.data.bones:
        if not bone.use_deform:
            continue
        deform_segments.append((bone.name, bone.head_local.copy(), bone.tail_local.copy()))

    def point_seg_dist(p, a, b):
        ab = b - a
        len_sq = ab.length_squared
        if len_sq < 1e-8:
            return (p - a).length
        t = max(0.0, min(1.0, (p - a).dot(ab) / len_sq))
        return (p - (a + ab * t)).length

    vg_by_idx = {vg.index: vg.name for vg in mesh_obj.vertex_groups}
    fallback_count = 0
    for v in mesh_obj.data.vertices:
        valid = []
        for g in v.groups:
            name = vg_by_idx.get(g.group)
            if name in BONE_INDEX and g.weight > 1e-5:
                valid.append((name, g.weight))
        if not valid:
            fallback_count += 1
            # Nearest 2 deform bone segments with inverse-distance-squared falloff.
            scored = []
            for bname, a, b in deform_segments:
                # Keep left/right limbs on their own side.
                if bname.endswith("_l") and v.co.x < -0.02:
                    continue
                if bname.endswith("_r") and v.co.x > 0.02:
                    continue
                d = point_seg_dist(v.co, a, b)
                scored.append((d, bname))
            scored.sort(key=lambda item: item[0])
            top = scored[:2]
            inv_w = [(bname, 1.0 / ((d + 0.015) ** 2)) for d, bname in top]
            total = sum(w for _, w in inv_w)
            for bname, w in inv_w:
                vg = mesh_obj.vertex_groups.get(bname) or mesh_obj.vertex_groups.new(name=bname)
                vg.add([v.index], w / total, "REPLACE")

    if fallback_count > 0:
        print(f"  Assigned geometric fallback weights to {fallback_count} vertices on {mesh_obj.name}")


def bl_to_gltf_vec(v):
    """Converts Blender (X left, -Y forward, +Z up) to Acrux/glTF (X left, +Y up, +Z forward)."""
    return Vector((v.x, v.z, -v.y))


def quat_align_neg_y(direction):
    """Computes a roll-free quaternion rotating (0, -1, 0) onto unit `direction` in glTF space."""
    d = direction.normalized()
    # First rotate around Z to align in XY plane, then pitch around X.
    # For (0, -1, 0): Rz(rz) * (0, -1, 0) = (sin(rz), -cos(rz), 0).
    # Then Rx(rx) tilts in local YZ plane. Using shortest-arc quaternion from -Y to d is exact.
    neg_y = Vector((0.0, -1.0, 0.0))
    return neg_y.rotation_difference(d).normalized()


def compute_acrux_bones(landmarks):
    """Computes topological bone bind & standing-rest transforms in Acrux/glTF unit-height space."""
    world_pos = {}
    world_bind_rot = {}
    local_rest_rot = {}

    for name, _ in CANONICAL_BONES:
        world_pos[name] = bl_to_gltf_vec(landmarks[name])
        world_bind_rot[name] = Quaternion((1.0, 0.0, 0.0, 0.0))  # w, x, y, z
        local_rest_rot[name] = Quaternion((1.0, 0.0, 0.0, 0.0))

    # Align arm bones along the actual A-pose/T-pose mesh centerline in bind pose,
    # while setting standing rest rotations to Acrux's relaxed-sides convention.
    for side, sign in (("l", 1.0), ("r", -1.0)):
        ua = f"upper_arm_{side}"
        fa = f"forearm_{side}"
        ha = f"hand_{side}"
        tip = bl_to_gltf_vec(landmarks[f"hand_tip_{side}"])

        world_bind_rot[ua] = quat_align_neg_y(world_pos[fa] - world_pos[ua])
        world_bind_rot[fa] = quat_align_neg_y(world_pos[ha] - world_pos[fa])
        world_bind_rot[ha] = quat_align_neg_y(tip - world_pos[ha])

        local_rest_rot[ua] = Quaternion((0.0, 0.0, 1.0), sign * 0.12)
        local_rest_rot[fa] = Quaternion((1.0, 0.0, 0.0), -0.14)
        local_rest_rot[ha] = Quaternion((1.0, 0.0, 0.0), 0.0)

    records = []
    for name, parent_name in CANONICAL_BONES:
        if parent_name is None:
            p_idx = -1
            b_trans = world_pos[name]
            b_rot = world_bind_rot[name]
        else:
            p_idx = BONE_INDEX[parent_name]
            p_pos = world_pos[parent_name]
            p_rot_inv = world_bind_rot[parent_name].inverted()
            b_trans = p_rot_inv @ (world_pos[name] - p_pos)
            b_rot = (p_rot_inv @ world_bind_rot[name]).normalized()

        r_rot = local_rest_rot[name].normalized()
        records.append((name, p_idx, b_trans, b_rot, r_rot))
    return records


def compute_vertex_ao(mesh_obj):
    """Computes smooth, deterministic crevice + ambient occlusion in [0.58, 1.0]."""
    bm = bmesh.new()
    bm.from_mesh(mesh_obj.data)
    bm.verts.ensure_lookup_table()

    ao = [1.0] * len(bm.verts)
    for v in bm.verts:
        # Concavity estimate: neighbors that project in front of our tangent plane darken AO.
        n = v.normal
        concavity = 0.0
        nbr_count = 0
        for e in v.link_edges:
            other = e.other_vert(v)
            d = other.co - v.co
            dist = d.length
            if dist > 1e-6:
                proj = d.dot(n) / dist
                if proj > 0.0:
                    concavity += proj
                nbr_count += 1
        mean_concav = (concavity / nbr_count) if nbr_count > 0 else 0.0

        # Subtle upward hemisphere shading + crevice darkening (under chin, armpits, inner legs).
        hemi = 0.86 + 0.14 * max(-1.0, min(1.0, n.z))
        # Darken slightly near soles for grounded contact shading.
        ground = 0.82 + 0.18 * min(1.0, v.co.z / 0.12)
        val = hemi * ground * (1.0 - 0.55 * min(1.0, mean_concav * 1.8))
        ao[v.index] = max(0.58, min(1.0, val))

    # One Laplacian smoothing pass so AO is silky across low-poly edges.
    smoothed = ao[:]
    for v in bm.verts:
        if not v.link_edges:
            continue
        nbr_avg = sum(ao[e.other_vert(v).index] for e in v.link_edges) / len(v.link_edges)
        smoothed[v.index] = 0.60 * ao[v.index] + 0.40 * nbr_avg

    bm.free()
    return smoothed


def classify_material_zone(v_co, bone_weights, landmarks):
    """Classifies a vertex into Skin, UpperOutfit, LowerOutfit, or BootsTrim."""
    w_by_name = {CANONICAL_BONES[idx][0]: w for idx, w in bone_weights}
    z = v_co.z
    abs_x = abs(v_co.x)

    # 1. Head & neck -> Skin (ActorPrimary).
    head_neck_w = w_by_name.get("head", 0.0) + w_by_name.get("neck", 0.0)
    if z >= landmarks["z_neck"] - 0.018 - 1e-4 or head_neck_w >= 0.55:
        return ZONE_SKIN

    # 2. Hands -> Skin (ActorPrimary), aligned with the bisected wrist planes.
    for side in ("l", "r"):
        el = landmarks[f"forearm_{side}"]
        wr = landmarks[f"hand_{side}"]
        axis = wr - el
        if axis.length > 1e-4:
            axis = axis.normalized()
            plane_co = wr - axis * 0.006
            if (v_co - plane_co).dot(axis) >= -1e-4 and abs_x >= landmarks["forearm_l"].x * 0.85 and z > 0.35:
                return ZONE_SKIN
    hand_w = w_by_name.get("hand_l", 0.0) + w_by_name.get("hand_r", 0.0)
    if hand_w >= 0.55:
        return ZONE_SKIN

    # 3. Boots (feet + lower shins up to the bisected 0.175 cuff) -> BootsTrim (ActorTrim).
    if z <= 0.175 + 1e-4:
        return ZONE_BOOTS_TRIM

    # 4. Waist belt band on torso -> BootsTrim (ActorTrim).
    z_waist = landmarks["z_waist"]
    belt_center = z_waist - 0.04
    belt_half = 0.022
    arm_w = (
        w_by_name.get("upper_arm_l", 0.0)
        + w_by_name.get("upper_arm_r", 0.0)
        + w_by_name.get("forearm_l", 0.0)
        + w_by_name.get("forearm_r", 0.0)
    )
    torso_max_x = max(landmarks["upper_arm_l"].x * 1.18, 0.13)
    if abs(z - belt_center) <= belt_half + 1e-4 and abs_x <= torso_max_x and arm_w < 0.35:
        return ZONE_BOOTS_TRIM

    # 5. Pelvis / hips and legs -> LowerOutfit (ActorSecondary shaded darker).
    if z < belt_center - belt_half + 1e-4 and abs_x <= torso_max_x and arm_w < 0.35:
        return ZONE_LOWER_OUTFIT
    leg_hip_w = (
        w_by_name.get("hips", 0.0)
        + w_by_name.get("thigh_l", 0.0)
        + w_by_name.get("thigh_r", 0.0)
        + w_by_name.get("shin_l", 0.0)
        + w_by_name.get("shin_r", 0.0)
    )
    if leg_hip_w >= 0.45:
        return ZONE_LOWER_OUTFIT

    # 6. Torso & sleeves -> UpperOutfit (ActorSecondary).
    return ZONE_UPPER_OUTFIT


def quantize_weights(pairs):
    """Packs up to 4 (bone_idx, weight) pairs into (u8x4 indices, u8x4 weights summing to 255)."""
    pairs = sorted(pairs, key=lambda x: x[1], reverse=True)[:4]
    while len(pairs) < 4:
        pairs.append((0, 0.0))
    total = sum(w for _, w in pairs)
    if total <= 1e-6:
        return [1, 0, 0, 0], [255, 0, 0, 0]
    norm = [w / total for _, w in pairs]
    q = [int(round(w * 255.0)) for w in norm]
    diff = 255 - sum(q)
    q[0] = max(1, min(255, q[0] + diff))
    idxs = [idx for idx, _ in pairs]
    return idxs, q


def extract_lod_data(mesh_obj, landmarks):
    mesh = mesh_obj.data
    ao_vals = compute_vertex_ao(mesh_obj)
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
    zone_counts = [0, 0, 0, 0]
    for v in mesh.vertices:
        pairs = []
        for g in v.groups:
            bname = vg_by_idx.get(g.group)
            if bname in BONE_INDEX and g.weight > 1e-5:
                pairs.append((BONE_INDEX[bname], float(g.weight)))
        if not pairs:
            pairs = [(BONE_INDEX["hips"], 1.0)]

        zone = classify_material_zone(v.co, pairs, landmarks)
        zone_counts[zone] += 1
        j_idx, j_w = quantize_weights(pairs)

        pos = bl_to_gltf_vec(v.co)
        nrm = bl_to_gltf_vec(v.normal)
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
                zone,
                j_idx,
                j_w,
            )
        )

    indices = []
    for poly in mesh.polygons:
        if len(poly.vertices) != 3:
            continue
        indices.extend([poly.vertices[0], poly.vertices[1], poly.vertices[2]])

    print(
        f"  {mesh_obj.name}: {len(vertices)} verts, {len(indices)//3} tris, "
        f"zones(skin={zone_counts[0]}, upper={zone_counts[1]}, lower={zone_counts[2]}, trim={zone_counts[3]})"
    )
    return vertices, indices


def write_ahmt(out_path, ref_height, bone_records, lods):
    os.makedirs(os.path.dirname(os.path.abspath(out_path)), exist_ok=True)
    buf = bytearray()
    buf += struct.pack("<4sIfHH", MAGIC, FORMAT_VERSION, float(ref_height), len(bone_records), len(lods))

    for name, parent_idx, b_trans, b_rot, r_rot in bone_records:
        name_bytes = name.encode("utf-8")
        buf += struct.pack("<H", len(name_bytes))
        buf += name_bytes
        buf += struct.pack(
            "<h3f4f4f",
            parent_idx,
            b_trans.x,
            b_trans.y,
            b_trans.z,
            # Store quaternions in glTF / bevy_math [x, y, z, w] order.
            b_rot.x,
            b_rot.y,
            b_rot.z,
            b_rot.w,
            r_rot.x,
            r_rot.y,
            r_rot.z,
            r_rot.w,
        )

    for vertices, indices in lods:
        if len(vertices) > 65535:
            raise RuntimeError(f"LOD vertex count {len(vertices)} exceeds u16 limit")
        buf += struct.pack("<II", len(vertices), len(indices))
        for pos, nrm, uv, ao, zone, j_idx, j_w in vertices:
            buf += struct.pack(
                "<3f3f2ffB4B4B",
                pos[0],
                pos[1],
                pos[2],
                nrm[0],
                nrm[1],
                nrm[2],
                uv[0],
                uv[1],
                ao,
                zone,
                j_idx[0],
                j_idx[1],
                j_idx[2],
                j_idx[3],
                j_w[0],
                j_w[1],
                j_w[2],
                j_w[3],
            )
        buf += struct.pack(f"<{len(indices)}H", *indices)

    with open(out_path, "wb") as f:
        f.write(buf)
    print(f"Wrote {out_path} ({len(buf):,} bytes, {len(buf)/1024:.1f} KB)")


def main():
    args = parse_args()
    clear_scene()
    print(f"Baking {args.input} -> {args.output} (LOD0={args.lod0_tris}, LOD1={args.lod1_tris})")

    src_obj = import_and_join_mesh(args.input)
    ref_height = normalize_mesh(src_obj)
    print(f"  Normalized reference height: {ref_height:.4f} m")

    landmarks = detect_landmarks(src_obj)
    arm_obj = build_armature(landmarks)
    bone_records = compute_acrux_bones(landmarks)

    # Decimate slightly under budget so clean seam bisection lands right on target.
    lod0_obj = duplicate_and_decimate(src_obj, "humanoid_lod0", max(400, args.lod0_tris - 180))
    lod1_obj = duplicate_and_decimate(src_obj, "humanoid_lod1", max(200, args.lod1_tris - 100))

    # Remove the un-decimated source mesh before seam cutting and binding.
    bpy.data.objects.remove(src_obj, do_unlink=True)

    bisect_clothing_seams(lod0_obj, landmarks)
    bisect_clothing_seams(lod1_obj, landmarks)

    bind_with_auto_weights(lod0_obj, arm_obj, landmarks)
    bind_with_auto_weights(lod1_obj, arm_obj, landmarks)

    lod0_data = extract_lod_data(lod0_obj, landmarks)
    lod1_data = extract_lod_data(lod1_obj, landmarks)

    write_ahmt(args.output, ref_height, bone_records, [lod0_data, lod1_data])

    if args.export_debug_glb:
        bpy.ops.object.select_all(action="DESELECT")
        arm_obj.select_set(True)
        lod0_obj.select_set(True)
        bpy.ops.export_scene.gltf(
            filepath=args.export_debug_glb,
            export_format="GLB",
            use_selection=True,
            export_skins=True,
        )
        print(f"Exported debug GLB to {args.export_debug_glb}")


if __name__ == "__main__":
    main()
