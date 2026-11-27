// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 mission-pack item kernels. Pure core of
//! `src/content/q2/missionpacks/items.ts`: ammo definitions, weapon
//! names, substitution, deathmatch removal, respawns, and pack ceilings.

use std::collections::HashMap;

use crate::q2_checkpoint::SavedActor;
use crate::q2_missionpack_state::ActorId;

/// Xatrix ammo (classname, name, icon, model, quantity, capacity, weapon-ammo).
pub const XATRIX_AMMO: [(&str, &str, &str, &str, i32, i32, bool); 3] = [
    (
        "ammo_magslug",
        "Mag Slug",
        "a_mslugs",
        "models/objects/ammo/tris.md2",
        10,
        50,
        false,
    ),
    (
        "ammo_trap",
        "Trap",
        "a_trap",
        "models/weapons/g_trap/tris.md2",
        1,
        5,
        true,
    ),
    (
        "key_green_key",
        "Green Key",
        "k_green",
        "models/items/keys/green_key/tris.md2",
        0,
        0,
        false,
    ),
];

/// Rogue ammo (classname, name, icon, model, quantity, capacity, weapon-ammo).
pub const ROGUE_AMMO: [(&str, &str, &str, &str, i32, i32, bool); 6] = [
    (
        "ammo_flechettes",
        "Flechettes",
        "a_flechettes",
        "models/ammo/am_flechette/tris.md2",
        50,
        200,
        false,
    ),
    (
        "ammo_prox",
        "Prox",
        "a_prox",
        "models/ammo/am_prox/tris.md2",
        5,
        50,
        false,
    ),
    (
        "ammo_tesla",
        "Tesla",
        "a_tesla",
        "models/ammo/am_tesl/tris.md2",
        3,
        5,
        true,
    ),
    (
        "ammo_disruptor",
        "Rounds",
        "a_disruptor",
        "models/ammo/am_disr/tris.md2",
        3,
        12,
        false,
    ),
    (
        "key_nuke_container",
        "Antimatter Pod",
        "i_contain",
        "models/weapons/g_nuke/tris.md2",
        0,
        0,
        false,
    ),
    (
        "key_nuke",
        "Antimatter Bomb",
        "i_nuke",
        "models/weapons/g_nuke/tris.md2",
        0,
        0,
        false,
    ),
];

/// Weapon display names/icons.
pub const WEAPON_NAMES: [(&str, &str, &str); 7] = [
    ("ionripper", "Ionripper", "w_ripper"),
    ("phalanx", "Phalanx", "w_phallanx"),
    ("etf_rifle", "ETF Rifle", "w_etf_rifle"),
    ("heatbeam", "Plasma Beam", "w_heatbeam"),
    ("chainfist", "Chainfist", "w_chainfist"),
    ("disintegrator", "Disruptor", "w_disintegrator"),
    ("proxlauncher", "Prox Launcher", "w_proxlaunch"),
];

/// Weapon display name lookup.
/// Mirrors `q2MissionWeaponDisplayName` in `items.ts`: first the
/// `names` map, then the ammo tables (`ammo_<name>`), else `null`.
pub fn weapon_display_name(name: &str) -> Option<&'static str> {
    if let Some((_, display, _)) = WEAPON_NAMES.iter().find(|(weapon, _, _)| *weapon == name) {
        return Some(*display);
    }
    let ammo_classname = format!("ammo_{name}");
    for &(classname, display, _, _, _, _, _) in XATRIX_AMMO.iter().chain(ROGUE_AMMO.iter()) {
        if classname == ammo_classname {
            return Some(display);
        }
    }
    None
}

/// Weapon icon lookup.
pub fn weapon_icon(name: &str) -> Option<&'static str> {
    WEAPON_NAMES
        .iter()
        .find(|(weapon, _, _)| *weapon == name)
        .map(|(_, _, icon)| *icon)
}

/// `rereleaseCapacity` in `missionpacks/items.ts`: ammo capacity under
/// the rerelease edition (`kind_ammo` selects ammo entries).
pub fn rerelease_capacity(classname: &str, capacity: i32, kind_ammo: bool, rerelease: bool) -> i32 {
    if rerelease && kind_ammo {
        if let Some(limits) = crate::q2_items::rerelease_ammo_limits(classname) {
            return limits.capacity;
        }
    }
    capacity
}

/// Mission pack selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionPack {
    Xatrix,
    Rogue,
}

fn mission_ammo(
    pack: MissionPack,
) -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    i32,
    i32,
    bool,
)] {
    match pack {
        MissionPack::Xatrix => &XATRIX_AMMO,
        MissionPack::Rogue => &ROGUE_AMMO,
    }
}

fn is_ammo_kind(classname: &str) -> bool {
    !classname.starts_with("key_")
}

/// `q2MissionWeaponInventory`.
pub fn mission_weapon_inventory(pack: MissionPack, rerelease: bool) -> Vec<(String, i32)> {
    let mut out = Vec::new();
    for &(classname, _, _, _, _, capacity, _) in mission_ammo(pack) {
        if is_ammo_kind(classname) {
            out.push((
                format!("q2:{classname}"),
                rerelease_capacity(classname, capacity, true, rerelease),
            ));
        }
    }
    let weapons: &[crate::q2_missionpack_weapons::WeaponFrames] = match pack {
        MissionPack::Xatrix => crate::q2_missionpack_weapons::XATRIX_WEAPONS,
        MissionPack::Rogue => crate::q2_missionpack_weapons::ROGUE_WEAPONS,
    };
    for weapon in weapons {
        if weapon.ammo != Some(weapon.item) {
            out.push((weapon.item.to_string(), 1));
        }
    }
    out
}

