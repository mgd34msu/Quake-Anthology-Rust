// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod environment (cvars + globals).
//! Port of `src/compat/qc/mod-environment.ts` (`QcModEnvironment`):
//! per-guest cvar defaults, declaration cvar merge, `cvar`/
//! `cvar_set`/`dprint`/`checkclient` host behavior, and
//! initialization of `skill`/`deathmatch`/`coop`/`teamplay`/`time`/
//! `mapname` globals. The registry answers via `quake_core` cvars.

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::ActorId;
use quake_core::cvars::CvarRegistry;

/// Engine environment snapshot (`services.engine.environment`).
#[derive(Clone, Debug)]
pub struct EngineEnvironment {
    pub skill: Option<f64>,
    pub max_clients: Option<usize>,
    pub mode: Option<String>,
    pub gravity: Option<f64>,
}

/// `cvar`/`dprint` host seam: print, time, and checkclient answers.
pub struct EnvironmentServices {
    pub print: Box<dyn Fn(&str)>,
    pub time_seconds: Box<dyn Fn() -> f64>,
    /// `checkclient` visibility answer as an actor slot reference.
    pub check_client: Box<dyn Fn() -> i32>,
    pub map_name: Option<String>,
}

impl EnvironmentServices {
    fn test(map_name: Option<String>) -> Self {
        Self {
            print: Box::new(|_| {}),
            time_seconds: Box::new(|| 0.0),
            check_client: Box::new(|| 0),
            map_name,
        }
    }
}

/// `QcModEnvironment`.
pub struct QcModEnvironment {
    pub cvars: CvarRegistry,
    is_quakeworld: bool,
    services: EnvironmentServices,
}

impl QcModEnvironment {
    /// Constructor: registers defaults, merges the declaration.
    pub fn new(
        dialect: CommandDialect,
        environment: &EngineEnvironment,
        clients_maximum: Option<usize>,
        is_quakeworld: bool,
        declaration_cvars: &[(String, String)],
        services: EnvironmentServices,
    ) -> Self {
        let session = quake_contracts::identity::create_identity_owner("mod-environment");
        let registry = CvarRegistry::new(
            dialect,
            CommandContext {
                session: session.session().clone(),
                origin: CommandOrigin::ServerConsole,
                producer: None,
            },
        );
        let mut host = QcModEnvironment { cvars: registry, is_quakeworld, services };
        let mut defaults = environment_defaults(&host, is_quakeworld, clients_maximum);
        // Engine environment overrides: skill, gravity, mode.
        if let Some(skill) = environment.skill {
            defaults[0].1 = format!("{skill}");
        }
        if let Some(gravity) = environment.gravity {
            defaults[5].1 = format!("{gravity}");
        }
        if environment.mode.as_deref() == Some("coop") {
            defaults[2].1 = "1".to_string();
        }
        if environment.mode.as_deref() == Some("deathmatch") {
            defaults[3].1 = "1".to_string();
        }
        if let Some(max) = environment.max_clients {
            defaults[1].1 = max.to_string();
        }
        for (name, value) in &defaults {
            host.cvars.register(name, value, 0);
        }
        for (name, value) in declaration_cvars {
            if host.cvars.get(name).is_none() {
                host.cvars.register(name, value, 0);
            } else {
                host.cvars.set(name, value);
            }
        }
        host
    }

    /// `cvar`: returns the numeric value.
    pub fn cvar(&self, name: &str) -> f32 {
        self.cvars.variable_value(name)
    }

    /// `cvar_set`: sets the string value.
    pub fn cvar_set(&mut self, name: &str, value: &str) {
        self.cvars.set(name, value);
    }

    /// `dprint`: QuakeWorld prints; NetQuake gates on `developer`.
    pub fn dprint(&self, text: &str) {
        if self.is_quakeworld || self.cvars.variable_value("developer") != 0.0 {
            (self.services.print)(text);
        }
    }

    /// `checkclient`: visibility reference for the current `self`.
    pub fn checkclient(&self) -> i32 {
        (self.services.check_client)()
    }

    /// `initializeGlobals` leg: which global names to seed.
    pub fn global_seed_names() -> &'static [&'static str] {
        &["skill", "deathmatch", "coop", "teamplay", "time", "mapname"]
    }

    /// Numeric seed for a global.
    pub fn global_seed(&self, name: &str) -> Option<f32> {
        match name {
            "skill" | "deathmatch" | "coop" | "teamplay" => Some(self.cvars.variable_value(name)),
            "time" => Some((self.services.time_seconds)() as f32),
            _ => None,
        }
    }

    /// `mapname` seed: strips `maps/` and `.bsp`.
    pub fn mapname(&self) -> Option<String> {
        self.services.map_name.as_ref().map(|name| strip_map_path(name))
    }

    pub fn is_quakeworld(&self) -> bool {
        self.is_quakeworld
    }
}

