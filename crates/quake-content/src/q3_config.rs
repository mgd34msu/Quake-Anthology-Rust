// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client cvar table. Pure core of
//! `src/content/q3/presentation/config.ts` (CG_RegisterCvars).
//! Generated from the TS oracle; flag letters A/C/R/U/S kept verbatim.

pub const MAX_CLIENTS: i32 = 64;
pub const CS_PLAYERS: i32 = 544;
pub const MAX_CVAR_VALUE_STRING: usize = 256;
pub const MAX_TOKEN_CHARS: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CvarDef {
    pub symbol: &'static str,
    pub name: &'static str,
    pub default: &'static str,
    pub flags: &'static str,
}

pub const BASE_CVARS: &[CvarDef] = &[
    CvarDef {
        symbol: "cg_ignore",
        name: "cg_ignore",
        default: "0",
        flags: "",
    },
    CvarDef {
        symbol: "cg_autoswitch",
        name: "cg_autoswitch",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawGun",
        name: "cg_drawGun",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_zoomFov",
        name: "cg_zoomfov",
        default: "22.5",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_fov",
        name: "cg_fov",
        default: "90",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_viewsize",
        name: "cg_viewsize",
        default: "100",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_stereoSeparation",
        name: "cg_stereoSeparation",
        default: "0.4",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_shadows",
        name: "cg_shadows",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_gibs",
        name: "cg_gibs",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_draw2D",
        name: "cg_draw2D",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawStatus",
        name: "cg_drawStatus",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawTimer",
        name: "cg_drawTimer",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawFPS",
        name: "cg_drawFPS",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawSnapshot",
        name: "cg_drawSnapshot",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_draw3dIcons",
        name: "cg_draw3dIcons",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawIcons",
        name: "cg_drawIcons",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawAmmoWarning",
        name: "cg_drawAmmoWarning",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawAttacker",
        name: "cg_drawAttacker",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawCrosshair",
        name: "cg_drawCrosshair",
        default: "4",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawCrosshairNames",
        name: "cg_drawCrosshairNames",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawRewards",
        name: "cg_drawRewards",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_crosshairSize",
        name: "cg_crosshairSize",
        default: "24",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_crosshairHealth",
        name: "cg_crosshairHealth",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_crosshairX",
        name: "cg_crosshairX",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_crosshairY",
        name: "cg_crosshairY",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_brassTime",
        name: "cg_brassTime",
        default: "2500",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_simpleItems",
        name: "cg_simpleItems",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_addMarks",
        name: "cg_marks",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_lagometer",
        name: "cg_lagometer",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_railTrailTime",
        name: "cg_railTrailTime",
        default: "400",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_gun_x",
        name: "cg_gunX",
        default: "0",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_gun_y",
        name: "cg_gunY",
        default: "0",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_gun_z",
        name: "cg_gunZ",
        default: "0",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_centertime",
        name: "cg_centertime",
        default: "3",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_runpitch",
        name: "cg_runpitch",
        default: "0.002",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_runroll",
        name: "cg_runroll",
        default: "0.005",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_bobup",
        name: "cg_bobup",
        default: "0.005",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_bobpitch",
        name: "cg_bobpitch",
        default: "0.002",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_bobroll",
        name: "cg_bobroll",
        default: "0.002",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_swingSpeed",
        name: "cg_swingSpeed",
        default: "0.3",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_animSpeed",
        name: "cg_animspeed",
        default: "1",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_debugAnim",
        name: "cg_debuganim",
        default: "0",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_debugPosition",
        name: "cg_debugposition",
        default: "0",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_debugEvents",
        name: "cg_debugevents",
        default: "0",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_errorDecay",
        name: "cg_errordecay",
        default: "100",
        flags: "",
    },
    CvarDef {
        symbol: "cg_nopredict",
        name: "cg_nopredict",
        default: "0",
        flags: "",
    },
    CvarDef {
        symbol: "cg_noPlayerAnims",
        name: "cg_noplayeranims",
        default: "0",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_showmiss",
        name: "cg_showmiss",
        default: "0",
        flags: "",
    },
    CvarDef {
        symbol: "cg_footsteps",
        name: "cg_footsteps",
        default: "1",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_tracerChance",
        name: "cg_tracerchance",
        default: "0.4",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_tracerWidth",
        name: "cg_tracerwidth",
        default: "1",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_tracerLength",
        name: "cg_tracerlength",
        default: "100",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_thirdPersonRange",
        name: "cg_thirdPersonRange",
        default: "40",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_thirdPersonAngle",
        name: "cg_thirdPersonAngle",
        default: "0",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_thirdPerson",
        name: "cg_thirdPerson",
        default: "0",
        flags: "",
    },
    CvarDef {
        symbol: "cg_teamChatTime",
        name: "cg_teamChatTime",
        default: "3000",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_teamChatHeight",
        name: "cg_teamChatHeight",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_forceModel",
        name: "cg_forceModel",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_predictItems",
        name: "cg_predictItems",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_deferPlayers",
        name: "cg_deferPlayers",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_drawTeamOverlay",
        name: "cg_drawTeamOverlay",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_teamOverlayUserinfo",
        name: "teamoverlay",
        default: "0",
        flags: "R|U",
    },
    CvarDef {
        symbol: "cg_stats",
        name: "cg_stats",
        default: "0",
        flags: "",
    },
    CvarDef {
        symbol: "cg_drawFriend",
        name: "cg_drawFriend",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_teamChatsOnly",
        name: "cg_teamChatsOnly",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_noVoiceChats",
        name: "cg_noVoiceChats",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_noVoiceText",
        name: "cg_noVoiceText",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_buildScript",
        name: "com_buildScript",
        default: "0",
        flags: "",
    },
    CvarDef {
        symbol: "cg_paused",
        name: "cl_paused",
        default: "0",
        flags: "R",
    },
    CvarDef {
        symbol: "cg_blood",
        name: "com_blood",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_synchronousClients",
        name: "g_synchronousClients",
        default: "0",
        flags: "",
    },
    CvarDef {
        symbol: "cg_cameraOrbit",
        name: "cg_cameraOrbit",
        default: "0",
        flags: "C",
    },
    CvarDef {
        symbol: "cg_cameraOrbitDelay",
        name: "cg_cameraOrbitDelay",
        default: "50",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_timescaleFadeEnd",
        name: "cg_timescaleFadeEnd",
        default: "1",
        flags: "",
    },
    CvarDef {
        symbol: "cg_timescaleFadeSpeed",
        name: "cg_timescaleFadeSpeed",
        default: "0",
        flags: "",
    },
    CvarDef {
        symbol: "cg_timescale",
        name: "timescale",
        default: "1",
        flags: "",
    },
    CvarDef {
        symbol: "cg_scorePlum",
        name: "cg_scorePlums",
        default: "1",
        flags: "U|A",
    },
    CvarDef {
        symbol: "cg_smoothClients",
        name: "cg_smoothClients",
        default: "0",
        flags: "U|A",
    },
    CvarDef {
        symbol: "cg_cameraMode",
        name: "com_cameraMode",
        default: "0",
        flags: "C",
    },
    CvarDef {
        symbol: "pmove_fixed",
        name: "pmove_fixed",
        default: "0",
        flags: "",
    },
    CvarDef {
        symbol: "pmove_msec",
        name: "pmove_msec",
        default: "8",
        flags: "",
    },
    CvarDef {
        symbol: "pmove_ladders",
        name: "pmove_ladders",
        default: "1",
        flags: "",
    },
    CvarDef {
        symbol: "cg_noTaunt",
        name: "cg_noTaunt",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_noProjectileTrail",
        name: "cg_noProjectileTrail",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_smallFont",
        name: "ui_smallFont",
        default: "0.25",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_bigFont",
        name: "ui_bigFont",
        default: "0.4",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_oldRail",
        name: "cg_oldRail",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_oldRocket",
        name: "cg_oldRocket",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_oldPlasma",
        name: "cg_oldPlasma",
        default: "1",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_trueLightning",
        name: "cg_trueLightning",
        default: "0.0",
        flags: "A",
    },
];

