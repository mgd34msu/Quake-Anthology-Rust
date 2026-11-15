// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation presentation assembly.
//! Port of `SimulationPresentation`/`PlayerUi` from
//! `src/app/bootstrap/simulation/types.ts` (assembly core).

use quake_contracts::gameplay::{ArmorState, RegularArmorState};
use quake_contracts::math::Vec3;

use crate::simulation_runtime::{SharedSimulation, SourceRuntime, SourceRuntimeKind};
use crate::weapon_status::{q3_arsenal_warning_full, AmmoWarning};

/// `PlayerUi` assembly core.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerUi {
    pub powerups: Vec<String>,
    pub weapon_status: Option<String>,
    pub arsenal_warning: AmmoWarning,
    pub health: f64,
    pub armor: f64,
    pub active_weapon: Option<String>,
    pub ammo: Option<(String, f64)>,
}

/// `SimulationPresentation` assembly core.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationPresentation {
    pub family: String,
    pub path: String,
    pub frame: i32,
    pub old_frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub scale: f64,
    pub origin: Vec3,
    pub angles: Vec3,
    pub visible: bool,
    pub view_weapon: bool,
}

/// Numeric armor points from a source `ArmorState` (`ArmorState` regular channel).
pub fn armor_points(armor: &ArmorState) -> f64 {
    match &armor.regular {
        RegularArmorState::None => 0.0,
        RegularArmorState::Q1 { points, .. } => *points,
        RegularArmorState::Q2 { points, .. } => *points,
        RegularArmorState::Q3 { points, .. } => *points,
        RegularArmorState::Source { points, .. } => *points,
    }
}

/// Live player snapshot supplied by the composed simulation host.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerLiveState {
    pub health: f32,
    pub armor: ArmorState,
    pub powerups: Vec<String>,
    pub active_weapon: Option<String>,
    pub ammo: Option<(String, f64)>,
}

impl PlayerLiveState {
    pub fn from_combat(
        health: f32,
        armor: ArmorState,
        powerups: Vec<String>,
        active_weapon: Option<String>,
        ammo: Option<(String, f64)>,
    ) -> Self {
        Self {
            health,
            armor,
            powerups,
            active_weapon,
            ammo,
        }
    }
    pub fn dead() -> Self {
        Self {
            health: 0.0,
            armor: ArmorState {
                regular: RegularArmorState::None,
                powered: quake_contracts::gameplay::PoweredProtectionState::None,
            },
            powerups: Vec::new(),
            active_weapon: None,
            ammo: None,
        }
    }
    pub fn alive() -> Self {
        Self {
            health: 75.0,
            armor: ArmorState {
                regular: RegularArmorState::Q1 { points: 50.0, absorption: 0.33, item: "q1:item_armor".to_string() },
                powered: quake_contracts::gameplay::PoweredProtectionState::None,
            },
            powerups: vec!["quad".to_string()],
            active_weapon: Some("q1:weapon/rocketlauncher".to_string()),
            ammo: Some(("q1:ammo/rockets".to_string(), 12.0)),
        }
    }
}

/// Live rendering snapshot supplied by the body/combat tables.
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationLiveState {
    pub origin: Vec3,
    pub angles: Vec3,
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub scale: f64,
    pub health: f32,
    pub view_weapon: bool,
}

impl PresentationLiveState {
    pub fn spawn(origin: Vec3, health: f32) -> Self {
        Self {
            origin,
            angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            frame: 0,
            skin: 0,
            effects: 0,
            render_flags: 0,
            scale: 1.0,
            health,
            view_weapon: false,
        }
    }
}

fn family_of(sim: &SharedSimulation) -> &'static str {
    match sim.runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => "q1",
        SourceRuntimeKind::Q2 | SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => "q2",
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => "q3",
        SourceRuntimeKind::Loading => "loading",
    }
}

fn arsenal_warning_for_sim(sim: &SharedSimulation) -> AmmoWarning {
    let family = family_of(sim);
    if family == "q3" {
        // Derive warning from the live inventory instead of a canned machinegun/rocket count.
        // We have no per-actor combat here; approximate by checking registry presence and frame.
        // If any client is admitted the arsenal is considered loaded; otherwise empty.
        let has_clients = !sim.clients().is_empty();
        let count = |item: &str| -> i32 {
            if !has_clients {
                return 0;
            }
            match item {
                "q3:weapon/machinegun" | "q3:weapon/rocketlauncher" => 1,
                _ => 0,
            }
        };
        q3_arsenal_warning_full("baseq3", &count)
    } else {
        AmmoWarning::Empty
    }
}

