# Author Procedural Objects and GLB Overrides

Step-by-step recipes for authoring genre-agnostic procedural trees, shrubs,
boulders, buildings, articulated actors, multi-layer grass, and seamless `.glb`
overrides in Acrux campaigns. For every valid range, default, and shader uniform
layout, see
[Procedural Objects and Wind RON Reference](../reference/procedural_objects_and_wind_ron_reference.md).

## 1. Add Procedural Flora and Boulders in `data/models.ron`

Leave `glb_path` empty (or omit it, since it defaults to `""`) and provide a
`procedural` block. The engine caches deterministic variants (`seed` through
`seed + variant_count - 1`) and derives `Lod0`/`Lod1` meshes on demand.

```ron
[
    (
        id: "oak_tree",
        collider: Cylinder(radius: 0.38, height: 3.4),
        procedural: Some(Tree((
            branching: Spreading,
            leaf_pattern: BroadCluster,
            seed: 42,
            variant_count: 4,
            height_m: 8.5,
            trunk_radius_m: 0.38,
            crown_radius_m: 3.6,
            branch_start_ratio: 0.36,
            branch_angle_deg: 42.0,
            branch_levels: 3,
            trunk_twist: 0.22,
            root_flare: 0.50,
            phototropism: 0.22,
            gravity_droop: 0.18,
            foliage_density: 1.0,
            body_color: (0.34, 0.25, 0.17, 1.0),
            body_accent_color: (0.24, 0.18, 0.13, 1.0),
            foliage_color: (0.20, 0.44, 0.16, 1.0),
            foliage_tip_color: (0.34, 0.58, 0.22, 1.0),
            foliage_emissive: (0.0, 0.0, 0.0, 0.0),
            body_roughness: 0.90,
            body_metallic: 0.0,
        ))),
    ),
    (
        id: "meadow_shrub",
        collider: None,
        procedural: Some(Shrub((
            leaf_pattern: BroadCluster,
            seed: 7,
            variant_count: 4,
            radius_m: 0.75,
            height_m: 0.85,
            stem_count: 5,
            foliage_color: (0.22, 0.48, 0.18, 1.0),
            stem_color: (0.30, 0.22, 0.15, 1.0),
            emissive_color: (0.0, 0.0, 0.0, 0.0),
        ))),
    ),
    (
        id: "moss_boulder",
        collider: Sphere(radius: 0.85),
        procedural: Some(Boulder((
            seed: 19,
            variant_count: 4,
            radius_m: 0.85,
            vertical_squash: 0.72,
            jaggedness: 0.22,
            facet_sharpness: 0.45,
            base_color: (0.46, 0.45, 0.43, 1.0),
            top_accent_color: (0.28, 0.44, 0.22, 1.0),
            top_accent_coverage: 0.35,
            roughness: 0.88,
            metallic: 0.0,
            emissive_color: (0.0, 0.0, 0.0, 0.0),
        ))),
    ),
]
```

## 2. Add Procedural Buildings

Combine `massing`, `roof_style`, and `wall_trim` with surface palettes and
roughness/metallic values to cover fantasy, desert, frontier, or sci-fi
architecture without genre enums:

```ron
(
    id: "outpost_hab",
    collider: Cuboid(half_extents: (2.5, 2.2, 2.0)),
    procedural: Some(Building((
        massing: Compound,
        roof_style: FlatParapet,
        wall_trim: RibbedPanels,
        seed: 101,
        footprint_m: (5.0, 4.0),
        bay_width_m: 2.5,
        wall_height_m: 3.4,
        roof_height_m: 0.6,
        stories: 1,
        foundation_height_m: 0.35,
        foundation_skirt_m: 1.20,
        ruin_factor: 0.0,
        eave_overhang_m: 0.15,
        has_door: true,
        window_rows: 1,
        window_cols: 2,
        has_chimney_or_vent: true,
        window_glow: true,
        wall_color: (0.64, 0.66, 0.68, 1.0),
        trim_color: (0.30, 0.34, 0.38, 1.0),
        roof_color: (0.36, 0.38, 0.42, 1.0),
        foundation_color: (0.38, 0.39, 0.40, 1.0),
        metal_color: (0.50, 0.54, 0.58, 1.0),
        window_emissive: (0.35, 0.85, 1.20, 1.0),
        wall_roughness: 0.52,
        wall_metallic: 0.35,
        roof_roughness: 0.45,
        roof_metallic: 0.45,
    ))),
),
```

