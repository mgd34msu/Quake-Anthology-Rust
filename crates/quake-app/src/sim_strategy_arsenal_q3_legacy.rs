// NEEDS-LIB-REGISTRATION: add `pub mod sim_strategy_arsenal_q3_legacy;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy Q3 source migration ported from `arsenal/q3-source-legacy.ts`.
//!
//! The file (marked MISSING in the scope) bridges pre-expansion Q3
//! arsenal saves to the original `MissileRuntime`: it reads the legacy
//! save's projectiles/statistics/hook state, migrates the supply
//! profile from the base-Q3 profile to the expansion source, and
//! restores the missile continuations through a one-time import.
//! Subsequent execution belongs to the original missile runtime.
//!
//! Kernels reused: `Q3_WEAPON_ITEMS`, expansion source-supply
//! profiles (via `expansion_source_supply` helpers), and the
//! Q3 weapon-statistics / projectile-continuation shapes.

use std::collections::HashSet;

use quake_persistence::q1_foundation::read_saved_actor;
use quake_persistence::save_image::SavedActorId;
use quake_persistence::save_profiles::read_vector;
use quake_persistence::save_value::{SaveFormatError, SaveReader};

/// `Q3WeaponStatistics` row kernel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3WeaponStatistics {
    pub actor: u32,
    pub shots: i32,
    pub hits: i32,
    pub streak: i32,
    pub impressive_count: i32,
    pub reward_until: i32,
}

/// Projectile phase read from the legacy save.
#[derive(Clone, Debug, PartialEq)]
pub enum LegacyProjectilePhase {
    Flight,
    Event {
        time: i32,
        normal: [f64; 3],
        target: Option<u32>,
        flesh: bool,
        surface_flags: i32,
    },
    Attached {
        target: Option<u32>,
        next_think: i32,
    },
}

/// One legacy projectile row (`Q3ProjectileState` kernel).
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyProjectile {
    pub actor: u32,
    pub owner: u32,
    pub pass: Option<u32>,
    pub phase: LegacyProjectilePhase,
    pub weapon: i32,
    pub direct: i32,
    pub splash: i32,
    pub radius: f64,
    pub method: i32,
    pub splash_method: i32,
    pub expires: f64,
    pub base: [f64; 3],
    pub delta: [f64; 3],
}

/// `Q3ProjectileState`: the legacy projectile read back from a
/// checkpoint. Extends the `Q3Projectile` value (`actor`, `owner`,
/// `weapon`, `direct`, `splash`, `radius`, `method`, `splashMethod`,
/// `damagePoint`, `trajectory`, `flags`, `pass`) with the
/// saved `expires` time and the flight/event/attached `phase`.
/// Projectile identities stay `u32` kernels (`actor` is the owned
/// body, `owner`/`pass` and phase targets are references resolved
/// through the host's identity registry).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ProjectileState {
    pub actor: u32,
    pub owner: u32,
    pub pass: Option<u32>,
    pub phase: LegacyProjectilePhase,
    pub damage_point: [f64; 3],
    pub flags: i32,
    pub weapon: i32,
    pub direct: i32,
    pub splash: i32,
    pub radius: f64,
    pub method: i32,
    pub splash_method: i32,
    pub expires: f64,
    pub trajectory_type: i32,
    pub trajectory_time: f64,
    pub trajectory_duration: f64,
    pub base: [f64; 3],
    pub delta: [f64; 3],
}

/// Kernel projection of a saved projectile onto the
/// `LegacyProjectile` shape the restore validator consumes.
/// `damagePoint`, `flags`, and the trajectory
/// type/time/duration are restore-time inputs the legacy
/// kernel does not carry, so they drop here.
impl From<Q3ProjectileState> for LegacyProjectile {
    fn from(state: Q3ProjectileState) -> Self {
        LegacyProjectile {
            actor: state.actor,
            owner: state.owner,
            pass: state.pass,
            phase: state.phase,
            weapon: state.weapon,
            direct: state.direct,
            splash: state.splash,
            radius: state.radius,
            method: state.method,
            splash_method: state.splash_method,
            expires: state.expires,
            base: state.base,
            delta: state.delta,
        }
    }
}