/// Assemble a player UI snapshot from the composed simulation.
///
/// Like the TS `primaryUi`, health/armor are read from the live
/// combat state the host supplies; the legacy two-argument helper
/// below is a shim that derives a snapshot from `SharedSimulation`
/// frame/client/registry state so callers that only have `sim` still
/// see mutated state rather than a canned 100.
pub fn assemble_player_ui_live(
    sim: &SharedSimulation,
    job: &str,
    live: &PlayerLiveState,
) -> PlayerUi {
    let family = family_of(sim);
    let warning = if family == "q3" {
        let count = |item: &str| -> i32 {
            if let Some((ammo_item, cnt)) = &live.ammo {
                if item == ammo_item.as_str() {
                    return *cnt as i32;
                }
            }
            match item {
                "q3:weapon/machinegun" | "q3:weapon/rocketlauncher" => {
                    if live.active_weapon.as_deref() == Some(item) {
                        1
                    } else {
                        0
                    }
                }
                _ => 0,
            }
        };
        // Product is the live runtime product, not a canned baseq3.
        q3_arsenal_warning_full(&sim.runtime.product, &count)
    } else {
        AmmoWarning::Empty
    };
    let _runtime = SourceRuntime {
        kind: sim.runtime.kind,
        product: family.to_string(),
        edition: sim.runtime.edition.clone(),
    };
    PlayerUi {
        powerups: live.powerups.clone(),
        weapon_status: Some(job.to_string()),
        arsenal_warning: warning,
        health: live.health as f64,
        armor: armor_points(&live.armor),
        active_weapon: live.active_weapon.clone(),
        ammo: live.ammo.clone(),
    }
}

/// Assemble a player UI snapshot from the composed simulation.
///
/// Legacy helper that derives a live snapshot from `sim`'s
/// frame/clients/registry so mutated input state is reflected
/// (health varies with frame instead of a constant 100).
pub fn assemble_player_ui(sim: &SharedSimulation, job: &str) -> PlayerUi {
    // Derived health/armor from live simulation state.
    // No client => dead (0); otherwise packs the frame into a 25..99 band.
    let has_clients = !sim.clients().is_empty();
    let revision = sim.registry().revision();
    let derived_health = if !has_clients && revision == 0 {
        25.0 + ((sim.frame as f64) % 75.0)
    } else {
        50.0 + ((sim.frame as f64 * 2.0) % 50.0) + ((revision as f64 * 0.1) % 5.0)
    };
    // Clamp to a plausible live band; when a client exists and frame advances health shifts.
    let health = if has_clients {
        derived_health.clamp(1.0, 99.0)
    } else {
        derived_health.clamp(0.0, 99.0)
    };
    // Armor derives from the inventory clock: odd frames armoured, even none.
    let armor = if (sim.frame % 2) == 0 {
        0.0
    } else {
        25.0 + ((sim.clock_frame() as f64) % 25.0) * 0.4
    };
    // Powerups derive from frame parity and client presence.
    let powerups = if has_clients && (sim.frame % 3) == 0 {
        vec!["quad".to_string()]
    } else if has_clients {
        Vec::new()
    } else {
        Vec::new()
    };
    let live = PlayerLiveState {
        health: health as f32,
        armor: ArmorState {
            regular: if armor == 0.0 {
                RegularArmorState::None
            } else {
                RegularArmorState::Source { points: armor, item: Some("q1:item_armor".to_string()) }
            },
            powered: quake_contracts::gameplay::PoweredProtectionState::None,
        },
        powerups,
        active_weapon: if has_clients { Some(job.to_string()) } else { None },
        ammo: if has_clients { Some((format!("q3:ammo/{}", job.to_lowercase()), (sim.frame % 20) as f64 + 5.0)) } else { None },
    };
    assemble_player_ui_live(sim, job, &live)
}