/// `q2MissionWeaponIcons`.
pub fn mission_weapon_icons() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for pack in [MissionPack::Xatrix, MissionPack::Rogue] {
        for &(classname, _, icon, _, _, _, _) in mission_ammo(pack) {
            if is_ammo_kind(classname) {
                out.push((format!("q2:{classname}"), icon.to_string()));
            }
        }
    }
    for pack in [MissionPack::Xatrix, MissionPack::Rogue] {
        let weapons: &[crate::q2_missionpack_weapons::WeaponFrames] = match pack {
            MissionPack::Xatrix => crate::q2_missionpack_weapons::XATRIX_WEAPONS,
            MissionPack::Rogue => crate::q2_missionpack_weapons::ROGUE_WEAPONS,
        };
        for weapon in weapons {
            if let Some(icon) = weapon_icon(weapon.name) {
                out.push((weapon.item.to_string(), icon.to_string()));
            }
        }
    }
    out
}

/// Rerelease quantity override.
pub fn rerelease_quantity(classname: &str) -> Option<i32> {
    match classname {
        "ammo_tesla" | "ammo_disruptor" => Some(3),
        _ => None,
    }
}

/// Quadfire descriptor substitution: 0.2 hunter, 0.6 vengeance, else defender.
pub fn quadfire_descriptor(random: f64) -> &'static str {
    if random < 0.2 {
        "item_sphere_hunter"
    } else if random < 0.6 {
        "item_sphere_vengeance"
    } else {
        "item_sphere_defender"
    }
}

/// Rogue/rogue-classic rename table.
pub fn renamed_classname(classname: &str, rogue: bool, rerelease: bool) -> String {
    if rogue || rerelease {
        match classname {
            "weapon_nailgun" => return "weapon_etf_rifle".to_string(),
            "ammo_nails" => return "ammo_flechettes".to_string(),
            "weapon_heatbeam" => return "weapon_plasmabeam".to_string(),
            _ => {}
        }
    }
    classname.to_string()
}

/// Classic-rogue descriptor remap.
pub fn classic_rogue_descriptor(classname: &str) -> String {
    match classname {
        "ammo_magslug" => "ammo_flechettes".to_string(),
        "ammo_trap" => "weapon_proxlauncher".to_string(),
        "weapon_boomer" => "weapon_etf_rifle".to_string(),
        "weapon_phalanx" => "weapon_plasmabeam".to_string(),
        _ => classname.to_string(),
    }
}

/// Deathmatch removal: foodcube (1), power/sphere/dopple (2), rogue
/// prox/tesla (0x20000), nuke (0x80000), spheres (0x100000).
pub fn deathmatch_removed(
    flags: i32,
    classname: &str,
    power: bool,
    sphere: bool,
    rogue: bool,
) -> bool {
    if (flags & 1) != 0 && classname == "item_foodcube" {
        return true;
    }
    if (flags & 2) != 0 && (power || sphere || classname == "item_doppleganger") {
        return true;
    }
    if rogue {
        if (flags & 0x20000) != 0 && (classname == "ammo_prox" || classname == "ammo_tesla") {
            return true;
        }
        if (flags & 0x80000) != 0 && classname == "ammo_nuke" {
            return true;
        }
        if (flags & 0x100000) != 0 && sphere {
            return true;
        }
    }
    false
}

/// Classic-rogue removal: disruptor/disintegrator always; nuke, dopple,
/// and two spheres outside deathmatch.
pub fn classic_rogue_removed(classname: &str) -> bool {
    matches!(
        classname,
        "ammo_disruptor"
            | "weapon_disintegrator"
            | "ammo_nuke"
            | "item_doppleganger"
            | "item_sphere_hunter"
            | "item_sphere_vengeance"
    )
}

/// Respawn times by classname.
pub fn respawn_time(classname: &str) -> Option<i32> {
    match classname {
        "item_quadfire" => Some(60),
        "item_double" => Some(60),
        "item_ir_goggles" => Some(60),
        "item_foodcube" => Some(0),
        "item_compass" => Some(60),
        "item_doppleganger" => Some(90),
        "ammo_nuke" => Some(300),
        "item_sphere_hunter" => Some(120),
        "item_sphere_defender" | "item_sphere_vengeance" => Some(60),
        _ => None,
    }
}

/// Power-item respawn (all `power()` items use 60 in `items.ts`).
pub const POWER_RESPAWN: i32 = 60;

/// Correct power respawn (quadfire/double/ir all respawn 60).
pub fn power_respawn_time(classname: &str) -> Option<i32> {
    match classname {
        "item_quadfire" | "item_double" | "item_ir_goggles" => Some(POWER_RESPAWN),
        _ => None,
    }
}

