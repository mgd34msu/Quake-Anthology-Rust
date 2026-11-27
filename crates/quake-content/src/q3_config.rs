// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client cvar table. Pure core of
//! `src/content/q3/presentation/config.ts` (CG_RegisterCvars).
//! Generated from the TS oracle; flag letters A/C/R/U/S kept verbatim.

use quake_core::cvars::CvarFlag;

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

/// The C globals addressed by `cvarTable`, distinct from their engine cvar
/// names (`ClientVmCvarSymbol` in `src/content/q3/presentation/config.ts`).
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClientVmCvarSymbol {
    cg_ignore,
    cg_autoswitch,
    cg_drawGun,
    cg_zoomFov,
    cg_fov,
    cg_viewsize,
    cg_stereoSeparation,
    cg_shadows,
    cg_gibs,
    cg_draw2D,
    cg_drawStatus,
    cg_drawTimer,
    cg_drawFPS,
    cg_drawSnapshot,
    cg_draw3dIcons,
    cg_drawIcons,
    cg_drawAmmoWarning,
    cg_drawAttacker,
    cg_drawCrosshair,
    cg_drawCrosshairNames,
    cg_drawRewards,
    cg_crosshairSize,
    cg_crosshairHealth,
    cg_crosshairX,
    cg_crosshairY,
    cg_brassTime,
    cg_simpleItems,
    cg_addMarks,
    cg_lagometer,
    cg_railTrailTime,
    cg_gun_x,
    cg_gun_y,
    cg_gun_z,
    cg_centertime,
    cg_runpitch,
    cg_runroll,
    cg_bobup,
    cg_bobpitch,
    cg_bobroll,
    cg_swingSpeed,
    cg_animSpeed,
    cg_debugAnim,
    cg_debugPosition,
    cg_debugEvents,
    cg_errorDecay,
    cg_nopredict,
    cg_noPlayerAnims,
    cg_showmiss,
    cg_footsteps,
    cg_tracerChance,
    cg_tracerWidth,
    cg_tracerLength,
    cg_thirdPersonRange,
    cg_thirdPersonAngle,
    cg_thirdPerson,
    cg_teamChatTime,
    cg_teamChatHeight,
    cg_forceModel,
    cg_predictItems,
    cg_deferPlayers,
    cg_drawTeamOverlay,
    cg_teamOverlayUserinfo,
    cg_stats,
    cg_drawFriend,
    cg_teamChatsOnly,
    cg_noVoiceChats,
    cg_noVoiceText,
    cg_buildScript,
    cg_paused,
    cg_blood,
    cg_synchronousClients,
    cg_redTeamName,
    cg_blueTeamName,
    cg_currentSelectedPlayer,
    cg_currentSelectedPlayerName,
    cg_singlePlayer,
    cg_enableDust,
    cg_enableBreath,
    cg_singlePlayerActive,
    cg_recordSPDemo,
    cg_recordSPDemoName,
    cg_obeliskRespawnDelay,
    cg_hudFiles,
    cg_cameraOrbit,
    cg_cameraOrbitDelay,
    cg_timescaleFadeEnd,
    cg_timescaleFadeSpeed,
    cg_timescale,
    cg_scorePlum,
    cg_smoothClients,
    cg_cameraMode,
    pmove_fixed,
    pmove_msec,
    pmove_ladders,
    cg_noTaunt,
    cg_noProjectileTrail,
    cg_smallFont,
    cg_bigFont,
    cg_oldRail,
    cg_oldRocket,
    cg_oldPlasma,
    cg_trueLightning,
}

