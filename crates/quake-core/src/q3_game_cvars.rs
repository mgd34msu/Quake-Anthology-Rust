// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 game cvar definitions and settings host.
//! Pure tables from `src/content/q3/base/settings.ts`
//! (`q3GameCvarDefinitions`): common, missionpack, and final
//! cvars with archive/server/user/latch/readonly/norestart/
//! sysinfo flag bits. The live `Q3GameSettings` layer registers
//! through the [`Q3SettingsHost`] seam and dispatches the
//! `G_UpdateCvars` update loop over the shared registry.

use std::collections::HashMap;

use crate::command_text::ascii_fold;
use crate::cvars::{CvarFlag, CvarRegistry, CvarSnapshot};
use crate::game_format::{game_format, GameFormatArgument};

fn flag(f: CvarFlag) -> i32 {
    f.as_u32() as i32
}

/// One cvar definition.
#[derive(Clone, Debug, PartialEq)]
pub struct CvarDefinition {
    pub name: &'static str,
    pub value: &'static str,
    pub flags: i32,
    pub track: bool,
    pub team_shader: bool,
}

fn cvar(name: &'static str, value: &'static str) -> CvarDefinition {
    CvarDefinition {
        name,
        value,
        flags: 0,
        track: false,
        team_shader: false,
    }
}

fn flagged(name: &'static str, value: &'static str, flags: i32) -> CvarDefinition {
    CvarDefinition {
        name,
        value,
        flags,
        track: false,
        team_shader: false,
    }
}

fn tracked(name: &'static str, value: &'static str, flags: i32) -> CvarDefinition {
    CvarDefinition {
        name,
        value,
        flags,
        track: true,
        team_shader: false,
    }
}

/// Common cvars.
pub fn common_cvars() -> Vec<CvarDefinition> {
    vec![
        cvar("sv_cheats", ""),
        flagged("g_restarted", "0", flag(CvarFlag::ReadOnly)),
        flagged(
            "g_gametype",
            "0",
            flag(CvarFlag::ServerInfo) | flag(CvarFlag::UserInfo) | flag(CvarFlag::Latch),
        ),
        flagged(
            "sv_maxclients",
            "8",
            flag(CvarFlag::ServerInfo) | flag(CvarFlag::Latch) | flag(CvarFlag::Archive),
        ),
        flagged(
            "g_maxGameClients",
            "0",
            flag(CvarFlag::ServerInfo) | flag(CvarFlag::Latch) | flag(CvarFlag::Archive),
        ),
        tracked(
            "dmflags",
            "0",
            flag(CvarFlag::ServerInfo) | flag(CvarFlag::Archive),
        ),
        tracked(
            "fraglimit",
            "20",
            flag(CvarFlag::ServerInfo) | flag(CvarFlag::Archive) | flag(CvarFlag::NoRestart),
        ),
        tracked(
            "timelimit",
            "0",
            flag(CvarFlag::ServerInfo) | flag(CvarFlag::Archive) | flag(CvarFlag::NoRestart),
        ),
        tracked(
            "capturelimit",
            "8",
            flag(CvarFlag::ServerInfo) | flag(CvarFlag::Archive) | flag(CvarFlag::NoRestart),
        ),
        flagged("g_synchronousClients", "0", flag(CvarFlag::SystemInfo)),
        tracked("g_friendlyFire", "0", flag(CvarFlag::Archive)),
        flagged("g_teamAutoJoin", "0", flag(CvarFlag::Archive)),
        flagged("g_teamForceBalance", "0", flag(CvarFlag::Archive)),
        tracked("g_warmup", "20", flag(CvarFlag::Archive)),
        tracked("g_doWarmup", "0", 0),
        flagged("g_log", "games.log", flag(CvarFlag::Archive)),
        flagged("g_logSync", "0", flag(CvarFlag::Archive)),
        flagged("g_password", "", flag(CvarFlag::UserInfo)),
        flagged("g_banIPs", "", flag(CvarFlag::Archive)),
        flagged("g_filterBan", "1", flag(CvarFlag::Archive)),
        flagged(
            "g_needpass",
            "0",
            flag(CvarFlag::ServerInfo) | flag(CvarFlag::ReadOnly),
        ),
        cvar("dedicated", "0"),
        tracked("g_speed", "320", 0),
        tracked("g_gravity", "800", 0),
        tracked("g_knockback", "1000", 0),
        tracked("g_quadfactor", "3", 0),
        tracked("g_weaponrespawn", "5", 0),
        tracked("g_weaponTeamRespawn", "30", 0),
        tracked("g_forcerespawn", "20", 0),
        tracked("g_inactivity", "0", 0),
        cvar("g_debugMove", "0"),
        cvar("g_debugDamage", "0"),
        cvar("g_debugAlloc", "0"),
        cvar("g_motd", ""),
        cvar("com_blood", "1"),
        cvar("g_podiumDist", "80"),
        cvar("g_podiumDrop", "70"),
        flagged("g_allowVote", "1", flag(CvarFlag::Archive)),
        cvar("g_listEntity", "0"),
    ]
}