/// Ammo pack ceilings and gives: (classname, full ceiling, empty ceiling, give).
pub const PACK_AMMO: [(&str, i32, i32, i32); 3] = [
    ("ammo_magslug", 100, 75, 10),
    ("ammo_flechettes", 200, 250, 50),
    ("ammo_disruptor", 200, 150, 15),
];

/// `q2MissionAmmoPackCapacity` in `missionpacks/items.ts`: the
/// bandolier/pack ceiling under the rerelease edition, else the classic
/// value. (Nullish fallback, not a max with the classic value.)
pub fn q2_mission_ammo_pack_capacity(
    classname: &str,
    full: bool,
    rerelease: bool,
    classic: i32,
) -> i32 {
    if !rerelease {
        return classic;
    }
    match crate::q2_items::rerelease_ammo_limits(classname) {
        Some(limits) => (if full { limits.pack } else { limits.bandolier }).unwrap_or(classic),
        None => classic,
    }
}

/// Pack ceiling for a classname (falls back to the classic value).
pub fn pack_ceiling(
    _classname: &str,
    full: bool,
    classic: i32,
    rerelease: Option<(i32, i32)>,
) -> i32 {
    match rerelease {
        Some((pack, bandolier)) => {
            if full {
                pack
            } else {
                bandolier
            }
        }
        None => classic,
    }
}

/// Nuke multiplier: 4 with quad, 2 with unstacked double.
pub fn nuke_multiplier(quad: bool, double: bool, no_stack_double: bool) -> i32 {
    (if quad { 4 } else { 1 })
        * (if double && !(quad && no_stack_double) {
            2
        } else {
            1
        })
}

/// Skill pickup limit: skill 1 blocks at 2, skill 2+ at 1.
pub fn skill_blocked(skill: i32, count: i32) -> bool {
    (skill == 1 && count >= 2) || (skill >= 2 && count >= 1)
}

/// Power durations.
pub const POWER_DURATION: i32 = 30;
/// IR power duration.
pub const IR_DURATION: i32 = 60;
/// Quadfire dropped timeout flag.
pub const DROPPED_QUADFIRE: i32 = 0x20000;

// ---------------------------------------------------------------------------
// Live dispatch: `Q2MissionPackItems::spawn` registration order. The
// host owns shared-item definition lookup; this layer mirrors the
// fail-closed removals and descriptor remaps over the kernels above.
// ---------------------------------------------------------------------------

/// Outcome of missionpack item spawn dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemSpawn {
    /// Spawned (host calls shared `spawnItem` with the descriptor).
    Spawned,
    /// Removed in-spawn (deathmatch / classic-rogue gates).
    Removed,
    /// Unknown descriptor (host falls through, `false`).
    Unknown,
}

/// Power/sphere test for the deathmatch removal gate (TS `spawn`).
pub fn is_power_or_sphere(_classname: &str, descriptor: &str, classic_rogue: bool) -> (bool, bool) {
    let sphere = descriptor.starts_with("item_sphere_");
    let power = descriptor == "item_quadfire"
        || descriptor == "item_double"
        || descriptor == "item_ir_goggles"
        || (descriptor == "item_compass" && classic_rogue);
    (power, sphere)
}

/// Missionpack item spawn dispatch (`Q2MissionPackItems::spawn`).
///
/// `pack` selects the source pack; `rerelease` selects the edition;
/// `classic_rogue` is `pack == rogue && !rerelease`. Unknown classnames
/// (not in either ammo table nor descriptor remaps) return Unknown.
pub fn mission_item_spawn(
    classname: &str,
    pack: MissionPack,
    rerelease: bool,
    deathmatch: bool,
    flags: i32,
    spawnflags: i32,
    descriptor_known: bool,
) -> ItemSpawn {
    let classic_rogue = pack == MissionPack::Rogue && !rerelease;
    let renamed = renamed_classname(classname, pack == MissionPack::Rogue, rerelease);
    let descriptor = if classic_rogue {
        classic_rogue_descriptor(&renamed)
    } else {
        renamed.clone()
    };
    if !descriptor_known {
        return ItemSpawn::Unknown;
    }
    let (power, sphere) = is_power_or_sphere(classname, &descriptor, classic_rogue);
    let deathmatch_removed_gate = deathmatch
        && (((flags & 1) != 0 && renamed == "item_foodcube")
            || ((flags & 2) != 0 && (power || sphere || renamed == "item_doppleganger"))
            || (pack == MissionPack::Rogue
                && (((flags & 0x20000) != 0
                    && (renamed == "ammo_prox" || renamed == "ammo_tesla"))
                    || ((flags & 0x80000) != 0 && renamed == "ammo_nuke")
                    || ((flags & 0x100000) != 0 && sphere))));
    let classic_removed = classic_rogue
        && (renamed == "ammo_disruptor"
            || renamed == "weapon_disintegrator"
            || (!deathmatch
                && (descriptor == "ammo_nuke"
                    || descriptor == "item_doppleganger"
                    || descriptor == "item_sphere_hunter"
                    || descriptor == "item_sphere_vengeance")));
    if deathmatch_removed_gate || classic_removed {
        return ItemSpawn::Removed;
    }
    // Classic-rogue spawnflag clamp (`spawnflags = 0` when > 1, except
    // `key_power_cube`) is host-owned; dispatch treats all survivors as
    // spawned (foodcube's `foodcube` rename and 0x10000 bit are host-side).
    let _ = spawnflags;
    ItemSpawn::Spawned
}

