// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon HUD icon selection.
//! Port of `weaponHudIcons` / `weaponHudResources` in
//! `content/catalog/weapon-hud.ts`. Q2/Q3 definition tables stay
//! caller-supplied; the Q1 picture table is built in.

/// One HUD icon (`WeaponHudIcon` in `contracts/ui.ts`, staged).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponHudIcon {
    pub kind: String,
    pub path: String,
    pub lump: Option<String>,
    pub name: Option<String>,
}

/// The three icon slots (`WeaponHudIcons` in
/// `content/catalog/weapon-hud.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponHudIcons {
    pub weapon: Option<WeaponHudIcon>,
    pub selected_weapon: Option<WeaponHudIcon>,
    pub ammo: Option<WeaponHudIcon>,
}

/// `ProductExpectation` (staged fields).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductExpectation {
    pub family: String,
    pub campaign: String,
    pub edition: String,
}

/// One Q1 picture row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q1Picture {
    pub item: String,
    pub classic: Option<String>,
    pub wheel: String,
    pub ammo: Option<String>,
}

/// `q1Pictures` in `content/catalog/weapon-hud.ts`.
pub fn q1_weapon_pictures(campaign: &str) -> Vec<Q1Picture> {
    let mut pictures: Vec<Q1Picture> = vec![]
    .into_iter()
    .chain(vec![
        ("q1:weapon/axe", None, "axe", None),
        ("q1:weapon/shotgun", Some("shotgun"), "shotgun1", Some("sb_shells")),
        ("q1:weapon/supershotgun", Some("sshotgun"), "shotgun2", Some("sb_shells")),
        ("q1:weapon/nailgun", Some("nailgun"), "nail1", Some("sb_nails")),
        ("q1:weapon/supernailgun", Some("snailgun"), "nail2", Some("sb_nails")),
        ("q1:weapon/grenadelauncher", Some("rlaunch"), "rocket1", Some("sb_rocket")),
        ("q1:weapon/rocketlauncher", Some("srlaunch"), "rocket2", Some("sb_rocket")),
        ("q1:weapon/lightning", Some("lightng"), "light", Some("sb_cells")),
    ].into_iter())
    .map(|(item, classic, wheel, ammo): (&str, Option<&str>, &str, Option<&str>)| Q1Picture {
        item: item.to_owned(),
        classic: classic.map(|s| s.to_owned()),
        wheel: wheel.to_owned(),
        ammo: ammo.map(|s| s.to_owned()),
    })
    .collect();
    match campaign {
        "hipnotic" => pictures.extend([
            Q1Picture {
                item: "q1:weapon/hipnotic:laser".to_owned(),
                classic: Some("laser".to_owned()),
                wheel: "ui_h_weapon_laser".to_owned(),
                ammo: Some("sb_cells".to_owned()),
            },
            Q1Picture {
                item: "q1:weapon/hipnotic:mjolnir".to_owned(),
                classic: Some("mjolnir".to_owned()),
                wheel: "ui_h_weapon_mjolnir".to_owned(),
                ammo: Some("sb_cells".to_owned()),
            },
            Q1Picture {
                item: "q1:weapon/hipnotic:proximity".to_owned(),
                classic: Some("prox".to_owned()),
                wheel: "ui_h_weapon_gren".to_owned(),
                ammo: Some("sb_rocket".to_owned()),
            },
        ]),
        "rogue" => pictures.extend([
            Q1Picture {
                item: "q1:weapon/rogue:lava-nailgun".to_owned(),
                classic: Some("r_lava".to_owned()),
                wheel: "ui_r_weapon_lava".to_owned(),
                ammo: Some("r_ammolava".to_owned()),
            },
            Q1Picture {
                item: "q1:weapon/rogue:lava-supernailgun".to_owned(),
                classic: Some("r_superlava".to_owned()),
                wheel: "ui_r_weapon_superlava".to_owned(),
                ammo: Some("r_ammolava".to_owned()),
            },
            Q1Picture {
                item: "q1:weapon/rogue:multi-grenade".to_owned(),
                classic: Some("r_gren".to_owned()),
                wheel: "ui_r_weapon_gren".to_owned(),
                ammo: Some("r_ammoplasma".to_owned()),
            },
            Q1Picture {
                item: "q1:weapon/rogue:multi-rocket".to_owned(),
                classic: Some("r_multirock".to_owned()),
                wheel: "ui_r_weapon_multirock".to_owned(),
                ammo: Some("r_ammoplasma".to_owned()),
            },
            Q1Picture {
                item: "q1:weapon/rogue:plasma".to_owned(),
                classic: Some("r_plasma".to_owned()),
                wheel: "ui_r_weapon_plasma".to_owned(),
                ammo: Some("r_ammomulti".to_owned()),
            },
        ]),
        "mg3" => pictures.extend([
            Q1Picture {
                item: "q1:weapon/mg3:laser".to_owned(),
                classic: Some("laser".to_owned()),
                wheel: "ui_h_weapon_laser".to_owned(),
                ammo: Some("sb_cells".to_owned()),
            },
            Q1Picture {
                item: "q1:weapon/mg3:mjolnir".to_owned(),
                classic: None,
                wheel: "ui_h_weapon_mjolnir".to_owned(),
                ammo: Some("sb_cells".to_owned()),
            },
        ]),
        _ => {}
    }
    pictures
}

fn image(path: String) -> WeaponHudIcon {
    WeaponHudIcon {
        kind: "image".to_owned(),
        path,
        lump: None,
        name: None,
    }
}

