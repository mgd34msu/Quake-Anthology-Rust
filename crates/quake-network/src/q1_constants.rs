// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 protocol constants.
//! Pure tables from `src/network/q1/constants.ts`: update bits,
//! clientdata bits, sound bits, svc/clc opcodes, temp-entity
//! ids, protocol versions, PRFL flags, extended bits, entity
//! alpha/scale encodings, and svc extension opcodes.

/// Protocol versions.
pub const PROTOCOL_VERSION: i32 = 15;
pub const PROTOCOL_NETQUAKE: i32 = 15;
pub const PROTOCOL_FITZQUAKE: i32 = 666;
pub const PROTOCOL_RMQ: i32 = 999;

/// Entity update bits (classic).
pub const U_MOREBITS: i32 = 1 << 0;
pub const U_ORIGIN1: i32 = 1 << 1;
pub const U_ORIGIN2: i32 = 1 << 2;
pub const U_ORIGIN3: i32 = 1 << 3;
pub const U_ANGLE2: i32 = 1 << 4;
pub const U_NOLERP: i32 = 1 << 5;
pub const U_FRAME: i32 = 1 << 6;
pub const U_SIGNAL: i32 = 1 << 7;
pub const U_ANGLE1: i32 = 1 << 8;
pub const U_ANGLE3: i32 = 1 << 9;
pub const U_MODEL: i32 = 1 << 10;
pub const U_COLORMAP: i32 = 1 << 11;
pub const U_SKIN: i32 = 1 << 12;
pub const U_EFFECTS: i32 = 1 << 13;
pub const U_LONGENTITY: i32 = 1 << 14;
pub const U_EXTEND1: i32 = 1 << 15;
pub const U_ALPHA: i32 = 1 << 16;
pub const U_FRAME2: i32 = 1 << 17;
pub const U_MODEL2: i32 = 1 << 18;
pub const U_LERPFINISH: i32 = 1 << 19;
pub const U_SCALE: i32 = 1 << 20;
pub const U_UNUSED21: i32 = 1 << 21;
pub const U_UNUSED22: i32 = 1 << 22;
pub const U_EXTEND2: i32 = 1 << 23;
pub const U_STEP: i32 = U_NOLERP;

/// Clientdata bits.
pub const SU_VIEWHEIGHT: i32 = 1 << 0;
pub const SU_IDEALPITCH: i32 = 1 << 1;
pub const SU_PUNCH1: i32 = 1 << 2;
pub const SU_PUNCH2: i32 = 1 << 3;
pub const SU_PUNCH3: i32 = 1 << 4;
pub const SU_VELOCITY1: i32 = 1 << 5;
pub const SU_VELOCITY2: i32 = 1 << 6;
pub const SU_VELOCITY3: i32 = 1 << 7;
pub const SU_ITEMS: i32 = 1 << 9;
pub const SU_ONGROUND: i32 = 1 << 10;
pub const SU_INWATER: i32 = 1 << 11;
pub const SU_WEAPONFRAME: i32 = 1 << 12;
pub const SU_ARMOR: i32 = 1 << 13;
pub const SU_WEAPON: i32 = 1 << 14;
pub const SU_EXTEND1: i32 = 1 << 15;
pub const SU_WEAPON2: i32 = 1 << 16;
pub const SU_ARMOR2: i32 = 1 << 17;
pub const SU_AMMO2: i32 = 1 << 18;
pub const SU_SHELLS2: i32 = 1 << 19;
pub const SU_NAILS2: i32 = 1 << 20;
pub const SU_ROCKETS2: i32 = 1 << 21;
pub const SU_CELLS2: i32 = 1 << 22;
pub const SU_EXTEND2: i32 = 1 << 23;
pub const SU_WEAPONFRAME2: i32 = 1 << 24;
pub const SU_WEAPONALPHA: i32 = 1 << 25;
pub const SU_EXTEND3: i32 = 1 << 31;

/// Sound bits.
pub const SND_VOLUME: i32 = 1 << 0;
pub const SND_ATTENUATION: i32 = 1 << 1;
pub const SND_LOOPING: i32 = 1 << 2;
pub const SND_LARGEENTITY: i32 = 1 << 3;
pub const SND_LARGESOUND: i32 = 1 << 4;

/// Baseline flags.
pub const B_LARGEMODEL: i32 = 1 << 0;
pub const B_LARGEFRAME: i32 = 1 << 1;
pub const B_ALPHA: i32 = 1 << 2;
pub const B_SCALE: i32 = 1 << 3;

