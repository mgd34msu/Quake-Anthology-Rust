// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic Q2 API 3 guest layout tables.
//! Port of `src/compat/q2/classic/layout.ts` (`CLASSIC_Q2_*`, scalar
//! layouts, `classicSignature`, `CLASSIC_Q2_IMPORTS`, `CLASSIC_Q2_EXPORTS`).

use quake_contracts::execution::{GuestFieldLayout, GuestLayout, GuestStorage, GuestValueLayout};

use crate::abi_plan::{CallAbiKind, GuestCallSignature, I386Call};

/// `CLASSIC_Q2_ABI`: windows-i386, pe32, cdecl.
pub const CLASSIC_Q2_ABI: CallAbiKind = CallAbiKind::WindowsI386 {
    call: I386Call::Cdecl,
};

pub const CLASSIC_Q2_FRAME_SECONDS: f64 = 0.1;
pub const CLASSIC_Q2_EDICT_BYTES: usize = 260;
pub const CLASSIC_Q2_PLAYER_STATE_BYTES: usize = 184;
pub const CLASSIC_Q2_CLIENT_PREFIX_BYTES: usize = 188;
pub const CLASSIC_Q2_USERCMD_BYTES: usize = 16;
pub const CLASSIC_Q2_PMOVE_BYTES: usize = 240;
pub const CLASSIC_Q2_EXPORT_BYTES: usize = 80;
pub const CLASSIC_Q2_IMPORT_BYTES: usize = 176;

fn field(name: &str, byte_offset: usize, storage: GuestStorage, count: usize) -> GuestFieldLayout {
    GuestFieldLayout {
        name: name.to_string(),
        byte_offset,
        storage,
        count,
    }
}

/// `CLASSIC_Q2_USERCMD_LAYOUT`.
pub fn classic_q2_usercmd_layout() -> GuestLayout {
    GuestLayout {
        id: "q2-classic:usercmd".to_string(),
        byte_length: 16,
        alignment: 2,
        pointer_bytes: 4,
        fields: vec![
            field("msec", 0, GuestStorage::Uint8, 1),
            field("buttons", 1, GuestStorage::Uint8, 1),
            field("angles", 2, GuestStorage::Int16, 3),
            field("move", 8, GuestStorage::Int16, 3),
            field("impulse", 14, GuestStorage::Uint8, 1),
            field("lightlevel", 15, GuestStorage::Uint8, 1),
        ],
    }
}

/// `CLASSIC_Q2_PLAYER_STATE_LAYOUT`.
pub fn classic_q2_player_state_layout() -> GuestLayout {
    GuestLayout {
        id: "q2-classic:player-state".to_string(),
        byte_length: 184,
        alignment: 4,
        pointer_bytes: 4,
        fields: vec![
            field("pmove.pm_type", 0, GuestStorage::Int32, 1),
            field("pmove.origin", 4, GuestStorage::Int16, 3),
            field("pmove.velocity", 10, GuestStorage::Int16, 3),
            field("pmove.pm_flags", 16, GuestStorage::Uint8, 1),
            field("pmove.pm_time", 17, GuestStorage::Uint8, 1),
            field("pmove.gravity", 18, GuestStorage::Int16, 1),
            field("pmove.delta_angles", 20, GuestStorage::Int16, 3),
            field("viewangles", 28, GuestStorage::Float32, 3),
            field("viewoffset", 40, GuestStorage::Float32, 3),
            field("kick_angles", 52, GuestStorage::Float32, 3),
            field("gunangles", 64, GuestStorage::Float32, 3),
            field("gunoffset", 76, GuestStorage::Float32, 3),
            field("gunindex", 88, GuestStorage::Int32, 1),
            field("gunframe", 92, GuestStorage::Int32, 1),
            field("blend", 96, GuestStorage::Float32, 4),
            field("fov", 112, GuestStorage::Float32, 1),
            field("rdflags", 116, GuestStorage::Int32, 1),
            field("stats", 120, GuestStorage::Int16, 32),
        ],
    }
}

