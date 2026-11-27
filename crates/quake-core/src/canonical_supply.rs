// SPDX-License-Identifier: GPL-2.0-or-later
//! Canonical expansion supply IDs (`expansionSupply` / `expansionSourceSupply`)
//! and the 24-entry `CONSOLE_CATALOG` cvar/command table.
//!
//! 1:1 parity with `quake-anthology-ts/src/content/composition/{expansion-supply.ts, expansion-source-supply.ts}`
//! and `/home/buzzkill/Projects/qsrc`.

use crate::cvars::{CvarFlag, CvarRegistry};

/// Canonical product-to-supply mapping entry (`expansion-supply.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpansionSupplyEntry {
    pub product_id: &'static str,
    pub family: &'static str,
    pub weapons: &'static [&'static str],
    pub ammo: &'static [&'static str],
    pub powerups: &'static [&'static str],
    pub items: &'static [&'static str],
}

/// Canonical source-product-to-supply mapping entry (`expansion-source-supply.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpansionSourceSupplyEntry {
    pub source_id: &'static str,
    pub product_id: &'static str,
    pub canonical_ids: &'static [&'static str],
}

/// Authoritative expansion supply table matching `quake-anthology-ts`.
pub const EXPANSION_SUPPLY: &[ExpansionSupplyEntry] = &[
    ExpansionSupplyEntry {
        product_id: "q1-hipnotic",
        family: "q1",
        weapons: &[
            "q1:weapon/hipnotic:mjolnir",
            "q1:weapon/hipnotic:laser",
            "q1:weapon/hipnotic:proximity",
        ],
        ammo: &[],
        powerups: &[
            "q1:powerup/hipnotic:wetsuit",
            "q1:powerup/hipnotic:empathy",
            "q1:powerup/hipnotic:horn",
        ],
        items: &[],
    },
    ExpansionSupplyEntry {
        product_id: "q1-rogue",
        family: "q1",
        weapons: &[
            "q1:weapon/rogue:lava-nailgun",
            "q1:weapon/rogue:lava-supernailgun",
            "q1:weapon/rogue:multi-grenade",
            "q1:weapon/rogue:multi-rocket",
            "q1:weapon/rogue:plasma",
        ],
        ammo: &[
            "rogue:ammo/lava-nails",
            "rogue:ammo/multi-rockets",
            "rogue:ammo/plasma",
        ],
        powerups: &[
            "q1:powerup/rogue:power-shield",
            "q1:powerup/rogue:anti-grav",
            "q1:powerup/rogue:vengeance",
        ],
        items: &[],
    },
    ExpansionSupplyEntry {
        product_id: "q1-mg1",
        family: "q1",
        weapons: &[],
        ammo: &[],
        powerups: &[],
        items: &["q1:item/mg1:sigil5", "q1:item/mg1:sigil6"],
    },
    ExpansionSupplyEntry {
        product_id: "q1-mg3",
        family: "q1",
        weapons: &["q1:weapon/mg3:laser", "q1:weapon/mg3:mjolnir"],
        ammo: &[],
        powerups: &[],
        items: &["q1:item/mg3:horde-coin"],
    },
    ExpansionSupplyEntry {
        product_id: "q2-xatrix",
        family: "q2",
        weapons: &["q2:weapon_boomer", "q2:weapon_phalanx"],
        ammo: &["q2:ammo_magslug", "q2:ammo_trap"],
        powerups: &["q2:powerup/xatrix:quadfire"],
        items: &["q2:ammo_trap"],
    },
    ExpansionSupplyEntry {
        product_id: "q2-rogue",
        family: "q2",
        weapons: &[
            "q2:weapon_chainfist",
            "q2:weapon_etf_rifle",
            "q2:weapon_proxlauncher",
            "q2:weapon_plasmabeam",
            "q2:weapon_disintegrator",
        ],
        ammo: &[
            "q2:ammo_flechettes",
            "q2:ammo_prox",
            "q2:ammo_tesla",
            "q2:ammo_disruptor",
        ],
        powerups: &[
            "q2:powerup/rogue:double",
            "q2:powerup/rogue:ir-goggles",
            "q2:powerup/rogue:vengeance-sphere",
            "q2:powerup/rogue:hunter-sphere",
            "q2:powerup/rogue:defender-sphere",
        ],
        items: &[
            "q2:ammo_tesla",
            "q2:item/rogue:doppleganger",
            "q2:item/rogue:compass",
        ],
    },
    ExpansionSupplyEntry {
        product_id: "q2-mg2",
        family: "q2",
        weapons: &[],
        ammo: &[],
        powerups: &[],
        items: &["q2:item/mg2:compass", "q2:item/mg2:beacon"],
    },
    ExpansionSupplyEntry {
        product_id: "q2-q64",
        family: "q2",
        weapons: &[],
        ammo: &[],
        powerups: &[],
        items: &["q2:item/q64:colored-key"],
    },
    ExpansionSupplyEntry {
        product_id: "q3-missionpack",
        family: "q3",
        weapons: &[
            "q3:weapon/nailgun",
            "q3:weapon/proxlauncher",
            "q3:weapon/chaingun",
        ],
        ammo: &[
            "q3:ammo/nailgun",
            "q3:ammo/proxlauncher",
            "q3:ammo/chaingun",
        ],
        powerups: &[
            "q3:powerup/missionpack:scout",
            "q3:powerup/missionpack:guard",
            "q3:powerup/missionpack:doubler",
            "q3:powerup/missionpack:ammoregen",
        ],
        items: &[
            "q3:item/missionpack:kamikaze",
            "q3:item/missionpack:invulnerability",
            "q3:item/missionpack:portal",
        ],
    },
];

