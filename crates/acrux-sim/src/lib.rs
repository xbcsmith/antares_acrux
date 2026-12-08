// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Authoritative simulation core for Acrux.

use acrux_domain::types::GameTime;
use acrux_protocol::{GameCommand, GameEvent};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

/// Deterministic authoritative simulation host.
#[derive(Debug)]
pub struct Simulation {
    /// Current in-game clock.
    pub time: GameTime,
    rng: ChaCha8Rng,
}

impl Simulation {
    /// Creates a new simulation instance seeded with the provided 64-bit seed.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// let sim = Simulation::new(42);
    /// assert_eq!(sim.time.day, 1);
    /// ```
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            time: GameTime::default(),
            rng: ChaCha8Rng::seed_from_u64(seed),
        }
    }

    /// Processes a single command and returns emitted simulation events.
    pub fn step(&mut self, command: GameCommand) -> Vec<GameEvent> {
        let _ = &mut self.rng;
        match command {
            GameCommand::LoadArea { area_id } => vec![GameEvent::AreaLoaded { area_id }],
            GameCommand::MoveEntity { entity_uid, target } => vec![GameEvent::EntityMoved {
                entity_uid,
                position: target,
            }],
        }
    }
}
