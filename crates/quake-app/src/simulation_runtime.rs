// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation composition shell.
//! Port of `src/app/bootstrap/simulation/runtime.ts`
//! (`SharedSimulation`, `createSimulation`, `orderedActorTurns`) and
//! `src/app/bootstrap/simulation/types.ts` (`SimulationOptions`).
//! Guest dispatch fails closed until the guest runtimes are wired.

use std::collections::HashSet;

use quake_contracts::time::{FramePhase, SourceTime};
use quake_world::clocks::SourceClock;
use quake_world::gameplay::SharedInventoryTable;
use quake_world::registry::SessionActorRegistry;

/// `SimulationOptions` subset: recipe, mode, skill, seed, client cap.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationOptions {
    pub recipe: String,
    pub map: String,
    pub mode: String,
    pub skill: u8,
    pub seed: u64,
    pub max_clients: usize,
    pub dedicated: bool,
}

/// `SourceRuntime` kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceRuntimeKind {
    Loading,
    Quakec,
    Q1,
    Q2,
    Q3,
    Q3Qvm,
    Q2NativeClassic,
    Q2NativeRerelease,
}

/// One selected source runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRuntime {
    pub kind: SourceRuntimeKind,
    pub product: String,
    pub edition: String,
}

impl SourceRuntime {
    pub fn is_guest(self) -> bool {
        matches!(
            self.kind,
            SourceRuntimeKind::Quakec
                | SourceRuntimeKind::Q3Qvm
                | SourceRuntimeKind::Q2NativeClassic
                | SourceRuntimeKind::Q2NativeRerelease
        )
    }
}

/// Composed simulation: options plus the selected runtime.
pub struct SharedSimulation {
    pub options: SimulationOptions,
    pub runtime: SourceRuntime,
    pub frame: u64,
    clients: Vec<String>,
    registry: SessionActorRegistry,
    clock: SourceClock,
    inventory: SharedInventoryTable,
}

impl SharedSimulation {
    pub fn new(options: SimulationOptions, runtime: SourceRuntime) -> Result<Self, String> {
        if options.recipe.is_empty() {
            return Err("Simulation recipe is required".to_string());
        }
        if options.max_clients == 0 {
            return Err("Simulation requires at least one client".to_string());
        }
        if options.skill > 3 {
            return Err(format!("Invalid simulation skill: {}", options.skill));
        }
        if !["singleplayer", "coop", "deathmatch"].contains(&options.mode.as_str()) {
            return Err(format!("Invalid simulation mode: {}", options.mode));
        }
        let capacity = (options.max_clients * 64).max(256);
        Ok(Self {
            options,
            runtime,
            frame: 0,
            clients: Vec::new(),
            registry: SessionActorRegistry::new(capacity.max(1)),
            clock: SourceClock::new(SourceTime::milliseconds(0.0), 0),
            inventory: SharedInventoryTable::new(),
        })
    }

    pub fn add_client(&mut self, client: String) -> Result<(), String> {
        if self.clients.len() >= self.options.max_clients {
            return Err("Simulation client limit reached".to_string());
        }
        if !self.clients.contains(&client) {
            let definition = self.options.recipe.clone();
            self.registry.allocate(&client, &definition);
            self.clients.push(client);
        }
        Ok(())
    }

    pub fn clients(&self) -> &[String] {
        &self.clients
    }

    pub fn registry(&self) -> &SessionActorRegistry {
        &self.registry
    }

    pub fn clock_frame(&self) -> u64 {
        self.clock.frame().frame
    }

    pub fn inventory(&self) -> &SharedInventoryTable {
        &self.inventory
    }

    pub fn inventory_mut(&mut self) -> &mut SharedInventoryTable {
        &mut self.inventory
    }

    /// Advance frames; guest dispatch fails closed until wired.
    pub fn tick(&mut self, frames: u64) -> Result<u64, String> {
        match self.runtime.kind {
            SourceRuntimeKind::Loading => Err("Simulation is loading".to_string()),
            SourceRuntimeKind::Quakec
            | SourceRuntimeKind::Q3Qvm
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => {
                Err(format!("Guest runtime is not wired: {}", self.runtime.product))
            }
            SourceRuntimeKind::Q1 | SourceRuntimeKind::Q2 | SourceRuntimeKind::Q3 => {
                for _ in 0..frames {
                    self.clock.advance(SourceTime::milliseconds(16.0), FramePhase::FrameEntry);
                }
                self.frame = self.frame.wrapping_add(frames);
                Ok(self.frame)
            }
        }
    }
}

/// `createSimulation`.
pub fn create_simulation(options: SimulationOptions, runtime: SourceRuntime) -> Result<SharedSimulation, String> {
    SharedSimulation::new(options, runtime)
}

/// `SourceStrategy` kinds from `source-strategy.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceStrategyKind {
    Loading,
    QuakeC,
    Q1,
    Q2,
    Q3,
    Q3Qvm,
    Q2Native,
}