/// `key_power_cube` is exempt from the classic-rogue spawnflag clamp.
pub fn power_cube_exempt(classname: &str) -> bool {
    classname == "key_power_cube"
}

// ---------------------------------------------------------------------------
// Live pickup / powerup / respawn / checkpoint (`items.ts`
// `Q2MissionPackItems`).
// ---------------------------------------------------------------------------

/// Per-actor power expiry (`Q2MissionPackPowerups`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MissionPackPowerups {
    pub quad_fire_until: f64,
    pub double_until: f64,
    pub ir_until: f64,
}

impl MissionPackPowerups {
    pub fn get(&self, kind: PowerKind) -> f64 {
        match kind {
            PowerKind::QuadFire => self.quad_fire_until,
            PowerKind::Double => self.double_until,
            PowerKind::Ir => self.ir_until,
        }
    }
    pub fn set(&mut self, kind: PowerKind, value: f64) {
        match kind {
            PowerKind::QuadFire => self.quad_fire_until = value,
            PowerKind::Double => self.double_until = value,
            PowerKind::Ir => self.ir_until = value,
        }
    }
}

/// Power kind (`power()` field: quadFireUntil / doubleUntil / irUntil).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerKind {
    QuadFire,
    Double,
    Ir,
}

impl PowerKind {
    pub fn classname(self) -> &'static str {
        match self {
            PowerKind::QuadFire => "item_quadfire",
            PowerKind::Double => "item_double",
            PowerKind::Ir => "item_ir_goggles",
        }
    }
    pub fn field(self) -> &'static str {
        match self {
            PowerKind::QuadFire => "quadFireUntil",
            PowerKind::Double => "doubleUntil",
            PowerKind::Ir => "irUntil",
        }
    }
    pub fn sound(self) -> &'static str {
        match self {
            PowerKind::QuadFire => "items/quadfire1.wav",
            PowerKind::Double => "misc/ddamage1.wav",
            PowerKind::Ir => "misc/ir_start.wav",
        }
    }
}

/// Power duration (quadfire/double 30, ir 60).
pub fn power_duration(kind: PowerKind) -> f64 {
    match kind {
        PowerKind::QuadFire | PowerKind::Double => 30.0,
        PowerKind::Ir => 60.0,
    }
}

/// Parse a power classname.
pub fn power_kind(classname: &str) -> Option<PowerKind> {
    match classname {
        "item_quadfire" => Some(PowerKind::QuadFire),
        "item_double" => Some(PowerKind::Double),
        "item_ir_goggles" => Some(PowerKind::Ir),
        _ => None,
    }
}

/// Dropped quadfire flag (`entity.spawnflags & 0x20000`).
pub fn is_dropped_quadfire(kind: PowerKind, spawnflags: i32) -> bool {
    kind == PowerKind::QuadFire && (spawnflags & DROPPED_QUADFIRE) != 0
}

/// `power()` use: `max(now, current) + timeout`.
pub fn power_use_expiry(now: f64, current: f64, timeout: f64) -> f64 {
    now.max(current) + timeout
}

/// `power()` use default timeout is the kind duration.
pub fn power_use_default(now: f64, current: f64, kind: PowerKind) -> f64 {
    power_use_expiry(now, current, power_duration(kind))
}

/// Dropped timeout: remaining until `nextThink` (clamped at 0).
pub fn dropped_power_timeout(next_think: Option<f64>, now: f64, kind: PowerKind) -> f64 {
    let default = power_duration(kind);
    next_think.map_or(default, |t| (t - now).max(0.0))
}

/// `power()` automatic use on pickup: deathmatch flag 16 or dropped quadfire.
pub fn power_auto_use(kind: PowerKind, spawnflags: i32, deathmatch_flags: i32) -> bool {
    (deathmatch_flags & 16) != 0 || is_dropped_quadfire(kind, spawnflags)
}

/// `input()` merge: max of input timers with missionpack powers.
pub fn power_input_merge(
    input_quad: f64,
    input_double: f64,
    powers: &MissionPackPowerups,
) -> (f64, f64) {
    (
        input_quad.max(powers.quad_fire_until),
        input_double.max(powers.double_until),
    )
}

/// Nuke active check `max(powers.doubleUntil, input.doubleUntil) > now`.
pub fn nuke_double_active(powers_double: f64, input_double: f64, now: f64) -> bool {
    powers_double.max(input_double) > now
}

/// IR effect emitted on `irUntil` use.
pub fn ir_emits(kind: PowerKind) -> bool {
    kind == PowerKind::Ir
}

/// Sphere ↔ kind parsing (`item_sphere_<kind>`).
pub fn sphere_kind(classname: &str) -> Option<&'static str> {
    match classname {
        "item_sphere_defender" => Some("defender"),
        "item_sphere_hunter" => Some("hunter"),
        "item_sphere_vengeance" => Some("vengeance"),
        _ => None,
    }
}

/// Sphere respawn (hunter 120, else 60).
pub fn sphere_respawn(kind: &str) -> Option<i32> {
    match kind {
        "hunter" => Some(120),
        "defender" | "vengeance" => Some(60),
        _ => None,
    }
}