/// Missionpack cvars.
pub fn missionpack_cvars() -> Vec<CvarDefinition> {
    vec![
        cvar("g_obeliskHealth", "2500"),
        cvar("g_obeliskRegenPeriod", "1"),
        cvar("g_obeliskRegenAmount", "15"),
        flagged("g_obeliskRespawnDelay", "10", flag(CvarFlag::ServerInfo)),
        cvar("g_cubeTimeout", "30"),
        CvarDefinition {
            name: "g_redteam",
            value: "Stroggs",
            flags: flag(CvarFlag::Archive) | flag(CvarFlag::ServerInfo) | flag(CvarFlag::UserInfo),
            track: true,
            team_shader: true,
        },
        CvarDefinition {
            name: "g_blueteam",
            value: "Pagans",
            flags: flag(CvarFlag::Archive) | flag(CvarFlag::ServerInfo) | flag(CvarFlag::UserInfo),
            track: true,
            team_shader: true,
        },
        cvar("ui_singlePlayerActive", ""),
        CvarDefinition {
            name: "g_enableDust",
            value: "0",
            flags: flag(CvarFlag::ServerInfo),
            track: true,
            team_shader: false,
        },
        CvarDefinition {
            name: "g_enableBreath",
            value: "0",
            flags: flag(CvarFlag::ServerInfo),
            track: true,
            team_shader: false,
        },
        cvar("g_proxMineTimeout", "20000"),
    ]
}

/// Final (team arena) cvars.
pub fn final_cvars() -> Vec<CvarDefinition> {
    vec![
        cvar("g_smoothClients", "1"),
        flagged("pmove_fixed", "0", flag(CvarFlag::SystemInfo)),
        flagged("pmove_msec", "8", flag(CvarFlag::SystemInfo)),
        flagged("pmove_ladders", "1", flag(CvarFlag::SystemInfo)),
        cvar("g_rankings", "0"),
        cvar("sv_enableRankings", "0"),
        flagged("sv_rankingsActive", "0", flag(CvarFlag::ReadOnly)),
        flagged(
            "sv_rankingsGameKey",
            "",
            flag(CvarFlag::ReadOnly) | flag(CvarFlag::ServerInfo),
        ),
        flagged(
            "sv_rankingsGameID",
            "",
            flag(CvarFlag::ReadOnly) | flag(CvarFlag::ServerInfo),
        ),
    ]
}

/// `q3GameCvarDefinitions`: common + optional missionpack + final.
pub fn q3_game_cvar_definitions(missionpack: bool) -> Vec<CvarDefinition> {
    let mut all = common_cvars();
    if missionpack {
        all.extend(missionpack_cvars());
    }
    all.extend(final_cvars());
    all
}

/// `Q3SettingsHost` interface in `settings.ts`: the shared cvar registry
/// plus the `sendServerCommand`/`remapTeams` host effects. Implementors
/// expose their registry; [`Q3GameSettings`] drives registration and the
/// `G_UpdateCvars` update loop through this seam.
pub trait Q3SettingsHost {
    /// The shared cvar registry (`host.cvars`).
    fn cvars(&self) -> &CvarRegistry;
    /// Mutable registry access for `register` (`host.cvars.register`).
    fn cvars_mut(&mut self) -> &mut CvarRegistry;
    /// `sendServerCommand(client, command)`.
    fn send_server_command(&mut self, client: i32, command: &str);
    /// `remapTeams()`.
    fn remap_teams(&mut self);
}

/// `Q3GameSettings` in `settings.ts`: snapshots of the shared game cvars
/// taken at registration and refreshed by [`Q3GameSettings::update`].
/// `missionpack` selects the missionpack table (`product === "missionpack"`).
/// `order` tracks the TS `Map` insertion order of `snapshots` (names in the
/// order first set: definitions order from `register`, or restored-list
/// order from `restoreSaveState`); updating an existing snapshot keeps its
/// position.
pub struct Q3GameSettings {
    pub missionpack: bool,
    pub definitions: Vec<CvarDefinition>,
    snapshots: HashMap<String, CvarSnapshot>,
    order: Vec<String>,
}

impl Q3GameSettings {
    /// `constructor(host, product)`: snapshots fill in on `register`; the
    /// host is borrowed per call through [`Q3SettingsHost`].
    pub fn new(missionpack: bool) -> Self {
        Self {
            missionpack,
            definitions: q3_game_cvar_definitions(missionpack),
            snapshots: HashMap::new(),
            order: Vec::new(),
        }
    }

