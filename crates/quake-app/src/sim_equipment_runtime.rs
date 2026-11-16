// NEEDS-LIB-REGISTRATION: pub mod sim_equipment_runtime; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Hand grenade equipment runtime (live object).
//!
//! Port of `src/app/bootstrap/simulation/equipment-runtime.ts`
//! (`HandGrenadeRuntime`): `admit` / `respawn` / `input` / `step` /
//! `travel` / `capture` / `restore`, plus the `rebase` action-timer
//! shift. Action and input edges share the session's actors,
//! ammunition and source continuations.
//!
//! The live equipment itself is `Q2HandGrenadeEquipment` in
//! `quake-content` (behind its `HandGrenadeHost` seam); checkpoint
//! serialization reuses the `quake-persistence` `q2_hand_grenades`
//! codec (`HandGrenadesCheckpoint`). The independent source
//! continuations are `random` (`SourceRandom`) and the foundation
//! entities (`IndependentGameHost` seam).

use std::collections::HashMap;

use quake_content::q2_hand_grenade::{
    HandAction, HandGrenadeEquipmentInput, HandGrenadeEquipmentState, HandGrenadeHost,
    HandGrenadeLoadout, Q2HandGrenadeEquipment, HAND_GRENADE_AMMO,
};
use quake_contracts::gameplay::InventoryEntry;
use quake_contracts::numeric::RandomState;
use quake_persistence::equipment_checkpoint::HandGrenadeControl;
use quake_persistence::q2_foundation::Q2FoundationCheckpoint;
use quake_persistence::save_image::SavedActorId;

use crate::random::SourceRandom;

/// Actor key (slot, generation), matching the content equipment seam.
pub type HandGrenadeActor = (i32, i32);

/// Per-actor input edges (`HandControl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandControl {
    pub held: bool,
    pub pressed: bool,
    pub released: bool,
}

/// `HandGrenadeRuntimeCheckpoint` (live object form). The controller
/// part is the `quake-persistence` codec type; the random part keeps
/// the full source continuation (the persistence reader only gates
/// its kind).
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadeRuntimeCheckpoint {
    pub version: i64,
    pub controller: quake_persistence::q2_hand_grenades::HandGrenadesCheckpoint,
    pub controls: Vec<HandGrenadeControl>,
    pub entities: Q2FoundationCheckpoint,
    pub random: RandomState,
}

/// `HandGrenadeTravel`: transferred hand-grenade state and ammo.
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadeTravel {
    pub state: HandGrenadeEquipmentState,
    pub ammo: InventoryEntry,
    pub seconds: f64,
}

/// `step` input without the action edges
/// (`Omit<HandGrenadeEquipmentInput, "pressed" | "held" | "released">`).
#[derive(Clone, Copy, Debug)]
pub struct HandGrenadeStepInput {
    pub angles: [f64; 3],
    pub gravity: f64,
    pub quad_until: f64,
    pub double_until: f64,
    pub quad_fire_until: f64,
    pub haste: bool,
    pub no_stack_double: bool,
    pub players_collide: bool,
    pub lifecycle: quake_content::q2_hand_grenade::Lifecycle,
}

/// Independent source entities (`independent.game`).
pub trait IndependentGameHost {
    fn capture_entities(&self) -> Q2FoundationCheckpoint;
    fn restore_entities(
        &mut self,
        checkpoint: &Q2FoundationCheckpoint,
    ) -> Result<(), String>;
}

/// Shift action timers by `delta` (`rebase`).
pub fn rebase_action(action: &HandAction, delta: f64) -> HandAction {
    match *action {
        HandAction::Idle | HandAction::Disarmed => action.clone(),
        HandAction::Preparing {
            frame,
            next_at,
            release_queued,
        } => HandAction::Preparing {
            frame,
            next_at: next_at + delta,
            release_queued,
        },
        HandAction::Cooking { expires_at } => HandAction::Cooking {
            expires_at: expires_at + delta,
        },
        HandAction::Releasing {
            expires_at,
            throw_at,
        } => HandAction::Releasing {
            expires_at: expires_at + delta,
            throw_at: throw_at + delta,
        },
        HandAction::Recovering {
            ready_at,
            require_release,
        } => HandAction::Recovering {
            ready_at: ready_at + delta,
            require_release,
        },
    }
}

fn content_to_persistence_checkpoint(
    checkpoint: &quake_content::q2_hand_grenade::HandGrenadesCheckpoint,
) -> quake_persistence::q2_hand_grenades::HandGrenadesCheckpoint {
    quake_persistence::q2_hand_grenades::HandGrenadesCheckpoint {
        version: checkpoint.version as i64,
        edition: checkpoint.edition.clone(),
        actors: checkpoint
            .actors
            .iter()
            .map(|(saved, state)| {
                quake_persistence::q2_hand_grenades::HandGrenadeActor {
                    actor: SavedActorId {
                        slot: saved.slot as i64,
                        generation: saved.generation as i64,
                    },
                    config: state.config,
                    action: state.action,
                }
            })
            .collect(),
    }
}