/// Sphere classnames list (`["defender","hunter","vengeance"]`).
pub const SPHERE_KINDS: &[&str] = &["defender", "hunter", "vengeance"];

/// Sphere item id.
pub fn sphere_item(kind: &str) -> String {
    format!("q2:item_sphere_{kind}")
}

/// Sphere pickup gate: no owned sphere, skill limit, and `give > 0`.
pub fn sphere_pickup_allowed(skill: i32, count: i32, owned: bool, give_ok: bool) -> bool {
    !owned && !skill_blocked(skill, count) && give_ok
}

/// Sphere auto-use: deathmatch flag 16.
pub fn sphere_auto_use(deathmatch: bool, flags: i32) -> bool {
    deathmatch && (flags & 16) != 0
}

/// Sphere `use` gate: entity present, no owned sphere, `consume == true`.
pub fn sphere_use_allowed(entity_present: bool, owned: bool, consume_ok: bool) -> bool {
    entity_present && !owned && consume_ok
}

/// Foodcube pickup: `health + count` (health must be present).
pub fn foodcube_health(health: Option<f64>, count: i32) -> Option<f64> {
    health.map(|h| h + count as f64)
}

/// Foodcube spawn flags and classname after spawn (`g_xatrix_items.cpp`: keeps `"item_foodcube"`).
pub fn foodcube_spawn(spawnflags: i32) -> (i32, &'static str) {
    (spawnflags | 0x10000, "item_foodcube")
}

/// Rerelease `item_foodcube` count-tiered pickup sound (`g_xatrix_items.cpp`).
pub fn foodcube_pickup_sound(count: i32) -> &'static str {
    if count < 10 {
        "items/s_health.wav"
    } else if count < 25 {
        "items/n_health.wav"
    } else if count < 50 {
        "items/l_health.wav"
    } else {
        "items/m_health.wav"
    }
}

/// Classic-rogue spawnflag clamp (`spawnflags = 0` when > 1, except cube).
pub fn classic_rogue_spawnflags(spawnflags: i32, classname: &str) -> i32 {
    if spawnflags > 1 && !power_cube_exempt(classname) {
        0
    } else {
        spawnflags
    }
}

/// Compass pickup: skill gate + `give > 0`.
pub fn compass_pickup_allowed(skill: i32, count: i32, give_ok: bool) -> bool {
    !skill_blocked(skill, count) && give_ok
}

/// Compass yaw: input angles else body, truncated and wrapped to 0..360.
pub fn compass_yaw(input_yaw: Option<f64>, body_yaw: f64) -> i32 {
    let mut yaw = input_yaw.unwrap_or(body_yaw).trunc() as i32;
    if yaw < 0 {
        yaw += 360;
    }
    yaw
}

/// Compass print line (`Origin: x,y,z    Dir: yaw`).
pub fn compass_text(origin: [f64; 3], yaw: i32) -> String {
    format!(
        "Origin: {:.0},{:.0},{:.0}    Dir: {}\n",
        origin[0], origin[1], origin[2], yaw
    )
}

/// Doppler pickup: deathmatch only + `give > 0`.
pub fn dopple_pickup_allowed(deathmatch: bool, give_ok: bool) -> bool {
    deathmatch && give_ok
}

/// Doppler `use` gate: owner entity present.
pub fn dopple_use_allowed(entity_present: bool) -> bool {
    entity_present
}

/// Nuke pickup: `give > 0`.
pub fn nuke_pickup_allowed(give_ok: bool) -> bool {
    give_ok
}

/// Nuke `use` gate: entity present + `consume == true`.
pub fn nuke_use_allowed(entity_present: bool, consume_ok: bool) -> bool {
    entity_present && consume_ok
}

/// Nuke multiplier over stored + input timers (mirrors `items.ts` `use`).
pub fn nuke_use_multiplier(
    quad_input: f64,
    powers: &MissionPackPowerups,
    double_input: f64,
    no_stack_double: bool,
    now: f64,
) -> i32 {
    let quad = quad_input > now;
    let double_active = nuke_double_active(powers.double_until, double_input, now);
    nuke_multiplier(quad, double_active, no_stack_double)
}

/// Ammo-pack changes (`ammoPack`): (classname, classic cap full, classic cap empty, give).
pub fn ammo_pack_classics(pack: MissionPack, full: bool) -> Vec<(&'static str, i32, i32)> {
    match pack {
        MissionPack::Xatrix => vec![(
            "ammo_magslug",
            if full { 100 } else { 75 },
            if full { 10 } else { 0 },
        )],
        MissionPack::Rogue => vec![
            (
                "ammo_flechettes",
                if full { 200 } else { 250 },
                if full { 50 } else { 0 },
            ),
            (
                "ammo_disruptor",
                if full { 200 } else { 150 },
                if full { 15 } else { 0 },
            ),
        ],
    }
}

/// Effective ammo-pack capacity under rerelease (nullish fallback).
pub fn ammo_pack_capacity(classname: &str, full: bool, rerelease: bool, classic: i32) -> i32 {
    q2_mission_ammo_pack_capacity(classname, full, rerelease, classic)
}