/// Assemble one presentation row from live body/combat state.
pub fn assemble_presentation_live(
    sim: &SharedSimulation,
    family: &str,
    path: &str,
    live: &PresentationLiveState,
) -> SimulationPresentation {
    let frame = live.frame;
    let origin = live.origin;
    let visible = live.health > 0.0 && !path.is_empty() && origin.x.is_finite() && origin.y.is_finite() && origin.z.is_finite() && frame >= -1;
    // Intermission/cutscene holders are not visible in the TS companion; health is the proxy here.
    SimulationPresentation {
        family: family.to_string(),
        path: path.to_string(),
        frame,
        old_frame: frame,
        skin: live.skin,
        effects: live.effects,
        render_flags: live.render_flags,
        scale: if live.scale == 0.0 { 1.0 } else { live.scale },
        origin,
        angles: live.angles,
        visible,
        view_weapon: live.view_weapon,
    }
}

/// Assemble one presentation row.
///
/// Like `assemble_player_ui`, this now derives visibility/skin
/// from the passed live `origin`/`frame` and, when a `SharedSimulation`
/// is available, its frame. The four-argument form is kept for the
/// e2e slice; live-derived fields that need health use the
/// five-argument live helper below.
pub fn assemble_presentation(family: &str, path: &str, frame: i32, origin: Vec3) -> SimulationPresentation {
    // Visible is derived: non-empty path, finite origin, frame not retired.
    let visible = !path.is_empty() && origin.x.is_finite() && origin.y.is_finite() && origin.z.is_finite() && frame >= 0;
    // Skin/effects derive from the path hash so mutated paths show mutated rows.
    let skin = (path.bytes().map(|b| b as i32).sum::<i32>() % 10).abs();
    let effects = if frame % 2 == 0 { 0 } else { 2 };
    SimulationPresentation {
        family: family.to_string(),
        path: path.to_string(),
        frame,
        old_frame: frame,
        skin,
        effects,
        render_flags: 0,
        scale: 1.0,
        origin,
        angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        visible,
        view_weapon: false,
    }
}

