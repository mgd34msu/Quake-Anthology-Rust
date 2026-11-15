// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 prerelease-demo product gating.
//! Port of `src/core/q3-product-policy.ts`.

use quake_contracts::common::{CommandContext, CommandDialect};

use crate::cvars::{CvarFlag, CvarRegistry};

#[path = "q3policy_goldens.rs"]
mod q3policy_goldens;

/// Retail vs prerelease-demo product gating.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ProductPolicy {
    Retail,
    PrereleaseDemo { team_arena_ui: bool },
    PrereleaseTaDemo,
}

impl Q3ProductPolicy {
    pub fn kind(self) -> &'static str {
        match self {
            Q3ProductPolicy::Retail => "retail",
            Q3ProductPolicy::PrereleaseDemo { .. } => "prerelease-demo",
            Q3ProductPolicy::PrereleaseTaDemo => "prerelease-ta-demo",
        }
    }

    pub fn team_arena_ui(self) -> Option<&'static str> {
        match self {
            Q3ProductPolicy::PrereleaseDemo { team_arena_ui } => {
                Some(if team_arena_ui { "demo" } else { "retail" })
            }
            _ => None,
        }
    }
}

pub fn q3_product_policy(
    prerelease_demo: bool,
    prerelease_team_arena_demo: bool,
) -> Q3ProductPolicy {
    if prerelease_demo {
        Q3ProductPolicy::PrereleaseDemo {
            team_arena_ui: prerelease_team_arena_demo,
        }
    } else if prerelease_team_arena_demo {
        Q3ProductPolicy::PrereleaseTaDemo
    } else {
        Q3ProductPolicy::Retail
    }
}

/// Call after startup +set values have been applied, before mounting content.
pub fn register_q3_product_policy(cvars: &mut CvarRegistry) -> Q3ProductPolicy {
    let demo = cvars
        .register("com_prereleaseDemo", "0", CvarFlag::Init.as_u32())
        .integer_value
        != 0;
    let team_arena = cvars
        .register("com_prereleaseTeamArenaDemo", "0", CvarFlag::Init.as_u32())
        .integer_value
        != 0;
    q3_product_policy(demo, team_arena)
}

pub fn q3_prerelease_demo(policy: Q3ProductPolicy) -> bool {
    matches!(policy, Q3ProductPolicy::PrereleaseDemo { .. })
}

pub fn q3_team_arena_demo(policy: Q3ProductPolicy) -> bool {
    matches!(policy, Q3ProductPolicy::PrereleaseTaDemo)
        || matches!(
            policy,
            Q3ProductPolicy::PrereleaseDemo {
                team_arena_ui: true
            }
        )
}

pub enum Q3MountRestriction {
    None,
    Demo {
        directory: &'static str,
        pak_checksum: u32,
    },
}

pub fn q3_mount_restriction(policy: Q3ProductPolicy, fs_restrict: bool) -> Q3MountRestriction {
    if fs_restrict || q3_prerelease_demo(policy) {
        Q3MountRestriction::Demo {
            directory: "demota",
            pak_checksum: 437558517,
        }
    } else {
        Q3MountRestriction::None
    }
}

/// `scrambledProductId` in `content/q3/product-restriction.ts`.
pub const SCRAMBLED_PRODUCT_ID: &[u8] = &[
    220, 129, 255, 108, 244, 163, 171, 55, 133, 65, 199, 36, 140, 222, 53, 99, 65, 171, 175, 232, 236, 193, 210, 250,
    169, 104, 231, 231, 21, 201, 170, 208, 135, 175, 130, 136, 85, 215, 71, 23, 96, 32, 96, 83, 44, 240, 219, 138, 184,
    215, 73, 27, 196, 247, 55, 139, 148, 68, 78, 203, 213, 238, 139, 23, 45, 205, 118, 186, 236, 230, 231, 107, 212, 1,
    10, 98, 30, 20, 116, 180, 216, 248, 166, 35, 45, 22, 215, 229, 35, 116, 250, 167, 117, 3, 57, 55, 201, 229, 218, 222,
    128, 12, 141, 149, 32, 110, 168, 215, 184, 53, 31, 147, 62, 12, 138, 67, 132, 54, 125, 6, 221, 148, 140, 4, 21, 44,
    198, 3, 126, 12, 100, 236, 61, 42, 44, 251, 15, 135, 14, 134, 89, 92, 177, 246, 152, 106, 124, 78, 118, 80, 28, 42,
];

/// `resolveQ3MountRestriction` product-id check: XOR with the
/// `seed = 5000, seed = 69069 * seed + 1` (int32) stream.
pub fn verify_product_id(product_id: &[u8]) -> bool {
    let mut seed: i32 = 5000;
    for (index, scrambled) in SCRAMBLED_PRODUCT_ID.iter().enumerate() {
        if (scrambled ^ (seed & 0xff) as u8) != product_id.get(index).copied().unwrap_or(0) {
            return false;
        }
        seed = seed.wrapping_mul(69069).wrapping_add(1);
    }
    true
}

/// `resolveQ3MountRestriction` decision core (sync; the caller supplies
/// the product-id bytes). A demo restriction short-circuits; a missing id
/// falls back to demo; a present id must verify.
pub fn resolve_q3_mount_restriction(
    policy: Q3ProductPolicy,
    fs_restrict: bool,
    product_id: Option<&[u8]>,
) -> Result<Q3MountRestriction, String> {
    let forced = q3_mount_restriction(policy, fs_restrict);
    if matches!(forced, Q3MountRestriction::Demo { .. }) {
        return Ok(forced);
    }
    match product_id {
        None => Ok(q3_mount_restriction(policy, true)),
        Some(bytes) => {
            if verify_product_id(bytes) {
                Ok(forced)
            } else {
                Err("Invalid product identification".to_string())
            }
        }
    }
}