/// Authoritative expansion source supply table (`expansion-source-supply.ts`).
pub const EXPANSION_SOURCE_SUPPLY: &[ExpansionSourceSupplyEntry] = &[
    ExpansionSourceSupplyEntry {
        source_id: "hipnotic",
        product_id: "q1-hipnotic",
        canonical_ids: &[
            "q1:weapon/hipnotic:mjolnir",
            "q1:weapon/hipnotic:laser",
            "q1:weapon/hipnotic:proximity",
            "q1:powerup/hipnotic:wetsuit",
            "q1:powerup/hipnotic:empathy",
            "q1:powerup/hipnotic:horn",
        ],
    },
    ExpansionSourceSupplyEntry {
        source_id: "rogue",
        product_id: "q1-rogue",
        canonical_ids: &[
            "q1:weapon/rogue:lava-nailgun",
            "q1:weapon/rogue:lava-supernailgun",
            "q1:weapon/rogue:multi-grenade",
            "q1:weapon/rogue:multi-rocket",
            "q1:weapon/rogue:plasma",
            "rogue:ammo/lava-nails",
            "rogue:ammo/multi-rockets",
            "rogue:ammo/plasma",
            "q1:powerup/rogue:power-shield",
            "q1:powerup/rogue:anti-grav",
            "q1:powerup/rogue:vengeance",
        ],
    },
    ExpansionSourceSupplyEntry {
        source_id: "mg1",
        product_id: "q1-mg1",
        canonical_ids: &["q1:item/mg1:sigil5", "q1:item/mg1:sigil6"],
    },
    ExpansionSourceSupplyEntry {
        source_id: "mg3",
        product_id: "q1-mg3",
        canonical_ids: &[
            "q1:weapon/mg3:laser",
            "q1:weapon/mg3:mjolnir",
            "q1:item/mg3:horde-coin",
        ],
    },
    ExpansionSourceSupplyEntry {
        source_id: "xatrix",
        product_id: "q2-xatrix",
        canonical_ids: &[
            "q2:weapon_boomer",
            "q2:weapon_phalanx",
            "q2:ammo_magslug",
            "q2:ammo_trap",
            "q2:powerup/xatrix:quadfire",
        ],
    },
    ExpansionSourceSupplyEntry {
        source_id: "q2-rogue",
        product_id: "q2-rogue",
        canonical_ids: &[
            "q2:weapon_chainfist",
            "q2:weapon_etf_rifle",
            "q2:weapon_proxlauncher",
            "q2:weapon_plasmabeam",
            "q2:weapon_disintegrator",
            "q2:ammo_flechettes",
            "q2:ammo_prox",
            "q2:ammo_tesla",
            "q2:ammo_disruptor",
            "q2:powerup/rogue:double",
            "q2:powerup/rogue:ir-goggles",
            "q2:powerup/rogue:vengeance-sphere",
            "q2:powerup/rogue:hunter-sphere",
            "q2:powerup/rogue:defender-sphere",
            "q2:item/rogue:doppleganger",
            "q2:item/rogue:compass",
        ],
    },
    ExpansionSourceSupplyEntry {
        source_id: "mg2",
        product_id: "q2-mg2",
        canonical_ids: &["q2:item/mg2:compass", "q2:item/mg2:beacon"],
    },
    ExpansionSourceSupplyEntry {
        source_id: "q64",
        product_id: "q2-q64",
        canonical_ids: &["q2:item/q64:colored-key"],
    },
    ExpansionSourceSupplyEntry {
        source_id: "missionpack",
        product_id: "q3-missionpack",
        canonical_ids: &[
            "q3:weapon/nailgun",
            "q3:weapon/proxlauncher",
            "q3:weapon/chaingun",
            "q3:ammo/nailgun",
            "q3:ammo/proxlauncher",
            "q3:ammo/chaingun",
            "q3:powerup/missionpack:scout",
            "q3:powerup/missionpack:guard",
            "q3:powerup/missionpack:doubler",
            "q3:powerup/missionpack:ammoregen",
            "q3:item/missionpack:kamikaze",
            "q3:item/missionpack:invulnerability",
            "q3:item/missionpack:portal",
        ],
    },
];

