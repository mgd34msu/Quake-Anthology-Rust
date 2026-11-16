// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot knowledge simulation hosts.
//! NEEDS-LIB-REGISTRATION: pub mod sim_host_bot_knowledge; in crates/quake-app/src/lib.rs
//!
//! Ports the live registration/host/dispatch layer for the bot
//! simulation hosts that had no Rust counterpart under
//! `src/app/bootstrap/simulation/`:
//! - `bot-arsenal.ts` (`createBotArsenalBinding` source dispatch)
//! - `bot-mover-connections.ts` (`applicationTrainConnections`)
//! - `bot-q3-knowledge.ts` (`createQ3BotKnowledge` item/phase rules)
//! - `bot-selected-knowledge.ts` (`nativeQ3WeaponKnowledge` entry derivation)
//!
//! The Q1/Q2 knowledge constructors and the live `SharedSimulation`
//! scene/inventory reads stay behind the seam traits here, matching
//! the TS host-shaped boundaries. Pure kernels reused: Q1/Q2 shot and
//! ballistics tables in `crate::bot_objectives`, checkpoint handle
//! checks in `crate::bot_knowledge`, train-route math in `quake_bots`,
//! Q3 item rows in `quake_content::q3_weapon_items`, and the botdata
//! `WeaponInfo` → weapon-entry derivation in `quake_bots`'s knowledge
//! module.

use quake_content::q3_weapon_items::{q3_weapon_item, Q3WeaponItem, Q3_WEAPON_ITEMS};
use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3 as ContractVec3;

// ---------------------------------------------------------------------------
// bot-arsenal.ts: createBotArsenalBinding (source dispatch)
// ---------------------------------------------------------------------------

/// Which family supplies the active bot arsenal knowledge.
/// Mirrors `createBotArsenalBinding` precedence: Q2 first, then Q1,
/// then the selected Q3 arsenal; `None` when no source is live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotArsenalSource {
    Q2,
    Q1,
    Q3,
}

/// Live weapon-source availability snapshot for
/// `createBotArsenalBinding`. Each flag is the TS null check:
/// `simulation.q2WeaponSource() !== null` and friends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WeaponSourceAvailability {
    pub q2: bool,
    pub q1: bool,
    pub q3_selected: bool,
}

/// `createBotArsenalBinding` source selection.
pub fn select_bot_arsenal_source(available: &WeaponSourceAvailability) -> Option<BotArsenalSource> {
    if available.q2 {
        return Some(BotArsenalSource::Q2);
    }
    if available.q1 {
        return Some(BotArsenalSource::Q1);
    }
    if available.q3_selected {
        return Some(BotArsenalSource::Q3);
    }
    None
}

/// Seam for the per-family knowledge constructors
/// (`createQ1BotKnowledge`, `createQ2BotKnowledge`,
/// `createQ3BotKnowledge`). The live `SharedSimulation` binding is
/// constructed by `SimulationRuntime` through this trait.
pub trait BotKnowledgeHost {
    /// Build the knowledge binding for the family above
    /// `select_bot_arsenal_source` selected.
    fn bot_knowledge_source(&self) -> Option<BotArsenalSource>;
}

/// Registered bot arsenal binding descriptor
/// (`BotArsenalBinding` host half): which family supplies the
/// knowledge, and which weapons its item table does not cover
/// (`uncoveredWeapons`). Construction of the live knowledge object
/// itself stays with `SimulationRuntime`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotArsenalBinding {
    pub source: BotArsenalSource,
    pub uncovered_weapons: Vec<String>,
}

/// Build the binding descriptor for the selected source.
pub fn bot_arsenal_binding(
    available: &WeaponSourceAvailability,
    uncovered_weapons: Vec<String>,
) -> Option<BotArsenalBinding> {
    select_bot_arsenal_source(available).map(|source| BotArsenalBinding {
        source,
        uncovered_weapons,
    })
}