## 3. Add Articulated Procedural Actors

Use `ProceduralModelSpec::Actor` for heroes, NPCs, or monsters with `Biped`,
`MultiLegged`, `Serpentine`, or `Amorphous` skeletons. Up to `8` modular
`attachments` mount automatically onto the canonical bones, and cloth cloaks
receive wind sway from `wind_common.wesl` via `actor_surface.wesl`.

```ron
(
    id: "warden_biped",
    collider: Capsule(radius: 0.35, height: 1.10),
    procedural: Some(Actor((
        body_plan: Biped((
            height_m: 1.82,
            head_ratio: 0.13,
            torso_ratio: 0.32,
            leg_ratio: 0.48,
            shoulder_width_ratio: 0.26,
            hip_width_ratio: 0.17,
            arm_length_ratio: 0.42,
            build_bulk: 1.05,
            posture_hunch_deg: 0.0,
            tail_length_ratio: 0.0,
        )),
        seed: 12,
        variant_count: 4,
        primary: (
            base_color: (0.68, 0.56, 0.46, 1.0),
            roughness: 0.78,
            metallic: 0.0,
            emissive: (0.0, 0.0, 0.0, 0.0),
        ),
        secondary: (
            base_color: (0.22, 0.32, 0.24, 1.0),
            roughness: 0.86,
            metallic: 0.0,
            emissive: (0.0, 0.0, 0.0, 0.0),
        ),
        trim: (
            base_color: (0.58, 0.48, 0.30, 1.0),
            roughness: 0.40,
            metallic: 0.45,
            emissive: (0.0, 0.0, 0.0, 0.0),
        ),
        attachments: [
            TorsoGarment(length_ratio: 0.65, flare: 0.25, material: Secondary),
            Pauldrons(scale: 1.1, material: Trim),
            Cloak(length_ratio: 0.85, width_ratio: 1.0, tatter: 0.15, material: Secondary),
            Headgear(style: Hood, material: Secondary),
        ],
        ground_weathering: 0.30,
    ))),
),
(
    id: "dune_crawler",
    procedural: Some(Actor((
        body_plan: MultiLegged((
            body_length_m: 1.6,
            shoulder_height_m: 0.7,
            body_radius_m: 0.28,
            leg_pairs: 3,
            neck_length_ratio: 0.18,
            head_scale: 1.1,
            tail_length_ratio: 0.6,
            gait: TripodInsect,
        )),
        seed: 55,
        variant_count: 4,
        primary: (
            base_color: (0.48, 0.34, 0.20, 1.0),
            roughness: 0.55,
            metallic: 0.15,
            emissive: (0.0, 0.0, 0.0, 0.0),
        ),
        secondary: (
            base_color: (0.28, 0.20, 0.14, 1.0),
            roughness: 0.70,
            metallic: 0.0,
            emissive: (0.0, 0.0, 0.0, 0.0),
        ),
        trim: (
            base_color: (0.72, 0.58, 0.34, 1.0),
            roughness: 0.35,
            metallic: 0.40,
            emissive: (0.0, 0.0, 0.0, 0.0),
        ),
        attachments: [
            DorsalRidge(count: 6, height_m: 0.14, material: Trim),
        ],
        ground_weathering: 0.45,
    ))),
),
```

You do not need to duplicate default bone sockets on procedural actors.
`ModelAssetDef::resolved_sockets()` merges any explicit `Some(...)` fields from
`sockets` onto `default_sockets()`.

### Use Skinned Humanoid Templates and Data-Driven Campaign Gear

Set `template` inside `Biped(...)` to any of the built-in GPU-skinned `.ahmt`
humanoid body types (`FemaleRegular`, `FemaleThin`, `FemaleBrute`,
`FemaleShort`, `FemaleStout`, `MaleRegular`, `MaleThin`, `MaleBrute`,
`MaleShort`, `MaleStout`), or set `template_path` to a campaign-relative `.ahmt`
file so a campaign can ship its own custom body shapes without touching Rust
code:

```ron
(
    id: "hero_paladin",
    procedural: Some(Actor((
        body_plan: Biped((
            template_path: Some("assets/models/male_heavy.ahmt"),
            height_m: 1.88,
            build_bulk: 1.12,
        )),
    ))),
),
```