fn wad(lump: String) -> WeaponHudIcon {
    WeaponHudIcon {
        kind: "wad-picture".to_owned(),
        path: "gfx.wad".to_owned(),
        lump: Some(lump),
        name: None,
    }
}

/// `shader` icon (`teamArenaImages` input path).
fn shader(name: &str) -> WeaponHudIcon {
    WeaponHudIcon {
        kind: "shader".to_owned(),
        path: String::new(),
        lump: None,
        name: Some(name.to_owned()),
    }
}

/// `teamArenaImages` in `content/catalog/weapon-hud.ts`.
pub fn team_arena_image(name: &str) -> Option<&'static str> {
    match name {
        "icons/iconw_nailgun" => Some("icons/nailgun128.tga"),
        "icons/iconw_chaingun" => Some("icons/chaingun128.tga"),
        "icons/iconw_proxlauncher" => Some("icons/proxmine.tga"),
        "icons/icona_nailgun" => Some("icons/ammo_nailgun.tga"),
        "icons/icona_chaingun" => Some("icons/ammo_chaingun.tga"),
        "icons/icona_proxlauncher" => Some("icons/ammo_proxmine.tga"),
        _ => None,
    }
}

/// `weaponHudIcons` in `content/catalog/weapon-hud.ts` (Q1 arm;
/// Q2/Q3 arms need caller catalog tables and are out of scope).
pub fn weapon_hud_icons(
    product: &ProductExpectation,
    item: &str,
) -> Option<WeaponHudIcons> {
    if product.family == "q1"
        && ["id1", "hipnotic", "rogue", "dopa", "mg1", "mg3"].contains(&product.campaign.as_str())
        && (product.edition == "classic" || product.edition == "rerelease")
    {
        let pictures = q1_weapon_pictures(&product.campaign);
        let pictures = pictures.iter().find(|entry| entry.item == item)?;
        let image_icons = product.edition == "rerelease" || item.starts_with("q1:weapon/mg3:");
        let wheel = |suffix: &str| -> String {
            let wheel = &pictures.wheel;
            let name = if wheel.starts_with("ui_") {
                wheel.clone()
            } else {
                format!("ww_{wheel}")
            };
            format!("gfx/weapons/{name}_{suffix}.lmp")
        };
        let classic = |prefix: &str| -> Option<WeaponHudIcon> {
            pictures.classic.as_ref().map(|classic| {
                let lump = if classic.starts_with("r_") {
                    classic.clone()
                } else {
                    format!("{prefix}{classic}")
                };
                wad(lump)
            })
        };
        return Some(WeaponHudIcons {
            weapon: if image_icons { Some(image(wheel("1"))) } else { classic("inv_") },
            selected_weapon: if image_icons { Some(image(wheel("2"))) } else { classic("inv2_") },
            ammo: pictures.ammo.as_ref().map(|lump| wad(lump.clone())),
        });
    }
    None
}

/// `weaponHudResources` in `content/catalog/weapon-hud.ts` (Q1 arm
/// plus the family tails for the Q2/Q3 icon kinds).
pub fn weapon_hud_resources(
    product: &ProductExpectation,
    icons: &[WeaponHudIcons],
) -> Vec<String> {
    let mut paths = std::collections::HashSet::new();
    for icon in icons {
        for slot in [&icon.weapon, &icon.selected_weapon, &icon.ammo] {
            if let Some(icon) = slot {
                match icon.kind.as_str() {
                    "shader" => {
                        let name = icon.name.as_deref().unwrap_or("");
                        paths.insert(team_arena_image(name).unwrap_or(name).to_owned());
                    }
                    _ => {
                        paths.insert(icon.path.clone());
                    }
                }
            }
        }
    }
    let mut out: Vec<String> = paths.into_iter().collect();
    out.sort();
    if !out.is_empty() {
        match product.family.as_str() {
            "q1" => {
                out.push("gfx/palette.lmp".to_owned());
                if product.edition == "rerelease" {
                    out.push("wwheel.txt".to_owned());
                }
            }
            "q2" => out.push("pics/colormap.pcx".to_owned()),
            "q3" if product.campaign == "missionpack" => out.push("scripts/gfx.shader".to_owned()),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q1_icons() {
        let product = ProductExpectation {
            family: "q1".to_owned(),
            campaign: "id1".to_owned(),
            edition: "classic".to_owned(),
        };
        let icons = weapon_hud_icons(&product, "q1:weapon/shotgun").unwrap();
        assert_eq!(icons.weapon.unwrap().lump.unwrap(), "inv_shotgun");
        assert_eq!(icons.ammo.unwrap().lump.unwrap(), "sb_shells");
        assert!(weapon_hud_icons(&product, "q1:weapon/axe").unwrap().weapon.is_none());
    }

    #[test]
    fn mg3_rerelease_images() {
        let product = ProductExpectation {
            family: "q1".to_owned(),
            campaign: "mg3".to_owned(),
            edition: "classic".to_owned(),
        };
        let icons = weapon_hud_icons(&product, "q1:weapon/mg3:laser").unwrap();
        assert_eq!(icons.weapon.unwrap().path, "gfx/weapons/ui_h_weapon_laser_1.lmp");
    }

    #[test]
    fn resources_tails() {
        let product = ProductExpectation {
            family: "q1".to_owned(),
            campaign: "id1".to_owned(),
            edition: "rerelease".to_owned(),
        };
        let icons = weapon_hud_icons(&product, "q1:weapon/shotgun").unwrap();
        let resources = weapon_hud_resources(&product, &[icons]);
        assert!(resources.contains(&"gfx/palette.lmp".to_owned()));
        assert!(resources.contains(&"wwheel.txt".to_owned()));
    }
}