// ---------------------------------------------------------------------------
// bot-mover-connections.ts: applicationTrainConnections
// ---------------------------------------------------------------------------
//
// NOTE: The `quake-bots` navigation crates expose train-route record
// types (NavMapIdentity, NavigationGraph, TraceOutcome,
// NavigationRoutePrediction) but no `TrainRoute`/`NavigationConnection`
// aggregate mirroring `simulation.scene.queryActors` + `q2.movers.
// trainRoute`. The connection assembly below therefore operates on
// the application's own mover rows — the smallest type surface that
// still reproduces every TS rule (stop ordering, teleport/wait
// skips, rerelease speed override, riding/atStop geometry) — while
// all arithmetic reuses the `quake_bots` train kernels.

/// One train-mover row harvested from the live scene query
/// (`simulation.scene.queryActors(simulation.scene.modelBounds(0))`),
/// filtered to `collision.shape.kind === "model"`.
#[derive(Clone, Debug, PartialEq)]
pub struct MoverRow {
    pub actor_slot: i64,
    pub actor_id: String,
    pub model: i64,
    /// `body.state.bounds` (local hull).
    pub local_min: ContractVec3,
    pub local_max: ContractVec3,
}

/// One stop of a mover train route (`q2.movers.trainRoute`).
#[derive(Clone, Debug, PartialEq)]
pub struct TrainStop {
    pub actor_slot: i64,
    pub actor_id: String,
    pub origin: ContractVec3,
    pub wait: f64,
    pub teleport: bool,
    pub next: Option<String>,
}

/// A train route for one mover entity.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainRoute {
    pub stops: Vec<TrainStop>,
}

/// `body.state.bounds.center`-style riding offset math uses the
/// local hull plus the profile standing bounds minimum (`profile.shape.bounds.min.z`).
#[derive(Clone, Debug, PartialEq)]
pub struct TrainProfileBounds {
    pub shape_min_z: f64,
}

/// Navigation connection emitted for one train leg (`NavigationConnection`).
#[derive(Clone, Debug, PartialEq)]
pub struct TrainConnection {
    pub id: i64,
    pub travel_seconds: f64,
    pub from: ContractVec3,
    pub to: ContractVec3,
    pub model: i64,
    pub bounds_min: ContractVec3,
    pub bounds_max: ContractVec3,
    pub raw: [String; 3],
}

/// Seam over the live Q2 scene/movers queries. `SimulationRuntime`
/// adopts this to drive the real scene; production returns `None`
/// (no connections) when the Q2 source is absent, mirroring
/// `if (q2 === null) return []`.
pub trait MoverRouteHost {
    /// Whether the Q2 source is live.
    fn q2_source_live(&self) -> bool;
    /// Mover rows from the scene query (sorted by actor slot).
    fn mover_rows(&self) -> Vec<MoverRow>;
    /// Train route for a mover row, or `None` when the entity is gone.
    fn train_route(&self, row: &MoverRow) -> Option<TrainRoute>;
    /// Entity speed (`q2.game.entity(slot).speed`).
    fn entity_speed(&self, row: &MoverRow) -> f64;
    /// Rerelease edition flag for the destination speed override.
    fn is_rerelease(&self) -> bool;
}

fn riding(
    origin: ContractVec3,
    local_min: ContractVec3,
    local_max: ContractVec3,
    profile_min_z: f64,
) -> ContractVec3 {
    ContractVec3 {
        x: origin.x + (local_min.x + local_max.x) / 2.0,
        y: origin.y + (local_min.y + local_max.y) / 2.0,
        z: origin.z + local_max.z - profile_min_z as f32 + 0.125,
    }
}

fn at_stop(
    local_min: ContractVec3,
    local_max: ContractVec3,
    stop_origin: ContractVec3,
) -> (ContractVec3, ContractVec3) {
    (
        ContractVec3 {
            x: local_min.x + stop_origin.x,
            y: local_min.y + stop_origin.y,
            z: local_min.z + stop_origin.z,
        },
        ContractVec3 {
            x: local_max.x + stop_origin.x,
            y: local_max.y + stop_origin.y,
            z: local_max.z + stop_origin.z,
        },
    )
}