    /// `register(buildDate)`: registers `gamename`/`gamedate` alongside
    /// `g_restarted`, then every definition. The TS `undefined`-throw is
    /// unreachable here: `CvarRegistry::register` is infallible.
    pub fn register(&mut self, build_date: &str, host: &mut dyn Q3SettingsHost) {
        for definition in self.definitions.clone() {
            if definition.name == "g_restarted" {
                host.cvars_mut().register(
                    "gamename",
                    "baseq3",
                    flag(CvarFlag::ServerInfo) as u32 | flag(CvarFlag::ReadOnly) as u32,
                );
                host.cvars_mut()
                    .register("gamedate", build_date, flag(CvarFlag::ReadOnly) as u32);
            }
            let current = host.cvars_mut().register(
                definition.name,
                definition.value,
                definition.flags as u32,
            );
            if self
                .snapshots
                .insert(definition.name.to_string(), current)
                .is_none()
            {
                self.order.push(definition.name.to_string());
            }
        }
    }

    /// `snapshot(name)`.
    pub fn snapshot(&self, name: &str) -> &CvarSnapshot {
        self.snapshots
            .get(name)
            .unwrap_or_else(|| panic!("Unregistered Q3 game cvar {name}"))
    }

    /// `integer(name)`.
    pub fn integer(&self, name: &str) -> i32 {
        self.snapshot(name).integer_value
    }

    /// `number(name)`: `Math.fround(numericValue)`; the stored
    /// `numeric_value` is already f32 (fround-ed by the registry).
    pub fn number(&self, name: &str) -> f32 {
        self.snapshot(name).numeric_value
    }

    /// `string(name)`.
    pub fn string(&self, name: &str) -> &str {
        &self.snapshot(name).value
    }

    /// `update()` (`G_UpdateCvars`): refreshes snapshots from the shared
    /// registry, announces tracked changes on client -1, and remaps teams
    /// once when any team-shader cvar changed.
    pub fn update(&mut self, host: &mut dyn Q3SettingsHost) {
        let mut remapped = false;
        for definition in self.definitions.clone() {
            let previous = match self.snapshots.get(definition.name) {
                Some(previous) => previous.clone(),
                None => panic!("Unregistered Q3 game cvar {}", definition.name),
            };
            let current = match host.cvars().get(definition.name) {
                Some(current) => current,
                None => panic!("Game cvar disappeared: {}", definition.name),
            };
            self.snapshots
                .insert(definition.name.to_string(), current.clone());
            if previous.modification_count == current.modification_count {
                continue;
            }
            if definition.track {
                let line = game_format(
                    "print \"Server: %s changed to %s\n\"",
                    &[
                        GameFormatArgument::Text(definition.name.to_string()),
                        GameFormatArgument::Text(current.value.clone()),
                    ],
                    32_000,
                );
                host.send_server_command(-1, &line);
            }
            if definition.team_shader {
                remapped = true;
            }
        }
        if remapped {
            host.remap_teams();
        }
    }

    /// `captureSaveState`: retained snapshots (`captureModuleCvar`) in TS
    /// `Map` insertion order (`snapshots.values()`): definitions order after
    /// `register`, restored-list order after `restoreSaveState`.
    pub fn capture_save_state(&self) -> Vec<CvarSnapshot> {
        self.order
            .iter()
            .filter_map(|name| self.snapshots.get(name).cloned())
            .collect()
    }

    /// `restoreSaveState`: validates the saved list against the definitions
    /// (`readModuleCvar`), folding names case-insensitively, and replaces
    /// the retained snapshots (in saved-list order, canonicalized).
    pub fn restore_save_state(&mut self, saved: &[CvarSnapshot]) -> Result<(), String> {
        if saved.len() != self.definitions.len() {
            return Err("invalid settings snapshot names".to_string());
        }
        let folded: HashMap<String, String> = self
            .definitions
            .iter()
            .map(|definition| (ascii_fold(definition.name), definition.name.to_string()))
            .collect();
        let mut restored: HashMap<String, CvarSnapshot> = HashMap::new();
        let mut order: Vec<String> = Vec::with_capacity(saved.len());
        for snapshot in saved {
            let Some(name) = folded.get(&ascii_fold(&snapshot.name)) else {
                return Err("invalid settings snapshot names".to_string());
            };
            if restored.contains_key(name) {
                return Err("invalid settings snapshot names".to_string());
            }
            restored.insert(name.clone(), snapshot.clone());
            order.push(name.clone());
        }
        if restored.len() != self.definitions.len() {
            return Err("invalid settings snapshot names".to_string());
        }
        self.snapshots = restored;
        self.order = order;
        Ok(())
    }
}
