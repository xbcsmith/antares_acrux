// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Crowd steering and synchronous path queries over `bevy_landmass`.
//!
//! Everything runs in [`PreUpdate`]: [`CrowdAgent`] values written during one
//! frame yield [`CrowdSteering`] output at the start of the next, and
//! [`NavQueries`] is current in every later schedule of that frame.

use crate::config::{
    NavConfig, SAMPLE_ABOVE_M, SAMPLE_BELOW_M, SAMPLE_HORIZONTAL_M, SAMPLE_VERTICAL_PREFERENCE,
};
use crate::navmesh::{NavArchipelago, NavMeshPlugin, NavMeshSystems, NavTiles};
use acrux_domain::types::{EntityUid, WorldPos};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_landmass::{
    Agent3d, AgentDesiredVelocity3d, AgentSettings, AgentState, AgentTarget3d, Archipelago3d,
    ArchipelagoRef3d, LandmassSystems, PathStep, PermittedAnimationLinks, PointSampleDistance3d,
    TargetReachedCondition, Velocity3d,
};
use std::collections::HashMap;

/// Distance at which an agent counts as having arrived.
const ARRIVAL_DISTANCE_M: f32 = 0.2;
/// `landmass` avoidance needs a non-zero speed limit.
const MIN_MAX_SPEED_MPS: f32 = 0.01;

/// An actor taking part in crowd steering.
///
/// Give every actor one, idle ones included, so that others walk around them.
/// The entity's translation is the actor's feet position. The host moves the
/// actor itself and reports the result in `velocity`.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::EntityUid;
/// use acrux_nav::CrowdAgent;
///
/// let agent = CrowdAgent::new(EntityUid::new(), 3.5);
/// assert_eq!(agent.target, None);
/// assert_eq!(agent.max_speed, 3.5);
/// ```
#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[require(Transform, CrowdSteering)]
pub struct CrowdAgent {
    /// Identity used to look up the output in [`CrowdVelocities`].
    pub uid: EntityUid,
    /// Speed the agent walks at when unobstructed, in meters per second.
    pub desired_speed: f32,
    /// Speed it may reach while avoiding others.
    pub max_speed: f32,
    /// Destination, or `None` to stand still.
    pub target: Option<Vec3>,
    /// Velocity the actor actually has.
    pub velocity: Vec3,
}

impl CrowdAgent {
    /// A standing agent whose desired and maximum speed are `speed`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::EntityUid;
    /// use acrux_nav::CrowdAgent;
    ///
    /// assert_eq!(CrowdAgent::new(EntityUid::new(), 2.0).desired_speed, 2.0);
    /// ```
    #[must_use]
    pub fn new(uid: EntityUid, speed: f32) -> Self {
        Self {
            uid,
            desired_speed: speed,
            max_speed: speed,
            target: None,
            velocity: Vec3::ZERO,
        }
    }

    fn settings(&self, config: &NavConfig) -> AgentSettings {
        let max_speed = self.max_speed.max(MIN_MAX_SPEED_MPS);
        AgentSettings {
            radius: config.agent_radius,
            desired_speed: self.desired_speed.clamp(0.0, max_speed),
            max_speed,
        }
    }

    fn landmass_target(&self) -> AgentTarget3d {
        self.target
            .map_or(AgentTarget3d::None, AgentTarget3d::Point)
    }
}

/// Steering output of a [`CrowdAgent`].
///
/// # Examples
///
/// ```
/// assert_eq!(acrux_nav::CrowdSteering::default().velocity, None);
/// ```
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct CrowdSteering {
    /// Collision-avoiding desired velocity. `None` unless the agent is on the
    /// mesh and moving toward a reachable target, so a host can tell "stand
    /// still" or "no route" apart from a steering direction.
    pub velocity: Option<Vec3>,
}

/// [`CrowdSteering`] velocities of all moving agents, keyed by actor.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::EntityUid;
///
/// let velocities = acrux_nav::CrowdVelocities::default();
/// assert_eq!(velocities.velocity(EntityUid::new()), None);
/// ```
#[derive(Resource, Debug, Default)]
pub struct CrowdVelocities(HashMap<EntityUid, Vec3>);