/// Defaults.
pub const DEFAULT_VIEWHEIGHT: i32 = 22;
pub const DEFAULT_SOUND_PACKET_VOLUME: i32 = 255;
pub const DEFAULT_SOUND_PACKET_ATTENUATION: f64 = 1.0;
pub const GAME_COOP: i32 = 0;
pub const GAME_DEATHMATCH: i32 = 1;

/// Server opcodes (`SvcOpsT`).
pub const SVC_BAD: i32 = 0;
pub const SVC_NOP: i32 = 1;
pub const SVC_DISCONNECT: i32 = 2;
pub const SVC_UPDATESTAT: i32 = 3;
pub const SVC_VERSION: i32 = 4;
pub const SVC_SETVIEW: i32 = 5;
pub const SVC_SOUND: i32 = 6;
pub const SVC_TIME: i32 = 7;
pub const SVC_PRINT: i32 = 8;
pub const SVC_STUFFTEXT: i32 = 9;
pub const SVC_SETANGLE: i32 = 10;
pub const SVC_SERVERINFO: i32 = 11;
pub const SVC_LIGHTSTYLE: i32 = 12;
pub const SVC_UPDATENAME: i32 = 13;
pub const SVC_UPDATEFRAGS: i32 = 14;
pub const SVC_CLIENTDATA: i32 = 15;
pub const SVC_STOPSOUND: i32 = 16;
pub const SVC_UPDATECOLORS: i32 = 17;
pub const SVC_PARTICLE: i32 = 18;
pub const SVC_DAMAGE: i32 = 19;
pub const SVC_SPAWNSTATIC: i32 = 20;
pub const SVC_SPAWNBASELINE: i32 = 22;
pub const SVC_TEMP_ENTITY: i32 = 23;
pub const SVC_SETPAUSE: i32 = 24;
pub const SVC_SIGNONNUM: i32 = 25;
pub const SVC_CENTERPRINT: i32 = 26;
pub const SVC_KILLEDMONSTER: i32 = 27;
pub const SVC_FOUNDSECRET: i32 = 28;
pub const SVC_SPAWNSTATICSOUND: i32 = 29;
pub const SVC_INTERMISSION: i32 = 30;
pub const SVC_FINALE: i32 = 31;
pub const SVC_CDTRACK: i32 = 32;
pub const SVC_SELLSCREEN: i32 = 33;
pub const SVC_CUTSCENE: i32 = 34;
pub const SVC_SKYBOX: i32 = 37;
pub const SVC_BOTCHAT: i32 = 38;
pub const SVC_SPAWNEDMONSTER: i32 = 39;
pub const SVC_BF: i32 = 40;
pub const SVC_FOG: i32 = 41;
pub const SVC_SPAWNBASELINE2: i32 = 42;
pub const SVC_SPAWNSTATIC2: i32 = 43;
pub const SVC_SPAWNSTATICSOUND2: i32 = 44;
pub const SVC_SETVIEWS: i32 = 45;
pub const SVC_UPDATEPING: i32 = 46;
pub const SVC_UPDATESOCIAL: i32 = 47;
pub const SVC_UPDATEPLINFO: i32 = 48;
pub const SVC_RAWPRINT: i32 = 49;
pub const SVC_SERVERVARS: i32 = 50;
pub const SVC_SEQ: i32 = 51;
pub const SVC_ACHIEVEMENT: i32 = 52;
pub const SVC_CHAT: i32 = 53;
pub const SVC_LEVELCOMPLETED: i32 = 54;
pub const SVC_BACKTOLOBBY: i32 = 55;
pub const SVC_LOCALSOUND: i32 = 56;
pub const SVC_PROMPT: i32 = 57;

/// Client opcodes (`ClcOpsT`).
pub const CLC_BAD: i32 = 0;
pub const CLC_NOP: i32 = 1;
pub const CLC_DISCONNECT: i32 = 2;
pub const CLC_MOVE: i32 = 3;
pub const CLC_STRINGCMD: i32 = 4;

/// Temp-entity ids.
pub const TE_SPIKE: i32 = 0;
pub const TE_SUPERSPIKE: i32 = 1;
pub const TE_GUNSHOT: i32 = 2;
pub const TE_EXPLOSION: i32 = 3;
pub const TE_TAREXPLOSION: i32 = 4;
pub const TE_LIGHTNING1: i32 = 5;
pub const TE_LIGHTNING2: i32 = 6;
pub const TE_WIZSPIKE: i32 = 7;
pub const TE_KNIGHTSPIKE: i32 = 8;
pub const TE_LIGHTNING3: i32 = 9;
pub const TE_LAVASPLASH: i32 = 10;
pub const TE_TELEPORT: i32 = 11;
pub const TE_EXPLOSION2: i32 = 12;
pub const TE_BEAM: i32 = 13;