/// Normalizes legacy or shorthand expansion supply IDs into canonical IDs
/// matching `quake-anthology-ts` and `../qsrc`.
pub fn normalize_canonical_supply_id(raw: &str) -> String {
    let trimmed = raw.trim();
    match trimmed {
        // Hipnotic aliases
        "q1:weapon/hipnotic:prox"
        | "q1:weapon/hipnotic:proximity-gun"
        | "hipnotic:weapon/proximity"
        | "weapon_proximity_gun" => "q1:weapon/hipnotic:proximity".to_string(),
        "q1:weapon/hipnotic:laser-cannon" | "hipnotic:weapon/laser" | "weapon_laser_gun" => {
            "q1:weapon/hipnotic:laser".to_string()
        }
        "hipnotic:weapon/mjolnir" | "weapon_mjolnir" => "q1:weapon/hipnotic:mjolnir".to_string(),
        "hipnotic:powerup/wetsuit" | "item_artifact_wetsuit" => {
            "q1:powerup/hipnotic:wetsuit".to_string()
        }
        "hipnotic:powerup/empathy" | "item_artifact_empathy_shields" => {
            "q1:powerup/hipnotic:empathy".to_string()
        }
        "hipnotic:powerup/horn" | "item_hornofconjuring" => "q1:powerup/hipnotic:horn".to_string(),
        // Rogue (Q1) aliases
        "q1:weapon/rogue:lava_nailgun" | "rogue:weapon/lava-nailgun" => {
            "q1:weapon/rogue:lava-nailgun".to_string()
        }
        "q1:weapon/rogue:lava_supernailgun"
        | "q1:weapon/rogue:lava-super-nailgun"
        | "rogue:weapon/lava-supernailgun" => "q1:weapon/rogue:lava-supernailgun".to_string(),
        "q1:weapon/rogue:multi_grenade" | "rogue:weapon/multi-grenade" => {
            "q1:weapon/rogue:multi-grenade".to_string()
        }
        "q1:weapon/rogue:multi_rocket" | "rogue:weapon/multi-rocket" => {
            "q1:weapon/rogue:multi-rocket".to_string()
        }
        "q1:weapon/rogue:plasma-gun" | "rogue:weapon/plasma" => {
            "q1:weapon/rogue:plasma".to_string()
        }
        "q1:ammo/lava_nails" | "q1:ammo/rogue:lava-nails" | "rogue:ammo/lava_nails" => {
            "rogue:ammo/lava-nails".to_string()
        }
        "q1:ammo/multi_rockets" | "q1:ammo/rogue:multi-rockets" | "rogue:ammo/multi_rockets" => {
            "rogue:ammo/multi-rockets".to_string()
        }
        "q1:ammo/plasma" | "q1:ammo/rogue:plasma" => "rogue:ammo/plasma".to_string(),
        "q1:powerup/rogue:shield" | "item_power_shield" => {
            "q1:powerup/rogue:power-shield".to_string()
        }
        "q1:powerup/rogue:belt" | "item_power_belt" => "q1:powerup/rogue:anti-grav".to_string(),
        // Q2 Xatrix aliases -> canonical `quake-anthology-ts` `q2:*` IDs
        "weapon_boomer" | "xatrix:weapon/ionripper" | "q2:weapon/xatrix:ionripper" => {
            "q2:weapon_boomer".to_string()
        }
        "weapon_phalanx" | "xatrix:weapon/phalanx" | "q2:weapon/xatrix:phalanx" => {
            "q2:weapon_phalanx".to_string()
        }
        "ammo_magslug" | "xatrix:ammo/magslug" | "q2:ammo/xatrix:magslug" => {
            "q2:ammo_magslug".to_string()
        }
        "ammo_trap" | "xatrix:ammo/trap" | "q2:ammo/xatrix:trap" | "q2:item/xatrix:trap" => {
            "q2:ammo_trap".to_string()
        }
        "item_quadfire" | "xatrix:powerup/quadfire" => "q2:powerup/xatrix:quadfire".to_string(),
        // Q2 Rogue aliases -> canonical `quake-anthology-ts` `q2:*` IDs
        "weapon_etf_rifle" | "q2:weapon/rogue:etf_rifle" | "q2:weapon/rogue:etf-rifle" => {
            "q2:weapon_etf_rifle".to_string()
        }
        "weapon_proxlauncher"
        | "q2:weapon/rogue:prox_launcher"
        | "q2:weapon/rogue:prox-launcher" => "q2:weapon_proxlauncher".to_string(),
        "weapon_plasmabeam" | "q2:weapon/rogue:plasma_beam" | "q2:weapon/rogue:plasma-beam" => {
            "q2:weapon_plasmabeam".to_string()
        }
        "weapon_chainfist" | "q2:weapon/rogue:chainfist" => "q2:weapon_chainfist".to_string(),
        "weapon_disintegrator" | "q2:weapon/rogue:disruptor" => {
            "q2:weapon_disintegrator".to_string()
        }
        "ammo_flechettes" | "q2:ammo/rogue:flechettes" => "q2:ammo_flechettes".to_string(),
        "ammo_prox" | "q2:ammo/rogue:prox" => "q2:ammo_prox".to_string(),
        "ammo_nuke" | "ammo_disruptor" | "q2:ammo/rogue:rounds" | "q2:ammo/rogue:disruptor" => {
            "q2:ammo_disruptor".to_string()
        }
        "ammo_tesla" | "q2:ammo/rogue:tesla" | "q2:item/rogue:tesla" => "q2:ammo_tesla".to_string(),
        "item_double" => "q2:powerup/rogue:double".to_string(),
        "item_ir_goggles" => "q2:powerup/rogue:ir-goggles".to_string(),
        "item_sphere_vengeance" => "q2:powerup/rogue:vengeance-sphere".to_string(),
        "item_sphere_hunter" => "q2:powerup/rogue:hunter-sphere".to_string(),
        "item_sphere_defender" => "q2:powerup/rogue:defender-sphere".to_string(),
        "item_doppleganger" => "q2:item/rogue:doppleganger".to_string(),
        // Q3 Team Arena aliases -> canonical `quake-anthology-ts` `q3:weapon/*` & `q3:ammo/*` IDs
        "q3:ammo/nails" | "ammo_nails" | "q3:ammo/missionpack:nailgun" => {
            "q3:ammo/nailgun".to_string()
        }
        "q3:ammo/prox" | "q3:ammo/mines" | "ammo_mines" | "q3:ammo/missionpack:proxlauncher" => {
            "q3:ammo/proxlauncher".to_string()
        }
        "q3:ammo/belt" | "ammo_belt" | "q3:ammo/missionpack:chaingun" => {
            "q3:ammo/chaingun".to_string()
        }
        "weapon_nailgun" | "q3:weapon/ta:nailgun" | "q3:weapon/missionpack:nailgun" => {
            "q3:weapon/nailgun".to_string()
        }
        "weapon_prox_launcher"
        | "q3:weapon/ta:proxlauncher"
        | "q3:weapon/missionpack:proxlauncher" => "q3:weapon/proxlauncher".to_string(),
        "weapon_chaingun" | "q3:weapon/ta:chaingun" | "q3:weapon/missionpack:chaingun" => {
            "q3:weapon/chaingun".to_string()
        }
        "item_scout" | "q3:powerup/ta:scout" => "q3:powerup/missionpack:scout".to_string(),
        "item_guard" | "q3:powerup/ta:guard" => "q3:powerup/missionpack:guard".to_string(),
        "item_doubler" | "q3:powerup/ta:doubler" => "q3:powerup/missionpack:doubler".to_string(),
        "item_ammoregen" | "q3:powerup/ta:ammoregen" => {
            "q3:powerup/missionpack:ammoregen".to_string()
        }
        "holdable_kamikaze" => "q3:item/missionpack:kamikaze".to_string(),
        "holdable_invulnerability" => "q3:item/missionpack:invulnerability".to_string(),
        "holdable_portal" => "q3:item/missionpack:portal".to_string(),
        other => other.to_string(),
    }
}