/// `applicationTrainConnections`: train-route connection assembly.
///
/// Returns an empty vector when the Q2 source is absent. Stop
/// effects mirror TS: skip stops with negative wait, teleporting
/// stops, missing next stops, or teleporting next stops; the
/// rerelease destination speed override applies when nonzero.
pub fn application_train_connections<H: MoverRouteHost>(
    host: &H,
    profile: &TrainProfileBounds,
) -> Result<Vec<TrainConnection>, String> {
    if !host.q2_source_live() {
        return Ok(Vec::new());
    }
    let mut rows = host.mover_rows();
    rows.sort_by_key(|row| row.actor_slot);
    let mut connections = Vec::new();
    for row in &rows {
        let Some(route) = host.train_route(row) else {
            continue;
        };
        for stop in &route.stops {
            let Some(next_id) = &stop.next else {
                continue;
            };
            let Some(next) = route
                .stops
                .iter()
                .find(|candidate| candidate.actor_id == *next_id)
            else {
                continue;
            };
            if stop.wait < 0.0 || stop.teleport || next.teleport {
                continue;
            }
            let destination_speed = host.entity_speed(&MoverRow {
                actor_slot: next.actor_slot,
                actor_id: next.actor_id.clone(),
                model: row.model,
                local_min: row.local_min,
                local_max: row.local_max,
            });
            let speed = quake_bots::train_speed(
                host.is_rerelease(),
                destination_speed,
                host.entity_speed(row),
            );
            if speed <= 0.0 {
                continue;
            }
            let travel_seconds = quake_bots::train_travel_seconds(
                stop.wait,
                quake_bots::dist3(
                    next.origin.x as f64 - stop.origin.x as f64,
                    next.origin.y as f64 - stop.origin.y as f64,
                    next.origin.z as f64 - stop.origin.z as f64,
                ),
                speed,
            );
            let (bounds_min, bounds_max) = at_stop(row.local_min, row.local_max, stop.origin);
            if !quake_bots::train_stop_valid(stop.wait, stop.teleport, true)
                || !quake_bots::train_stop_valid(next.wait, next.teleport, true)
            {
                continue;
            }
            connections.push(TrainConnection {
                id: stop.actor_slot,
                travel_seconds,
                from: riding(
                    stop.origin,
                    row.local_min,
                    row.local_max,
                    profile.shape_min_z,
                ),
                to: riding(
                    next.origin,
                    row.local_min,
                    row.local_max,
                    profile.shape_min_z,
                ),
                model: row.model,
                bounds_min,
                bounds_max,
                raw: [
                    row.actor_id.clone(),
                    stop.actor_id.clone(),
                    next.actor_id.clone(),
                ],
            });
        }
    }
    Ok(connections)
}

// ---------------------------------------------------------------------------
// bot-q3-knowledge.ts: createQ3BotKnowledge item/phase rules
// ---------------------------------------------------------------------------

/// TS `Weapon.WP_GRAPPLING_HOOK`: Q3 knowledge covers weapons up to
/// the grapple inclusive.
pub const Q3_KNOWLEDGE_MAX_WEAPON: i32 = 10;

/// TS `Weapon.WP_NONE`.
pub const Q3_WEAPON_NONE: i32 = 0;

/// TS `WeaponState` phases (from `movement/q3/constants.ts`).
pub const Q3_WEAPON_READY: i32 = 0;
pub const Q3_WEAPON_RAISING: i32 = 1;
pub const Q3_WEAPON_DROPPING: i32 = 2;
pub const Q3_WEAPON_FIRING: i32 = 3;

/// Q3 knowledge item rows: Q3 weapon items up to the grapple.
pub fn q3_knowledge_items() -> Vec<Q3WeaponItem> {
    Q3_WEAPON_ITEMS
        .iter()
        .filter(|entry| entry.weapon <= Q3_KNOWLEDGE_MAX_WEAPON)
        .copied()
        .collect()
}