impl ClientVmCvarSymbol {
    /// The TS enum string value (identical to the variant name).
    pub fn as_str(&self) -> &'static str {
        match self {
            ClientVmCvarSymbol::cg_ignore => "cg_ignore",
            ClientVmCvarSymbol::cg_autoswitch => "cg_autoswitch",
            ClientVmCvarSymbol::cg_drawGun => "cg_drawGun",
            ClientVmCvarSymbol::cg_zoomFov => "cg_zoomFov",
            ClientVmCvarSymbol::cg_fov => "cg_fov",
            ClientVmCvarSymbol::cg_viewsize => "cg_viewsize",
            ClientVmCvarSymbol::cg_stereoSeparation => "cg_stereoSeparation",
            ClientVmCvarSymbol::cg_shadows => "cg_shadows",
            ClientVmCvarSymbol::cg_gibs => "cg_gibs",
            ClientVmCvarSymbol::cg_draw2D => "cg_draw2D",
            ClientVmCvarSymbol::cg_drawStatus => "cg_drawStatus",
            ClientVmCvarSymbol::cg_drawTimer => "cg_drawTimer",
            ClientVmCvarSymbol::cg_drawFPS => "cg_drawFPS",
            ClientVmCvarSymbol::cg_drawSnapshot => "cg_drawSnapshot",
            ClientVmCvarSymbol::cg_draw3dIcons => "cg_draw3dIcons",
            ClientVmCvarSymbol::cg_drawIcons => "cg_drawIcons",
            ClientVmCvarSymbol::cg_drawAmmoWarning => "cg_drawAmmoWarning",
            ClientVmCvarSymbol::cg_drawAttacker => "cg_drawAttacker",
            ClientVmCvarSymbol::cg_drawCrosshair => "cg_drawCrosshair",
            ClientVmCvarSymbol::cg_drawCrosshairNames => "cg_drawCrosshairNames",
            ClientVmCvarSymbol::cg_drawRewards => "cg_drawRewards",
            ClientVmCvarSymbol::cg_crosshairSize => "cg_crosshairSize",
            ClientVmCvarSymbol::cg_crosshairHealth => "cg_crosshairHealth",
            ClientVmCvarSymbol::cg_crosshairX => "cg_crosshairX",
            ClientVmCvarSymbol::cg_crosshairY => "cg_crosshairY",
            ClientVmCvarSymbol::cg_brassTime => "cg_brassTime",
            ClientVmCvarSymbol::cg_simpleItems => "cg_simpleItems",
            ClientVmCvarSymbol::cg_addMarks => "cg_addMarks",
            ClientVmCvarSymbol::cg_lagometer => "cg_lagometer",
            ClientVmCvarSymbol::cg_railTrailTime => "cg_railTrailTime",
            ClientVmCvarSymbol::cg_gun_x => "cg_gun_x",
            ClientVmCvarSymbol::cg_gun_y => "cg_gun_y",
            ClientVmCvarSymbol::cg_gun_z => "cg_gun_z",
            ClientVmCvarSymbol::cg_centertime => "cg_centertime",
            ClientVmCvarSymbol::cg_runpitch => "cg_runpitch",
            ClientVmCvarSymbol::cg_runroll => "cg_runroll",
            ClientVmCvarSymbol::cg_bobup => "cg_bobup",
            ClientVmCvarSymbol::cg_bobpitch => "cg_bobpitch",
            ClientVmCvarSymbol::cg_bobroll => "cg_bobroll",
            ClientVmCvarSymbol::cg_swingSpeed => "cg_swingSpeed",
            ClientVmCvarSymbol::cg_animSpeed => "cg_animSpeed",
            ClientVmCvarSymbol::cg_debugAnim => "cg_debugAnim",
            ClientVmCvarSymbol::cg_debugPosition => "cg_debugPosition",
            ClientVmCvarSymbol::cg_debugEvents => "cg_debugEvents",
            ClientVmCvarSymbol::cg_errorDecay => "cg_errorDecay",
            ClientVmCvarSymbol::cg_nopredict => "cg_nopredict",
            ClientVmCvarSymbol::cg_noPlayerAnims => "cg_noPlayerAnims",
            ClientVmCvarSymbol::cg_showmiss => "cg_showmiss",
            ClientVmCvarSymbol::cg_footsteps => "cg_footsteps",
            ClientVmCvarSymbol::cg_tracerChance => "cg_tracerChance",
            ClientVmCvarSymbol::cg_tracerWidth => "cg_tracerWidth",
            ClientVmCvarSymbol::cg_tracerLength => "cg_tracerLength",
            ClientVmCvarSymbol::cg_thirdPersonRange => "cg_thirdPersonRange",
            ClientVmCvarSymbol::cg_thirdPersonAngle => "cg_thirdPersonAngle",
            ClientVmCvarSymbol::cg_thirdPerson => "cg_thirdPerson",
            ClientVmCvarSymbol::cg_teamChatTime => "cg_teamChatTime",
            ClientVmCvarSymbol::cg_teamChatHeight => "cg_teamChatHeight",
            ClientVmCvarSymbol::cg_forceModel => "cg_forceModel",
            ClientVmCvarSymbol::cg_predictItems => "cg_predictItems",
            ClientVmCvarSymbol::cg_deferPlayers => "cg_deferPlayers",
            ClientVmCvarSymbol::cg_drawTeamOverlay => "cg_drawTeamOverlay",
            ClientVmCvarSymbol::cg_teamOverlayUserinfo => "cg_teamOverlayUserinfo",
            ClientVmCvarSymbol::cg_stats => "cg_stats",
            ClientVmCvarSymbol::cg_drawFriend => "cg_drawFriend",
            ClientVmCvarSymbol::cg_teamChatsOnly => "cg_teamChatsOnly",
            ClientVmCvarSymbol::cg_noVoiceChats => "cg_noVoiceChats",
            ClientVmCvarSymbol::cg_noVoiceText => "cg_noVoiceText",
            ClientVmCvarSymbol::cg_buildScript => "cg_buildScript",
            ClientVmCvarSymbol::cg_paused => "cg_paused",
            ClientVmCvarSymbol::cg_blood => "cg_blood",
            ClientVmCvarSymbol::cg_synchronousClients => "cg_synchronousClients",
            ClientVmCvarSymbol::cg_redTeamName => "cg_redTeamName",
            ClientVmCvarSymbol::cg_blueTeamName => "cg_blueTeamName",
            ClientVmCvarSymbol::cg_currentSelectedPlayer => "cg_currentSelectedPlayer",
            ClientVmCvarSymbol::cg_currentSelectedPlayerName => "cg_currentSelectedPlayerName",
            ClientVmCvarSymbol::cg_singlePlayer => "cg_singlePlayer",
            ClientVmCvarSymbol::cg_enableDust => "cg_enableDust",
            ClientVmCvarSymbol::cg_enableBreath => "cg_enableBreath",
            ClientVmCvarSymbol::cg_singlePlayerActive => "cg_singlePlayerActive",
            ClientVmCvarSymbol::cg_recordSPDemo => "cg_recordSPDemo",
            ClientVmCvarSymbol::cg_recordSPDemoName => "cg_recordSPDemoName",
            ClientVmCvarSymbol::cg_obeliskRespawnDelay => "cg_obeliskRespawnDelay",
            ClientVmCvarSymbol::cg_hudFiles => "cg_hudFiles",
            ClientVmCvarSymbol::cg_cameraOrbit => "cg_cameraOrbit",
            ClientVmCvarSymbol::cg_cameraOrbitDelay => "cg_cameraOrbitDelay",
            ClientVmCvarSymbol::cg_timescaleFadeEnd => "cg_timescaleFadeEnd",
            ClientVmCvarSymbol::cg_timescaleFadeSpeed => "cg_timescaleFadeSpeed",
            ClientVmCvarSymbol::cg_timescale => "cg_timescale",
            ClientVmCvarSymbol::cg_scorePlum => "cg_scorePlum",
            ClientVmCvarSymbol::cg_smoothClients => "cg_smoothClients",
            ClientVmCvarSymbol::cg_cameraMode => "cg_cameraMode",
            ClientVmCvarSymbol::pmove_fixed => "pmove_fixed",
            ClientVmCvarSymbol::pmove_msec => "pmove_msec",
            ClientVmCvarSymbol::pmove_ladders => "pmove_ladders",
            ClientVmCvarSymbol::cg_noTaunt => "cg_noTaunt",
            ClientVmCvarSymbol::cg_noProjectileTrail => "cg_noProjectileTrail",
            ClientVmCvarSymbol::cg_smallFont => "cg_smallFont",
            ClientVmCvarSymbol::cg_bigFont => "cg_bigFont",
            ClientVmCvarSymbol::cg_oldRail => "cg_oldRail",
            ClientVmCvarSymbol::cg_oldRocket => "cg_oldRocket",
            ClientVmCvarSymbol::cg_oldPlasma => "cg_oldPlasma",
            ClientVmCvarSymbol::cg_trueLightning => "cg_trueLightning",
        }
    }

    /// Reverse of [`Self::as_str`]: the symbol named by a TS enum value.
    pub fn from_symbol(symbol: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|s| s.as_str() == symbol)
    }

    /// All symbols in `ClientVmCvarSymbol` declaration order.
    pub const ALL: &[ClientVmCvarSymbol] = &[
        ClientVmCvarSymbol::cg_ignore,
        ClientVmCvarSymbol::cg_autoswitch,
        ClientVmCvarSymbol::cg_drawGun,
        ClientVmCvarSymbol::cg_zoomFov,
        ClientVmCvarSymbol::cg_fov,
        ClientVmCvarSymbol::cg_viewsize,
        ClientVmCvarSymbol::cg_stereoSeparation,
        ClientVmCvarSymbol::cg_shadows,
        ClientVmCvarSymbol::cg_gibs,
        ClientVmCvarSymbol::cg_draw2D,
        ClientVmCvarSymbol::cg_drawStatus,
        ClientVmCvarSymbol::cg_drawTimer,
        ClientVmCvarSymbol::cg_drawFPS,
        ClientVmCvarSymbol::cg_drawSnapshot,
        ClientVmCvarSymbol::cg_draw3dIcons,
        ClientVmCvarSymbol::cg_drawIcons,
        ClientVmCvarSymbol::cg_drawAmmoWarning,
        ClientVmCvarSymbol::cg_drawAttacker,
        ClientVmCvarSymbol::cg_drawCrosshair,
        ClientVmCvarSymbol::cg_drawCrosshairNames,
        ClientVmCvarSymbol::cg_drawRewards,
        ClientVmCvarSymbol::cg_crosshairSize,
        ClientVmCvarSymbol::cg_crosshairHealth,
        ClientVmCvarSymbol::cg_crosshairX,
        ClientVmCvarSymbol::cg_crosshairY,
        ClientVmCvarSymbol::cg_brassTime,
        ClientVmCvarSymbol::cg_simpleItems,
        ClientVmCvarSymbol::cg_addMarks,
        ClientVmCvarSymbol::cg_lagometer,
        ClientVmCvarSymbol::cg_railTrailTime,
        ClientVmCvarSymbol::cg_gun_x,
        ClientVmCvarSymbol::cg_gun_y,
        ClientVmCvarSymbol::cg_gun_z,
        ClientVmCvarSymbol::cg_centertime,
        ClientVmCvarSymbol::cg_runpitch,
        ClientVmCvarSymbol::cg_runroll,
        ClientVmCvarSymbol::cg_bobup,
        ClientVmCvarSymbol::cg_bobpitch,
        ClientVmCvarSymbol::cg_bobroll,
        ClientVmCvarSymbol::cg_swingSpeed,
        ClientVmCvarSymbol::cg_animSpeed,
        ClientVmCvarSymbol::cg_debugAnim,
        ClientVmCvarSymbol::cg_debugPosition,
        ClientVmCvarSymbol::cg_debugEvents,
        ClientVmCvarSymbol::cg_errorDecay,
        ClientVmCvarSymbol::cg_nopredict,
        ClientVmCvarSymbol::cg_noPlayerAnims,
        ClientVmCvarSymbol::cg_showmiss,
        ClientVmCvarSymbol::cg_footsteps,
        ClientVmCvarSymbol::cg_tracerChance,
        ClientVmCvarSymbol::cg_tracerWidth,
        ClientVmCvarSymbol::cg_tracerLength,
        ClientVmCvarSymbol::cg_thirdPersonRange,
        ClientVmCvarSymbol::cg_thirdPersonAngle,
        ClientVmCvarSymbol::cg_thirdPerson,
        ClientVmCvarSymbol::cg_teamChatTime,
        ClientVmCvarSymbol::cg_teamChatHeight,
        ClientVmCvarSymbol::cg_forceModel,
        ClientVmCvarSymbol::cg_predictItems,
        ClientVmCvarSymbol::cg_deferPlayers,
        ClientVmCvarSymbol::cg_drawTeamOverlay,
        ClientVmCvarSymbol::cg_teamOverlayUserinfo,
        ClientVmCvarSymbol::cg_stats,
        ClientVmCvarSymbol::cg_drawFriend,
        ClientVmCvarSymbol::cg_teamChatsOnly,
        ClientVmCvarSymbol::cg_noVoiceChats,
        ClientVmCvarSymbol::cg_noVoiceText,
        ClientVmCvarSymbol::cg_buildScript,
        ClientVmCvarSymbol::cg_paused,
        ClientVmCvarSymbol::cg_blood,
        ClientVmCvarSymbol::cg_synchronousClients,
        ClientVmCvarSymbol::cg_redTeamName,
        ClientVmCvarSymbol::cg_blueTeamName,
        ClientVmCvarSymbol::cg_currentSelectedPlayer,
        ClientVmCvarSymbol::cg_currentSelectedPlayerName,
        ClientVmCvarSymbol::cg_singlePlayer,
        ClientVmCvarSymbol::cg_enableDust,
        ClientVmCvarSymbol::cg_enableBreath,
        ClientVmCvarSymbol::cg_singlePlayerActive,
        ClientVmCvarSymbol::cg_recordSPDemo,
        ClientVmCvarSymbol::cg_recordSPDemoName,
        ClientVmCvarSymbol::cg_obeliskRespawnDelay,
        ClientVmCvarSymbol::cg_hudFiles,
        ClientVmCvarSymbol::cg_cameraOrbit,
        ClientVmCvarSymbol::cg_cameraOrbitDelay,
        ClientVmCvarSymbol::cg_timescaleFadeEnd,
        ClientVmCvarSymbol::cg_timescaleFadeSpeed,
        ClientVmCvarSymbol::cg_timescale,
        ClientVmCvarSymbol::cg_scorePlum,
        ClientVmCvarSymbol::cg_smoothClients,
        ClientVmCvarSymbol::cg_cameraMode,
        ClientVmCvarSymbol::pmove_fixed,
        ClientVmCvarSymbol::pmove_msec,
        ClientVmCvarSymbol::pmove_ladders,
        ClientVmCvarSymbol::cg_noTaunt,
        ClientVmCvarSymbol::cg_noProjectileTrail,
        ClientVmCvarSymbol::cg_smallFont,
        ClientVmCvarSymbol::cg_bigFont,
        ClientVmCvarSymbol::cg_oldRail,
        ClientVmCvarSymbol::cg_oldRocket,
        ClientVmCvarSymbol::cg_oldPlasma,
        ClientVmCvarSymbol::cg_trueLightning,
    ];
}