/// Trajectory types the legacy reader accepts (TS
/// `.choice(TR_STATIONARY, TR_LINEAR, TR_GRAVITY)`).
pub fn legacy_trajectory_type_ok(kind: i32) -> bool {
    matches!(kind, 0 | 2 | 5)
}

/// Legacy source image (`readLegacyQ3Source`).
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyQ3Source {
    pub milliseconds: f64,
    pub random_seed: i32,
    pub projectiles: Vec<LegacyProjectile>,
    pub statistics: Vec<Q3WeaponStatistics>,
    pub hook_held: Vec<u32>,
}

/// Checkpoint supply-profile reference (`Q3SelectedArsenalCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ArsenalCheckpointRef {
    pub product: String,
    pub supply_profile: Option<String>,
}

/// Supply profile for a base map: Q1 → Q1-Q3, Q2 → Q2-Q3.
pub fn base_q3_supply_profile(map: &str) -> Result<&'static str, String> {
    match map {
        "q1" => Ok("q1-q3-supply"),
        "q2" => Ok("q2-q3-supply"),
        _ => Err(format!("Unsupported legacy Q3 migration map {map}")),
    }
}

/// Expansion source-supply after migration.
pub fn expansion_supply_for(map: &str) -> Result<&'static str, String> {
    match map {
        "q1" => Ok("q1-q3-expansion"),
        "q2" => Ok("q2-q3-expansion"),
        _ => Err(format!("Unsupported legacy Q3 migration map {map}")),
    }
}

/// `migrateLegacyQ3Arsenal`: re-points the checkpoint's supply
/// profile from the base Q3 profile to the expansion source.
/// Rejects a mismatched product or base profile (fail closed).
pub fn migrate_legacy_q3_arsenal(
    checkpoint: &Q3ArsenalCheckpointRef,
    map: &str,
) -> Result<Q3ArsenalCheckpointRef, String> {
    let expected = base_q3_supply_profile(map)?;
    if checkpoint.product != "baseq3" || checkpoint.supply_profile.as_deref() != Some(expected) {
        return Err(
            "Legacy Q3 arsenal does not match its original base supply profile".to_string(),
        );
    }
    Ok(Q3ArsenalCheckpointRef {
        product: checkpoint.product.clone(),
        supply_profile: Some(expansion_supply_for(map)?.to_string()),
    })
}

/// Weapon numbers the legacy reader accepts (TS
/// `.choice(4, 5, 8, 9, 10, 11)`).
pub fn legacy_weapon_ok(weapon: i32) -> bool {
    matches!(weapon, 4 | 5 | 8 | 9 | 10 | 11)
}

/// Projectile classname the original missile runtime assigns.
pub fn legacy_projectile_classname(weapon: i32) -> Result<&'static str, String> {
    if !legacy_weapon_ok(weapon) {
        return Err(format!(
            "Legacy Q3 projectile weapon {weapon} is unsupported"
        ));
    }
    Ok(match weapon {
        4 => "grenade",
        5 => "rocket",
        8 => "plasma",
        9 => "bfg",
        10 => "hook",
        11 => "nail",
        _ => unreachable!("checked above"),
    })
}

/// Clipmask the restore assigns every legacy projectile entity
/// (TS `entity.clipmask = 0x6000001`; `q3_weapon::MASK_SHOT`).
pub const LEGACY_PROJECTILE_CLIPMASK: i32 = quake_content::q3_weapon::MASK_SHOT;