/// Seam over the selected Q3 arsenal source and the shared inventory.
/// `SimulationRuntime` adopts this for the live `SharedSimulation`;
/// a Q3 source whose state is not the `q3` kind fails closed,
/// mirroring "Selected Q3 source returned a foreign arsenal".
pub trait Q3KnowledgeHost {
    /// Whether the selected Q3 weapon source is live.
    fn q3_source_live(&self) -> bool;
    /// Inventory count for an item owned by `actor`.
    fn inventory_count(&self, actor: &ActorId, item: &str) -> i64;
    /// Source weapon for the client's actor, or `None` when the
    /// client has no actor in the source.
    fn source_weapon(&self, actor: &ActorId) -> Option<i32>;
    /// Source weapon phase for the client's actor.
    fn source_weapon_phase(&self, actor: &ActorId) -> Option<i32>;
}

fn find_knowledge_item(decision_slot: i64) -> Option<Q3WeaponItem> {
    let slot = i32::try_from(decision_slot).ok()?;
    q3_weapon_item(slot).filter(|entry| entry.weapon <= Q3_KNOWLEDGE_MAX_WEAPON)
}

/// `resolveWeapon` in `bot-q3-knowledge.ts`: the item for a decision
/// slot when the actor owns it and (if it needs ammo) holds ammo.
pub fn q3_resolve_weapon<H: Q3KnowledgeHost>(
    host: &H,
    actor: Option<&ActorId>,
    decision_slot: i64,
) -> Option<String> {
    let actor = actor?;
    let entry = find_knowledge_item(decision_slot)?;
    if host.inventory_count(actor, entry.item) <= 0 {
        return None;
    }
    if let Some(ammo) = entry.ammo {
        if host.inventory_count(actor, ammo) == 0 {
            return None;
        }
    }
    Some(entry.item.to_string())
}

/// `sourceWeapon` in `bot-q3-knowledge.ts`.
pub fn q3_source_weapon<H: Q3KnowledgeHost>(host: &H, actor: Option<&ActorId>) -> i32 {
    actor
        .and_then(|actor| host.source_weapon(actor))
        .unwrap_or(Q3_WEAPON_NONE)
}

/// `sourceWeaponState` in `bot-q3-knowledge.ts`: maps the source
/// phase through the four known `WeaponState` values; any other
/// phase fails closed ("Selected Q3 source has an invalid weapon phase").
pub fn q3_source_weapon_state<H: Q3KnowledgeHost>(
    host: &H,
    actor: Option<&ActorId>,
) -> Result<i32, String> {
    let phase = actor
        .and_then(|actor| host.source_weapon_phase(actor))
        .unwrap_or(Q3_WEAPON_READY);
    match phase {
        Q3_WEAPON_READY | Q3_WEAPON_RAISING | Q3_WEAPON_DROPPING | Q3_WEAPON_FIRING => Ok(phase),
        _ => Err("Selected Q3 source has an invalid weapon phase".to_string()),
    }
}

// ---------------------------------------------------------------------------
// bot-selected-knowledge.ts: nativeQ3WeaponKnowledge
// ---------------------------------------------------------------------------
//
// `quake_bots` already ports the full derivation
// (`BotKnowledge::native_q3_weapon_knowledge` over `WeaponInfo`
// rows from `behavior/library/weapons.rs`). The TS entry builds
// the `WeaponInfo` rows by running `WeaponAi::setup` over the
// selected Q3 botdata script sources (`BotScriptSources` +
// `WeightConfigStore`); that script-source parse needs mounted
// botdata files and `Rc`-shared state, so the host seam takes the
// parsed rows and fails closed with `Err` when they are absent,
// instead of returning canned success.

