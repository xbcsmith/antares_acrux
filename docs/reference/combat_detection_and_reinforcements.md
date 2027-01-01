# Combat Detection and Reinforcements

Acrux uses two separate distance systems to decide when monsters enter combat:

1. **Exploration detection** controls when an unaware monster notices the party
   and starts a new fight.
2. **Mid-combat reinforcements** control when other living monsters join an
   encounter that is already in progress.

Because these two systems use different fields and rules, a monster with no
exploration perception (or a short sight range) can still join an active fight
from farther away.

## Summary

| Mechanism                 | Where configured                         | Default         | Checks LOS/FOV/Stealth? |
| ------------------------- | ---------------------------------------- | --------------- | ----------------------- |
| Player-initiated attack   | Interact with a living monster           | Melee reach     | No                      |
| Exploration perception    | `ai_profile.perception` in `areas/*.ron` | `None` (off)    | Yes                     |
| Mid-combat reinforcements | `perception_radius_m` in `monsters.ron`  | `15.0` meters   | No (flat XZ circle)     |

## Starting Combat During Exploration

There are two ways a fight begins during exploration:

### Attacking a Monster Directly

Clicking or interacting with a living monster starts an encounter with **only
that target**. If the target is out of reach, the lead party member walks up to
it first so clicking a distant monster does not start a fight from across the
area.

### Ambient AI Perception

During exploration, the simulation checks each actor's `ai_profile.perception`
every `0.5` seconds (`PERCEPTION_INTERVAL_SECS`). An actor only escalates to
combat if it is a `Monster` and has a `perception` profile:

- **Sight** requires the party member to be within `sight_range_m`, inside the
  horizontal cone defined by `sight_fov_deg`, and in line of sight (tested at
  eye height `1.6` m).
- **Hearing** detects moving party members (speed above `AUDIBLE_SPEED_MPS`)
  within `hearing_range_m`, ignoring line of sight and facing angle.
- **Opposed check**: When a target is sensed, the actor rolls
  `d20 + perception_modifier` against the party member's Stealth check.
- **Awareness ladder**: The first detection moves the actor from `Unaware` to
  `Suspicious`. A second detection by **sight** escalates a `Monster` to
  `Hostile` (hearing alone stops at `Suspicious`). Hostile memory fades after
  `4.0` seconds without sensing the target, and suspicion fades after `6.0`
  seconds.

When a monster becomes `Hostile`, the simulation starts an encounter with all
currently hostile living monsters (or adds it if a fight starts).

### Configuring Exploration Perception

Configure `ai_profile.perception` per actor in `data/areas/*.ron`:

```ron
ai_profile: (
    behavior: Patrol(
        waypoint_ids: ["hill_watch_west", "hill_watch_north"],
        route_mode: Loop,
        pause_seconds: 1.5,
    ),
    perception: Some((
        sight_range_m: 10.0,
        sight_fov_deg: 120.0,
        hearing_range_m: 5.0,
        perception_modifier: 2,
    )),
),
```

Set `perception: None` to prevent an actor from actively spotting the party
during exploration.

| Field                 | Type  | Meaning                                                   |
| --------------------- | ----- | --------------------------------------------------------- |
| `sight_range_m`       | `f32` | Maximum sight distance in meters.                         |
| `sight_fov_deg`       | `f32` | Full width of the sight cone in degrees around facing.    |
| `hearing_range_m`     | `f32` | Maximum distance at which movement can be heard.          |
| `perception_modifier` | `i32` | Bonus added to the d20 perception roll (defaults to `0`). |

## Mid-Combat Reinforcements

Once a fight is active, `check_reinforcements` runs:

- On every combat tick while non-participating actors continue their ambient
  movement (`advance_combat`).
- After every combat movement step.

For every living monster not yet in the encounter, the simulation checks the
horizontal XZ distance (`distance_xz`) between that monster and **every living
party member**. If any living party member is within the monster's
`perception_radius_m`, the monster immediately rolls initiative and joins the
turn order.

Important behavior details:

- **Default radius is `15.0` meters.** Any monster definition that omits
  `perception_radius_m` inherits `15.0` m.
- **No line-of-sight, FOV, or stealth check.** It is a flat horizontal circle
  around each living party member. Elevation differences are ignored.
- **Ignores `ai_profile.perception`.** Even if an actor has `perception: None`
  in the area file, it will still join an active fight if it is within its
  monster definition's `perception_radius_m`.
- **Roaming continues during combat.** Patrolling or wandering monsters outside
  the fight keep moving in real time and can walk into range mid-fight.

### Configuring Reinforcement Radius

Set `perception_radius_m` on a monster definition in `data/monsters.ron`:

```ron
(
    id: "goblin",
    name: "Goblin",
    model_id: "monster_goblin",
    level: 1,
    max_hp: 14,
    armor_class: 13,
    perception_radius_m: 8.0,
    // ... other fields ...
)
```

To prevent a monster type from pulling into active fights as reinforcements, set
`perception_radius_m: 0.0`.

## Example: Why Nearby Goblins Join the Meadow Goblin Fight

In `data/test_campaign/data/monsters.ron`, the `goblin` definition omits
`perception_radius_m`, so every goblin inherits the `15.0` m default.

In `data/test_campaign/data/areas/outdoor_meadow.ron`:

- `meadow_goblin` spawns at `(4.18, 1.75, 9.38)` with `perception: None`.
- `hill_scout` patrols near `(-11.0, 8.97, 15.0)` to `(-19.0, 7.39, 13.0)`.
- `hill_prowler` wanders up to `4.0` m from `(-16.0, 5.45, -12.0)`.

Because `check_reinforcements` measures horizontal XZ distance to **any living
party member** and ignores elevation, line of sight, and `ai_profile.perception`,
the party members standing near the center or engaging `meadow_goblin` can bring
other goblins within `15.0` m horizontally and pull them into the encounter.

## Current Limitations

- `perception_radius_m` is defined per monster type in `data/monsters.ron`; there
  is currently no per-actor override in `data/areas/*.ron`.
- Mid-combat reinforcement checks do not consider line of sight, facing cone,
  vertical distance, or Stealth.
- Non-participating actors continue wandering and patrolling during combat.