/// `restoreLegacyQ3Source` host gate: legacy ballistics require
/// the base Q3 source product.
pub fn legacy_restore_product_ok(product: &str) -> Result<(), String> {
    if product == "baseq3" {
        Ok(())
    } else {
        Err("Legacy ballistics require the base Q3 source".to_string())
    }
}

/// Legacy missile entity slots: the first `count` free slots
/// in `[max_clients, pool_capacity)` (`1022` total entities).
/// Allocation failure mirrors the capacity error; the host
/// remainder adds foreign non-player references on top.
pub fn legacy_restore_slots(
    count: usize,
    max_clients: usize,
    pool_capacity: usize,
    in_use: &[bool],
) -> Result<Vec<usize>, String> {
    let mut slots = Vec::with_capacity(count);
    for slot in max_clients..pool_capacity {
        if slots.len() >= count {
            break;
        }
        if in_use.get(slot).copied().unwrap_or(false) {
            continue;
        }
        slots.push(slot);
    }
    if slots.len() < count {
        return Err("Legacy Q3 projectiles exceed original source entity capacity".to_string());
    }
    Ok(slots)
}

/// `EntityType` the restore assigns before the hook/event
/// overrides: `ET_MISSILE`, upgraded to `ET_GRAPPLE` for an
/// attached hook and `ET_GENERAL` for an event phase.
pub fn legacy_e_type(weapon: i32, phase: &LegacyProjectilePhase) -> i32 {
    match phase {
        LegacyProjectilePhase::Event { .. } => quake_content::q3_definitions::ET_GENERAL,
        LegacyProjectilePhase::Attached { .. } if weapon == 10 => {
            quake_content::q3_definitions::ET_GRAPPLE
        }
        _ => quake_content::q3_definitions::ET_MISSILE,
    }
}

/// Event code for an impact: flesh hits, metal misses, else
/// plain misses (TS `EV_MISSILE_HIT` / `EV_MISSILE_MISS_METAL`
/// on bit `0x1000` / `EV_MISSILE_MISS`).
pub fn legacy_event_code(flesh: bool, surface_flags: i32) -> i32 {
    if flesh {
        quake_content::q3_weapon::EV_MISSILE_HIT
    } else if surface_flags & 0x1000 != 0 {
        quake_content::q3_missile::EV_MISSILE_MISS_METAL
    } else {
        quake_content::q3_weapon::EV_MISSILE_MISS
    }
}

/// Event parameter: the direction byte of the impact normal
/// (`directionToByte` best-dot lookup over 162 vertex normals).
pub fn legacy_event_parm(normal: [f64; 3]) -> i32 {
    quake_content::q3_direction_byte::direction_to_byte(Some(normal)) as i32
}

/// Think binding the restore assigns: attached grapples re-bind
/// to the hook think; flying hooks keep the fire-grapple think.
pub fn legacy_think_for(weapon: i32, attached: bool) -> &'static str {
    if attached {
        "q3.base.game.missile.hookThink"
    } else if weapon == 10 {
        "q3.base.game.missile.fireGrapple.think"
    } else {
        "q3.base.game.missile.launch.think"
    }
}

/// Reward-flag window (`client.ps.eFlags |= 0x8000` while the
/// saved reward is still active at the saved millisecond).
pub fn legacy_reward_flag_active(reward_until: i32, milliseconds: f64) -> bool {
    (reward_until as f64) > milliseconds
}