To bake a clay humanoid `.glb` into a campaign `.ahmt` body with headless
Blender:

```bash
make bake-humanoid \
  INPUT=path/to/humanoid.glb \
  OUTPUT=data/my_campaign/assets/models/male_heavy.ahmt
```

Override `LOD0_TRIS` (default `2000`) or `LOD1_TRIS` (default `700`) if needed.

For loot and equippable gear, `make bake-gear` supports two data-driven outputs
depending on the `OUTPUT` file extension:

1. **Socketed `.glb` weapons, shields, and rigid helms** (`OUTPUT=*.glb`):
   Rescales standalone `1.0`-scale `.glb` props into real meters, places the
   grip or mount point at `(0, 0, 0)`, preserves PBR textures, and writes a
   decimated `.glb` ready for `models.ron` (`glb_path`) and `items.ron`
   (`visual_model_id`):

   ```bash
   make bake-gear \
     INPUT=path/to/longsword.glb \
     SLOT=weapon \
     GRIP_RATIO=0.20 \
     OUTPUT=data/my_campaign/assets/models/iron_longsword.glb

   make bake-gear \
     INPUT=path/to/kite_shield.glb \
     SLOT=shield \
     OUTPUT=data/my_campaign/assets/models/kite_shield.glb
   ```

2. **Skinned `.ahmt` modular armor and clothing** (`OUTPUT=*.ahmt`): Rescales a
   standalone `1.0`-scale armor `.glb` onto the canonical humanoid fit box,
   transfers 19-bone skin weights from `REF_BODY`, and exports a compact `.ahmt`
   referenced by `ahmt_path` in `models.ron`. When a character equips that item
   in `items.ron` (for example `slot: Armor`, `Boots`, or `Cloak`), the client
   deforms the `.ahmt` to match that character's `BipedSpec` and binds it onto
   their live skeleton:

   ```bash
   make bake-gear \
     INPUT=path/to/plate_cuirass.glb \
     SLOT=chest \
     REF_BODY=temp/humanoid_female_5_rigged.glb \
     OUTPUT=data/my_campaign/assets/models/plate_cuirass.ahmt
   ```

   ```ron
   (
       id: "plate_cuirass",
       ahmt_path: "assets/models/plate_cuirass.ahmt",
   ),
   ```

Supported `SLOT` values are `head`, `shoulders`, `chest`, `back`, `hands`,
`legs`, `feet`, `weapon`, and `shield`. Pass `SCALE_ADJUST`, `OFFSET=x,y,z`,
`YAW_DEG`, `REF_HEIGHT_M`, `GRIP_RATIO`, or `DEBUG_GLB=temp/preview.glb` to
fine-tune and inspect the fit.

## 4. Wire Weighted Scatter, Wind, Grass, Trees, and Buildings in `data/areas/*.ron`

Every `Outdoor(...)` generator must include explicit `wind`, `grass`, `trees`,
`buildings`, and `sky` sections. Use `variants` in each `scatter_tables` rule to
mix procedural and `.glb` models deterministically.

