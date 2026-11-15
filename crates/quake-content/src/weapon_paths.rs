
// ---------------------------------------------------------------------------
// Weapon precache path tables
// ---------------------------------------------------------------------------
//
// Port of the static path tables in `content/catalog/weapons.ts`:
// `q1HipnoticWeaponPaths`, `q1RogueWeaponPaths`, `q1Mg3WeaponPaths`, and
// `q2ExpansionWeaponPaths`, plus the `q2BaseWeaponPaths` builder.

use crate::q1_mission_weapons::MISSION_WEAPONS;
use crate::q2_weapon_definitions::Q2_BASE_WEAPONS;

/// Hipnotic mission weapon paths (models + world models + hardcoded effects).
pub fn q1_hipnotic_weapon_paths() -> Vec<String> {
    let mut paths: Vec<String> = MISSION_WEAPONS
        .iter()
        .filter(|weapon| weapon.id.starts_with("hipnotic:"))
        .flat_map(|weapon| [weapon.model.to_string(), weapon.world_model.to_string()])
        .collect();
    paths.extend([
        "progs/lasrspik.mdl".to_string(),
        "progs/proxbomb.mdl".to_string(),
        "sound/hipweap/laserg.wav".to_string(),
        "sound/hipweap/laserric.wav".to_string(),
        "sound/enforcer/enfstop.wav".to_string(),
        "sound/hipweap/proxbomb.wav".to_string(),
        "sound/hipweap/proxwarn.wav".to_string(),
        "sound/hipweap/mjoltink.wav".to_string(),
        "sound/knight/sword1.wav".to_string(),
        "sound/hipweap/mjolslap.wav".to_string(),
        "sound/hipweap/mjolhit.wav".to_string(),
    ]);
    paths
}

/// Rogue mission weapon paths (models + world models + hardcoded effects).
pub fn q1_rogue_weapon_paths() -> Vec<String> {
    let mut paths: Vec<String> = MISSION_WEAPONS
        .iter()
        .filter(|weapon| weapon.id.starts_with("rogue:"))
        .flat_map(|weapon| [weapon.model.to_string(), weapon.world_model.to_string()])
        .collect();
    paths.extend([
        "progs/hook.mdl".to_string(),
        "progs/v_grpple.mdl".to_string(),
        "sound/weapons/chain1.wav".to_string(),
        "sound/pendulum/hit.wav".to_string(),
        "progs/lspike.mdl".to_string(),
        "progs/mervup.mdl".to_string(),
        "progs/rockup.mdl".to_string(),
        "progs/rockup_d.mdl".to_string(),
        "progs/plasma.mdl".to_string(),
        "sound/plasma/flight.wav".to_string(),
        "sound/plasma/fire.wav".to_string(),
        "sound/plasma/explode.wav".to_string(),
        "sound/weapons/spike2.wav".to_string(),
        "sound/weapons/lhit.wav".to_string(),
    ]);
    paths
}

/// Mg3 weapon paths (models at the head; filtered hipnotic sounds after).
pub fn q1_mg3_weapon_paths() -> Vec<String> {
    let mut paths = vec![
        "progs/lasrspik.mdl".to_string(),
        "progs/v_laserg.mdl".to_string(),
        "progs/v_hammer.mdl".to_string(),
        "progs/v_hammer_glow.mdl".to_string(),
        "progs/v_bloodshot.mdl".to_string(),
        "progs/v_bloodshot2.mdl".to_string(),
    ];
    paths.extend(
        q1_hipnotic_weapon_paths()
            .into_iter()
            .filter(|path| path.starts_with("sound/") && !path.contains("prox")),
    );
    paths
}