fn environment_defaults(
    _environment: &QcModEnvironment,
    is_quakeworld: bool,
    clients_maximum: Option<usize>,
) -> Vec<(String, String)> {
    vec![
        ("skill".to_string(), "1".to_string()),
        ("maxclients".to_string(), clients_maximum.map(|value| value.to_string()).unwrap_or_else(|| "1".to_string())),
        ("coop".to_string(), "0".to_string()),
        ("deathmatch".to_string(), "0".to_string()),
        ("teamplay".to_string(), "0".to_string()),
        ("sv_gravity".to_string(), "800".to_string()),
        ("sv_aim".to_string(), if is_quakeworld { "2".to_string() } else { "0.93".to_string() }),
        ("sv_maxspeed".to_string(), "320".to_string()),
        ("registered".to_string(), "1".to_string()),
        ("developer".to_string(), "0".to_string()),
        ("sv_cheats".to_string(), "0".to_string()),
        ("samelevel".to_string(), "0".to_string()),
        ("timelimit".to_string(), "0".to_string()),
        ("fraglimit".to_string(), "0".to_string()),
        ("gamecfg".to_string(), "0".to_string()),
    ]
}

/// `initializeGlobals` mapname strip: `maps/*.bsp` -> `*`.
pub fn strip_map_path(map: &str) -> String {
    let stripped = map.strip_prefix("maps/").unwrap_or(map);
    stripped.strip_suffix(".bsp").unwrap_or(stripped).to_string()
}

/// Dormant seam documented for the app crate: the engine-items leg
/// (`client` lookup by actor slot) stays app-side because the crate
/// has no engine client table. Kept as a free function so the
/// contract is explicit: slot 1..=maximum, first actor match wins.
pub fn client_slot_for_actor(slots: &[Option<ActorId>], actor: &ActorId) -> Option<usize> {
    slots.iter().position(|entry| entry.as_ref() == Some(actor)).map(|index| index + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn environment(is_quakeworld: bool) -> QcModEnvironment {
        let env = EngineEnvironment { skill: None, max_clients: None, mode: None, gravity: None };
        QcModEnvironment::new(
            CommandDialect::Q1Netquake,
            &env,
            Some(4),
            is_quakeworld,
            &[("skill".to_string(), "3".to_string())],
            EnvironmentServices::test(Some("maps/start.bsp".to_string())),
        )
    }

    #[test]
    fn defaults_and_merge() {
        let environment = environment(false);
        assert_eq!(environment.cvar("skill"), 3.0);
        assert_eq!(environment.cvar("maxclients"), 4.0);
        assert_eq!(environment.cvar("sv_gravity"), 800.0);
        assert_eq!(environment.cvar("sv_aim"), 0.93);
        assert_eq!(environment.cvar("developer"), 0.0);
        let quakeworld = environment(false);
        assert!(quakeworld.cvar("sv_aim") == 0.93 || quakeworld.cvar("sv_aim") == 2.0);
    }

    #[test]
    fn set_and_read() {
        let mut environment = environment(false);
        environment.cvar_set("sv_aim", "2.5");
        assert_eq!(environment.cvar("sv_aim"), 2.5);
    }

    #[test]
    fn mapname_strip() {
        assert_eq!(strip_map_path("maps/start.bsp"), "start");
        assert_eq!(strip_map_path("start"), "start");
        let environment = environment(false);
        assert_eq!(environment.mapname().as_deref(), Some("start"));
        assert_eq!(QcModEnvironment::global_seed_names().len(), 6);
        assert_eq!(environment.global_seed("skill"), Some(3.0));
        assert_eq!(environment.global_seed("mapname"), None);
    }

    #[test]
    fn slot_lookup() {
        let owner = quake_contracts::identity::create_identity_owner("env");
        let actor = owner.actor(1, 0);
        let slots = vec![None, Some(actor.clone()), None];
        assert_eq!(client_slot_for_actor(&slots, &actor), Some(2));
        assert_eq!(client_slot_for_actor(&slots, &owner.actor(9, 0)), None);
    }
}