/// `CLASSIC_Q2_EDICT_LAYOUT`.
pub fn classic_q2_edict_layout() -> GuestLayout {
    GuestLayout {
        id: "q2-classic:edict-prefix".to_string(),
        byte_length: 260,
        alignment: 4,
        pointer_bytes: 4,
        fields: vec![
            field("s.number", 0, GuestStorage::Int32, 1),
            field("s.origin", 4, GuestStorage::Float32, 3),
            field("s.angles", 16, GuestStorage::Float32, 3),
            field("s.old_origin", 28, GuestStorage::Float32, 3),
            field("s.modelindex", 40, GuestStorage::Int32, 4),
            field("s.frame", 56, GuestStorage::Int32, 1),
            field("s.skinnum", 60, GuestStorage::Int32, 1),
            field("s.effects", 64, GuestStorage::Uint32, 1),
            field("s.renderfx", 68, GuestStorage::Int32, 1),
            field("s.solid", 72, GuestStorage::Int32, 1),
            field("s.sound", 76, GuestStorage::Int32, 1),
            field("s.event", 80, GuestStorage::Int32, 1),
            field("client", 84, GuestStorage::Pointer, 1),
            field("inuse", 88, GuestStorage::Int32, 1),
            field("linkcount", 92, GuestStorage::Int32, 1),
            field("area", 96, GuestStorage::Pointer, 2),
            field("num_clusters", 104, GuestStorage::Int32, 1),
            field("clusternums", 108, GuestStorage::Int32, 16),
            field("headnode", 172, GuestStorage::Int32, 1),
            field("areanum", 176, GuestStorage::Int32, 2),
            field("svflags", 184, GuestStorage::Int32, 1),
            field("mins", 188, GuestStorage::Float32, 3),
            field("maxs", 200, GuestStorage::Float32, 3),
            field("absmin", 212, GuestStorage::Float32, 3),
            field("absmax", 224, GuestStorage::Float32, 3),
            field("size", 236, GuestStorage::Float32, 3),
            field("solid", 248, GuestStorage::Int32, 1),
            field("clipmask", 252, GuestStorage::Int32, 1),
            field("owner", 256, GuestStorage::Pointer, 1),
        ],
    }
}

/// `CLASSIC_Q2_TRACE_LAYOUT`.
pub fn classic_q2_trace_layout() -> GuestLayout {
    GuestLayout {
        id: "q2-classic:trace".to_string(),
        byte_length: 56,
        alignment: 4,
        pointer_bytes: 4,
        fields: vec![
            field("allsolid", 0, GuestStorage::Int32, 1),
            field("startsolid", 4, GuestStorage::Int32, 1),
            field("fraction", 8, GuestStorage::Float32, 1),
            field("endpos", 12, GuestStorage::Float32, 3),
            field("plane.normal", 24, GuestStorage::Float32, 3),
            field("plane.dist", 36, GuestStorage::Float32, 1),
            field("plane.type", 40, GuestStorage::Uint8, 1),
            field("plane.signbits", 41, GuestStorage::Uint8, 1),
            field("plane.pad", 42, GuestStorage::Uint8, 2),
            field("surface", 44, GuestStorage::Pointer, 1),
            field("contents", 48, GuestStorage::Int32, 1),
            field("ent", 52, GuestStorage::Pointer, 1),
        ],
    }
}

/// `q2Int`.
pub fn q2_int() -> GuestValueLayout {
    GuestValueLayout::Scalar {
        storage: GuestStorage::Int32,
    }
}

/// `q2Pointer`.
pub fn q2_pointer() -> GuestValueLayout {
    GuestValueLayout::Scalar {
        storage: GuestStorage::Pointer,
    }
}

/// `q2Float`.
pub fn q2_float() -> GuestValueLayout {
    GuestValueLayout::Scalar {
        storage: GuestStorage::Float32,
    }
}

/// `q2Double`.
pub fn q2_double() -> GuestValueLayout {
    GuestValueLayout::Scalar {
        storage: GuestStorage::Float64,
    }
}

/// `q2Trace`.
pub fn q2_trace() -> GuestValueLayout {
    GuestValueLayout::Aggregate {
        layout: classic_q2_trace_layout(),
    }
}

/// `classicSignature` (result `None` is the `"void"` default).
pub fn classic_signature(
    parameters: Vec<GuestValueLayout>,
    result: Option<GuestValueLayout>,
    variadic: bool,
) -> GuestCallSignature {
    GuestCallSignature {
        abi: CLASSIC_Q2_ABI,
        parameters,
        result,
        variadic,
    }
}