pub const MISSIONPACK_CVARS: &[CvarDef] = &[
    CvarDef {
        symbol: "cg_redTeamName",
        name: "g_redteam",
        default: "Stroggs",
        flags: "A|S|U",
    },
    CvarDef {
        symbol: "cg_blueTeamName",
        name: "g_blueteam",
        default: "Pagans",
        flags: "A|S|U",
    },
    CvarDef {
        symbol: "cg_currentSelectedPlayer",
        name: "cg_currentSelectedPlayer",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_currentSelectedPlayerName",
        name: "cg_currentSelectedPlayerName",
        default: "",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_singlePlayer",
        name: "ui_singlePlayerActive",
        default: "0",
        flags: "U",
    },
    CvarDef {
        symbol: "cg_enableDust",
        name: "g_enableDust",
        default: "0",
        flags: "S",
    },
    CvarDef {
        symbol: "cg_enableBreath",
        name: "g_enableBreath",
        default: "0",
        flags: "S",
    },
    CvarDef {
        symbol: "cg_singlePlayerActive",
        name: "ui_singlePlayerActive",
        default: "0",
        flags: "U",
    },
    CvarDef {
        symbol: "cg_recordSPDemo",
        name: "ui_recordSPDemo",
        default: "0",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_recordSPDemoName",
        name: "ui_recordSPDemoName",
        default: "",
        flags: "A",
    },
    CvarDef {
        symbol: "cg_obeliskRespawnDelay",
        name: "g_obeliskRespawnDelay",
        default: "10",
        flags: "S",
    },
    CvarDef {
        symbol: "cg_hudFiles",
        name: "cg_hudFiles",
        default: "ui/hud.txt",
        flags: "A",
    },
];