/// Look up an expansion supply entry by product ID or short source ID.
pub fn expansion_supply_for(id: &str) -> Option<&'static ExpansionSupplyEntry> {
    let lower = id.to_ascii_lowercase();
    let canonical_product = match lower.as_str() {
        "hipnotic" | "q1-hipnotic" | "q1-rerelease-hipnotic" => "q1-hipnotic",
        "rogue" | "q1-rogue" | "q1-rerelease-rogue" => "q1-rogue",
        "mg1" | "q1-mg1" | "q1-rerelease-mg1" => "q1-mg1",
        "mg3" | "q1-mg3" | "q1-rerelease-mg3" => "q1-mg3",
        "xatrix" | "q2-xatrix" | "q2-rerelease-xatrix" => "q2-xatrix",
        "q2-rogue" | "q2-rerelease-rogue" => "q2-rogue",
        "mg2" | "q2-mg2" | "q2-rerelease-mg2" => "q2-mg2",
        "q64" | "q2-q64" | "q2-rerelease-q64" => "q2-q64",
        "missionpack" | "q3-missionpack" | "q3-team-arena" | "ta" => "q3-missionpack",
        other => other,
    };
    EXPANSION_SUPPLY
        .iter()
        .find(|entry| entry.product_id == canonical_product)
}