fn persistence_to_content_checkpoint(
    checkpoint: &quake_persistence::q2_hand_grenades::HandGrenadesCheckpoint,
) -> Result<quake_content::q2_hand_grenade::HandGrenadesCheckpoint, String> {
    let version = i32::try_from(checkpoint.version)
        .map_err(|_| "Hand grenade checkpoint version out of range".to_string())?;
    let mut actors = Vec::with_capacity(checkpoint.actors.len());
    for entry in &checkpoint.actors {
        let slot = i32::try_from(entry.actor.slot)
            .map_err(|_| "Hand grenade checkpoint actor out of range".to_string())?;
        let generation = i32::try_from(entry.actor.generation)
            .map_err(|_| "Hand grenade checkpoint actor out of range".to_string())?;
        actors.push((
            quake_content::q2_checkpoint::SavedActor { slot, generation },
            HandGrenadeEquipmentState {
                config: entry.config,
                action: entry.action,
            },
        ));
    }
    Ok(quake_content::q2_hand_grenade::HandGrenadesCheckpoint {
        version,
        edition: checkpoint.edition.clone(),
        actors,
    })
}

/// `HandGrenadeRuntime` live object.
///
/// The allowance matches the enabled `HandGrenadeSelection`
/// (`initial_ammo` / `capacity`); the independent source is the
/// `random` stream plus the `IndependentGameHost` entity seam.
pub struct HandGrenadeRuntime {
    initial_ammo: i32,
    capacity: i32,
    pub controller: Q2HandGrenadeEquipment,
    pub random: SourceRandom,
    controls: HashMap<HandGrenadeActor, HandControl>,
}

impl HandGrenadeRuntime {
    /// `new HandGrenadeRuntime(selection, controller, independent)`.
    pub fn new(
        initial_ammo: i32,
        capacity: i32,
        controller: Q2HandGrenadeEquipment,
        random: SourceRandom,
    ) -> Self {
        HandGrenadeRuntime {
            initial_ammo,
            capacity,
            controller,
            random,
            controls: HashMap::new(),
        }
    }

    /// Actor release (`onRelease`): drop the input edges and the
    /// equipment state.
    pub fn release_actor(&mut self, actor: HandGrenadeActor) {
        self.controls.remove(&actor);
        self.controller.states.remove(&actor);
    }

    /// Live input-edge state for an admitted actor.
    pub fn has_control(&self, actor: HandGrenadeActor) -> bool {
        self.controls.contains_key(&actor)
    }

    /// Number of admitted input-edge states.
    pub fn controls_len(&self) -> usize {
        self.controls.len()
    }

    fn grant_initial(
        &mut self,
        host: &mut dyn HandGrenadeHost,
        actor: HandGrenadeActor,
    ) -> Result<(), String> {
        let owner = host
            .resolve_owned(actor)
            .ok_or_else(|| "Equipment allowance requires shared inventory".to_string())?;
        let (count, capacity) = host
            .ammo_entry(actor)
            .ok_or_else(|| "Equipment allowance requires shared inventory".to_string())?;
        host.configure_ammo(
            owner,
            count.max(self.initial_ammo),
            capacity.max(self.capacity),
        );
        Ok(())
    }

    /// `admit(actor, carry?)`.
    pub fn admit(
        &mut self,
        host: &mut dyn HandGrenadeHost,
        actor: HandGrenadeActor,
        carry: Option<&HandGrenadeTravel>,
    ) -> Result<(), String> {
        let first = self.controller.state(actor).is_none();
        self.controller.configure(
            host,
            actor,
            HandGrenadeLoadout {
                enabled: true,
                initial_ammo: self.initial_ammo,
                capacity: self.capacity,
                infinite_ammo: false,
            },
        )?;
        self.controls.insert(
            actor,
            HandControl {
                held: false,
                pressed: false,
                released: false,
            },
        );
        if first && carry.is_none() {
            self.grant_initial(host, actor)?;
        }
        if let Some(carry) = carry {
            let owner = host
                .resolve_owned(actor)
                .ok_or_else(|| "Equipment travel requires a live actor".to_string())?;
            host.configure_ammo(owner, carry.ammo.count, carry.ammo.capacity);
            let mut checkpoint = self.controller.capture(host)?;
            let delta = host.now() - carry.seconds;
            for (saved, state) in checkpoint.actors.iter_mut() {
                if (saved.slot, saved.generation) == actor {
                    state.action = rebase_action(&carry.state.action, delta);
                }
            }
            self.controller.restore(host, &checkpoint)?;
        }
        Ok(())
    }

    /// `respawn(actor)`: re-admit with a fresh allowance and idle action.
    pub fn respawn(
        &mut self,
        host: &mut dyn HandGrenadeHost,
        actor: HandGrenadeActor,
    ) -> Result<(), String> {
        self.admit(host, actor, None)?;
        self.grant_initial(host, actor)?;
        let mut checkpoint = self.controller.capture(host)?;
        for (saved, state) in checkpoint.actors.iter_mut() {
            if (saved.slot, saved.generation) == actor {
                state.action = HandAction::Idle;
            }
        }
        self.controller.restore(host, &checkpoint)?;
        Ok(())
    }

