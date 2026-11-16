// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod expansion_arsenals;` to lib.rs (orchestrator step).
//! Expansion arsenal selection.
//! Port of `src/content/composition/q1-expansion-arsenal.ts`
//! (`registerSelectedQ1MissionWeapons`) and
//! `src/content/composition/q2-expansion-arsenal.ts`
//! (`registerSelectedQ2MissionWeapons`): which mission weapons the
//! selected program registers, the Q2 shared pickup order, and the
//! rerelease fallback order. Registration itself (the `Q1EntityServices`
//! / `Q2GameServices` wiring) is host-shaped and stays with the
//! composition owner; this module is the pure selection table.

/// Q1 program (`SelectedQ1Program`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectedQ1Program {
    Id1,
    Hipnotic,
    Rogue,
    Dopa,
    Mg1,
    Mg3,
}

impl SelectedQ1Program {
    pub fn as_str(self) -> &'static str {
        match self {
            SelectedQ1Program::Id1 => "id1",
            SelectedQ1Program::Hipnotic => "hipnotic",
            SelectedQ1Program::Rogue => "rogue",
            SelectedQ1Program::Dopa => "dopa",
            SelectedQ1Program::Mg1 => "mg1",
            SelectedQ1Program::Mg3 => "mg3",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "id1" => Some(SelectedQ1Program::Id1),
            "hipnotic" => Some(SelectedQ1Program::Hipnotic),
            "rogue" => Some(SelectedQ1Program::Rogue),
            "dopa" => Some(SelectedQ1Program::Dopa),
            "mg1" => Some(SelectedQ1Program::Mg1),
            "mg3" => Some(SelectedQ1Program::Mg3),
            _ => None,
        }
    }
}

/// Q1 arsenal route (`registerSelectedQ1MissionWeapons` branches).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1ArsenalRoute {
    /// Hippnotic weapons + mission impulse.
    Hipnotic,
    /// Rogue mission-pack arsenal.
    Rogue,
    /// MG3 items with a base-weapon impulse fallback.
    Mg3,
    /// Base Q1 weapon impulse only.
    Default,
}

/// Which Q1 arsenal a program registers.
pub fn q1_arsenal_route(program: SelectedQ1Program) -> Q1ArsenalRoute {
    match program {
        SelectedQ1Program::Hipnotic => Q1ArsenalRoute::Hipnotic,
        SelectedQ1Program::Rogue => Q1ArsenalRoute::Rogue,
        SelectedQ1Program::Mg3 => Q1ArsenalRoute::Mg3,
        _ => Q1ArsenalRoute::Default,
    }
}

/// Whether the program needs per-frame ticking (`frame` is only
/// non-trivial for MG3, which runs the addon context frame).
pub fn q1_arsenal_frames(program: SelectedQ1Program) -> bool {
    q1_arsenal_route(program) == Q1ArsenalRoute::Mg3
}

/// Whether the program enables pickup combos (`preparePickup` is
/// only wired for Rogue).
pub fn q1_arsenal_prepares_pickup(program: SelectedQ1Program) -> bool {
    q1_arsenal_route(program) == Q1ArsenalRoute::Rogue
}

/// Q2 program (`SelectedQ2Program`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectedQ2Program {
    Baseq2,
    Xatrix,
    Rogue,
    Mg2,
}

impl SelectedQ2Program {
    pub fn as_str(self) -> &'static str {
        match self {
            SelectedQ2Program::Baseq2 => "baseq2",
            SelectedQ2Program::Xatrix => "xatrix",
            SelectedQ2Program::Rogue => "rogue",
            SelectedQ2Program::Mg2 => "mg2",
        }
    }

    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "baseq2" => Some(SelectedQ2Program::Baseq2),
            "xatrix" => Some(SelectedQ2Program::Xatrix),
            "rogue" => Some(SelectedQ2Program::Rogue),
            "mg2" => Some(SelectedQ2Program::Mg2),
            _ => None,
        }
    }
}

/// Shared pickup preference, weakest first (`pickupOrder`). A
/// composition policy, not native Q2 autoswitch.
pub const Q2_PICKUP_ORDER: &[&str] = &[
    "q2:weapon_blaster",
    "q2:weapon_chainfist",
    "q2:weapon_shotgun",
    "q2:weapon_supershotgun",
    "q2:weapon_machinegun",
    "q2:weapon_etf_rifle",
    "q2:weapon_chaingun",
    "q2:ammo_grenades",
    "q2:ammo_trap",
    "q2:ammo_tesla",
    "q2:weapon_grenadelauncher",
    "q2:weapon_proxlauncher",
    "q2:weapon_rocketlauncher",
    "q2:weapon_hyperblaster",
    "q2:weapon_boomer",
    "q2:weapon_plasmabeam",
    "q2:weapon_railgun",
    "q2:weapon_phalanx",
    "q2:weapon_disintegrator",
    "q2:weapon_bfg",
];

