// NEEDS-LIB-REGISTRATION: pub mod app_startup_config; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Startup script ordering live layer.
//! Port of `src/app/bootstrap/startup-config.ts`: `startupScripts`
//! per dialect, script-depth walking, `StartupConfig` stage machine
//! (`defaultsApplied`/`archiveApplied`/launch options), and the
//! scoped script-reader root selection. File reads stay host-bound.

/// `StartupScriptScope` in TS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupScriptScope {
    Mounted,
    User,
    BaseLoose,
    GameLoose,
    Loose,
    Seat,
}

/// One startup script entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupScript {
    pub name: String,
    pub scope: StartupScriptScope,
}

/// Command dialects that order startup scripts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupDialect {
    Q1Netquake,
    Q1Quakeworld,
    Q3,
    Q2Classic,
    Q2Rerelease,
}

/// `startupScripts` in TS (non-dedicated branch).
pub fn startup_scripts(dialect: StartupDialect, has_mod: bool) -> Vec<StartupScript> {
    match dialect {
        StartupDialect::Q1Netquake | StartupDialect::Q1Quakeworld => vec![StartupScript {
            name: "quake.rc".to_string(),
            scope: StartupScriptScope::Mounted,
        }],
        StartupDialect::Q3 => vec![
            StartupScript {
                name: "default.cfg".to_string(),
                scope: StartupScriptScope::Mounted,
            },
            StartupScript {
                name: "q3config.cfg".to_string(),
                scope: StartupScriptScope::User,
            },
            StartupScript {
                name: "autoexec.cfg".to_string(),
                scope: StartupScriptScope::User,
            },
        ],
        StartupDialect::Q2Rerelease => {
            let mut scripts = vec![
                StartupScript {
                    name: "default.cfg".to_string(),
                    scope: StartupScriptScope::Mounted,
                },
                StartupScript {
                    name: "config.cfg".to_string(),
                    scope: StartupScriptScope::Loose,
                },
            ];
            if has_mod {
                scripts.push(StartupScript {
                    name: "autoexec.cfg".to_string(),
                    scope: StartupScriptScope::BaseLoose,
                });
            }
            scripts.push(StartupScript {
                name: "autoexec.cfg".to_string(),
                scope: StartupScriptScope::GameLoose,
            });
            scripts.push(StartupScript {
                name: "postexec.cfg".to_string(),
                scope: StartupScriptScope::Loose,
            });
            scripts
        }
        StartupDialect::Q2Classic => vec![
            StartupScript {
                name: "default.cfg".to_string(),
                scope: StartupScriptScope::Mounted,
            },
            StartupScript {
                name: "config.cfg".to_string(),
                scope: StartupScriptScope::User,
            },
            StartupScript {
                name: "autoexec.cfg".to_string(),
                scope: StartupScriptScope::GameLoose,
            },
        ],
    }
}

/// Dedicated QuakeWorld servers only run `server.cfg`.
pub fn startup_scripts_dedicated(
    dedicated_quakeworld: bool,
    dialect: StartupDialect,
    has_mod: bool,
) -> Vec<StartupScript> {
    if dedicated_quakeworld {
        vec![StartupScript {
            name: "server.cfg".to_string(),
            scope: StartupScriptScope::User,
        }]
    } else {
        startup_scripts(dialect, has_mod)
    }
}

/// Seat-scope scripts (`scope: "seat"` branch in TS).
pub fn seat_startup_scripts(dialect: StartupDialect) -> Vec<StartupScript> {
    vec![
        StartupScript {
            name: if dialect == StartupDialect::Q3 {
                "q3config.cfg".to_string()
            } else {
                "config.cfg".to_string()
            },
            scope: StartupScriptScope::Seat,
        },
        StartupScript {
            name: "autoexec.cfg".to_string(),
            scope: StartupScriptScope::Seat,
        },
    ]
}

/// Depth of nested script origins (caller chain length).
pub fn script_depth(chain: &[bool]) -> usize {
    chain.iter().filter(|nested| **nested).count()
}

/// Direct-read scope: active script names resolve to their own scope,
/// otherwise the reader falls back to user/seat/mounted.
pub fn read_script_scope(
    active_name: Option<&str>,
    requested: &str,
    depth: usize,
    caller_depth: usize,
    q1_child: bool,
) -> StartupScriptScope {
    if let Some(active) = active_name {
        if depth == caller_depth && requested == active {
            return match active {
                "default.cfg" | "quake.rc" => StartupScriptScope::Mounted,
                "config.cfg" | "q3config.cfg" | "autoexec.cfg" if active == "autoexec.cfg" => {
                    StartupScriptScope::User
                }
                _ => StartupScriptScope::User,
            };
        }
    }
    if q1_child && requested == "default.cfg" {
        return StartupScriptScope::Mounted;
    }
    StartupScriptScope::User
}