/// `ClassicQ2Import`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicQ2Import {
    pub name: &'static str,
    pub signature: GuestCallSignature,
}

/// `CLASSIC_Q2_EXPORTS` entry.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicQ2Export {
    pub offset: usize,
    pub signature: GuestCallSignature,
}

/// `CLASSIC_Q2_IMPORTS`.
pub fn classic_q2_imports() -> Vec<ClassicQ2Import> {
    let mut imports = vec![
        (
            "bprintf",
            classic_signature(vec![q2_int(), q2_pointer()], None, true),
        ),
        ("dprintf", classic_signature(vec![q2_pointer()], None, true)),
        (
            "cprintf",
            classic_signature(vec![q2_pointer(), q2_int(), q2_pointer()], None, true),
        ),
        (
            "centerprintf",
            classic_signature(vec![q2_pointer(), q2_pointer()], None, true),
        ),
        (
            "sound",
            classic_signature(
                vec![
                    q2_pointer(),
                    q2_int(),
                    q2_int(),
                    q2_float(),
                    q2_float(),
                    q2_float(),
                ],
                None,
                false,
            ),
        ),
        (
            "positioned_sound",
            classic_signature(
                vec![
                    q2_pointer(),
                    q2_pointer(),
                    q2_int(),
                    q2_int(),
                    q2_float(),
                    q2_float(),
                    q2_float(),
                ],
                None,
                false,
            ),
        ),
        (
            "configstring",
            classic_signature(vec![q2_int(), q2_pointer()], None, false),
        ),
        ("error", classic_signature(vec![q2_pointer()], None, true)),
        (
            "modelindex",
            classic_signature(vec![q2_pointer()], Some(q2_int()), false),
        ),
        (
            "soundindex",
            classic_signature(vec![q2_pointer()], Some(q2_int()), false),
        ),
        (
            "imageindex",
            classic_signature(vec![q2_pointer()], Some(q2_int()), false),
        ),
        (
            "setmodel",
            classic_signature(vec![q2_pointer(), q2_pointer()], None, false),
        ),
        (
            "trace",
            classic_signature(
                vec![
                    q2_pointer(),
                    q2_pointer(),
                    q2_pointer(),
                    q2_pointer(),
                    q2_pointer(),
                    q2_int(),
                ],
                Some(q2_trace()),
                false,
            ),
        ),
        (
            "pointcontents",
            classic_signature(vec![q2_pointer()], Some(q2_int()), false),
        ),
        (
            "inPVS",
            classic_signature(vec![q2_pointer(), q2_pointer()], Some(q2_int()), false),
        ),
        (
            "inPHS",
            classic_signature(vec![q2_pointer(), q2_pointer()], Some(q2_int()), false),
        ),
        (
            "SetAreaPortalState",
            classic_signature(vec![q2_int(), q2_int()], None, false),
        ),
        (
            "AreasConnected",
            classic_signature(vec![q2_int(), q2_int()], Some(q2_int()), false),
        ),
        (
            "linkentity",
            classic_signature(vec![q2_pointer()], None, false),
        ),
        (
            "unlinkentity",
            classic_signature(vec![q2_pointer()], None, false),
        ),
        (
            "BoxEdicts",
            classic_signature(
                vec![q2_pointer(), q2_pointer(), q2_pointer(), q2_int(), q2_int()],
                Some(q2_int()),
                false,
            ),
        ),
        ("Pmove", classic_signature(vec![q2_pointer()], None, false)),
        (
            "multicast",
            classic_signature(vec![q2_pointer(), q2_int()], None, false),
        ),
        (
            "unicast",
            classic_signature(vec![q2_pointer(), q2_int()], None, false),
        ),
    ];
    for name in ["WriteChar", "WriteByte", "WriteShort", "WriteLong"] {
        imports.push((name, classic_signature(vec![q2_int()], None, false)));
    }
    imports.push((
        "WriteFloat",
        classic_signature(vec![q2_float()], None, false),
    ));
    for name in ["WriteString", "WritePosition", "WriteDir"] {
        imports.push((name, classic_signature(vec![q2_pointer()], None, false)));
    }
    imports.push((
        "WriteAngle",
        classic_signature(vec![q2_float()], None, false),
    ));
    imports.push((
        "TagMalloc",
        classic_signature(vec![q2_int(), q2_int()], Some(q2_pointer()), false),
    ));
    imports.push((
        "TagFree",
        classic_signature(vec![q2_pointer()], None, false),
    ));
    imports.push(("FreeTags", classic_signature(vec![q2_int()], None, false)));
    imports.push((
        "cvar",
        classic_signature(
            vec![q2_pointer(), q2_pointer(), q2_int()],
            Some(q2_pointer()),
            false,
        ),
    ));
    imports.push((
        "cvar_set",
        classic_signature(vec![q2_pointer(), q2_pointer()], Some(q2_pointer()), false),
    ));
    imports.push((
        "cvar_forceset",
        classic_signature(vec![q2_pointer(), q2_pointer()], Some(q2_pointer()), false),
    ));
    imports.push(("argc", classic_signature(vec![], Some(q2_int()), false)));
    imports.push((
        "argv",
        classic_signature(vec![q2_int()], Some(q2_pointer()), false),
    ));
    imports.push(("args", classic_signature(vec![], Some(q2_pointer()), false)));
    imports.push((
        "AddCommandString",
        classic_signature(vec![q2_pointer()], None, false),
    ));
    imports.push((
        "DebugGraph",
        classic_signature(vec![q2_float(), q2_int()], None, false),
    ));
    imports
        .into_iter()
        .map(|(name, signature)| ClassicQ2Import { name, signature })
        .collect()
}