/// `ClientHudCvar` names (`hud.ts`).
pub const CLIENT_HUD_CVARS: &[&str] = &[
    "cg_draw2D",
    "cg_drawStatus",
    "cg_drawIcons",
    "cg_draw3dIcons",
    "cg_drawRewards",
    "cg_drawCrosshair",
    "cg_crosshairHealth",
    "cg_crosshairSize",
    "cg_crosshairX",
    "cg_crosshairY",
    "cg_drawCrosshairNames",
    "cg_drawAmmoWarning",
    "cg_paused",
];

/// `ClientHudCornerCvar` names (`hud-corners.ts`).
pub const CLIENT_HUD_CORNER_CVARS: &[&str] = &[
    "cg_drawTeamOverlay",
    "cg_drawSnapshot",
    "cg_drawFPS",
    "cg_drawTimer",
    "cg_drawAttacker",
    "cg_teamChatHeight",
    "cg_teamChatTime",
];

// --- Live layer: ClientConfiguration ---
// Port of `ClientConfiguration` in `src/content/q3/presentation/config.ts`
// (`CG_RegisterCvars` / `CG_UpdateCvars` / `CG_ForceModelChange` + vmCvar_t
// copy). The engine cvar registry is the host seam; this layer owns the
// symbol table, the vmCvar cache, and the reload edges.

use std::collections::HashMap;

/// Engine cvar snapshot supplied by the host (`CvarSnapshot` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct EngineCvar {
    pub value: String,
    pub numeric: f64,
    pub integer: i32,
    pub modification_count: i32,
}

/// `ClientConfigurationHost` seam.
pub trait ClientConfigurationHost {
    fn register_cvar(&mut self, name: &str, default: &str, flags: &str) -> bool;
    fn get_cvar(&self, name: &str) -> Option<EngineCvar>;
    fn set_cvar(&mut self, name: &str, value: &str);
    fn config_string(&self, index: i32) -> String;
    fn reload_client(&mut self, client: i32, config: &str);
    fn status_visible(&self) -> bool;
}