/// PRFL feature flags.
pub const PRFL_SHORTANGLE: i32 = 1 << 1;
pub const PRFL_FLOATANGLE: i32 = 1 << 2;
pub const PRFL_24BITCOORD: i32 = 1 << 3;
pub const PRFL_FLOATCOORD: i32 = 1 << 4;
pub const PRFL_EDICTSCALE: i32 = 1 << 5;
pub const PRFL_ALPHASANITY: i32 = 1 << 6;
pub const PRFL_INT32COORD: i32 = 1 << 7;
pub const PRFL_MOREFLAGS: i32 = 1 << 31;
pub const PRFL_SUPPORTED: i32 =
    PRFL_SHORTANGLE | PRFL_FLOATANGLE | PRFL_24BITCOORD | PRFL_FLOATCOORD | PRFL_EDICTSCALE | PRFL_INT32COORD;

/// Entity alpha values.
pub const ENTALPHA_DEFAULT: i32 = 0;
pub const ENTALPHA_ZERO: i32 = 1;
pub const ENTALPHA_ONE: i32 = 255;
/// Entity scale default (float 1.0).
pub const ENTSCALE_DEFAULT: f64 = 16.0;

/// `Q_rint`: round half away from zero.
pub fn q_rint(x: f64) -> f64 {
    if x > 0.0 {
        (x + 0.5).trunc()
    } else {
        (x - 0.5).trunc()
    }
}

/// `ENTALPHA_ENCODE`.
pub fn entalpha_encode(a: f64) -> i32 {
    if a == 0.0 {
        return ENTALPHA_DEFAULT;
    }
    let v = a * 254.0 + 1.0;
    q_rint(v.clamp(1.0, 255.0)) as i32
}

/// `ENTALPHA_DECODE`.
pub fn entalpha_decode(a: i32) -> f64 {
    if a == ENTALPHA_DEFAULT {
        1.0
    } else {
        (a - 1) as f64 / 254.0
    }
}

/// `ENTALPHA_TOSAVE`.
pub fn entalpha_tosave(a: i32) -> f64 {
    if a == ENTALPHA_DEFAULT {
        0.0
    } else if a == ENTALPHA_ZERO {
        -1.0
    } else {
        (a - 1) as f64 / 254.0
    }
}

/// `ENTSCALE_ENCODE`.
pub fn entscale_encode(a: f64) -> f64 {
    if a == 0.0 {
        ENTSCALE_DEFAULT
    } else {
        a * ENTSCALE_DEFAULT
    }
}

/// `ENTSCALE_DECODE`.
pub fn entscale_decode(a: f64) -> f64 {
    a / ENTSCALE_DEFAULT
}

/// Prompt sub-opcodes.
pub const PROMPT_BEGIN: i32 = 0;
pub const PROMPT_CHOICE: i32 = 1;
pub const PROMPT_CLEAR: i32 = 2;

#[cfg(test)]
mod q1_constants_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!((PROTOCOL_NETQUAKE, PROTOCOL_FITZQUAKE, PROTOCOL_RMQ), (15, 666, 999));
        assert_eq!(U_LONGENTITY, 1 << 14);
        assert_eq!(U_STEP, 1 << 5);
        assert_eq!(SU_EXTEND3, 1 << 31);
        assert_eq!(SVC_PROMPT, 57);
        assert_eq!(CLC_STRINGCMD, 4);
        assert!(PRFL_SUPPORTED & PRFL_SHORTANGLE != 0);
        assert!(PRFL_SUPPORTED & PRFL_MOREFLAGS == 0);
    }

    #[test]
    fn alpha_roundtrip() {
        assert_eq!(entalpha_encode(0.0), ENTALPHA_DEFAULT);
        assert_eq!(entalpha_decode(ENTALPHA_DEFAULT), 1.0);
        assert_eq!(entalpha_tosave(ENTALPHA_ZERO), -1.0);
        let encoded = entalpha_encode(0.5);
        assert_eq!(entalpha_decode(encoded), 0.5);
        assert_eq!(q_rint(2.5), 3.0);
        assert_eq!(q_rint(-2.5), -3.0);
        assert_eq!(entscale_decode(entscale_encode(2.0)), 2.0);
    }
}