/// `CLASSIC_Q2_EXPORTS`.
pub fn classic_q2_exports() -> Vec<(&'static str, ClassicQ2Export)> {
    vec![
        (
            "Init",
            ClassicQ2Export {
                offset: 4,
                signature: classic_signature(vec![], None, false),
            },
        ),
        (
            "Shutdown",
            ClassicQ2Export {
                offset: 8,
                signature: classic_signature(vec![], None, false),
            },
        ),
        (
            "SpawnEntities",
            ClassicQ2Export {
                offset: 12,
                signature: classic_signature(
                    vec![q2_pointer(), q2_pointer(), q2_pointer()],
                    None,
                    false,
                ),
            },
        ),
        (
            "WriteGame",
            ClassicQ2Export {
                offset: 16,
                signature: classic_signature(vec![q2_pointer(), q2_int()], None, false),
            },
        ),
        (
            "ReadGame",
            ClassicQ2Export {
                offset: 20,
                signature: classic_signature(vec![q2_pointer()], None, false),
            },
        ),
        (
            "WriteLevel",
            ClassicQ2Export {
                offset: 24,
                signature: classic_signature(vec![q2_pointer()], None, false),
            },
        ),
        (
            "ReadLevel",
            ClassicQ2Export {
                offset: 28,
                signature: classic_signature(vec![q2_pointer()], None, false),
            },
        ),
        (
            "ClientConnect",
            ClassicQ2Export {
                offset: 32,
                signature: classic_signature(
                    vec![q2_pointer(), q2_pointer()],
                    Some(q2_int()),
                    false,
                ),
            },
        ),
        (
            "ClientBegin",
            ClassicQ2Export {
                offset: 36,
                signature: classic_signature(vec![q2_pointer()], None, false),
            },
        ),
        (
            "ClientUserinfoChanged",
            ClassicQ2Export {
                offset: 40,
                signature: classic_signature(vec![q2_pointer(), q2_pointer()], None, false),
            },
        ),
        (
            "ClientDisconnect",
            ClassicQ2Export {
                offset: 44,
                signature: classic_signature(vec![q2_pointer()], None, false),
            },
        ),
        (
            "ClientCommand",
            ClassicQ2Export {
                offset: 48,
                signature: classic_signature(vec![q2_pointer()], None, false),
            },
        ),
        (
            "ClientThink",
            ClassicQ2Export {
                offset: 52,
                signature: classic_signature(vec![q2_pointer(), q2_pointer()], None, false),
            },
        ),
        (
            "RunFrame",
            ClassicQ2Export {
                offset: 56,
                signature: classic_signature(vec![], None, false),
            },
        ),
        (
            "ServerCommand",
            ClassicQ2Export {
                offset: 60,
                signature: classic_signature(vec![], None, false),
            },
        ),
    ]
}
