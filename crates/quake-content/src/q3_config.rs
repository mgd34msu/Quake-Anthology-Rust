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