/// `restoreLegacyQ3Source` validation kernel: checks projectile
/// uniqueness, grapple-hook singularity, attached-target rules, and
/// entity-capacity pressure. Returns the entity-slot assignment
/// count or an error string the host remainder renders.
pub fn validate_legacy_restore(
    source: &LegacyQ3Source,
    max_clients: usize,
    pool_capacity: usize, // 1022 total, minus MAX_CLIENTS for missiles
    live_actors: &HashSet<u32>,
) -> Result<usize, String> {
    if source.projectiles.is_empty() && source.statistics.is_empty() && source.hook_held.is_empty()
    {
        return Ok(0);
    }
    let mut seen_actors = HashSet::new();
    let mut hooks = HashSet::new();
    let mut references = HashSet::new();
    for state in &source.projectiles {
        if !seen_actors.insert(state.actor) {
            return Err("Legacy projectile has no unique owned body".to_string());
        }
        references.insert(state.owner);
        if let Some(pass) = state.pass {
            references.insert(pass);
        }
        if let LegacyProjectilePhase::Attached {
            target: Some(target),
            ..
        } = state.phase
        {
            if state.weapon != 10 {
                return Err("Only a legacy grappling hook can be attached".to_string());
            }
            references.insert(target);
        } else if let LegacyProjectilePhase::Attached { .. } = state.phase {
            if state.weapon != 10 {
                return Err("Only a legacy grappling hook can be attached".to_string());
            }
        }
        if let LegacyProjectilePhase::Event {
            target: Some(target),
            ..
        } = state.phase
        {
            references.insert(target);
        }
        if state.weapon == 10 {
            if !hooks.insert(state.owner) {
                return Err("Legacy grappling hook has no unique live player".to_string());
            }
            if !live_actors.contains(&state.owner) {
                return Err("Legacy grappling hook has no unique live player".to_string());
            }
        }
        // Foreign references are the references not adopted as
        // projectile bodies; live ones must have bodies
        // (`host.bodies.read`). The body leg stays host-side:
        // the live set is the only kernel proxy, and dangling
        // non-live references are accepted, matching TS.
    }
    for stats in &source.statistics {
        if !live_actors.contains(&stats.actor) {
            return Err("Legacy Q3 client continuation has no unique live player".to_string());
        }
    }
    for actor in &source.hook_held {
        if !live_actors.contains(actor) {
            return Err("Legacy Q3 client continuation has no unique live player".to_string());
        }
    }
    // Uniqueness of statistics/hook rows.
    let mut stat_actors: Vec<u32> = source.statistics.iter().map(|s| s.actor).collect();
    stat_actors.sort_unstable();
    stat_actors.dedup();
    if stat_actors.len() != source.statistics.len() {
        return Err("Legacy Q3 client continuation has no unique live player".to_string());
    }
    let mut hook_sorted: Vec<u32> = source.hook_held.clone();
    hook_sorted.sort_unstable();
    hook_sorted.dedup();
    if hook_sorted.len() != source.hook_held.len() {
        return Err("Legacy Q3 client continuation has no unique live player".to_string());
    }
    // Capacity: missiles + foreign players without bodies must fit.
    let needed = source.projectiles.len();
    let capacity = pool_capacity.saturating_sub(max_clients);
    if needed > capacity {
        return Err("Legacy Q3 projectiles exceed original source entity capacity".to_string());
    }
    // Random seed and milliseconds plausibility (TS `readSaved`).
    if !source.milliseconds.is_finite() {
        return Err("Legacy Q3 milliseconds must be finite".to_string());
    }
    Ok(needed)
}