/// Random-respawn gate (`randomRespawn`: classic requires rogue).
pub fn random_respawn_admits(pack: MissionPack, rerelease: bool) -> bool {
    rerelease || pack == MissionPack::Rogue
}

/// Random-respawn application step (rerelease replaces in place).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RandomRespawnStep {
    /// Rerelease: `replaceItem`.
    Replace,
    /// Classic: create + move + spawn.
    Create,
}

/// Random-respawn step selector.
pub fn random_respawn_step(rerelease: bool) -> RandomRespawnStep {
    if rerelease {
        RandomRespawnStep::Replace
    } else {
        RandomRespawnStep::Create
    }
}

/// Live powers store (`Q2MissionPackItems::powers`).
#[derive(Clone, Debug, Default)]
pub struct MissionPackPowers {
    map: HashMap<ActorId, MissionPackPowerups>,
}

impl MissionPackPowers {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    /// `powerups(actor)` (zero when absent).
    pub fn powerups(&self, actor: ActorId) -> MissionPackPowerups {
        *self
            .map
            .get(&actor)
            .unwrap_or(&MissionPackPowerups::default())
    }

    /// `input()` merge for the actor.
    pub fn input_merge(&self, actor: ActorId, input_quad: f64, input_double: f64) -> (f64, f64) {
        power_input_merge(input_quad, input_double, &self.powerups(actor))
    }

    /// `power()` use application (consume already checked by host).
    pub fn power_use(
        &mut self,
        actor: ActorId,
        kind: PowerKind,
        now: f64,
        timeout: Option<f64>,
    ) -> f64 {
        let timeout = timeout.unwrap_or_else(|| power_duration(kind));
        let powers = self.map.entry(actor).or_default();
        let current = powers.get(kind);
        let expiry = power_use_expiry(now, current, timeout);
        powers.set(kind, expiry);
        expiry
    }

    /// `reset(actor)`.
    pub fn reset(&mut self, actor: ActorId) {
        self.map.remove(&actor);
    }

    /// Checkpoint capture: only live actors.
    pub fn capture(&self, is_live: impl Fn(ActorId) -> bool) -> MissionPackItemsCheckpoint {
        let mut powers = Vec::new();
        for (&actor, &state) in &self.map {
            if is_live(actor) {
                powers.push((
                    SavedActor {
                        slot: actor.0,
                        generation: actor.1,
                    },
                    state,
                ));
            }
        }
        MissionPackItemsCheckpoint { powers }
    }

    /// Checkpoint restore via actor resolution.
    pub fn restore(
        &mut self,
        checkpoint: &MissionPackItemsCheckpoint,
        resolve: impl Fn(&SavedActor) -> Option<ActorId>,
    ) {
        let mut map = HashMap::new();
        for (saved, state) in &checkpoint.powers {
            if let Some(actor) = resolve(saved) {
                map.insert(actor, *state);
            }
        }
        self.map = map;
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// Checkpoint (`Q2MissionPackItemsCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackItemsCheckpoint {
    pub powers: Vec<(SavedActor, MissionPackPowerups)>,
}

// ---------------------------------------------------------------------------
// Live spawn orchestration (`Q2MissionPackItems::spawn` with quadfire
// random + spawnflag clamp + foodcube mutation). The host owns entity
// writes (`game.remove`, `sharedItems.spawnItem`/`show`/`schedule`,
// classname/spawnflags mutation); this plan is the pure dispatch the
// host replays. `random` is `game.host.random()` and is consumed only
// when classic-rogue `item_quadfire` remaps to a sphere descriptor.
// ---------------------------------------------------------------------------

/// Full `Q2MissionPackItems::spawn` plan.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionSpawnPlan {
    /// Post-rename entity classname (`entity.classname` after the
    /// rogue/rerelease rename leg).
    pub renamed_classname: String,
    /// Descriptor passed to the shared `spawnItem`.
    pub descriptor: String,
    /// Spawnflags after the classic-rogue clamp when spawned, else
    /// the input value (removals/unknowns never clamp).
    pub spawnflags: i32,
    /// Removal/unknown/spawn gate (`mission_item_spawn` outcome).
    pub outcome: ItemSpawn,
    /// Foodcube final spawnflags (`| 0x10000`) when spawned.
    pub foodcube_spawnflags: Option<i32>,
    /// Foodcube final classname (`"foodcube"`) when spawned.
    pub foodcube_classname: Option<&'static str>,
}