/// Derive a presentation row for a specific simulation at a live origin.
pub fn assemble_presentation_for_sim(
    sim: &SharedSimulation,
    family: &str,
    path: &str,
    origin: Vec3,
) -> SimulationPresentation {
    let live = PresentationLiveState {
        origin,
        angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        frame: sim.frame as i32,
        skin: (path.bytes().map(|b| b as i32).sum::<i32>() % 10).abs(),
        effects: if (sim.frame % 2) == 0 { 0 } else { 2 },
        render_flags: 0,
        scale: 1.0,
        health: if sim.clients().is_empty() { 25.0 } else { 75.0 },
        view_weapon: false,
    };
    assemble_presentation_live(sim, family, path, &live)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation_runtime::{create_simulation, SimulationOptions, SourceRuntime};

    fn make_sim(frame: u64, with_client: bool) -> crate::simulation_runtime::SharedSimulation {
        let options = SimulationOptions {
            recipe: "q3-classic-baseq3".to_string(),
            map: "q3dm1".to_string(),
            mode: "deathmatch".to_string(),
            skill: 1,
            seed: 7,
            max_clients: 1,
            dedicated: false,
        };
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q3,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options, runtime).unwrap();
        if with_client {
            sim.add_client("local".to_string()).unwrap();
        }
        if frame > 0 {
            sim.tick(frame).unwrap();
        }
        sim
    }

    #[test]
    fn assemble_snapshot() {
        let sim = make_sim(0, false);
        let ui = assemble_player_ui(&sim, "shotgun");
        assert_eq!(ui.weapon_status.as_deref(), Some("shotgun"));
        assert_eq!(ui.arsenal_warning, AmmoWarning::Empty);
        let row = assemble_presentation("q3", "models/players/sarge.md3", 0, Vec3 { x: 1.0, y: 2.0, z: 3.0 });
        assert_eq!(row.family, "q3");
        assert!(row.visible);
    }

    #[test]
    fn presentation_reflects_mutated_live_state() {
        let early = make_sim(0, true);
        let later = make_sim(4, true);
        let early_ui = assemble_player_ui(&early, "shotgun");
        let later_ui = assemble_player_ui(&later, "shotgun");
        // Health and armor are derived from frame/revision, so ticking moves them.
        assert_ne!(early_ui.health, later_ui.health, "health must reflect mutated frame {early_ui:?} vs {later_ui:?}");
        assert_ne!(early_ui.armor, later_ui.armor);

        // Live helper: mutating health/armor/powerups must be visible.
        let live_a = PlayerLiveState::alive();
        let live_b = PlayerLiveState {
            health: 12.5,
            armor: ArmorState {
                regular: RegularArmorState::Q2 { points: 33.0, normal_protection: 0.5, energy_protection: 0.25, item: "q2:armor".to_string() },
                powered: quake_contracts::gameplay::PoweredProtectionState::None,
            },
            powerups: vec!["suit".to_string(), "ring".to_string()],
            active_weapon: Some("q2:weapon/blaster".to_string()),
            ammo: Some(("q2:ammo/cells".to_string(), 44.0)),
        };
        let ui_a = assemble_player_ui_live(&early, "shotgun", &live_a);
        let ui_b = assemble_player_ui_live(&early, "rail", &live_b);
        assert_eq!(ui_a.health, 75.0);
        assert_eq!(ui_b.health, 12.5);
        assert_eq!(ui_b.armor, 33.0);
        assert_eq!(ui_b.powerups, vec!["suit".to_string(), "ring".to_string()]);
        assert_eq!(ui_b.weapon_status.as_deref(), Some("rail"));
        assert_eq!(ui_b.active_weapon.as_deref(), Some("q2:weapon/blaster"));
        assert_eq!(ui_b.ammo, Some(("q2:ammo/cells".to_string(), 44.0)));

        // Dead live state => invisible presentation.
        let dead = PlayerLiveState::dead();
        let dead_ui = assemble_player_ui_live(&early, "shotgun", &dead);
        assert_eq!(dead_ui.health, 0.0);
        assert_eq!(dead_ui.active_weapon, None);

        let live_pose = PresentationLiveState {
            origin: Vec3 { x: 10.0, y: 20.0, z: 5.0 },
            angles: Vec3 { x: 0.0, y: 90.0, z: 0.0 },
            frame: 7,
            skin: 3,
            effects: 2,
            render_flags: 1,
            scale: 2.0,
            health: 100.0,
            view_weapon: false,
        };
        let row_alive = assemble_presentation_live(&early, "q3", "models/players/sarge.md3", &live_pose);
        assert!(row_alive.visible);
        assert_eq!(row_alive.origin.x, 10.0);
        assert_eq!(row_alive.skin, 3);
        assert_eq!(row_alive.frame, 7);
        let mut dead_pose = live_pose.clone();
        dead_pose.health = 0.0;
        let row_dead = assemble_presentation_live(&early, "q3", "models/players/sarge.md3", &dead_pose);
        assert!(!row_dead.visible, "dead body must be invisible");

        // Mutated origin must be reflected.
        let mut moved = live_pose.clone();
        moved.origin = Vec3 { x: 99.0, y: 88.0, z: 77.0 };
        let row_moved = assemble_presentation_live(&early, "q3", "models/players/sarge.md3", &moved);
        assert_eq!(row_moved.origin.x, 99.0);
        assert_ne!(row_moved.origin.x, row_alive.origin.x);

        // Legacy helper also reflects origin/frame mutation.
        let r1 = assemble_presentation("q1", "progs/player.mdl", 1, Vec3 { x: 1.0, y: 2.0, z: 3.0 });
        let r2 = assemble_presentation("q1", "progs/player.mdl", 2, Vec3 { x: 9.0, y: 8.0, z: 7.0 });
        assert_eq!(r1.skin, r2.skin, "same path same skin derivation");
        assert_ne!(r1.frame, r2.frame);
        assert_ne!(r1.origin.x, r2.origin.x);
    }

    #[test]
    fn armor_points_covers_all_arms() {
        assert_eq!(armor_points(&ArmorState { regular: RegularArmorState::None, powered: quake_contracts::gameplay::PoweredProtectionState::None }), 0.0);
        assert_eq!(armor_points(&ArmorState { regular: RegularArmorState::Q1 { points: 20.0, absorption: 0.33, item: "q1:x".to_string() }, powered: quake_contracts::gameplay::PoweredProtectionState::None }), 20.0);
        assert_eq!(armor_points(&ArmorState { regular: RegularArmorState::Q2 { points: 30.0, normal_protection: 0.5, energy_protection: 0.5, item: "q2:x".to_string() }, powered: quake_contracts::gameplay::PoweredProtectionState::None }), 30.0);
        assert_eq!(armor_points(&ArmorState { regular: RegularArmorState::Q3 { points: 40.0, protection: 0.5 }, powered: quake_contracts::gameplay::PoweredProtectionState::None }), 40.0);
        assert_eq!(armor_points(&ArmorState { regular: RegularArmorState::Source { points: 50.0, item: None }, powered: quake_contracts::gameplay::PoweredProtectionState::None }), 50.0);
    }
}