/// Loose-root order for a scope (game roots precede base roots).
pub fn loose_root_order(scope: StartupScriptScope) -> &'static str {
    match scope {
        StartupScriptScope::BaseLoose => "base",
        StartupScriptScope::GameLoose => "game",
        StartupScriptScope::Loose => "game-then-base",
        _ => "none",
    }
}

/// `StartupConfig` stage flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupStages {
    pub defaults_applied: bool,
    pub archive_applied: bool,
    pub completed: bool,
    pub has_failure: bool,
}

impl StartupStages {
    pub fn new(seat_scope: bool) -> Self {
        Self {
            defaults_applied: seat_scope,
            archive_applied: false,
            completed: false,
            has_failure: false,
        }
    }

    /// Q3 safe mode skips `q3config.cfg` but still archives.
    pub fn skip_script(safe_mode: bool, dialect: StartupDialect, name: &str) -> bool {
        safe_mode && dialect == StartupDialect::Q3 && name == "q3config.cfg"
    }

    /// Script completion stages: defaults on `default.cfg`, archive on
    /// `config.cfg`/`q3config.cfg`, launch options at completion.
    pub fn on_script_complete(&mut self, name: &str, direct: bool) -> Vec<&'static str> {
        let mut fired = Vec::new();
        if name == "default.cfg" && !self.defaults_applied {
            self.defaults_applied = true;
            fired.push("defaults");
        }
        if (name == "config.cfg" || name == "q3config.cfg") && !self.archive_applied {
            self.archive_applied = true;
            fired.push("archive");
        }
        if direct {
            fired.push("script-done");
        }
        fired
    }

    pub fn ready_to_complete(&self) -> bool {
        self.defaults_applied && self.archive_applied
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_ordering_per_dialect() {
        assert_eq!(startup_scripts(StartupDialect::Q3, false).len(), 3);
        assert_eq!(
            startup_scripts(StartupDialect::Q1Netquake, false)[0].name,
            "quake.rc"
        );
        assert_eq!(startup_scripts(StartupDialect::Q2Rerelease, true).len(), 5);
        assert_eq!(startup_scripts(StartupDialect::Q2Rerelease, false).len(), 4);
        assert_eq!(startup_scripts(StartupDialect::Q2Classic, false).len(), 3);
        assert_eq!(
            startup_scripts_dedicated(true, StartupDialect::Q3, false)[0].name,
            "server.cfg"
        );
        assert_eq!(
            seat_startup_scripts(StartupDialect::Q3)[0].name,
            "q3config.cfg"
        );
        assert_eq!(
            seat_startup_scripts(StartupDialect::Q2Classic)[0].name,
            "config.cfg"
        );
    }

    #[test]
    fn depth_and_scope_resolution() {
        assert_eq!(script_depth(&[true, true, false]), 2);
        assert_eq!(
            read_script_scope(Some("quake.rc"), "quake.rc", 0, 0, false),
            StartupScriptScope::Mounted
        );
        assert_eq!(
            read_script_scope(Some("quake.rc"), "default.cfg", 1, 0, true),
            StartupScriptScope::Mounted
        );
        assert_eq!(
            read_script_scope(None, "autoexec.cfg", 2, 0, false),
            StartupScriptScope::User
        );
        assert_eq!(
            loose_root_order(StartupScriptScope::Loose),
            "game-then-base"
        );
    }

    #[test]
    fn stages_fire_once() {
        let mut stages = StartupStages::new(false);
        assert!(!stages.ready_to_complete());
        let fired = stages.on_script_complete("default.cfg", true);
        assert!(fired.contains(&"defaults"));
        let fired = stages.on_script_complete("q3config.cfg", true);
        assert!(fired.contains(&"archive"));
        assert!(stages.ready_to_complete());
        let fired = stages.on_script_complete("autoexec.cfg", true);
        assert_eq!(fired, vec!["script-done"]);
    }

    #[test]
    fn safe_mode_skip() {
        assert!(StartupStages::skip_script(
            true,
            StartupDialect::Q3,
            "q3config.cfg"
        ));
        assert!(!StartupStages::skip_script(
            false,
            StartupDialect::Q3,
            "q3config.cfg"
        ));
        assert!(!StartupStages::skip_script(
            true,
            StartupDialect::Q3,
            "autoexec.cfg"
        ));
    }
}