/// Rerelease fallback order (`weapons.setFallbackOrder`).
pub const Q2_FALLBACK_ORDER: &[&str] = &[
    "disintegrator",
    "railgun",
    "heatbeam",
    "ionripper",
    "hyperblaster",
    "etf_rifle",
    "chaingun",
    "machinegun",
    "supershotgun",
    "shotgun",
    "phalanx",
    "rocketlauncher",
    "grenadelauncher",
    "proxlauncher",
    "chainfist",
    "blaster",
];

/// Mission packs to register (`packs` in
/// `registerSelectedQ2MissionWeapons`): the rerelease edition always
/// registers both xatrix and rogue; otherwise only the selected
/// missionpack program contributes.
pub fn q2_mission_packs(edition: &str, program: SelectedQ2Program) -> Vec<&'static str> {
    if edition == "rerelease" {
        return vec!["xatrix", "rogue"];
    }
    match program {
        SelectedQ2Program::Xatrix => vec!["xatrix"],
        SelectedQ2Program::Rogue => vec!["rogue"],
        _ => vec![],
    }
}

/// Whether the rerelease fallback order is installed.
pub fn q2_installs_fallback_order(edition: &str) -> bool {
    edition == "rerelease"
}

/// Pickup order filtered to registered inventory definitions
/// (`pickupOrder.filter(...)`): preference order entries whose item
/// the weapon set actually defines.
pub fn q2_pickup_order_filtered(active: &[&str]) -> Vec<&'static str> {
    Q2_PICKUP_ORDER.iter().copied().filter(|item| active.contains(item)).collect()
}

// ---------------------------------------------------------------------------
// Live registration legs (`registerSelectedQ1MissionWeapons` /
// `registerSelectedQ2MissionWeapons` in TS, live wiring)
// ---------------------------------------------------------------------------
//
// The pure tables above decide *which* arsenal a program registers;
// the live legs below carry the *wiring* against host-shaped services.
// Host traits abstract the Q1/Q2 entity services without importing the
// foundation hosts, so composition can dispatch impulses and frames.

/// Q1 arsenal host seam (`Q1EntityServices` + `Q1AddonServices` in TS).
/// Each method maps to one registration or dispatch the TS performs.
pub trait Q1ArsenalHost {
    fn register_hipnotic(&mut self);
    fn hipnotic_impulse(&mut self, impulse: i32) -> bool;
    fn register_rogue(&mut self);
    fn rogue_impulse(&mut self, impulse: i32) -> bool;
    fn rogue_enable_combos(&mut self);
    fn register_mg3(&mut self);
    fn mg3_impulse(&mut self, impulse: i32) -> bool;
    fn base_impulse(&mut self, impulse: i32) -> bool;
    fn frame(&mut self, elapsed: f64);
}

/// Handle returned by `register_q1_arsenal` (the `{ impulse, frame,
/// preparePickup }` object in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q1RegisteredArsenal {
    pub program: SelectedQ1Program,
    pub route: Q1ArsenalRoute,
}

/// The live leg of `registerSelectedQ1MissionWeapons`: perform the
/// program's registration on the host and return the controller.
pub fn register_q1_arsenal<H: Q1ArsenalHost>(host: &mut H, program: SelectedQ1Program) -> Q1RegisteredArsenal {
    let route = q1_arsenal_route(program);
    match route {
        Q1ArsenalRoute::Hipnotic => host.register_hipnotic(),
        Q1ArsenalRoute::Rogue => host.register_rogue(),
        Q1ArsenalRoute::Mg3 => host.register_mg3(),
        Q1ArsenalRoute::Default => {}
    }
    Q1RegisteredArsenal { program, route }
}

impl Q1RegisteredArsenal {
    /// Impulse dispatch: `missionWeaponImpulse` / `arsenal.impulse` /
    /// `handleMg3ItemImpulse || q1WeaponImpulse` / `q1WeaponImpulse`.
    pub fn impulse<H: Q1ArsenalHost>(&self, host: &mut H, impulse: i32) -> bool {
        match self.route {
            Q1ArsenalRoute::Hipnotic => host.hipnotic_impulse(impulse),
            Q1ArsenalRoute::Rogue => host.rogue_impulse(impulse),
            Q1ArsenalRoute::Mg3 => host.mg3_impulse(impulse) || host.base_impulse(impulse),
            Q1ArsenalRoute::Default => host.base_impulse(impulse),
        }
    }

    /// Per-frame tick: non-trivial only for MG3 (`context.frame`).
    pub fn frame<H: Q1ArsenalHost>(&self, host: &mut H, elapsed: f64) {
        if q1_arsenal_frames(self.program) {
            host.frame(elapsed);
        }
    }

    /// Pickup preparation: `arsenal.players.enableCombos` only for Rogue.
    pub fn prepare_pickup<H: Q1ArsenalHost>(&self, host: &mut H) {
        if q1_arsenal_prepares_pickup(self.program) {
            host.rogue_enable_combos();
        }
    }
}

/// Q2 weapon-set seam (`Q2Weapons` in TS).
pub trait Q2WeaponSet {
    fn register_mission(&mut self, pack: &str, edition: &str);
    fn set_fallback_order(&mut self, order: &[&str]);
    fn registered_definitions(&self) -> Vec<String>;
}