/// One row of `cvarTable` (`CvarDefinition` in
/// `src/content/q3/presentation/config.ts`). `flags` is the
/// [`CvarFlag`] bit word, as in the TS `flags: number` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CvarDefinition {
    pub symbol: ClientVmCvarSymbol,
    pub name: &'static str,
    pub default_value: &'static str,
    pub flags: u32,
}

/// `cv` in `src/content/q3/presentation/config.ts` (TS default
/// `flags = CvarFlag.None` is passed as `0` at the call site).
fn cv(
    symbol: ClientVmCvarSymbol,
    name: &'static str,
    default_value: &'static str,
    flags: u32,
) -> CvarDefinition {
    CvarDefinition {
        symbol,
        name,
        default_value,
        flags,
    }
}

/// `cvarTable` in `src/content/q3/presentation/config.ts`: the typed
/// table for a product (`missionpack` selects the missionpack rows).
/// `cg_deferPlayers` defaults to `"0"` on missionpack, else `"1"`.
pub fn cvar_definitions(missionpack: bool) -> Vec<CvarDefinition> {
    let a = CvarFlag::Archive.as_u32();
    let c = CvarFlag::Cheat.as_u32();
    let r = CvarFlag::ReadOnly.as_u32();
    let u = CvarFlag::UserInfo.as_u32();
    let s = CvarFlag::ServerInfo.as_u32();
    let none = CvarFlag::None.as_u32();
    use ClientVmCvarSymbol as Sym;
    let mut table: Vec<CvarDefinition> = vec![
        cv(Sym::cg_ignore, "cg_ignore", "0", none),
        cv(Sym::cg_autoswitch, "cg_autoswitch", "1", a),
        cv(Sym::cg_drawGun, "cg_drawGun", "1", a),
        cv(Sym::cg_zoomFov, "cg_zoomfov", "22.5", a),
        cv(Sym::cg_fov, "cg_fov", "90", a),
        cv(Sym::cg_viewsize, "cg_viewsize", "100", a),
        cv(Sym::cg_stereoSeparation, "cg_stereoSeparation", "0.4", a),
        cv(Sym::cg_shadows, "cg_shadows", "1", a),
        cv(Sym::cg_gibs, "cg_gibs", "1", a),
        cv(Sym::cg_draw2D, "cg_draw2D", "1", a),
        cv(Sym::cg_drawStatus, "cg_drawStatus", "1", a),
        cv(Sym::cg_drawTimer, "cg_drawTimer", "0", a),
        cv(Sym::cg_drawFPS, "cg_drawFPS", "0", a),
        cv(Sym::cg_drawSnapshot, "cg_drawSnapshot", "0", a),
        cv(Sym::cg_draw3dIcons, "cg_draw3dIcons", "1", a),
        cv(Sym::cg_drawIcons, "cg_drawIcons", "1", a),
        cv(Sym::cg_drawAmmoWarning, "cg_drawAmmoWarning", "1", a),
        cv(Sym::cg_drawAttacker, "cg_drawAttacker", "1", a),
        cv(Sym::cg_drawCrosshair, "cg_drawCrosshair", "4", a),
        cv(Sym::cg_drawCrosshairNames, "cg_drawCrosshairNames", "1", a),
        cv(Sym::cg_drawRewards, "cg_drawRewards", "1", a),
        cv(Sym::cg_crosshairSize, "cg_crosshairSize", "24", a),
        cv(Sym::cg_crosshairHealth, "cg_crosshairHealth", "1", a),
        cv(Sym::cg_crosshairX, "cg_crosshairX", "0", a),
        cv(Sym::cg_crosshairY, "cg_crosshairY", "0", a),
        cv(Sym::cg_brassTime, "cg_brassTime", "2500", a),
        cv(Sym::cg_simpleItems, "cg_simpleItems", "0", a),
        cv(Sym::cg_addMarks, "cg_marks", "1", a),
        cv(Sym::cg_lagometer, "cg_lagometer", "1", a),
        cv(Sym::cg_railTrailTime, "cg_railTrailTime", "400", a),
        cv(Sym::cg_gun_x, "cg_gunX", "0", c),
        cv(Sym::cg_gun_y, "cg_gunY", "0", c),
        cv(Sym::cg_gun_z, "cg_gunZ", "0", c),
        cv(Sym::cg_centertime, "cg_centertime", "3", c),
        cv(Sym::cg_runpitch, "cg_runpitch", "0.002", a),
        cv(Sym::cg_runroll, "cg_runroll", "0.005", a),
        cv(Sym::cg_bobup, "cg_bobup", "0.005", c),
        cv(Sym::cg_bobpitch, "cg_bobpitch", "0.002", a),
        cv(Sym::cg_bobroll, "cg_bobroll", "0.002", a),
        cv(Sym::cg_swingSpeed, "cg_swingSpeed", "0.3", c),
        cv(Sym::cg_animSpeed, "cg_animspeed", "1", c),
        cv(Sym::cg_debugAnim, "cg_debuganim", "0", c),
        cv(Sym::cg_debugPosition, "cg_debugposition", "0", c),
        cv(Sym::cg_debugEvents, "cg_debugevents", "0", c),
        cv(Sym::cg_errorDecay, "cg_errordecay", "100", none),
        cv(Sym::cg_nopredict, "cg_nopredict", "0", none),
        cv(Sym::cg_noPlayerAnims, "cg_noplayeranims", "0", c),
        cv(Sym::cg_showmiss, "cg_showmiss", "0", none),
        cv(Sym::cg_footsteps, "cg_footsteps", "1", c),
        cv(Sym::cg_tracerChance, "cg_tracerchance", "0.4", c),
        cv(Sym::cg_tracerWidth, "cg_tracerwidth", "1", c),
        cv(Sym::cg_tracerLength, "cg_tracerlength", "100", c),
        cv(Sym::cg_thirdPersonRange, "cg_thirdPersonRange", "40", c),
        cv(Sym::cg_thirdPersonAngle, "cg_thirdPersonAngle", "0", c),
        cv(Sym::cg_thirdPerson, "cg_thirdPerson", "0", none),
        cv(Sym::cg_teamChatTime, "cg_teamChatTime", "3000", a),
        cv(Sym::cg_teamChatHeight, "cg_teamChatHeight", "0", a),
        cv(Sym::cg_forceModel, "cg_forceModel", "0", a),
        cv(Sym::cg_predictItems, "cg_predictItems", "1", a),
        cv(
            Sym::cg_deferPlayers,
            "cg_deferPlayers",
            if missionpack { "0" } else { "1" },
            a,
        ),
        cv(Sym::cg_drawTeamOverlay, "cg_drawTeamOverlay", "0", a),
        cv(Sym::cg_teamOverlayUserinfo, "teamoverlay", "0", r | u),
        cv(Sym::cg_stats, "cg_stats", "0", none),
        cv(Sym::cg_drawFriend, "cg_drawFriend", "1", a),
        cv(Sym::cg_teamChatsOnly, "cg_teamChatsOnly", "0", a),
        cv(Sym::cg_noVoiceChats, "cg_noVoiceChats", "0", a),
        cv(Sym::cg_noVoiceText, "cg_noVoiceText", "0", a),
        cv(Sym::cg_buildScript, "com_buildScript", "0", none),
        cv(Sym::cg_paused, "cl_paused", "0", r),
        cv(Sym::cg_blood, "com_blood", "1", a),
        cv(
            Sym::cg_synchronousClients,
            "g_synchronousClients",
            "0",
            none,
        ),
    ];
    if missionpack {
        table.extend([
            cv(Sym::cg_redTeamName, "g_redteam", "Stroggs", a | s | u),
            cv(Sym::cg_blueTeamName, "g_blueteam", "Pagans", a | s | u),
            cv(
                Sym::cg_currentSelectedPlayer,
                "cg_currentSelectedPlayer",
                "0",
                a,
            ),
            cv(
                Sym::cg_currentSelectedPlayerName,
                "cg_currentSelectedPlayerName",
                "",
                a,
            ),
            cv(Sym::cg_singlePlayer, "ui_singlePlayerActive", "0", u),
            cv(Sym::cg_enableDust, "g_enableDust", "0", s),
            cv(Sym::cg_enableBreath, "g_enableBreath", "0", s),
            cv(Sym::cg_singlePlayerActive, "ui_singlePlayerActive", "0", u),
            cv(Sym::cg_recordSPDemo, "ui_recordSPDemo", "0", a),
            cv(Sym::cg_recordSPDemoName, "ui_recordSPDemoName", "", a),
            cv(
                Sym::cg_obeliskRespawnDelay,
                "g_obeliskRespawnDelay",
                "10",
                s,
            ),
            cv(Sym::cg_hudFiles, "cg_hudFiles", "ui/hud.txt", a),
        ]);
    }
    table.extend([
        cv(Sym::cg_cameraOrbit, "cg_cameraOrbit", "0", c),
        cv(Sym::cg_cameraOrbitDelay, "cg_cameraOrbitDelay", "50", a),
        cv(Sym::cg_timescaleFadeEnd, "cg_timescaleFadeEnd", "1", none),
        cv(
            Sym::cg_timescaleFadeSpeed,
            "cg_timescaleFadeSpeed",
            "0",
            none,
        ),
        cv(Sym::cg_timescale, "timescale", "1", none),
        cv(Sym::cg_scorePlum, "cg_scorePlums", "1", u | a),
        cv(Sym::cg_smoothClients, "cg_smoothClients", "0", u | a),
        cv(Sym::cg_cameraMode, "com_cameraMode", "0", c),
        cv(Sym::pmove_fixed, "pmove_fixed", "0", none),
        cv(Sym::pmove_msec, "pmove_msec", "8", none),
        cv(Sym::pmove_ladders, "pmove_ladders", "1", none),
        cv(Sym::cg_noTaunt, "cg_noTaunt", "0", a),
        cv(Sym::cg_noProjectileTrail, "cg_noProjectileTrail", "0", a),
        cv(Sym::cg_smallFont, "ui_smallFont", "0.25", a),
        cv(Sym::cg_bigFont, "ui_bigFont", "0.4", a),
        cv(Sym::cg_oldRail, "cg_oldRail", "1", a),
        cv(Sym::cg_oldRocket, "cg_oldRocket", "1", a),
        cv(Sym::cg_oldPlasma, "cg_oldPlasma", "1", a),
        cv(Sym::cg_trueLightning, "cg_trueLightning", "0.0", a),
    ]);
    table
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
/// Truncation and length are counted in characters (one code unit per
/// byte-character), so a multibyte tail can never split a `char`.
pub fn source_string(value: &str, capacity: usize) -> Result<String, String> {
    if capacity < 1 {
        return Err("Source string capacity must be positive".to_string());
    }
    let mut end = value.chars().count();
    for (index, ch) in value.chars().enumerate() {
        let byte = ch as u32;
        if byte == 0 {
            end = index;
            break;
        }
        if byte > 255 {
            return Err("Cvar VM strings require source byte characters".to_string());
        }
    }
    let keep = end.min(capacity - 1);
    Ok(value.chars().take(keep).collect())
}

/// `changedSnapshot` — width guard on the engine value.
pub fn changed_snapshot_value(value: &str) -> Result<String, String> {
    let text = source_string(value, MAX_CVAR_VALUE_STRING)?;
    if text.chars().count() != value.chars().count() {
        return Err(format!(
            "Cvar_Update: src {} length {} exceeds MAX_CVAR_VALUE_STRING",
            value,
            value.chars().count()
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

    fn copy_definition(
        &mut self,
        def: &CvarDef,
        engine: &EngineCvar,
        forced: bool,
    ) -> Result<(), String> {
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
    pub fn register_cvars<H: ClientConfigurationHost>(
        &mut self,
        host: &mut H,
    ) -> Result<i32, String> {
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
            self.names
                .insert(def.name.to_ascii_lowercase(), def.symbol.to_string());
            self.cache.entry(def.symbol.to_string()).or_insert(VmCvar {
                numeric: 0.0,
                integer: 0,
                modification_count: 0,
            });
        }
        let running = host
            .get_cvar("sv_running")
            .map(|c| c.value)
            .unwrap_or_default();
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
    pub fn read_vm_symbol_gated(
        &self,
        symbol: &str,
        status_visible: bool,
    ) -> Result<VmCvar, String> {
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
            None => Err(format!(
                "VM cvar {} is not registered for {}",
                symbol,
                if self.missionpack {
                    "missionpack"
                } else {
                    "baseq3"
                }
            )),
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
        let symbol = self.names.get(&name.to_ascii_lowercase()).ok_or_else(|| {
            format!(
                "Cgame VM cvar {} is not registered for {}",
                name,
                if self.missionpack {
                    "missionpack"
                } else {
                    "baseq3"
                }
            )
        })?;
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
    pub fn force_model_change<H: ClientConfigurationHost>(
        &mut self,
        host: &mut H,
    ) -> Result<(), String> {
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

/// Table for a product: base rows, then missionpack rows (missionpack
/// only), then trailing rows — `cvarTable` order in
/// `src/content/q3/presentation/config.ts`. `cg_deferPlayers` defaults
/// to `"0"` on missionpack, else `"1"`.
pub fn cvar_table(missionpack: bool) -> Vec<CvarDef> {
    let trailing_at = BASE_CVARS
        .iter()
        .position(|def| def.symbol == "cg_cameraOrbit")
        .unwrap_or(BASE_CVARS.len());
    let mut table: Vec<CvarDef> = BASE_CVARS[..trailing_at].to_vec();
    if missionpack {
        if let Some(def) = table.iter_mut().find(|def| def.symbol == "cg_deferPlayers") {
            def.default = "0";
        }
        table.extend_from_slice(MISSIONPACK_CVARS);
    }
    table.extend_from_slice(&BASE_CVARS[trailing_at..]);
    table
}

/// `gameAtoi` — `bg_lib atoi` (`gameAtoi` in
/// `src/core/game-numeric.ts`): byte cursor (reads past the string
/// see NUL), bytes at most 32 are whitespace, `+`/`-` sign, and
/// every integer digit operation wraps as i32.
pub fn game_atoi(text: &str) -> i32 {
    let codes: Vec<i32> = text
        .chars()
        .map(|ch| {
            let code = ch as u32;
            if code > 255 {
                panic!("Game numbers require byte characters");
            }
            let byte = code as i32;
            if byte < 128 {
                byte
            } else {
                byte - 256
            }
        })
        .collect();
    let at = |offset: usize| -> i32 {
        if offset >= codes.len() {
            0
        } else {
            codes[offset]
        }
    };
    let mut offset = 0usize;
    while at(offset) <= 32 && at(offset) != 0 {
        offset += 1;
    }
    if at(offset) == 0 {
        return 0;
    }
    let mut sign: i32 = 1;
    let first = at(offset);
    if first == 43 || first == 45 {
        offset += 1;
        if first == 45 {
            sign = -1;
        }
    }
    let mut value: i32 = 0;
    loop {
        let character = at(offset);
        offset += 1;
        if !(48..=57).contains(&character) {
            break;
        }
        value = value.wrapping_mul(10).wrapping_add(character - 48);
    }
    value.wrapping_mul(sign)
}