impl CrowdVelocities {
    /// The desired velocity of a moving agent.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::EntityUid;
    ///
    /// let velocities = acrux_nav::CrowdVelocities::default();
    /// assert!(velocities.velocity(EntityUid::new()).is_none());
    /// ```
    #[must_use]
    pub fn velocity(&self, uid: EntityUid) -> Option<Vec3> {
        self.0.get(&uid).copied()
    }
}

/// Immediate queries against the same mesh the agents walk.
///
/// Take `Option<NavQueries>` in systems that also run without navigation.
///
/// # Examples
///
/// ```no_run
/// use acrux_domain::types::WorldPos;
/// use acrux_nav::NavQueries;
///
/// fn plan(nav: NavQueries) {
///     let goal = WorldPos::from_xyz(8.0, 0.0, 8.0);
///     if nav.covers(goal) {
///         let _route = nav.find_path(WorldPos::ZERO, goal);
///     }
/// }
/// ```
#[derive(SystemParam)]
pub struct NavQueries<'w, 's> {
    tiles: Res<'w, NavTiles>,
    archipelago: Res<'w, NavArchipelago>,
    archipelagos: Query<'w, 's, &'static Archipelago3d>,
}

fn sample_distance() -> PointSampleDistance3d {
    PointSampleDistance3d {
        horizontal_distance: SAMPLE_HORIZONTAL_M,
        distance_above: SAMPLE_ABOVE_M,
        distance_below: SAMPLE_BELOW_M,
        vertical_preference_ratio: SAMPLE_VERTICAL_PREFERENCE,
        animation_link_max_vertical_distance: SAMPLE_ABOVE_M,
    }
}

impl NavQueries<'_, '_> {
    /// See [`NavTiles::is_ready`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(nav: acrux_nav::NavQueries) {
    /// let up_to_date = nav.is_ready();
    /// # }
    /// ```
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.tiles.is_ready()
    }

    /// See [`NavTiles::has_settled`].
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(nav: acrux_nav::NavQueries) {
    /// let may_start_ai = nav.has_settled();
    /// # }
    /// ```
    #[must_use]
    pub fn has_settled(&self) -> bool {
        self.tiles.has_settled()
    }

    /// Whether the tile under `point` has been baked.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(nav: acrux_nav::NavQueries) {
    /// let known = nav.covers(acrux_domain::types::WorldPos::ZERO);
    /// # }
    /// ```
    #[must_use]
    pub fn covers(&self, point: WorldPos) -> bool {
        self.tiles.covers(point)
    }

    /// Nearest walkable point within the sample distances of `point`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(nav: acrux_nav::NavQueries) {
    /// let on_mesh = nav.project(acrux_domain::types::WorldPos::ZERO);
    /// # }
    /// ```
    #[must_use]
    pub fn project(&self, point: WorldPos) -> Option<WorldPos> {
        self.archipelagos
            .get(self.archipelago.0)
            .ok()?
            .sample_point(Vec3::from(point.to_array()), &sample_distance())
            .ok()
            .map(|sample| WorldPos(sample.point().to_array()))
    }

    /// Waypoints from `from` to `to`, like [`crate::NavWorld::find_path`]: the
    /// start is excluded and `None` means no route exists.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use acrux_domain::types::WorldPos;
    /// # fn system(nav: acrux_nav::NavQueries) {
    /// let route = nav.find_path(WorldPos::ZERO, WorldPos::from_xyz(4.0, 0.0, 0.0));
    /// # }
    /// ```
    #[must_use]
    pub fn find_path(&self, from: WorldPos, to: WorldPos) -> Option<Vec<WorldPos>> {
        let archipelago = self.archipelagos.get(self.archipelago.0).ok()?;
        let distance = sample_distance();
        let sample = |point: WorldPos| {
            archipelago
                .sample_point(Vec3::from(point.to_array()), &distance)
                .ok()
        };
        let steps = archipelago
            .find_path(
                &sample(from)?,
                &sample(to)?,
                &HashMap::new(),
                PermittedAnimationLinks::All,
            )
            .ok()?;
        Some(
            steps
                .into_iter()
                .skip(1)
                .filter_map(|step| match step {
                    PathStep::Waypoint(p) => Some(WorldPos(p.to_array())),
                    // No animation links are ever added.
                    PathStep::AnimationLink { .. } => None,
                })
                .collect(),
        )
    }
}