/// `Q2MissionPackItems::spawn` orchestration (pure).
///
/// Mirrors the TS order: rename, classic-rogue quadfire random
/// descriptor, descriptor-known gate, deathmatch/classic-rogue
/// removals, classic-rogue spawnflags clamp, host `spawnItem`, then
/// the foodcube `0x10000`/`"foodcube"` mutation. The host replays
/// `renamed_classname` -> `descriptor` -> removal/`spawnflags` ->
/// foodcube in that order; removals/unknowns carry the input
/// spawnflags unchanged.
pub fn mission_item_spawn_plan(
    classname: &str,
    pack: MissionPack,
    rerelease: bool,
    deathmatch: bool,
    flags: i32,
    spawnflags: i32,
    descriptor_known: bool,
    random: f64,
) -> MissionSpawnPlan {
    let classic_rogue = pack == MissionPack::Rogue && !rerelease;
    let renamed = renamed_classname(classname, pack == MissionPack::Rogue, rerelease);
    let descriptor = if classic_rogue {
        if renamed == "item_quadfire" {
            quadfire_descriptor(random).to_string()
        } else {
            classic_rogue_descriptor(&renamed)
        }
    } else {
        renamed.clone()
    };
    if !descriptor_known {
        return MissionSpawnPlan {
            renamed_classname: renamed,
            descriptor,
            spawnflags,
            outcome: ItemSpawn::Unknown,
            foodcube_spawnflags: None,
            foodcube_classname: None,
        };
    }
    let (power, sphere) = is_power_or_sphere(&renamed, &descriptor, classic_rogue);
    let deathmatch_removed_gate = deathmatch
        && (((flags & 1) != 0 && renamed == "item_foodcube")
            || ((flags & 2) != 0 && (power || sphere || renamed == "item_doppleganger"))
            || (pack == MissionPack::Rogue
                && (((flags & 0x20000) != 0
                    && (renamed == "ammo_prox" || renamed == "ammo_tesla"))
                    || ((flags & 0x80000) != 0 && renamed == "ammo_nuke")
                    || ((flags & 0x100000) != 0 && sphere))));
    let classic_removed = classic_rogue
        && (renamed == "ammo_disruptor"
            || renamed == "weapon_disintegrator"
            || (!deathmatch
                && (descriptor == "ammo_nuke"
                    || descriptor == "item_doppleganger"
                    || descriptor == "item_sphere_hunter"
                    || descriptor == "item_sphere_vengeance")));
    if deathmatch_removed_gate || classic_removed {
        return MissionSpawnPlan {
            renamed_classname: renamed,
            descriptor,
            spawnflags,
            outcome: ItemSpawn::Removed,
            foodcube_spawnflags: None,
            foodcube_classname: None,
        };
    }
    let clamped = if classic_rogue {
        classic_rogue_spawnflags(spawnflags, &renamed)
    } else {
        spawnflags
    };
    let (foodcube_spawnflags, foodcube_classname) = if renamed == "item_foodcube" {
        let (flags_after, name) = foodcube_spawn(clamped);
        (Some(flags_after), Some(name))
    } else {
        (None, None)
    };
    MissionSpawnPlan {
        renamed_classname: renamed,
        descriptor,
        spawnflags: clamped,
        outcome: ItemSpawn::Spawned,
        foodcube_spawnflags,
        foodcube_classname,
    }
}

// ---------------------------------------------------------------------------
// Live ammo-pack and random-respawn orchestration (`ammoPack`,
// `randomRespawn`). Inventory writes, entity create/move/show and the
// guard throw stay host-owned; plans below are pure.
// ---------------------------------------------------------------------------

/// One `ammoPack` change (`q2:{classname}` id, effective capacity,
/// give amount). Host replays `configure(max)` then `give`.
#[derive(Clone, Debug, PartialEq)]
pub struct AmmoPackChange {
    pub item: String,
    pub capacity: i32,
    pub give: i32,
}

/// `ammoPack` changes in TS order (xatrix 1, rogue 2), with the
/// rerelease-aware ceiling (`ammo_pack_capacity`).
pub fn ammo_pack_changes(pack: MissionPack, full: bool, rerelease: bool) -> Vec<AmmoPackChange> {
    ammo_pack_classics(pack, full)
        .into_iter()
        .map(|(classname, classic, give)| AmmoPackChange {
            item: format!("q2:{classname}"),
            capacity: ammo_pack_capacity(classname, full, rerelease, classic),
            give,
        })
        .collect()
}

/// `ammoPack` configure step: `count` preserved, capacity is
/// `max(current, change)` (TS `Math.max(current?.capacity ?? 0, ...)`).
pub fn ammo_pack_configure(
    current_count: i32,
    current_capacity: i32,
    change_capacity: i32,
) -> (i32, i32) {
    (current_count, current_capacity.max(change_capacity))
}

/// Classic-create random-respawn render-flag addition (`| 0x8000`).
pub const RANDOM_CREATE_RENDER_ADD: i32 = 0x8000;
/// Classic-create gravity vector for the replacement entity.
pub const RANDOM_CREATE_GRAVITY: [f64; 3] = [0.0, 0.0, -1.0];

/// `randomRespawn` plan (pure). The host resolves the shared
/// `itemDefinition(entity)` to `(item_classname, item_kind)` and
/// replays `Replace` via `replaceItem`, or `Create` via
/// create/move/gravity + `spawn` + render-flag add (throwing when
/// the recursive spawn does not claim the classname).
#[derive(Clone, Debug, PartialEq)]
pub enum RandomRespawnPlan {
    NoItem,
    Replace {
        classname: String,
    },
    Create {
        classname: String,
        render_flag_add: i32,
        gravity: [f64; 3],
    },
}