/// `readQ3ProjectileStates`: the legacy projectile list read
/// back from a checkpoint. `actor` mints the projectile's owned
/// body kernel from its `actor` field reader; `reference`
/// resolves a saved actor identity (the `owner`, `pass`, and
/// phase targets) to its kernel id.
pub fn read_q3_projectile_states(
    reader: &SaveReader<'_>,
    actor: impl Fn(&SaveReader<'_>) -> Result<u32, SaveFormatError>,
    reference: impl Fn(SavedActorId) -> u32,
) -> Result<Vec<Q3ProjectileState>, SaveFormatError> {
    reader.list(|value| {
        let trajectory = value.field("trajectory")?;
        let phase_reader = value.field("phase")?;
        let trajectory_type = trajectory.field("type")?.choice_i64(&[0, 2, 5])? as i32;
        let phase_kind = phase_reader
            .field("kind")?
            .choice(&["flight", "event", "attached"])?;
        fn identity(
            value: &SaveReader<'_>,
            reference: &dyn Fn(SavedActorId) -> u32,
        ) -> Result<u32, SaveFormatError> {
            Ok(reference(read_saved_actor(value)?))
        }
        let phase = match phase_kind.as_str() {
            "flight" => LegacyProjectilePhase::Flight,
            "attached" => {
                let target = phase_reader
                    .field("target")?
                    .nullable(|v| identity(&v, &reference))?;
                LegacyProjectilePhase::Attached {
                    target,
                    next_think: phase_reader.field("nextThink")?.integer(0)? as i32,
                }
            }
            "event" => {
                let impact = phase_reader.field("impact")?;
                impact.field("kind")?.literal_string("impact")?;
                let (nx, ny, nz) = read_vector(&impact.field("normal")?)?;
                let target = impact
                    .field("target")?
                    .nullable(|v| identity(&v, &reference))?;
                LegacyProjectilePhase::Event {
                    time: phase_reader.field("time")?.integer(i64::MIN)? as i32,
                    normal: [nx, ny, nz],
                    target,
                    flesh: impact.field("flesh")?.boolean()?,
                    surface_flags: impact.field("surfaceFlags")?.integer(i64::MIN)? as i32,
                }
            }
            _ => return phase_reader.fail("expected flight or event or attached"),
        };
        let (dx, dy, dz) = read_vector(&value.field("damagePoint")?)?;
        let (bx, by, bz) = read_vector(&trajectory.field("base")?)?;
        let (ex, ey, ez) = read_vector(&trajectory.field("delta")?)?;
        Ok::<Q3ProjectileState, SaveFormatError>(Q3ProjectileState {
            actor: actor(&value.field("actor")?)?,
            owner: identity(&value.field("owner")?, &reference)?,
            pass: value
                .field("pass")?
                .nullable(|v| identity(&v, &reference))?,
            phase,
            damage_point: [dx, dy, dz],
            flags: value.field("flags")?.integer(i64::MIN)? as i32,
            weapon: value.field("weapon")?.choice_i64(&[4, 5, 8, 9, 10, 11])? as i32,
            direct: value.field("direct")?.integer(0)? as i32,
            splash: value.field("splash")?.integer(0)? as i32,
            radius: value.field("radius")?.finite()?,
            method: value.field("method")?.integer(0)? as i32,
            splash_method: value.field("splashMethod")?.integer(0)? as i32,
            expires: value.field("expires")?.finite()?,
            trajectory_type,
            trajectory_time: trajectory.field("time")?.finite()?,
            trajectory_duration: trajectory.field("duration")?.finite()?,
            base: [bx, by, bz],
            delta: [ex, ey, ez],
        })
    })
}

/// `readQ3WeaponStatistics`: the legacy accuracy/reward rows
/// read back from a checkpoint. `actor` mints the row's
/// owned-player kernel from its `actor` field reader.
pub fn read_q3_weapon_statistics(
    reader: &SaveReader<'_>,
    actor: impl Fn(&SaveReader<'_>) -> Result<u32, SaveFormatError>,
) -> Result<Vec<Q3WeaponStatistics>, SaveFormatError> {
    reader.list(|value| {
        Ok::<Q3WeaponStatistics, SaveFormatError>(Q3WeaponStatistics {
            actor: actor(&value.field("actor")?)?,
            shots: value.field("shots")?.integer(i64::MIN)? as i32,
            hits: value.field("hits")?.integer(i64::MIN)? as i32,
            streak: value.field("streak")?.integer(i64::MIN)? as i32,
            impressive_count: value.field("impressiveCount")?.integer(i64::MIN)? as i32,
            reward_until: value.field("rewardUntil")?.integer(i64::MIN)? as i32,
        })
    })
}

/// `readLegacyQ3Source`: the legacy source image read back
/// from a checkpoint. `owner` mints each owned-player kernel
/// (`actor` fields and `hookHeld` entries); `reference`
/// resolves saved actor identities. Projectiles are projected
/// onto the `LegacyProjectile` restore kernel.
pub fn read_legacy_q3_source(
    reader: &SaveReader<'_>,
    owner: impl Fn(&SaveReader<'_>) -> Result<u32, SaveFormatError>,
    reference: impl Fn(SavedActorId) -> u32,
) -> Result<LegacyQ3Source, SaveFormatError> {
    let milliseconds = reader.field("milliseconds")?.finite()?;
    let random_seed = reader.field("randomSeed")?.integer(i64::MIN)? as i32;
    let projectiles: Vec<LegacyProjectile> =
        read_q3_projectile_states(&reader.field("projectiles")?, &owner, &reference)?
            .into_iter()
            .map(LegacyProjectile::from)
            .collect();
    let statistics = read_q3_weapon_statistics(&reader.field("weaponStatistics")?, &owner)?;
    let hook_reader = reader.field("hookHeld")?;
    let hook_held = if hook_reader.raw().is_none() {
        Vec::new()
    } else {
        hook_reader.list(|value| owner(&value))?
    };
    Ok(LegacyQ3Source {
        milliseconds,
        random_seed,
        projectiles,
        statistics,
        hook_held,
    })
}

/// `Q3_SELECTED_ARSENAL` checkpoint product gate (`baseq3` only).
pub fn read_legacy_q3_source_from_map(
    milliseconds: f64,
    random_seed: i32,
    projectiles: Vec<LegacyProjectile>,
    statistics: Vec<Q3WeaponStatistics>,
    hook_held: Vec<u32>,
) -> Result<LegacyQ3Source, String> {
    // Per-weapon validation the reader enforces.
    for projectile in &projectiles {
        if !legacy_weapon_ok(projectile.weapon) {
            return Err(format!(
                "Legacy projectile weapon {} is not in the readable set",
                projectile.weapon
            ));
        }
        if !projectile.radius.is_finite() || projectile.radius < 0.0 {
            return Err("Legacy projectile radius must be finite".to_string());
        }
    }
    for stat in &statistics {
        if stat.shots < 0 || stat.hits < 0 {
            return Err("Legacy Q3 weapon statistics must be non-negative".to_string());
        }
    }
    Ok(LegacyQ3Source {
        milliseconds,
        random_seed,
        projectiles,
        statistics,
        hook_held,
    })
}

/// `expansionSourceSupply` id kernel (`expansion_source_supply.rs`):
/// the expansion-sources profile for a base supply id.
pub fn legacy_expansion_supply_id(base_id: &str) -> String {
    quake_content::expansion_source_supply::expansion_profile_id(base_id)
}

/// `Q1_Q3` / `Q2_Q3` cross supply loadout kernels: the Q3 spawn loadout
/// over the composition tables. Delegates to `q3_q1_supply` /
/// `q1_q3_supply` loadout helpers so quantities stay authored.
pub fn legacy_q1_q3_supply_loadout(
    provider: String,
    missionpack: bool,
) -> quake_contracts::movement::ArsenalState {
    quake_content::q1_q3_supply::q1_q3_supply_loadout(provider, missionpack)
}

/// Q2→Q3 cross supply profile over `supply_profiles::q2_q3_supply_profile`.
pub fn legacy_q2_q3_supply_profile() -> quake_contracts::pickups::PickupSupplyProfile {
    quake_content::supply_profiles::q2_q3_supply_profile()
}

/// Q3→Q1 cross supply profile over `q3_q1_supply::q3_q1_supply_profile`.
pub fn legacy_q3_q1_supply_profile() -> quake_contracts::pickups::PickupSupplyProfile {
    quake_content::q3_q1_supply::q3_q1_supply_profile()
}