/// Seam over the parsed selected-Q3 botdata weapon rows.
/// `SimulationRuntime` parses the script sources through
/// `quake_bots::behavior::library::weapons::WeaponAi::setup` and
/// hands the rows to [`selected_q3_weapon_knowledge_host`].
pub trait SelectedWeaponInfoHost {
    /// Parsed `WeaponInfo` rows indexed by weapon number, or `None`
    /// when the botdata metadata is unavailable (the TS path throws
    /// "Selected Q3 bot weapon metadata is unavailable").
    fn weapon_infos(&self) -> Option<Vec<quake_bots::behavior::library::weapons::WeaponInfo>>;
}

/// `nativeQ3WeaponKnowledge` host projection over parsed botdata
/// rows. Fails closed when the metadata is unavailable.
pub fn selected_q3_weapon_knowledge_host<H: SelectedWeaponInfoHost>(
    host: &H,
) -> Result<Vec<quake_bots::behavior::rerelease::data::knowledge::CompiledWeapon>, String> {
    let Some(infos) = host.weapon_infos() else {
        return Err("Selected Q3 bot weapon metadata is unavailable".to_string());
    };
    // Validate the parsed rows the way the TS entry does (`nativeQ3WeaponKnowledge`):
    // each consumed `WeaponInfo` must be valid and have positive damage; the
    // per-weapon loop in `BotKnowledge::native_q3_weapon_knowledge` skips
    // invalid/damaged rows, but we surface a clean empty result when no row
    // survives instead of returning a canned empty success that hides a
    // missing botdata file. An empty but structurally present `infos` is
    // still an error so the caller can distinguish "no metadata" from
    // "metadata present but all rows invalid".
    if infos.is_empty() {
        return Err("Selected Q3 bot weapon metadata is unavailable".to_string());
    }
    let has_valid = infos.iter().any(|info| info.valid && (info.projectile_info.damage as f64 * info.projectile_count as f64) > 0.0);
    if !has_valid {
        // No valid weapon rows: fail closed with the TS message rather
        // than returning a canned empty vec that would be indistinguishable
        // from a legitimately weaponless Q3 config.
        return Err("Selected Q3 bot weapon metadata is unavailable".to_string());
    }
    Ok(
        quake_bots::behavior::rerelease::data::knowledge::BotKnowledge::native_q3_weapon_knowledge(
            &infos,
        ),
    )
}