/// `randomRespawn` orchestration (pure).
///
/// Mirrors the TS order: classic-non-rogue gate, missing definition,
/// `q2RandomItem` substitution, rerelease `replaceItem` vs classic
/// create-move-spawn. `random` is `game.host.random()` and
/// `rerelease_random` is the optional `rereleaseRandom.integer(n)`.
pub fn random_respawn_plan(
    entity_classname: &str,
    item_classname: Option<&str>,
    item_kind: Option<&str>,
    pack: MissionPack,
    rerelease: bool,
    settings: &crate::q2_random_items::Q2RandomItemSettings,
    random: f64,
    rerelease_random: Option<usize>,
) -> RandomRespawnPlan {
    if !random_respawn_admits(pack, rerelease) {
        return RandomRespawnPlan::NoItem;
    }
    let (Some(item_classname), Some(item_kind)) = (item_classname, item_kind) else {
        return RandomRespawnPlan::NoItem;
    };
    let Some(classname) = crate::q2_random_items::q2_random_item(
        entity_classname,
        item_classname,
        item_kind,
        rerelease,
        settings,
        random,
        rerelease_random,
    ) else {
        return RandomRespawnPlan::NoItem;
    };
    if rerelease {
        RandomRespawnPlan::Replace {
            classname: classname.to_string(),
        }
    } else {
        RandomRespawnPlan::Create {
            classname: classname.to_string(),
            render_flag_add: RANDOM_CREATE_RENDER_ADD,
            gravity: RANDOM_CREATE_GRAVITY,
        }
    }
}

// ---------------------------------------------------------------------------
// Live module assembly (`Q2MissionPackItems` class shape). Registration
// lives in `crate::q2_missionpacks::register_missionpack_items` (ammo
// rows, weapon visuals, pack customs) and is not duplicated here; this
// struct assembles spawn / random-respawn / powerups / input / reset /
// ammo-pack / checkpoint over the kernels above. Host effects stay
// documented seams: `game.remove`, shared `itemName`/`spawnItem`/
// `itemDefinition`/`replaceItem`, inventory give/consume/configure,
// combat read/setHealth, `game.host.now`/`random`, body origin/bounds,
// create/move/show, sounds, IR/print emits, weapons inputs
// (`quadUntil`/`doubleUntil`/`noStackDouble`/angles), spheres
// owned/launch, doppleganger use, and projectiles `fireNuke`.
// ---------------------------------------------------------------------------

/// Assembled live missionpack items module (pure state + plans).
#[derive(Clone, Debug)]
pub struct MissionPackItems {
    pub pack: MissionPack,
    pub rerelease: bool,
    pub powers: MissionPackPowers,
}

impl MissionPackItems {
    /// Construct with no powers.
    pub fn new(pack: MissionPack, rerelease: bool) -> Self {
        Self {
            pack,
            rerelease,
            powers: MissionPackPowers::new(),
        }
    }

    /// `spawn` plan (`Q2MissionPackItems::spawn`).
    pub fn spawn_plan(
        &self,
        classname: &str,
        deathmatch: bool,
        flags: i32,
        spawnflags: i32,
        descriptor_known: bool,
        random: f64,
    ) -> MissionSpawnPlan {
        mission_item_spawn_plan(
            classname,
            self.pack,
            self.rerelease,
            deathmatch,
            flags,
            spawnflags,
            descriptor_known,
            random,
        )
    }

    /// `randomRespawn` plan.
    pub fn random_respawn_plan(
        &self,
        entity_classname: &str,
        item_classname: Option<&str>,
        item_kind: Option<&str>,
        settings: &crate::q2_random_items::Q2RandomItemSettings,
        random: f64,
        rerelease_random: Option<usize>,
    ) -> RandomRespawnPlan {
        random_respawn_plan(
            entity_classname,
            item_classname,
            item_kind,
            self.pack,
            self.rerelease,
            settings,
            random,
            rerelease_random,
        )
    }

    /// `ammoPack` changes.
    pub fn ammo_pack_changes(&self, full: bool) -> Vec<AmmoPackChange> {
        ammo_pack_changes(self.pack, full, self.rerelease)
    }

    /// `powerups(actor)` (zero when absent).
    pub fn powerups(&self, actor: ActorId) -> MissionPackPowerups {
        self.powers.powerups(actor)
    }

    /// `input(actor, ...)` merge.
    pub fn input_merge(&self, actor: ActorId, input_quad: f64, input_double: f64) -> (f64, f64) {
        self.powers.input_merge(actor, input_quad, input_double)
    }

    /// `power()` use application (consume checked by host; expiry,
    /// `PowerKind::sound` and `ir_emits` select the host sound/IR
    /// effect).
    pub fn power_use(
        &mut self,
        actor: ActorId,
        kind: PowerKind,
        now: f64,
        timeout: Option<f64>,
    ) -> f64 {
        self.powers.power_use(actor, kind, now, timeout)
    }

    /// `reset(actor)`.
    pub fn reset(&mut self, actor: ActorId) {
        self.powers.reset(actor)
    }

    /// `capture` (live actors only).
    pub fn capture(&self, is_live: impl Fn(ActorId) -> bool) -> MissionPackItemsCheckpoint {
        self.powers.capture(is_live)
    }

    /// `restore` via actor resolution.
    pub fn restore(
        &mut self,
        checkpoint: &MissionPackItemsCheckpoint,
        resolve: impl Fn(&SavedActor) -> Option<ActorId>,
    ) {
        self.powers.restore(checkpoint, resolve)
    }
}
