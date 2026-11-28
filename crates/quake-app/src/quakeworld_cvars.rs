// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld engine cvar defaults.
//! Port of `src/app/bootstrap/simulation/quakeworld-cvars.ts`
//! (`registerQuakeWorldEngineCvars`) as a data table. Registry wiring
//! stays with the settings owner.

/// Engine cvars registered only when absent.
pub const QUAKEWORLD_ENGINE_CVARS: [(&str, &str); 11] = [
    ("sv_phs", "1"),
    ("sv_stopspeed", "100"),
    ("sv_spectatormaxspeed", "500"),
    ("sv_accelerate", "10"),
    ("sv_airaccelerate", "0.7"),
    ("sv_wateraccelerate", "10"),
    ("sv_friction", "4"),
    ("sv_waterfriction", "4"),
    ("password", ""),
    ("spectator_password", ""),
    ("sv_highchars", "1"),
];

/// Server-info cvar registered unconditionally.
pub const MAXSPECTATORS: (&str, &str) = ("maxspectators", "8");

/// Register defaults for absent cvars; unconditional server-info cvar.
pub fn register_quakeworld_engine_cvars(
    exists: impl Fn(&str) -> bool,
    register: impl Fn(&str, &str, bool),
) {
    for (name, value) in QUAKEWORLD_ENGINE_CVARS {
        if !exists(name) {
            register(name, value, false);
        }
    }
    register(MAXSPECTATORS.0, MAXSPECTATORS.1, true);
}