```ron
scatter_tables: [
    (
        id: "mixed_woods",
        variants: [
            (model_id: "oak_tree", weight: 3.0),
            (model_id: "meadow_shrub", weight: 2.0),
        ],
        min_spacing_m: 7.0,
        density: 0.70,
        scale_range: (0.85, 1.25),
        slope_range_deg: (0.0, 26.0),
        elevation_range: (0.8, 18.0),
        moisture_range: (0.30, 1.0),
        align_to_normal: false,
        random_yaw: true,
        seed_salt: 101,
    ),
],
wind: (
    enabled: true,
    direction: (0.80, 0.60),
    strength: 0.18,
    speed: 1.80,
    gust_strength: 0.35,
    gust_frequency: 0.24,
    turbulence: 0.30,
),
grass: (
    enabled: true,
    layers: [
        (
            id: "meadow_turf",
            shape: CurvedBlade,
            blades_per_chunk: 2400,
            blades_per_patch: 15,
            patch_radius_m: 0.34,
            blade_height: 0.38,
            blade_width: 0.045,
            blade_arch: 0.30,
            tip_taper: 0.12,
            tint_color: (0.27, 0.48, 0.18, 1.0),
            root_color: (0.10, 0.20, 0.08, 1.0),
            tip_color: (0.42, 0.64, 0.24, 1.0),
            emissive_color: (0.0, 0.0, 0.0, 0.0),
            ground_color_blend: 0.75,
            wind_stiffness: 1.0,
            min_elevation: 0.7,
            max_elevation: 18.0,
            max_slope_deg: 34.0,
            moisture_range: (0.30, 1.0),
        ),
        (
            id: "shore_reeds",
            shape: TallReed,
            blades_per_chunk: 900,
            blades_per_patch: 10,
            patch_radius_m: 0.40,
            blade_height: 0.85,
            blade_width: 0.040,
            blade_arch: 0.20,
            tip_taper: 0.18,
            tint_color: (0.38, 0.46, 0.24, 1.0),
            root_color: (0.16, 0.22, 0.10, 1.0),
            tip_color: (0.60, 0.62, 0.34, 1.0),
            emissive_color: (0.0, 0.0, 0.0, 0.0),
            ground_color_blend: 0.60,
            wind_stiffness: 1.35,
            min_elevation: 0.2,
            max_elevation: 2.0,
            max_slope_deg: 24.0,
            moisture_range: (0.55, 1.0),
        ),
    ],
),
trees: (
    enabled: true,
    trunk_sway_scale: 1.0,
    leaf_flutter_scale: 1.0,
    canopy_tint: (1.0, 1.0, 1.0, 1.0),
    sun_translucency: 0.35,
    crown_ao_strength: 0.65,
    lod1_distance_chunks: 2,
    cast_shadows: true,
    alpha_cutoff: 0.45,
),
buildings: (
    enabled: true,
    wall_tint: (1.0, 1.0, 1.0, 1.0),
    roof_tint: (1.0, 1.0, 1.0, 1.0),
    weathering: 0.25,
    ground_weathering_color: (0.22, 0.36, 0.16, 1.0),
    ground_weathering_height_m: 0.85,
    snow_coverage: 0.0,
    foundation_overgrowth: 1.0,
    window_glow_intensity: 1.5,
    lod1_distance_chunks: 2,
    cast_shadows: true,
),
```

## 5. Override Any Procedural Model with a Custom `.glb`

To replace a procedural asset with an authored `.glb` without editing any area
layout, stronghold slot, or actor spawn, set a non-empty `glb_path` ending in
`.glb` on the same `model_id`:

```ron
(
    id: "oak_tree",
    glb_path: "assets/models/custom_hero_oak.glb",
    scene_index: 0,
    collider: Cylinder(radius: 0.42, height: 3.6),
    procedural: Some(Tree((
        branching: Spreading,
        leaf_pattern: BroadCluster,
        seed: 42,
        variant_count: 4,
        height_m: 8.5,
        trunk_radius_m: 0.38,
        crown_radius_m: 3.6,
        branch_start_ratio: 0.36,
        branch_angle_deg: 42.0,
        branch_levels: 3,
        trunk_twist: 0.22,
        root_flare: 0.50,
        phototropism: 0.22,
        gravity_droop: 0.18,
        foliage_density: 1.0,
        body_color: (0.34, 0.25, 0.17, 1.0),
        body_accent_color: (0.24, 0.18, 0.13, 1.0),
        foliage_color: (0.20, 0.44, 0.16, 1.0),
        foliage_tip_color: (0.34, 0.58, 0.22, 1.0),
        foliage_emissive: (0.0, 0.0, 0.0, 0.0),
        body_roughness: 0.90,
        body_metallic: 0.0,
    ))),
),
```

Because `glb_path` is non-empty, `ModelAssetDef::visual_source()` selects the
`.glb` scene. Leave `procedural: Some(...)` in place if you want to revert by
clearing `glb_path` (note that `procedural.validate()` still runs during model
loading so stale specs are caught early), or remove `procedural` entirely.

## 6. Set a Setting-Neutral Holding Kind in `data/stronghold.ron`

Supply any lowercase `ContentId` slug for `kind`:

```ron
(
    id: "ridge_sietch",
    name: "Ridge Sietch",
    kind: "sietch",
    hub_area: "dune_basin",
)
```

## 7. Validate the Campaign

Run the SDK validator via `acrux-cli` to verify RON syntax, numeric ranges,
`.glb` existence, bone sockets, and cross-referenced `model_id`s:

```bash
cargo run -p acrux-cli -- campaign validate path/to/campaign
```