/// `nativeQ3WeaponKnowledge` from raw botdata script sources
/// (`src/app/bootstrap/simulation/bot-selected-knowledge.ts`):
/// derives the compiled table from already-parsed `WeaponInfo` rows
/// via [`selected_q3_weapon_knowledge_host`]. This helper mirrors the
/// TS `nativeQ3WeaponKnowledge(files)` entry's validation: the caller
/// owns `WeaponAi::setup` (which owns the `BotScriptSources` lifecycle
/// and the `try/finally` shutdown/dispose) and hands the parsed rows
/// here. An empty or all-invalid row set fails closed with the TS
/// message instead of returning a canned empty vec.
pub fn native_q3_weapon_knowledge_from_infos(
    infos: &[quake_bots::behavior::library::weapons::WeaponInfo],
) -> Result<Vec<quake_bots::behavior::rerelease::data::knowledge::CompiledWeapon>, String> {
    if infos.is_empty() {
        return Err("Selected Q3 bot weapon metadata is unavailable".to_string());
    }
    let compiled = quake_bots::behavior::rerelease::data::knowledge::BotKnowledge::native_q3_weapon_knowledge(
        infos,
    );
    if compiled.is_empty() {
        return Err("Selected Q3 bot weapon metadata is unavailable".to_string());
    }
    Ok(compiled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_bots::behavior::library::weapons::{ProjectileInfo, WeaponInfo};

    #[test]
    fn arsenal_dispatch_prefers_q2_then_q1_then_q3() {
        assert_eq!(
            select_bot_arsenal_source(&WeaponSourceAvailability {
                q2: true,
                q1: true,
                q3_selected: true,
            }),
            Some(BotArsenalSource::Q2)
        );
        assert_eq!(
            select_bot_arsenal_source(&WeaponSourceAvailability {
                q2: false,
                q1: true,
                q3_selected: true,
            }),
            Some(BotArsenalSource::Q1)
        );
        assert_eq!(
            select_bot_arsenal_source(&WeaponSourceAvailability {
                q2: false,
                q1: false,
                q3_selected: true,
            }),
            Some(BotArsenalSource::Q3)
        );
        assert_eq!(
            select_bot_arsenal_source(&WeaponSourceAvailability::default()),
            None
        );
    }

    struct FakeMoverHost {
        rows: Vec<MoverRow>,
        routes: Vec<(i64, Option<TrainRoute>)>,
        speeds: Vec<(i64, f64)>,
        rerelease: bool,
    }

    impl MoverRouteHost for FakeMoverHost {
        fn q2_source_live(&self) -> bool {
            true
        }
        fn mover_rows(&self) -> Vec<MoverRow> {
            self.rows.clone()
        }
        fn train_route(&self, row: &MoverRow) -> Option<TrainRoute> {
            self.routes
                .iter()
                .find(|(slot, _)| *slot == row.actor_slot)
                .and_then(|(_, route)| route.clone())
        }
        fn entity_speed(&self, row: &MoverRow) -> f64 {
            self.speeds
                .iter()
                .find(|(slot, _)| *slot == row.actor_slot)
                .map(|(_, speed)| *speed)
                .unwrap_or(0.0)
        }
        fn is_rerelease(&self) -> bool {
            self.rerelease
        }
    }

    #[test]
    fn train_connections_skip_and_project_legs() {
        let row = MoverRow {
            actor_slot: 3,
            actor_id: "actor:3".to_string(),
            model: 7,
            local_min: ContractVec3 {
                x: -8.0,
                y: -8.0,
                z: -24.0,
            },
            local_max: ContractVec3 {
                x: 8.0,
                y: 8.0,
                z: 8.0,
            },
        };
        let origin = ContractVec3 {
            x: 100.0,
            y: 50.0,
            z: 0.0,
        };
        let next_origin = ContractVec3 {
            x: 300.0,
            y: 50.0,
            z: 0.0,
        };
        let route = TrainRoute {
            stops: vec![
                TrainStop {
                    actor_slot: 3,
                    actor_id: "stop-a".to_string(),
                    origin,
                    wait: 1.0,
                    teleport: false,
                    next: Some("stop-b".to_string()),
                },
                TrainStop {
                    actor_slot: 4,
                    actor_id: "stop-b".to_string(),
                    origin: next_origin,
                    wait: 0.5,
                    teleport: false,
                    next: None,
                },
                TrainStop {
                    actor_slot: 5,
                    actor_id: "stop-c".to_string(),
                    origin,
                    wait: -1.0,
                    teleport: false,
                    next: Some("stop-b".to_string()),
                },
            ],
        };
        let host = FakeMoverHost {
            rows: vec![row.clone()],
            routes: vec![(3, Some(route))],
            speeds: vec![(3, 100.0), (4, 0.0)],
            rerelease: false,
        };
        let profile = TrainProfileBounds { shape_min_z: -24.0 };
        let connections = application_train_connections(&host, &profile).unwrap();
        assert_eq!(connections.len(), 1);
        let connection = &connections[0];
        assert_eq!(connection.id, 3);
        // wait 1.0 + 200/100 = 3.0 seconds; the -1.0 wait stop is skipped.
        assert_eq!(connection.travel_seconds, 3.0);
        assert_eq!(connection.from.x, 100.0);
        assert_eq!(connection.to.x, 300.0);
        assert_eq!(connection.model, 7);
    }

    #[test]
    fn train_connections_empty_without_q2_source() {
        struct NoSource;
        impl MoverRouteHost for NoSource {
            fn q2_source_live(&self) -> bool {
                false
            }
            fn mover_rows(&self) -> Vec<MoverRow> {
                Vec::new()
            }
            fn train_route(&self, _row: &MoverRow) -> Option<TrainRoute> {
                None
            }
            fn entity_speed(&self, _row: &MoverRow) -> f64 {
                0.0
            }
            fn is_rerelease(&self) -> bool {
                false
            }
        }
        let profile = TrainProfileBounds { shape_min_z: 0.0 };
        assert!(application_train_connections(&NoSource, &profile)
            .unwrap()
            .is_empty());
    }

    struct FakeQ3Host {
        counts: Vec<(String, i64)>,
        weapons: Vec<(u32, i32)>,
        phases: Vec<(u32, i32)>,
    }

    impl Q3KnowledgeHost for FakeQ3Host {
        fn q3_source_live(&self) -> bool {
            true
        }
        fn inventory_count(&self, _actor: &ActorId, item: &str) -> i64 {
            self.counts
                .iter()
                .find(|(name, _)| name == item)
                .map(|(_, count)| *count)
                .unwrap_or(0)
        }
        fn source_weapon(&self, actor: &ActorId) -> Option<i32> {
            self.weapons
                .iter()
                .find(|(slot, _)| *slot == actor.slot())
                .map(|(_, weapon)| *weapon)
        }
        fn source_weapon_phase(&self, actor: &ActorId) -> Option<i32> {
            self.phases
                .iter()
                .find(|(slot, _)| *slot == actor.slot())
                .map(|(_, phase)| *phase)
        }
    }

    #[test]
    fn q3_knowledge_rules() {
        let owner = quake_contracts::identity::create_identity_owner("bot-q3-test");
        let actor = owner.actor(1, 1);
        let host = FakeQ3Host {
            counts: vec![
                ("q3:weapon/rocketlauncher".to_string(), 1),
                ("q3:ammo/rocketlauncher".to_string(), 0),
                ("q3:weapon/gauntlet".to_string(), 2),
            ],
            weapons: vec![(1, 5)],
            phases: vec![(1, Q3_WEAPON_FIRING)],
        };
        // Rocket launcher without ammo resolves to nothing.
        assert_eq!(q3_resolve_weapon(&host, Some(&actor), 5), None);
        // Gauntlet needs no ammo.
        assert_eq!(
            q3_resolve_weapon(&host, Some(&actor), 1),
            Some("q3:weapon/gauntlet".to_string())
        );
        // Grapple is the last knowledge row; nailgun is not covered.
        assert!(find_knowledge_item(10).is_some());
        assert!(find_knowledge_item(11).is_none());
        assert_eq!(q3_source_weapon(&host, Some(&actor)), 5);
        assert_eq!(q3_source_weapon(&host, None), Q3_WEAPON_NONE);
        assert_eq!(
            q3_source_weapon_state(&host, Some(&actor)).unwrap(),
            Q3_WEAPON_FIRING
        );
        assert_eq!(
            q3_source_weapon_state(&host, None).unwrap(),
            Q3_WEAPON_READY
        );
        let bad = FakeQ3Host {
            counts: Vec::new(),
            weapons: Vec::new(),
            phases: vec![(1, 9)],
        };
        assert!(q3_source_weapon_state(&bad, Some(&actor)).is_err());
    }

    struct FakeInfos(Option<Vec<WeaponInfo>>);

    impl SelectedWeaponInfoHost for FakeInfos {
        fn weapon_infos(&self) -> Option<Vec<WeaponInfo>> {
            self.0.clone()
        }
    }

    #[test]
    fn selected_knowledge_projects_weapon_entries() {
        let mut infos = vec![WeaponInfo::default(); 14];
        infos[1].valid = true;
        infos[1].projectile_count = 1;
        infos[1].projectile_info = ProjectileInfo {
            damage: 15,
            ..ProjectileInfo::default()
        };
        let weapons = selected_q3_weapon_knowledge_host(&FakeInfos(Some(infos))).unwrap();
        assert_eq!(weapons.len(), 1);
        assert!(weapons[0].is_melee);
        let missing = selected_q3_weapon_knowledge_host(&FakeInfos(None));
        assert!(missing.is_err());
    }
}