    /// `input(actor, held)`: accumulate edge flags.
    pub fn input(
        &mut self,
        actor: HandGrenadeActor,
        held: bool,
    ) -> Result<(), String> {
        let previous = *self
            .controls
            .get(&actor)
            .ok_or_else(|| "Actor has no selected hand grenade equipment".to_string())?;
        self.controls.insert(
            actor,
            HandControl {
                held,
                pressed: previous.pressed || (held && !previous.held),
                released: previous.released || (!held && previous.held),
            },
        );
        Ok(())
    }

    /// `step(actor, input, enabled = true, project)`: consume one
    /// step's edges and forward to the equipment.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        host: &mut dyn HandGrenadeHost,
        actor: HandGrenadeActor,
        input: &HandGrenadeStepInput,
        enabled: bool,
        project: &impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
    ) -> Result<(), String> {
        let controls = match self.controls.get(&actor) {
            Some(controls) => *controls,
            None => return Ok(()),
        };
        if let Some(state) = self.controller.state(actor) {
            if state.config.enabled != enabled {
                let mut config = state.config;
                config.enabled = enabled;
                self.controller.configure(host, actor, config)?;
            }
        }
        self.controls.insert(
            actor,
            HandControl {
                held: controls.held,
                pressed: false,
                released: false,
            },
        );
        self.controller.step(
            host,
            actor,
            &HandGrenadeEquipmentInput {
                angles: input.angles,
                gravity: input.gravity,
                quad_until: input.quad_until,
                double_until: input.double_until,
                quad_fire_until: input.quad_fire_until,
                haste: input.haste,
                no_stack_double: input.no_stack_double,
                players_collide: input.players_collide,
                pressed: controls.pressed,
                held: controls.held,
                released: controls.released,
                lifecycle: input.lifecycle,
            },
            project,
        );
        Ok(())
    }

    /// `travel(actor)`: snapshot state + canonical ammo + clock.
    pub fn travel(
        &self,
        host: &dyn HandGrenadeHost,
        actor: HandGrenadeActor,
    ) -> Result<Option<HandGrenadeTravel>, String> {
        let state = match self.controller.state(actor) {
            Some(state) => state,
            None => return Ok(None),
        };
        let (count, capacity) = host
            .ammo_entry(actor)
            .ok_or_else(|| "Equipment travel lost its canonical ammunition".to_string())?;
        Ok(Some(HandGrenadeTravel {
            state,
            ammo: InventoryEntry {
                item: HAND_GRENADE_AMMO.to_string(),
                count,
                capacity,
                count_policy: None,
            },
            seconds: host.now(),
        }))
    }

    /// `capture()`: snapshot controller (persistence codec shape),
    /// input edges, and the independent source continuations.
    pub fn capture(
        &self,
        host: &dyn HandGrenadeHost,
        independent: &dyn IndependentGameHost,
    ) -> Result<HandGrenadeRuntimeCheckpoint, String> {
        let controller = content_to_persistence_checkpoint(&self.controller.capture(host)?);
        let mut controls: Vec<HandGrenadeControl> = self
            .controls
            .iter()
            .map(|(actor, control)| HandGrenadeControl {
                actor: SavedActorId {
                    slot: actor.0 as i64,
                    generation: actor.1 as i64,
                },
                held: control.held,
                pressed: control.pressed,
                released: control.released,
            })
            .collect();
        controls.sort_by_key(|entry| (entry.actor.slot, entry.actor.generation));
        Ok(HandGrenadeRuntimeCheckpoint {
            version: 1,
            controller,
            controls,
            entities: independent.capture_entities(),
            random: self.random.checkpoint(),
        })
    }

    /// `restore(checkpoint)`: restore the independent source first,
    /// then the controller and its input edges.
    pub fn restore(
        &mut self,
        host: &dyn HandGrenadeHost,
        independent: &mut dyn IndependentGameHost,
        checkpoint: &HandGrenadeRuntimeCheckpoint,
    ) -> Result<(), String> {
        self.random.restore(&checkpoint.random)?;
        independent.restore_entities(&checkpoint.entities)?;
        let controller = persistence_to_content_checkpoint(&checkpoint.controller)?;
        self.controller.restore(host, &controller)?;
        let mut controls: HashMap<HandGrenadeActor, HandControl> = HashMap::new();
        for entry in &checkpoint.controls {
            let actor = (
                i32::try_from(entry.actor.slot)
                    .map_err(|_| "Invalid equipment input owner".to_string())?,
                i32::try_from(entry.actor.generation)
                    .map_err(|_| "Invalid equipment input owner".to_string())?,
            );
            if self.controller.state(actor).is_none() || controls.contains_key(&actor) {
                return Err("Invalid equipment input owner".to_string());
            }
            controls.insert(
                actor,
                HandControl {
                    held: entry.held,
                    pressed: entry.pressed,
                    released: entry.released,
                },
            );
        }
        if controls.len() != controller.actors.len() {
            return Err(
                "Equipment checkpoint is missing an action's input state".to_string(),
            );
        }
        self.controls = controls;
        Ok(())
    }
}