/// Look up an expansion source supply entry by source or product ID.
pub fn expansion_source_supply_for(id: &str) -> Option<&'static ExpansionSourceSupplyEntry> {
    let lower = id.to_ascii_lowercase();
    EXPANSION_SOURCE_SUPPLY.iter().find(|entry| {
        entry.source_id == lower
            || entry.product_id == lower
            || (lower == "q3-team-arena" && entry.product_id == "q3-missionpack")
    })
}

/// Entry kind in `CONSOLE_CATALOG`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleCatalogKind {
    Cvar,
    Command,
}

/// One of the 24 canonical `CONSOLE_CATALOG` cvars/commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleCatalogEntry {
    pub name: &'static str,
    pub kind: ConsoleCatalogKind,
    pub default_value: &'static str,
    pub summary: &'static str,
}

/// All 24 canonical `CONSOLE_CATALOG` cvars and commands.
pub const CONSOLE_CATALOG: &[ConsoleCatalogEntry] = &[
    ConsoleCatalogEntry {
        name: "music_volume",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "0.7",
        summary: "Background music volume (0.0..1.0).",
    },
    ConsoleCatalogEntry {
        name: "hud_style",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "native",
        summary: "HUD presentation style (native, compact, minimal).",
    },
    ConsoleCatalogEntry {
        name: "visual_preset",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "classic",
        summary: "Visual rendering preset (classic, enhanced, rerelease).",
    },
    ConsoleCatalogEntry {
        name: "balance_preset",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "classic",
        summary: "Gameplay balance preset (classic, rerelease, modern).",
    },
    ConsoleCatalogEntry {
        name: "crosshair_style",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "1",
        summary: "Crosshair glyph index (0 = off, 1..10 = style).",
    },
    ConsoleCatalogEntry {
        name: "crosshair_color",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "white",
        summary: "Crosshair tint color name or hex.",
    },
    ConsoleCatalogEntry {
        name: "anisotropy",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "16",
        summary: "Anisotropic texture filtering level (1..16).",
    },
    ConsoleCatalogEntry {
        name: "msaa",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "4",
        summary: "Multisample antialiasing sample count (1, 2, 4, 8).",
    },
    ConsoleCatalogEntry {
        name: "bloom",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "0",
        summary: "Post-process bloom toggle (0 = off, 1 = on).",
    },
    ConsoleCatalogEntry {
        name: "smooth_anim",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "1",
        summary: "Model keyframe interpolation toggle (0 = classic snap, 1 = lerped).",
    },
    ConsoleCatalogEntry {
        name: "dynamic_shadows",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "0",
        summary: "Dynamic shadow mapping toggle.",
    },
    ConsoleCatalogEntry {
        name: "spatial_hrtf",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "1",
        summary: "Spatial HRTF audio mixing toggle.",
    },
    ConsoleCatalogEntry {
        name: "efx_reverb",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "1",
        summary: "Environmental EFX reverb toggle.",
    },
    ConsoleCatalogEntry {
        name: "profiler",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "0",
        summary: "On-screen frame profiler overlay toggle.",
    },
    ConsoleCatalogEntry {
        name: "captions",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "0",
        summary: "Closed captions / sound subtitles toggle.",
    },
    ConsoleCatalogEntry {
        name: "view_bob",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "1",
        summary: "First-person camera and weapon view bob toggle.",
    },
    ConsoleCatalogEntry {
        name: "screen_shake",
        kind: ConsoleCatalogKind::Cvar,
        default_value: "1",
        summary: "Explosion and damage screen shake intensity toggle.",
    },
    ConsoleCatalogEntry {
        name: "connect",
        kind: ConsoleCatalogKind::Command,
        default_value: "",
        summary: "Connect to a multiplayer server address.",
    },
    ConsoleCatalogEntry {
        name: "disconnect",
        kind: ConsoleCatalogKind::Command,
        default_value: "",
        summary: "Disconnect from the current game or server.",
    },
    ConsoleCatalogEntry {
        name: "bind",
        kind: ConsoleCatalogKind::Command,
        default_value: "",
        summary: "Bind a key or mouse button to a console command.",
    },
    ConsoleCatalogEntry {
        name: "unbind",
        kind: ConsoleCatalogKind::Command,
        default_value: "",
        summary: "Remove the binding from a key or mouse button.",
    },
    ConsoleCatalogEntry {
        name: "record",
        kind: ConsoleCatalogKind::Command,
        default_value: "",
        summary: "Begin recording a gameplay demo.",
    },
    ConsoleCatalogEntry {
        name: "stop",
        kind: ConsoleCatalogKind::Command,
        default_value: "",
        summary: "Stop recording the active gameplay demo.",
    },
    ConsoleCatalogEntry {
        name: "screenshot",
        kind: ConsoleCatalogKind::Command,
        default_value: "",
        summary: "Capture a screenshot of the current frame.",
    },
];

/// Registers all `ConsoleCatalogKind::Cvar` entries from [`CONSOLE_CATALOG`]
/// into `registry` if not already present.
pub fn register_console_catalog_cvars(registry: &mut CvarRegistry) {
    for entry in CONSOLE_CATALOG {
        if entry.kind == ConsoleCatalogKind::Cvar && registry.get(entry.name).is_none() {
            let _ = registry.register(entry.name, entry.default_value, CvarFlag::Archive.as_u32());
        }
    }
}

/// Looks up an entry in [`CONSOLE_CATALOG`] by case-insensitive name.
pub fn find_console_catalog_entry(name: &str) -> Option<&'static ConsoleCatalogEntry> {
    let lower = name.to_ascii_lowercase();
    CONSOLE_CATALOG.iter().find(|entry| entry.name == lower)
}