/// Mirrors [`CrowdAgent`]s into `bevy_landmass` and publishes their steering.
///
/// Requires [`NavMeshPlugin`] to have been added first; prefer
/// [`NavigationPlugin`], which adds both.
///
/// # Examples
///
/// ```no_run
/// use acrux_nav::{NavMeshPlugin, NavSteeringPlugin};
/// use avian3d::prelude::PhysicsPlugins;
/// use bevy::prelude::*;
///
/// App::new()
///     .add_plugins((DefaultPlugins, PhysicsPlugins::default()))
///     .add_plugins((NavMeshPlugin::default(), NavSteeringPlugin))
///     .run();
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct NavSteeringPlugin;

impl Plugin for NavSteeringPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CrowdVelocities>().add_systems(
            PreUpdate,
            (
                sync_agents
                    .after(NavMeshSystems)
                    .before(LandmassSystems::SyncExistence),
                publish_steering.after(LandmassSystems::Output),
            ),
        );
    }
}

/// NavMesh baking plus crowd steering: [`NavMeshPlugin`] and
/// [`NavSteeringPlugin`].
///
/// # Examples
///
/// ```no_run
/// use acrux_nav::NavigationPlugin;
/// use avian3d::prelude::PhysicsPlugins;
/// use bevy::prelude::*;
///
/// App::new()
///     .add_plugins((DefaultPlugins, PhysicsPlugins::default()))
///     .add_plugins(NavigationPlugin::default())
///     .run();
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct NavigationPlugin {
    /// Agent dimensions and tile size.
    pub config: NavConfig,
}

impl Plugin for NavigationPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            NavMeshPlugin {
                config: self.config,
            },
            NavSteeringPlugin,
        ));
    }
}

type NewAgents<'w, 's> = Query<'w, 's, (Entity, &'static CrowdAgent), Without<ArchipelagoRef3d>>;

fn sync_agents(
    mut commands: Commands,
    archipelago: Res<NavArchipelago>,
    tiles: Res<NavTiles>,
    new: NewAgents,
    mut existing: Query<(
        &CrowdAgent,
        &mut AgentSettings,
        &mut Velocity3d,
        &mut AgentTarget3d,
    )>,
    mut removed: RemovedComponents<CrowdAgent>,
    agents: Query<(), With<CrowdAgent>>,
) {
    for entity in removed.read() {
        if !agents.contains(entity) {
            commands.entity(entity).try_remove::<(
                Agent3d,
                AgentSettings,
                ArchipelagoRef3d,
                AgentTarget3d,
                Velocity3d,
            )>();
        }
    }
    for (agent, mut settings, mut velocity, mut target) in &mut existing {
        *settings = agent.settings(tiles.config());
        velocity.velocity = agent.velocity;
        *target = agent.landmass_target();
    }
    for (entity, agent) in &new {
        commands.entity(entity).insert((
            Agent3d::default(),
            agent.settings(tiles.config()),
            ArchipelagoRef3d::new(archipelago.0),
            Velocity3d {
                velocity: agent.velocity,
            },
            agent.landmass_target(),
            TargetReachedCondition::Distance(Some(ARRIVAL_DISTANCE_M)),
        ));
    }
}

fn publish_steering(
    mut agents: Query<(
        &CrowdAgent,
        &AgentState,
        &AgentDesiredVelocity3d,
        &mut CrowdSteering,
    )>,
    mut velocities: ResMut<CrowdVelocities>,
) {
    velocities.0.clear();
    for (agent, state, desired, mut steering) in &mut agents {
        let velocity = (*state == AgentState::Moving).then(|| desired.velocity());
        steering.set_if_neq(CrowdSteering { velocity });
        if let Some(velocity) = velocity {
            velocities.0.insert(agent.uid, velocity);
        }
    }
}