/// Cached vmCvar entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VmCvar {
    pub numeric: f64,
    pub integer: i32,
    pub modification_count: i32,
}

fn ff(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// `sourceString` — NUL-terminated source-byte string, bounded.
pub fn source_string(value: &str, capacity: usize) -> Result<String, String> {
    if capacity < 1 {
        return Err("Source string capacity must be positive".to_string());
    }
    let mut end = value.len();
    for (index, ch) in value.char_indices() {
        let byte = ch as u32;
        if byte == 0 {
            end = index;
            break;
        }
        if byte > 255 {
            return Err("Cvar VM strings require source byte characters".to_string());
        }
    }
    let text = &value[..end];
    if text.len() > capacity - 1 {
        return Ok(text[..capacity - 1].to_string());
    }
    Ok(text.to_string())
}

/// `changedSnapshot` — width guard on the engine value.
pub fn changed_snapshot_value(value: &str) -> Result<String, String> {
    let text = source_string(value, MAX_CVAR_VALUE_STRING)?;
    if text.len() != value.len() {
        return Err(format!(
            "Cvar_Update: src {} length {} exceeds MAX_CVAR_VALUE_STRING",
            value,
            value.len()
        ));
    }
    Ok(text)
}

/// `ClientConfiguration` live state machine.
pub struct ClientConfiguration {
    missionpack: bool,
    cache: HashMap<String, VmCvar>,
    names: HashMap<String, String>,
    registered: bool,
    updating: bool,
    force_model_count: i32,
    overlay_count: i32,
}

impl ClientConfiguration {
    pub fn new(missionpack: bool) -> Self {
        let mut cache = HashMap::new();
        let mut names = HashMap::new();
        let table = cvar_table(missionpack);
        for def in &table {
            names.insert(def.name.to_ascii_lowercase(), def.symbol.to_string());
            cache.insert(
                def.symbol.to_string(),
                VmCvar {
                    numeric: 0.0,
                    integer: 0,
                    modification_count: 0,
                },
            );
        }
        Self {
            missionpack,
            cache,
            names,
            registered: false,
            updating: false,
            force_model_count: 0,
            overlay_count: -1,
        }
    }

    pub fn is_missionpack(&self) -> bool {
        self.missionpack
    }

    fn copy_definition(&mut self, def: &CvarDef, engine: &EngineCvar, forced: bool) -> Result<(), String> {
        let cached = self.cache.get(def.symbol).copied();
        if !forced {
            if let Some(previous) = cached {
                if previous.modification_count == engine.modification_count {
                    return Ok(());
                }
            }
        }
        let retained = cached.unwrap_or(VmCvar {
            numeric: 0.0,
            integer: 0,
            modification_count: 0,
        });
        let _pending = VmCvar {
            numeric: retained.numeric,
            integer: retained.integer,
            modification_count: engine.modification_count,
        };
        let _ = changed_snapshot_value(&engine.value)?;
        self.cache.insert(
            def.symbol.to_string(),
            VmCvar {
                numeric: ff(engine.numeric),
                integer: engine.integer,
                modification_count: engine.modification_count,
            },
        );
        Ok(())
    }

    /// `registerCvars` — registers every table row and latches
    /// `localServer` + the force-model modification count.
    pub fn register_cvars<H: ClientConfigurationHost>(&mut self, host: &mut H) -> Result<i32, String> {
        if self.updating {
            return Err("Cannot register cvars during a configuration update".to_string());
        }
        self.names.clear();
        let table = cvar_table(self.missionpack);
        for def in &table {
            if !host.register_cvar(def.name, def.default, def.flags) {
                return Err(format!("Cgame cvar registration failed: {}", def.name));
            }
            let engine = match host.get_cvar(def.name) {
                Some(e) => e,
                None => return Err(format!("Cgame cvar registration failed: {}", def.name)),
            };
            self.copy_definition(def, &engine, true)?;
            self.names.insert(def.name.to_ascii_lowercase(), def.symbol.to_string());
            self.cache.entry(def.symbol.to_string()).or_insert(VmCvar {
                numeric: 0.0,
                integer: 0,
                modification_count: 0,
            });
        }
        let running = host.get_cvar("sv_running").map(|c| c.value).unwrap_or_default();
        let local_server = game_atoi(&source_string(&running, MAX_TOKEN_CHARS).unwrap_or_default());
        self.force_model_count = self
            .read_vm_symbol("cg_forceModel")
            .map(|c| c.modification_count)
            .unwrap_or(0);
        let team_model = if self.missionpack { "james" } else { "sarge" };
        let team_head = if self.missionpack { "*james" } else { "sarge" };
        host.register_cvar("model", "sarge", "U|A");
        host.register_cvar("headmodel", "sarge", "U|A");
        host.register_cvar("team_model", team_model, "U|A");
        host.register_cvar("team_headmodel", team_head, "U|A");
        self.registered = true;
        Ok(local_server)
    }

    /// `readVmSymbol` with the `cg_drawStatus` visibility gate applied
    /// from the host's `status_visible()` result.
    pub fn read_vm_symbol_gated(&self, symbol: &str, status_visible: bool) -> Result<VmCvar, String> {
        match self.cache.get(symbol) {
            Some(value) => {
                if symbol == "cg_drawStatus" && !status_visible {
                    Ok(VmCvar {
                        numeric: 0.0,
                        integer: 0,
                        modification_count: value.modification_count,
                    })
                } else {
                    Ok(*value)
                }
            }
            None => Err(format!("VM cvar {} is not registered for this product", symbol)),
        }
    }

    /// Ungated cache read (status bar visible).
    pub fn read_vm_symbol(&self, symbol: &str) -> Result<VmCvar, String> {
        self.read_vm_symbol_gated(symbol, true)
    }

    pub fn set_vm_numeric(&mut self, symbol: &str, value: f64) -> Result<(), String> {
        let previous = self.read_vm_symbol(symbol)?;
        self.cache.insert(
            symbol.to_string(),
            VmCvar {
                numeric: ff(value),
                integer: previous.integer,
                modification_count: previous.modification_count,
            },
        );
        Ok(())
    }

    pub fn set_vm_integer(&mut self, symbol: &str, value: i32) -> Result<(), String> {
        let previous = self.read_vm_symbol(symbol)?;
        self.cache.insert(
            symbol.to_string(),
            VmCvar {
                numeric: previous.numeric,
                integer: value,
                modification_count: previous.modification_count,
            },
        );
        Ok(())
    }

    pub fn read_vm_cvar(&self, name: &str) -> Result<VmCvar, String> {
        let symbol = self
            .names
            .get(&name.to_ascii_lowercase())
            .ok_or_else(|| format!("Cgame VM cvar {} is not registered for this product", name))?;
        self.read_vm_symbol(symbol)
    }

    /// Reload edge used by force-model and update: `newClientInfo`
    /// for every non-empty client configstring.
    pub fn reload_client_info<H: ClientConfigurationHost>(&mut self, host: &mut H) {
        for index in 0..MAX_CLIENTS {
            let config = host.config_string(CS_PLAYERS + index);
            if !config.is_empty() {
                let config = config.clone();
                host.reload_client(index, &config);
            }
        }
    }

    /// `forceModelChange` — guarded reload.
    pub fn force_model_change<H: ClientConfigurationHost>(&mut self, host: &mut H) -> Result<(), String> {
        if !self.registered {
            return Err("Client cvars must be registered before forcing models".to_string());
        }
        if self.updating {
            return Err("Client configuration update is already active".to_string());
        }
        self.updating = true;
        self.reload_client_info(host);
        self.updating = false;
        Ok(())
    }

    /// `updateCvars` — refresh changed rows, latch teamoverlay, and
    /// reload when the force-model counter moved.
    pub fn update_cvars<H: ClientConfigurationHost>(&mut self, host: &mut H) -> Result<(), String> {
        if !self.registered {
            return Err("Client cvars must be registered before updating".to_string());
        }
        if self.updating {
            return Err("Client configuration update is already active".to_string());
        }
        self.updating = true;
        let table = cvar_table(self.missionpack);
        for def in &table {
            if let Some(engine) = host.get_cvar(def.name) {
                self.copy_definition(def, &engine, false)?;
            }
        }
        let overlay = self.read_vm_symbol("cg_drawTeamOverlay").unwrap_or(VmCvar {
            numeric: 0.0,
            integer: 0,
            modification_count: 0,
        });
        if self.overlay_count != overlay.modification_count {
            self.overlay_count = overlay.modification_count;
            host.set_cvar("teamoverlay", if overlay.integer > 0 { "1" } else { "0" });
            host.set_cvar("teamoverlay", "1");
        }
        let force_model = self.read_vm_symbol("cg_forceModel").unwrap_or(VmCvar {
            numeric: 0.0,
            integer: 0,
            modification_count: 0,
        });
        if self.force_model_count != force_model.modification_count {
            self.force_model_count = force_model.modification_count;
            self.reload_client_info(host);
        }
        self.updating = false;
        Ok(())
    }
}

/// Table for a product: shared base rows plus missionpack rows.
pub fn cvar_table(missionpack: bool) -> Vec<CvarDef> {
    let mut table: Vec<CvarDef> = BASE_CVARS.to_vec();
    if missionpack {
        table.extend_from_slice(MISSIONPACK_CVARS);
    }
    table
}

/// `gameAtoi` — leading signed integer parse, 0 on failure.
pub fn game_atoi(text: &str) -> i32 {
    let mut value: i32 = 0;
    let mut seen = false;
    let mut negative = false;
    for ch in text.trim_start().chars() {
        if ch == '-' && !seen {
            negative = true;
            seen = true;
            continue;
        }
        if ch.is_ascii_digit() {
            seen = true;
            value = value.saturating_mul(10).saturating_add(ch.to_digit(10).unwrap_or(0) as i32);
        } else if seen {
            break;
        }
    }
    if negative {
        -value
    } else {
        value
    }
}

#[cfg(test)]
mod q3_config_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(BASE_CVARS.len(), 90);
        assert_eq!(MISSIONPACK_CVARS.len(), 12);
        assert_eq!(MAX_CLIENTS, 64);
        assert_eq!(CS_PLAYERS, 544);
        assert_eq!(MAX_CVAR_VALUE_STRING, 256);
        assert_eq!(MAX_TOKEN_CHARS, 1024);
        assert_eq!(BASE_CVARS[0].name, "cg_ignore");
        assert_eq!(BASE_CVARS[0].default, "0");
        let fov = BASE_CVARS.iter().find(|c| c.name == "cg_fov").unwrap();
        assert_eq!(fov.default, "90");
        assert_eq!(fov.flags, "A");
        assert_eq!(MISSIONPACK_CVARS[0].name, "g_redteam");
        assert_eq!(MISSIONPACK_CVARS[0].default, "Stroggs");
        let defer = BASE_CVARS
            .iter()
            .find(|c| c.symbol == "cg_deferPlayers")
            .unwrap();
        assert_eq!(defer.default, "1");
        let pmove = BASE_CVARS.iter().find(|c| c.name == "pmove_msec").unwrap();
        assert_eq!(pmove.default, "8");
        assert_eq!(CLIENT_HUD_CVARS.len(), 13);
        assert!(CLIENT_HUD_CVARS.contains(&"cg_draw2D"));
        assert_eq!(CLIENT_HUD_CORNER_CVARS.len(), 7);
        assert!(CLIENT_HUD_CORNER_CVARS.contains(&"cg_drawFPS"));
    }
}
