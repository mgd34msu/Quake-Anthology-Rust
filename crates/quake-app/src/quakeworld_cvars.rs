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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn table_defaults() {
        assert_eq!(QUAKEWORLD_ENGINE_CVARS.len(), 11);
        assert_eq!(QUAKEWORLD_ENGINE_CVARS[0], ("sv_phs", "1"));
        assert_eq!(QUAKEWORLD_ENGINE_CVARS[4], ("sv_airaccelerate", "0.7"));
        assert_eq!(QUAKEWORLD_ENGINE_CVARS[10], ("sv_highchars", "1"));
        assert_eq!(MAXSPECTATORS, ("maxspectators", "8"));
    }

    #[test]
    fn registers_absent_only() {
        let registered = RefCell::new(Vec::new());
        register_quakeworld_engine_cvars(
            |name| name == "sv_phs",
            |name, value, server_info| {
                registered.borrow_mut().push((
                    name.to_string(),
                    value.to_string(),
                    server_info,
                ));
            },
        );
        let registered = registered.borrow();
        assert_eq!(registered.len(), 11);
        assert!(!registered.iter().any(|(name, _, _)| name == "sv_phs"));
        assert_eq!(
            registered.last().unwrap(),
            &("maxspectators".to_string(), "8".to_string(), true)
        );
    }
}