/// `q2BaseWeaponPaths(rerelease)`.
pub fn q2_base_weapon_paths(rerelease: bool) -> Vec<String> {
    let mut models: Vec<String> = Q2_BASE_WEAPONS
        .iter()
        .flat_map(|weapon| [weapon.view_model, weapon.world_model])
        .filter(|path| !path.is_empty())
        .map(|path| path.to_string())
        .collect();
    for name in ["laser", "rocket", "debris2", "smoke", "explode", "r_explode"] {
        models.push(format!("models/objects/{name}/tris.md2"));
    }
    models.push(if rerelease {
        "models/objects/grenade4/tris.md2".to_string()
    } else {
        "models/objects/grenade/tris.md2".to_string()
    });
    models.push(if rerelease {
        "models/objects/grenade3/tris.md2".to_string()
    } else {
        "models/objects/grenade2/tris.md2".to_string()
    });
    let mut paths: Vec<String> = Vec::new();
    for path in &models {
        paths.push(path.clone());
        if path == "models/objects/r_explode/tris.md2" {
            for index in 0..7 {
                paths.push(format!("models/objects/r_explode/skin{}.pcx", index + 1));
            }
        } else {
            paths.push(path.replace("tris.md2", "skin.pcx"));
        }
    }
    if rerelease {
        paths.extend([
            "models/objects/explode/rskin.pcx".to_string(),
            "models/objects/explode/skin2.pcx".to_string(),
            "models/objects/laser/skinb.pcx".to_string(),
            "models/objects/laser/sking.pcx".to_string(),
        ]);
    }
    paths.push("pics/colormap.pcx".to_string());
    paths.push("sound/misc/lasfly.wav".to_string());
    for name in [
        "blastf1a", "shotgf1b", "shotgr1b", "sshotf1b", "machgf1b", "machgf2b", "machgf3b", "machgf4b",
        "machgf5b", "chngnu1a", "chngnl1a", "chngnd1a", "hgrent1a", "hgrena1b", "hgrenc1b", "hgrenb1a",
        "hgrenb2a", "grenlf1a", "grenlr1b", "grenlb1b", "rockfly", "rocklf1a", "rocklr1b", "hyprbu1a",
        "hyprbl1a", "hyprbf1a", "hyprbd1a", "rg_hum", "railgf1a", "bfg__f1y", "bfg__l1a", "bfg__x1b",
        "bfg_hum", "noammo",
    ] {
        paths.push(format!("sound/weapons/{name}.wav"));
    }
    for (index, count) in [2, 4, 6].iter().enumerate() {
        paths.push(format!("sprites/s_bfg{}.sp2", index + 1));
        for frame in 0..*count {
            paths.push(format!("sprites/s_bfg{}_{frame}.pcx", index + 1));
        }
    }
    if rerelease {
        paths.push("sound/weapons/change.wav".to_string());
        paths.push("sound/weapons/lowammo.wav".to_string());
    }
    paths
}

/// Q2 expansion weapon precaches by weapon name.
pub fn q2_expansion_weapon_paths(name: &str) -> Option<Vec<String>> {
    let paths: Vec<&str> = match name {
        "trap" => vec![
            "models/weapons/z_trap/tris.md2",
            "models/objects/trapfx/tris.md2",
            "models/objects/gibs/chest/tris.md2",
            "models/objects/gibs/sm_meat/tris.md2",
            "sound/misc/fhit3.wav",
            "sound/weapons/trapcock.wav",
            "sound/weapons/traploop.wav",
            "sound/weapons/trapsuck.wav",
            "sound/weapons/trapdown.wav",
            "sound/items/s_health.wav",
        ],
        "ionripper" => vec![
            "models/objects/boomrang/tris.md2",
            "sound/weapons/rg_hum.wav",
            "sound/weapons/rippfire.wav",
            "sound/misc/lasfly.wav",
        ],
        "phalanx" => vec![
            "sprites/s_photon.sp2",
            "sound/weapons/plasshot.wav",
            "sound/weapons/rockfly.wav",
        ],
        "tesla" => vec![
            "models/weapons/g_tesla/tris.md2",
            "sound/weapons/teslaopen.wav",
            "sound/weapons/hgrenb1a.wav",
            "sound/weapons/hgrenb2a.wav",
        ],
        "proxlauncher" => vec![
            "models/weapons/g_prox/tris.md2",
            "sound/weapons/grenlf1a.wav",
            "sound/weapons/grenlr1b.wav",
            "sound/weapons/grenlb1b.wav",
            "sound/weapons/proxwarn.wav",
            "sound/weapons/proxopen.wav",
        ],
        "chainfist" => vec![
            "sound/weapons/sawidle.wav",
            "sound/weapons/sawhit.wav",
            "sound/weapons/sawslice.wav",
        ],
        "disintegrator" => vec![
            "models/proj/disintegrator/tris.md2",
            "sound/weapons/disrupt.wav",
            "sound/weapons/disint2.wav",
            "sound/weapons/disrupthit.wav",
        ],
        "etf_rifle" => vec!["models/proj/flechette/tris.md2", "sound/weapons/nail1.wav"],
        "heatbeam" => vec!["sound/weapons/bfg__l1a.wav"],
        _ => return None,
    };
    Some(paths.into_iter().map(|path| path.to_string()).collect())
}

/// Registered Q2 weapon shape `q2RegisteredWeaponResources` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2RegisteredWeapon {
    pub name: &'static str,
    pub view_model: &'static str,
    pub world_model: &'static str,
}

impl From<&crate::q2_weapon_definitions::Q2WeaponDefinition> for Q2RegisteredWeapon {
    fn from(definition: &crate::q2_weapon_definitions::Q2WeaponDefinition) -> Self {
        Self { name: definition.name, view_model: definition.view_model, world_model: definition.world_model }
    }
}

impl From<&crate::q2_missionpack_weapons::WeaponFrames> for Q2RegisteredWeapon {
    fn from(definition: &crate::q2_missionpack_weapons::WeaponFrames) -> Self {
        Self { name: definition.name, view_model: definition.view_model, world_model: definition.world_model }
    }
}