/// `createSourceStrategy` dispatch.
pub fn create_source_strategy(runtime: &SourceRuntime) -> SourceStrategyKind {
    match runtime.kind {
        SourceRuntimeKind::Loading => SourceStrategyKind::Loading,
        SourceRuntimeKind::Quakec => SourceStrategyKind::QuakeC,
        SourceRuntimeKind::Q1 => SourceStrategyKind::Q1,
        SourceRuntimeKind::Q2 => SourceStrategyKind::Q2,
        SourceRuntimeKind::Q3 => SourceStrategyKind::Q3,
        SourceRuntimeKind::Q3Qvm => SourceStrategyKind::Q3Qvm,
        SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => SourceStrategyKind::Q2Native,
    }
}

/// `SupplyFamily` from `source-strategy.ts`.
pub fn supply_family(runtime: &SourceRuntime) -> Option<&'static str> {
    match runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => Some("q1"),
        SourceRuntimeKind::Q2 | SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
            Some("q2")
        }
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => Some("q3"),
        SourceRuntimeKind::Loading => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActorCursor {
    pub slot: usize,
    pub generation: usize,
}

/// `orderedActorTurns`: source-ordered traversal over actor cursors,
/// skipping visited actors and behind-cursor duplicates.
pub fn ordered_turns(actors: &[ActorCursor], visited: &HashSet<usize>) -> Vec<ActorCursor> {
    let mut pending: Vec<ActorCursor> = actors
        .iter()
        .copied()
        .filter(|cursor| !visited.contains(&cursor.slot))
        .collect();
    pending.sort_by_key(|cursor| (cursor.slot, cursor.generation));
    let mut cursor: Option<ActorCursor> = None;
    let mut out: Vec<ActorCursor> = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    for next in pending {
        if seen.contains(&next.slot) {
            continue;
        }
        if let Some(min) = cursor {
            if next.slot < min.slot || (next.slot == min.slot && next.generation <= min.generation) {
                continue;
            }
        }
        cursor = Some(next);
        seen.insert(next.slot);
        out.push(next);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> SimulationOptions {
        SimulationOptions {
            recipe: "q1-classic-id1".to_string(),
            map: "start".to_string(),
            mode: "singleplayer".to_string(),
            skill: 1,
            seed: 42,
            max_clients: 1,
            dedicated: false,
        }
    }

    #[test]
    fn composition_and_dispatch() {
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), runtime).unwrap();
        assert_eq!(sim.tick(3).unwrap(), 3);
        assert_eq!(sim.clock_frame(), 3);
        assert!(sim.add_client("a".to_string()).is_ok());
        assert_eq!(sim.registry().revision(), 1);
        assert!(sim.add_client("b".to_string()).is_err());
        let guest = SourceRuntime {
            kind: SourceRuntimeKind::Q3Qvm,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let mut guest_sim = create_simulation(options(), guest).unwrap();
        assert!(guest_sim.tick(1).is_err());
        let loading = SourceRuntime {
            kind: SourceRuntimeKind::Loading,
            product: String::new(),
            edition: String::new(),
        };
        let mut loading_sim = create_simulation(options(), loading).unwrap();
        assert!(loading_sim.tick(1).is_err());
        assert!(create_simulation(
            SimulationOptions {
                max_clients: 0,
                ..options()
            },
            SourceRuntime {
                kind: SourceRuntimeKind::Q1,
                product: "id1".to_string(),
                edition: "classic".to_string(),
            }
        )
        .is_err());
    }

    #[test]
    fn strategy_dispatch() {
        let q1 = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        assert_eq!(create_source_strategy(&q1), SourceStrategyKind::Q1);
        assert_eq!(supply_family(&q1), Some("q1"));
        let native = SourceRuntime {
            kind: SourceRuntimeKind::Q2NativeRerelease,
            product: "baseq2".to_string(),
            edition: "rerelease".to_string(),
        };
        assert_eq!(create_source_strategy(&native), SourceStrategyKind::Q2Native);
        assert_eq!(supply_family(&native), Some("q2"));
        let qvm = SourceRuntime {
            kind: SourceRuntimeKind::Q3Qvm,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        assert_eq!(create_source_strategy(&qvm), SourceStrategyKind::Q3Qvm);
        assert_eq!(supply_family(&qvm), Some("q3"));
    }

    #[test]
    fn ordered_actor_traversal() {
        let actors = vec![
            ActorCursor { slot: 2, generation: 1 },
            ActorCursor { slot: 1, generation: 3 },
            ActorCursor { slot: 1, generation: 1 },
        ];
        let visited = HashSet::new();
        let ordered = ordered_turns(&actors, &visited);
        assert_eq!(ordered.len(), 2);
        assert_eq!(ordered[0].slot, 1);
        assert_eq!(ordered[0].generation, 1);
        let visited = HashSet::from([1]);
        let ordered = ordered_turns(&actors, &visited);
        assert_eq!(ordered.len(), 1);
        assert_eq!(ordered[0].slot, 2);
    }
}