pub fn q3_product_map_commands(policy: Q3ProductPolicy) -> &'static [&'static str] {
    if q3_prerelease_demo(policy) {
        &["map"]
    } else {
        &["map", "devmap", "spmap", "spdevmap"]
    }
}

pub struct Q3TeamArenaCatalogPolicy {
    pub game_info: &'static str,
    pub team_info: &'static str,
    pub additional_teams: bool,
    pub additional_arenas: bool,
}

pub fn q3_team_arena_catalog_policy(policy: Q3ProductPolicy) -> Q3TeamArenaCatalogPolicy {
    let demo = q3_team_arena_demo(policy);
    Q3TeamArenaCatalogPolicy {
        game_info: if demo {
            "demogameinfo.txt"
        } else {
            "gameinfo.txt"
        },
        team_info: if demo {
            "demoteaminfo.txt"
        } else {
            "teaminfo.txt"
        },
        additional_teams: !demo,
        additional_arenas: !demo,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::CommandOrigin;
    use quake_contracts::identity::create_identity_owner;

    fn render(policy: Q3ProductPolicy) -> String {
        let mount = match q3_mount_restriction(policy, false) {
            Q3MountRestriction::None => "none".to_string(),
            Q3MountRestriction::Demo { .. } => "demo".to_string(),
        };
        let (mount2, directory2, checksum2) = match q3_mount_restriction(policy, true) {
            Q3MountRestriction::None => ("none".to_string(), "-".to_string(), "-".to_string()),
            Q3MountRestriction::Demo {
                directory,
                pak_checksum,
            } => (
                "demo".to_string(),
                directory.to_string(),
                pak_checksum.to_string(),
            ),
        };
        let catalog = q3_team_arena_catalog_policy(policy);
        format!(
            "kind={};ui={};mount={};mount2={}:{}:{};maps={};gameinfo={};teaminfo={};teams={};arenas={}",
            policy.kind(),
            policy.team_arena_ui().unwrap_or("-"),
            mount,
            mount2,
            directory2,
            checksum2,
            q3_product_map_commands(policy).join(","),
            catalog.game_info,
            catalog.team_info,
            catalog.additional_teams,
            catalog.additional_arenas,
        )
    }

    fn fresh_registry() -> CvarRegistry {
        let owner = create_identity_owner("q3-product-harness");
        CvarRegistry::new(
            CommandDialect::Q3,
            CommandContext {
                session: owner.session().clone(),
                origin: CommandOrigin::LocalSeat {
                    seat: owner.seat(0),
                    client: owner.client(0, 0),
                },
                producer: None,
            },
        )
    }

    fn run_case(case: &q3policy_goldens::Q3PolicyCase) -> Vec<(String, String)> {
        let policy = match case.name {
            "policy-00" => q3_product_policy(false, false),
            "policy-01" => q3_product_policy(false, true),
            "policy-10" => q3_product_policy(true, false),
            "policy-11" => q3_product_policy(true, true),
            "register-ta" => {
                let mut registry = fresh_registry();
                registry.register("com_prereleaseTeamArenaDemo", "1", CvarFlag::Init.as_u32());
                register_q3_product_policy(&mut registry)
            }
            "register-both" => {
                let mut registry = fresh_registry();
                registry.register("com_prereleaseDemo", "1", CvarFlag::Init.as_u32());
                registry.register("com_prereleaseTeamArenaDemo", "1", CvarFlag::Init.as_u32());
                register_q3_product_policy(&mut registry)
            }
            "register-zero" => {
                let mut registry = fresh_registry();
                registry.register("com_prereleaseDemo", "0", CvarFlag::Init.as_u32());
                register_q3_product_policy(&mut registry)
            }
            "register-default" => {
                let mut registry = fresh_registry();
                register_q3_product_policy(&mut registry)
            }
            _ => return Vec::new(),
        };
        vec![("render".to_string(), render(policy))]
    }

    #[test]
    fn product_id_check() {
        assert_eq!(SCRAMBLED_PRODUCT_ID.len(), 152);
        let mut product_id = Vec::new();
        let mut seed: i32 = 5000;
        for scrambled in SCRAMBLED_PRODUCT_ID {
            product_id.push(scrambled ^ (seed & 0xff) as u8);
            seed = seed.wrapping_mul(69069).wrapping_add(1);
        }
        assert!(verify_product_id(&product_id));
        let mut bad = product_id;
        bad[0] ^= 1;
        assert!(!verify_product_id(&bad));
    }

    #[test]
    fn mount_restriction_resolve() {
        let retail = q3_product_policy(false, false);
        let demo = q3_product_policy(true, false);
        assert!(matches!(
            resolve_q3_mount_restriction(demo, false, None).unwrap(),
            Q3MountRestriction::Demo { .. }
        ));
        assert!(matches!(
            resolve_q3_mount_restriction(retail, false, None).unwrap(),
            Q3MountRestriction::Demo { .. }
        ));
        let mut valid = Vec::new();
        let mut seed: i32 = 5000;
        for scrambled in SCRAMBLED_PRODUCT_ID {
            valid.push(scrambled ^ (seed & 0xff) as u8);
            seed = seed.wrapping_mul(69069).wrapping_add(1);
        }
        assert!(matches!(
            resolve_q3_mount_restriction(retail, false, Some(&valid)).unwrap(),
            Q3MountRestriction::None
        ));
        assert!(matches!(
            resolve_q3_mount_restriction(retail, false, Some(&[0u8; 152])),
            Err(ref message) if message == "Invalid product identification"
        ));
    }

    #[test]
    fn q3policy_goldens() {
        for &case in q3policy_goldens::Q3POLICY_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "q3policy case {}", case.name);
        }
    }
}