/// `q2RegisteredWeaponResources` in `content/catalog/weapons.ts`.
pub fn q2_registered_weapon_resources(definitions: &[Q2RegisteredWeapon], rerelease: bool) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    let mut push = |paths: &mut Vec<String>, path: &str| {
        if path.is_empty() || paths.iter().any(|existing| existing == path) {
            return;
        }
        paths.push(path.to_string());
    };
    for path in q2_base_weapon_paths(rerelease) {
        push(&mut paths, &path);
    }
    if !rerelease && definitions.iter().any(|definition| definition.name == "proxlauncher") {
        push(&mut paths, "models/weapons/v_plaunch/proxskin.pcx");
    }
    for definition in definitions {
        push(&mut paths, definition.view_model);
        push(&mut paths, definition.world_model);
        for path in q2_expansion_weapon_paths(definition.name).unwrap_or_default() {
            if rerelease || path != "sound/weapons/sawslice.wav" {
                push(&mut paths, &path);
            }
        }
        if definition.name == "tesla" && !rerelease {
            push(&mut paths, "models/weapons/v_tesla2/tris.md2");
        }
        if definition.name == "heatbeam" && !rerelease {
            push(&mut paths, "models/weapons/v_beamer2/tris.md2");
        }
    }
    if rerelease {
        push(&mut paths, "sound/weapons/railgr1b.wav");
    }
    paths
}

#[cfg(test)]
mod tests_wp {
    use super::*;

    #[test]
    fn hipnotic_and_rogue() {
        let hip = q1_hipnotic_weapon_paths();
        assert!(hip.iter().any(|path| path == "progs/lasrspik.mdl"));
        assert!(hip.iter().any(|path| path == "progs/v_laserg.mdl"));
        assert!(hip.iter().any(|path| path == "sound/hipweap/laserg.wav"));
        let rogue = q1_rogue_weapon_paths();
        assert!(rogue.iter().any(|path| path == "progs/hook.mdl"));
        assert!(rogue.iter().any(|path| path == "sound/plasma/flight.wav"));
        assert!(!hip.contains(&"progs/hook.mdl".to_string()));
    }

    #[test]
    fn mg3_filters_prox_sounds() {
        let mg3 = q1_mg3_weapon_paths();
        assert!(mg3.iter().any(|path| path == "progs/v_hammer.mdl"));
        assert!(!mg3.iter().any(|path| path.contains("prox")));
    }

    #[test]
    fn q2_base() {
        let classic = q2_base_weapon_paths(false);
        assert!(classic.iter().any(|path| path == "sound/weapons/noammo.wav"));
        assert!(classic.iter().any(|path| path == "pics/colormap.pcx"));
        assert!(classic.iter().any(|path| path == "sprites/s_bfg2.sp2"));
        assert!(classic.iter().any(|path| path == "models/objects/r_explode/skin7.pcx"));
        assert!(!classic.contains(&"sound/weapons/change.wav".to_string()));
        let rerelease = q2_base_weapon_paths(true);
        assert!(rerelease.contains(&"sound/weapons/change.wav".to_string()));
        assert!(rerelease.iter().any(|path| path == "models/objects/grenade4/tris.md2"));
    }

    #[test]
    fn expansion() {
        assert!(q2_expansion_weapon_paths("trap").is_some_and(|paths| paths.len() == 10));
        assert!(q2_expansion_weapon_paths("etf_rifle").is_some_and(|paths| paths.len() == 2));
        assert_eq!(q2_expansion_weapon_paths("blaster"), None);
    }

    #[test]
    fn registered_resources() {
        use crate::q2_weapon_definitions::Q2_BASE_WEAPONS;
        use crate::q2_missionpack_weapons::{XATRIX_WEAPONS, ROGUE_WEAPONS};
        let definitions: Vec<Q2RegisteredWeapon> = Q2_BASE_WEAPONS
            .iter()
            .map(Q2RegisteredWeapon::from)
            .chain(XATRIX_WEAPONS.iter().map(Q2RegisteredWeapon::from))
            .chain(ROGUE_WEAPONS.iter().map(Q2RegisteredWeapon::from))
            .collect();
        let classic = q2_registered_weapon_resources(&definitions, false);
        // Base paths are always included.
        assert!(classic.contains(&"sound/weapons/noammo.wav".to_string()));
        // The classic proxlauncher skin appears (a rogue definition name matches).
        assert!(classic.contains(&"models/weapons/v_plaunch/proxskin.pcx".to_string()));
        // Classic-only tesla/heatbeam view models appear.
        assert!(classic.contains(&"models/weapons/v_tesla2/tris.md2".to_string()));
        assert!(classic.contains(&"models/weapons/v_beamer2/tris.md2".to_string()));
        // The classic build drops the saw slice sound.
        assert!(!classic.contains(&"sound/weapons/sawslice.wav".to_string()));
        // No duplicates and no empty paths.
        let mut unique = classic.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), classic.len());
        assert!(!classic.iter().any(|path| path.is_empty()));
        let rerelease = q2_registered_weapon_resources(&definitions, true);
        assert!(rerelease.contains(&"sound/weapons/railgr1b.wav".to_string()));
        assert!(!rerelease.contains(&"models/weapons/v_plaunch/proxskin.pcx".to_string()));
        assert!(!rerelease.contains(&"models/weapons/v_tesla2/tris.md2".to_string()));
        assert!(rerelease.contains(&"sound/weapons/sawslice.wav".to_string()));
    }
}
