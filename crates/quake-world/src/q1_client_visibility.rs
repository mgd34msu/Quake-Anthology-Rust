// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 client visibility.
//! Port of `src/world/gameplay/q1-client-visibility.ts`
//! (`Q1ClientVisibility`): round-robin client checking with a
//! 0.1-second cadence. Scene queries stay host-bound.

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_core::numeric::NumericOperations;

/// `Q1ClientEye` in
/// `src/world/gameplay/q1-client-visibility.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q1ClientEye {
    pub origin: Vec3,
    pub view_offset: Vec3,
}

/// `Q1ClientVisibilityState` in
/// `src/world/gameplay/q1-client-visibility.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q1ClientVisibilityState {
    pub last_check_slot: i32,
    pub last_check_time: f64,
    pub checked_cluster: Option<i32>,
}

/// `Q1VisibilityClient` in
/// `src/world/gameplay/q1-client-visibility.ts`: a `Q1ClientEye` plus
/// the eligibility legs of one reserved client slot.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1VisibilityClient {
    pub eye: Q1ClientEye,
    pub actor: Option<ActorId>,
    pub free: bool,
    pub health: f64,
    pub notarget: bool,
}

/// `Q1ClientVisibilityScene` in
/// `src/world/gameplay/q1-client-visibility.ts` (a `Pick` of
/// `SharedSceneQueries`): cluster queries over the host scene. The
/// geometry leg (used by the TS constructor for the maximum cluster)
/// stays host-bound.
pub struct Q1ClientVisibilityScene<'a> {
    pub point_leaf: &'a mut dyn FnMut(Vec3) -> i32,
    pub leaf_cluster: &'a mut dyn FnMut(i32) -> i32,
    /// Third argument is the TS `"pvs"` mode: `false` selects PVS
    /// (matching `Q1SceneQueries::cluster_visible`'s `phs: bool`).
    pub cluster_visible: &'a mut dyn FnMut(i32, i32, bool) -> bool,
}

/// Services seam for [`Q1ClientVisibility::check`] (the `client` and
/// `visibility` legs of the TS constructor argument; `maxClients` is
/// held on the struct itself).
pub struct Q1ClientVisibilityServices<'a> {
    pub client: &'a mut dyn FnMut(i32) -> Q1VisibilityClient,
    pub visibility: Q1ClientVisibilityScene<'a>,
}

/// Round-robin client visibility.
#[derive(Clone, Debug)]
pub struct Q1ClientVisibility {
    pub max_clients: i32,
    pub state: Q1ClientVisibilityState,
}

impl Q1ClientVisibility {
    pub fn new(max_clients: i32) -> Result<Self, String> {
        if max_clients < 1 {
            return Err("Q1 visibility requires reserved client slots".to_string());
        }
        Ok(Self {
            max_clients,
            state: Q1ClientVisibilityState::default(),
        })
    }

    /// Slot advance: after a 0.1-second cadence, move to the
    /// next reserved slot (wrapping to 1).
    pub fn advance_slot(&mut self, time_seconds: f64) -> Option<i32> {
        if time_seconds - self.state.last_check_time < 0.1 {
            return None;
        }
        let previous = self.state.last_check_slot.clamp(1, self.max_clients);
        let slot = if previous == self.max_clients {
            1
        } else {
            previous + 1
        };
        self.state.last_check_slot = slot;
        self.state.last_check_time = time_seconds;
        Some(slot)
    }

    pub fn capture(&self) -> Q1ClientVisibilityState {
        self.state
    }

    pub fn restore(&mut self, state: Q1ClientVisibilityState) {
        self.state = state;
    }

    /// Whether the next check must advance the slot.
    pub fn next_check_due(&self, time_seconds: f64) -> bool {
        time_seconds - self.state.last_check_time >= 0.1
    }

    /// `check` in `src/world/gameplay/q1-client-visibility.ts`:
    /// round-robin client checking with the 0.1-second cadence and a
    /// PVS cluster test. On cadence, scan forward from the previous
    /// slot (wrapping to 1) until an eligible client or a full cycle,
    /// then cache that client's eye cluster. Returns the cached
    /// client's actor when its cluster is PVS-visible from the
    /// observer's eye cluster.
    pub fn check(
        &mut self,
        observer: &Q1ClientEye,
        time_seconds: f64,
        numeric: &NumericOperations,
        services: &mut Q1ClientVisibilityServices<'_>,
    ) -> Option<ActorId> {
        if self.next_check_due(time_seconds) {
            let previous = self.state.last_check_slot.clamp(1, self.max_clients);
            let mut slot = if previous == self.max_clients {
                1
            } else {
                previous + 1
            };
            let mut client = (services.client)(slot);
            loop {
                if slot == previous
                    || (!client.free
                        && (client.health > 0.0 || client.health.is_nan())
                        && !client.notarget)
                {
                    break;
                }
                slot = if slot == self.max_clients {
                    1
                } else {
                    slot + 1
                };
                client = (services.client)(slot);
            }
            let checked_cluster = eye_cluster(&client.eye, numeric, &mut services.visibility);
            self.state = Q1ClientVisibilityState {
                last_check_slot: slot,
                last_check_time: time_seconds,
                checked_cluster: Some(checked_cluster),
            };
        }
        let client = (services.client)(self.state.last_check_slot);
        if client.free || client.health <= 0.0 {
            return None;
        }
        let checked_cluster = self.state.checked_cluster?;
        let observer_cluster = eye_cluster(observer, numeric, &mut services.visibility);
        if (services.visibility.cluster_visible)(checked_cluster, observer_cluster, false) {
            client.actor
        } else {
            None
        }
    }
}

/// `eyeCluster` in `src/world/gameplay/q1-client-visibility.ts`:
/// the cluster at the eye point (`origin + view offset`).
fn eye_cluster(
    eye: &Q1ClientEye,
    numeric: &NumericOperations,
    scene: &mut Q1ClientVisibilityScene<'_>,
) -> i32 {
    let point = Vec3 {
        x: numeric.add(eye.origin.x, eye.view_offset.x),
        y: numeric.add(eye.origin.y, eye.view_offset.y),
        z: numeric.add(eye.origin.z, eye.view_offset.z),
    };
    (scene.leaf_cluster)((scene.point_leaf)(point))
}