/// Q2 mission host seam (`Q2GameServices` + projectiles/weapons in TS).
pub trait Q2MissionHost {
    /// Construct mission projectiles over the base weapon set.
    fn register_projectiles(&mut self);
    fn register_callbacks(&mut self);
    fn base_weapon_inventory(&self) -> Vec<(String, i32)>;
    fn mission_weapon_inventory(&self, pack: &str, edition: &str) -> Vec<(String, i32)>;
}

/// Result of `registerSelectedQ2MissionWeapons`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RegisteredArsenal {
    pub inventory_definitions: Vec<(String, i32)>,
    pub pickup_order: Vec<String>,
}

/// The live leg of `registerSelectedQ2MissionWeapons`: register the
/// mission packs, install the rerelease fallback order, and filter the
/// shared pickup order to the registered definitions.
pub fn register_q2_arsenal<H: Q2MissionHost, W: Q2WeaponSet>(
    host: &mut H,
    weapons: &mut W,
    program: SelectedQ2Program,
    edition: &str,
) -> Q2RegisteredArsenal {
    let packs = q2_mission_packs(edition, program);
    host.register_projectiles();
    for pack in &packs {
        weapons.register_mission(pack, edition);
    }
    host.register_callbacks();
    if q2_installs_fallback_order(edition) {
        weapons.set_fallback_order(Q2_FALLBACK_ORDER);
    }
    let definitions = weapons.registered_definitions();
    let mut inventory_definitions = host.base_weapon_inventory();
    for pack in &packs {
        inventory_definitions.extend(host.mission_weapon_inventory(pack, edition));
    }
    let active: Vec<String> = definitions.clone();
    let pickup_order: Vec<String> = Q2_PICKUP_ORDER
        .iter()
        .filter(|item| active.iter().any(|definition| definition == *item))
        .map(|item| item.to_string())
        .collect();
    Q2RegisteredArsenal {
        inventory_definitions,
        pickup_order,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q1_routes() {
        assert_eq!(q1_arsenal_route(SelectedQ1Program::Hipnotic), Q1ArsenalRoute::Hipnotic);
        assert_eq!(q1_arsenal_route(SelectedQ1Program::Rogue), Q1ArsenalRoute::Rogue);
        assert_eq!(q1_arsenal_route(SelectedQ1Program::Mg3), Q1ArsenalRoute::Mg3);
        assert_eq!(q1_arsenal_route(SelectedQ1Program::Id1), Q1ArsenalRoute::Default);
        assert_eq!(q1_arsenal_route(SelectedQ1Program::Dopa), Q1ArsenalRoute::Default);
        assert_eq!(q1_arsenal_route(SelectedQ1Program::Mg1), Q1ArsenalRoute::Default);
        assert!(q1_arsenal_frames(SelectedQ1Program::Mg3));
        assert!(!q1_arsenal_frames(SelectedQ1Program::Hipnotic));
        assert!(q1_arsenal_prepares_pickup(SelectedQ1Program::Rogue));
        assert!(!q1_arsenal_prepares_pickup(SelectedQ1Program::Mg3));
        assert_eq!(SelectedQ1Program::from_str("hipnotic"), Some(SelectedQ1Program::Hipnotic));
        assert_eq!(SelectedQ1Program::from_str("nope"), None);
        assert_eq!(SelectedQ1Program::Mg3.as_str(), "mg3");
    }

    #[test]
    fn q2_packs_and_orders() {
        assert_eq!(q2_mission_packs("rerelease", SelectedQ2Program::Baseq2), vec!["xatrix", "rogue"]);
        assert_eq!(q2_mission_packs("classic", SelectedQ2Program::Xatrix), vec!["xatrix"]);
        assert_eq!(q2_mission_packs("classic", SelectedQ2Program::Rogue), vec!["rogue"]);
        assert_eq!(q2_mission_packs("classic", SelectedQ2Program::Baseq2), Vec::<&str>::new());
        assert_eq!(q2_mission_packs("classic", SelectedQ2Program::Mg2), Vec::<&str>::new());
        assert!(q2_installs_fallback_order("rerelease"));
        assert!(!q2_installs_fallback_order("classic"));
        assert_eq!(Q2_PICKUP_ORDER.len(), 20);
        assert_eq!(Q2_PICKUP_ORDER[0], "q2:weapon_blaster");
        assert_eq!(Q2_PICKUP_ORDER[19], "q2:weapon_bfg");
        assert_eq!(Q2_FALLBACK_ORDER.len(), 16);
        assert_eq!(Q2_FALLBACK_ORDER[0], "disintegrator");
        let filtered = q2_pickup_order_filtered(&["q2:weapon_bfg", "q2:weapon_blaster", "q2:ammo_trap"]);
        assert_eq!(filtered, vec!["q2:weapon_blaster", "q2:ammo_trap", "q2:weapon_bfg"]);
        assert!(q2_pickup_order_filtered(&[]).is_empty());
        assert_eq!(SelectedQ2Program::from_str("rogue"), Some(SelectedQ2Program::Rogue));
        assert_eq!(SelectedQ2Program::from_str("nope"), None);
        assert_eq!(SelectedQ2Program::Baseq2.as_str(), "baseq2");
    }
}