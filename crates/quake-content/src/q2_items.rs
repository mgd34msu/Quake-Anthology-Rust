// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 item helpers. Port of `src/content/q2/foundation/start-items.ts`,
//! `infinite-ammo.ts`, `rerelease-ammo.ts`, `shadow-lights.ts`.

/// One parsed Q2 start item (classname + count).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2StartItem {
    pub classname: String,
    pub count: i64,
}

const MAX_SAFE_INTEGER: i64 = 9007199254740991;

/// Emulates `Number.parseInt(s, 10)`: parses an optional sign then a prefix of
/// ASCII digits, stopping at the first non-digit (trailing junk ignored).
/// Returns None when there is no digit prefix or the value is not a safe
/// integer (TS `Number.isSafeInteger`).
fn js_parse_int(s: &str) -> Option<i64> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    let (sign, rest) = if s.starts_with('+') || s.starts_with('-') {
        (if s.starts_with('-') { -1i64 } else { 1i64 }, &s[1..])
    } else {
        (1i64, s)
    };
    if rest.is_empty() || !rest.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let mut digits = String::new();
    for c in rest.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            break;
        }
    }
    if digits.is_empty() {
        return None;
    }
    let stripped = digits.trim_start_matches('0');
    let effective = if stripped.is_empty() { "0" } else { stripped };
    if effective.len() > 16 {
        return None;
    }
    let val: i64 = effective.parse().ok()?;
    let signed = sign * val;
    if signed > MAX_SAFE_INTEGER || signed < -MAX_SAFE_INTEGER {
        return None;
    }
    Some(signed)
}

/// Port of `parseQ2StartItems`: semicolon-separated pickups, one count per
/// entry (default 1). Classnames must be `[a-zA-Z0-9_]+` and counts safe
/// integers; either failure is an error. Count uses JS `parseInt` semantics
/// (trailing junk ignored, e.g. "12abc" -> 12).
pub fn parse_q2_start_items(expression: &str) -> Result<Vec<Q2StartItem>, String> {
    let mut out = Vec::new();
    for value in expression.split(';') {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let (classname, count) = match value.find(|c: char| c.is_whitespace()) {
            None => (value, 1i64),
            Some(space) => {
                let count_str = value[space + 1..].trim();
                let count = js_parse_int(count_str)
                    .ok_or_else(|| format!("Invalid Q2 starting item: {}", value))?;
                (&value[..space], count)
            }
        };
        if classname.is_empty()
            || !classname
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Err(format!("Invalid Q2 starting item: {}", value));
        }
        out.push(Q2StartItem {
            classname: classname.to_string(),
            count,
        });
    }
    Ok(out)
}

/// IF_NO_INFINITE_AMMO: trap and tesla ammo is spent even under g_infinite_ammo.
pub fn no_infinite_ammo(rerelease: bool, ammo: &str) -> bool {
    rerelease && (ammo == "q2:ammo_trap" || ammo == "q2:ammo_tesla")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2AmmoLimits {
    pub tag: usize,
    pub capacity: i32,
    pub bandolier: Option<i32>,
    pub pack: Option<i32>,
}

/// Ammunition capacities of the rerelease game DLL (client.pers.max_ammo[12]).
pub fn rerelease_ammo_limits(classname: &str) -> Option<Q2AmmoLimits> {
    let (tag, capacity, bandolier, pack) = match classname {
        "ammo_bullets" => (0, 200, Some(250), Some(300)),
        "ammo_shells" => (1, 100, Some(150), Some(200)),
        "ammo_rockets" => (2, 50, None, Some(100)),
        "ammo_grenades" => (3, 50, None, Some(100)),
        "ammo_cells" => (4, 200, Some(250), Some(300)),
        "ammo_slugs" => (5, 50, Some(75), Some(100)),
        "ammo_magslug" => (6, 50, Some(75), Some(100)),
        "ammo_trap" => (7, 5, None, None),
        "ammo_flechettes" => (8, 200, Some(250), Some(300)),
        "ammo_tesla" => (9, 5, None, None),
        "ammo_disruptor" => (10, 12, Some(21), Some(30)),
        "ammo_prox" => (11, 50, None, None),
        _ => return None,
    };
    Some(Q2AmmoLimits {
        tag,
        capacity,
        bandolier,
        pack,
    })
}

/// Packed skin color for a shadow light: 0 is white, else RGB in bytes 3..1.
pub fn shadow_color(packed: i32) -> [f64; 3] {
    if packed == 0 {
        [1.0, 1.0, 1.0]
    } else {
        [
            ((packed >> 24) & 0xff) as f64 / 255.0,
            ((packed >> 16) & 0xff) as f64 / 255.0,
            ((packed >> 8) & 0xff) as f64 / 255.0,
        ]
    }
}

/// Cone cos-half-angle from degrees (default 45).
pub fn shadow_cone_cos(degrees: f64) -> f64 {
    (degrees * std::f64::consts::PI / 180.0).cos()
}

/// Lightstyle: explicit integer field, default -1 (the style target lookup
/// is the host's).
pub fn shadow_lightstyle(style: Option<i32>, field: i32) -> i32 {
    style.unwrap_or(field)
}

/// Visibility from server flag 2^0 and the spawnflag-1 flip.
pub fn shadow_visible(server_flags: i32, spawnflags: i32) -> bool {
    let flags = if spawnflags & 1 != 0 {
        server_flags ^ 1
    } else {
        server_flags
    };
    (flags & 1) == 0
}

// ---------------------------------------------------------------------------
// Live start-item grant dispatch (`parseQ2StartItems` consumers in
// `src/content/q2/foundation/start-items.ts` and the `Q2ItemModule`
// `spawn`/`spawnItem` host expectations). Planning is pure: the session
// owns the inventory writes; this layer resolves capacities and clamps
// counts, failing closed on unknown classnames and nonpositive counts.

// ---------------------------------------------------------------------------

/// Inventory capacity for a start-item classname: rerelease ammo rows
/// carry their DLL capacities, weapons are unbounded slots (32767), and
/// anything else is not grantable through this path.
pub fn start_item_capacity(classname: &str) -> Option<i32> {
    if let Some(limits) = rerelease_ammo_limits(classname) {
        return Some(limits.capacity);
    }
    if classname.starts_with("weapon_") {
        return Some(32767);
    }
    None
}

/// One planned start-item grant (`requested` from the expression,
/// `granted` after clamping to capacity, `overflow` dropped).
#[derive(Clone, Debug, PartialEq)]
pub struct StartGrant {
    pub classname: String,
    pub capacity: i32,
    pub requested: i64,
    pub granted: i64,
    pub overflow: i64,
}

/// Plan a start-item expression against current counts. Fails closed
/// (Err) on parse errors, unknown classnames, and nonpositive counts;
/// overflow is reported, never silently granted.
pub fn apply_start_items(
    expression: &str,
    current: &[(String, i64)],
) -> Result<Vec<StartGrant>, String> {
    let items = parse_q2_start_items(expression)?;
    let mut grants = Vec::with_capacity(items.len());
    for item in items {
        if item.count <= 0 {
            return Err(format!(
                "Invalid Q2 starting item count: {}",
                item.classname
            ));
        }
        let capacity = start_item_capacity(&item.classname)
            .ok_or_else(|| format!("Unknown Q2 start item: {}", item.classname))?;
        let held = current
            .iter()
            .find(|(name, _)| name == &item.classname)
            .map(|(_, count)| *count)
            .unwrap_or(0);
        let total = held + item.count;
        let granted = total.min(capacity as i64);
        grants.push(StartGrant {
            classname: item.classname,
            capacity,
            requested: item.count,
            granted,
            overflow: total - granted,
        });
    }
    Ok(grants)
}

/// Whether a start grant is spent even under g_infinite_ammo
/// (`noInfiniteAmmo`: rerelease trap/tesla ammo). Session code uses this
/// to decide if the grant debit applies.
pub fn start_grant_spent_under_infinite(classname: &str, rerelease: bool) -> bool {
    no_infinite_ammo(rerelease, &format!("q2:{}", classname))
}

// ---------------------------------------------------------------------------
// Q2ItemModule live dispatch (`Q2ItemModule` in `foundation/items.ts`).
// Pure spawn/use/touch plans; host inventory/combat writes stay a seam.
// ---------------------------------------------------------------------------

use std::collections::HashMap;

/// Powerup expiry timers (`Q2PlayerPowerups`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q2PowerupsLive {
    pub quad_until: f64,
    pub invuln_until: f64,
    pub breather_until: f64,
    pub enviro_until: f64,
    pub haste_until: f64,
    pub regen_until: f64,
    pub flight_until: f64,
    pub invis_until: f64,
}

/// Pickup spawn plan: host creates the entity with these values.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemSpawnPlan {
    pub classname: String,
    pub model: String,
    pub icon: String,
    pub sound: String,
    pub rotate: bool,
    pub respawn: i32,
    pub stays_coop: bool,
}

/// Touch grant plan: host executes the inventory/combat writes.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemTouchPlan {
    Ignore,
    Grant {
        /// Respawn delay after the pickup (None = no respawn).
        respawn: Option<i32>,
        /// Whether the pickup stays in coop (staysCoop).
        stays_coop: bool,
        /// Human remainder for the host.
        host_remainder: &'static str,
    },
}

/// Use plan for a powerup/power-armor.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemUsePlan {
    Denied,
    ActivateTimer { slot: &'static str, duration: f64 },
    ToggleArmor { active: bool, kind: Option<&'static str> },
}

/// Live item module: tracks powerup timers and dispatches spawn/use/touch.
#[derive(Clone, Debug, Default)]
pub struct Q2ItemModule {
    powerups: HashMap<u32, Q2PowerupsLive>,
    power_cube_count: u32,
}

impl Q2ItemModule {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn powerups(&self, actor: u32) -> Q2PowerupsLive {
        *self.powerups.get(&actor).unwrap_or(&Q2PowerupsLive::default())
    }

    /// `spawnItem` plan: BFG disintegrator / instagib / deathmatch gates.
    pub fn spawn_plan(
        &mut self,
        classname: &str,
        mode_deathmatch: bool,
        instagib: bool,
        deathmatch_flags: i32,
        rerelease: bool,
        has_disintegrator: bool,
    ) -> Result<ItemSpawnPlan, String> {
        let spec = crate::q2_base_items::item_spawn(classname)
            .ok_or_else(|| format!("Q2 item is not registered: {classname}"))?;
        let decision = crate::q2_base_items::item_spawn_decision(
            &spec,
            mode_deathmatch,
            instagib,
            deathmatch_flags,
            rerelease,
            has_disintegrator,
        );
        use crate::q2_base_items::ItemSpawnDecision;
        match decision {
            ItemSpawnDecision::Remove => {
                return Err("removed".to_string());
            }
            ItemSpawnDecision::ReplaceDisintegrator => {
                return Err("disintegrator".to_string());
            }
            ItemSpawnDecision::Spawn => {}
        }
        // Coop power cube spawnflag bit assignment.
        if mode_deathmatch == false && classname == "key_power_cube" {
            self.power_cube_count = self.power_cube_count.wrapping_add(1);
        }
        Ok(ItemSpawnPlan {
            classname: classname.to_string(),
            model: spec.model.to_string(),
            icon: spec.icon.to_string(),
            sound: spec.sound.to_string(),
            rotate: spec.rotate,
            respawn: spec.respawn,
            stays_coop: crate::q2_base_items::item_stays_coop(&spec),
        })
    }

    /// `Touch_Item` / `touch` route: pure gate over player state.
    pub fn touch_plan(
        &self,
        classname: &str,
        is_player: bool,
        health: f64,
        live_pickup: bool,
        policy_allows: bool,
        deathmatch: bool,
        dropped: bool,
        weapon_override: Option<i32>,
    ) -> ItemTouchPlan {
        use crate::q2_base_items::{item_respawn_seconds, item_touch_route, ItemTouchRoute};
        let route = item_touch_route(is_player, health, live_pickup, policy_allows);
        match route {
            ItemTouchRoute::Ignore(_) => ItemTouchPlan::Ignore,
            ItemTouchRoute::Grant => {
                let spec = crate::q2_base_items::item_spawn(classname);
                let respawn = spec.and_then(|s| item_respawn_seconds(&s, deathmatch, dropped, weapon_override));
                let stays = spec.map(|s| crate::q2_base_items::item_stays_coop(&s)).unwrap_or(false);
                ItemTouchPlan::Grant {
                    respawn,
                    stays_coop: stays,
                    host_remainder: "host inventory + combat + emit pickup",
                }
            }
        }
    }

    /// `use` for powerups and power armor.
    pub fn use_plan(
        &mut self,
        actor: u32,
        classname: &str,
        inventory_count: i64,
        active_armor_kind: Option<&'static str>,
        cells_count: i64,
        now: f64,
    ) -> ItemUsePlan {
        if inventory_count == 0 {
            return ItemUsePlan::Denied;
        }
        let spec = match crate::q2_base_items::item_spawn(classname) {
            Some(s) => s,
            None => return ItemUsePlan::Denied,
        };
        use crate::q2_base_items::Q2ItemKind;
        match spec.kind {
            Q2ItemKind::PowerArmor => {
                let active = active_armor_kind.is_some() && active_armor_kind != Some("none");
                if !active && cells_count == 0 {
                    return ItemUsePlan::Denied; // "No cells for power armor."
                }
                ItemUsePlan::ToggleArmor {
                    active: !active,
                    kind: Some(if active { "none" } else { "screen" }),
                }
            }
            Q2ItemKind::Power => {
                let state = self.powerups.entry(actor).or_insert_with(Q2PowerupsLive::default);
                let duration = 30.0;
                let slot = match classname {
                    "item_quad" => {
                        state.quad_until = state.quad_until.max(now) + duration;
                        "quad"
                    }
                    "item_breather" => {
                        state.breather_until = state.breather_until.max(now) + 30.0;
                        "breather"
                    }
                    "item_enviro" => {
                        state.enviro_until = state.enviro_until.max(now) + 30.0;
                        "enviro"
                    }
                    "item_invulnerability" => {
                        state.invuln_until = state.invuln_until.max(now) + 30.0;
                        "invuln"
                    }
                    "item_silencer" => return ItemUsePlan::ActivateTimer { slot: "silencer", duration: 0.0 },
                    _ => return ItemUsePlan::Denied,
                };
                ItemUsePlan::ActivateTimer { slot, duration }
            }
            _ => ItemUsePlan::Denied,
        }
    }

    /// Megahealth think: drops 1 hp/s until max, then respawns.
    pub fn megahealth_tick(&self, health: f64, maximum: f64) -> bool {
        health > maximum
    }

    pub fn power_cube_count(&self) -> u32 {
        self.power_cube_count
    }
}

#[cfg(test)]
mod start_grant_tests {
    use super::*;

    #[test]
    fn grant_cases() {
        let grants =
            apply_start_items("weapon_blaster 1; ammo_bullets 50", &[]).unwrap();
        assert_eq!(grants.len(), 2);
        assert_eq!(grants[0].capacity, 32767);
        assert_eq!(grants[0].granted, 1);
        assert_eq!(grants[1].capacity, 200);
        assert_eq!(grants[1].granted, 50);
        assert_eq!(grants[1].overflow, 0);
        let grants =
            apply_start_items("ammo_bullets 50", &[("ammo_bullets".to_string(), 190)]).unwrap();
        assert_eq!(grants[0].granted, 200);
        assert_eq!(grants[0].overflow, 40);
        assert!(apply_start_items("item_nope 1", &[]).is_err());
        assert!(apply_start_items("ammo_bullets 0", &[]).is_err());
        assert!(apply_start_items("ammo_bullets -3", &[]).is_err());
        assert!(apply_start_items("bad-name!", &[]).is_err());
        assert_eq!(start_item_capacity("ammo_cells"), Some(200));
        assert_eq!(start_item_capacity("weapon_railgun"), Some(32767));
        assert_eq!(start_item_capacity("key_data_cd"), None);
    }

    #[test]
    fn infinite_cases() {
        assert!(start_grant_spent_under_infinite("ammo_trap", true));
        assert!(!start_grant_spent_under_infinite("ammo_trap", false));
        assert!(!start_grant_spent_under_infinite("ammo_cells", true));
    }
}

#[cfg(test)]
mod item_module_live_tests {
    use super::*;

    #[test]
    fn spawn_and_touch() {
        let mut module = Q2ItemModule::new();
        let plan = module.spawn_plan("ammo_bullets", false, false, 0, false, false).unwrap();
        assert_eq!(plan.classname, "ammo_bullets");
        assert_eq!(plan.respawn, 30);
        assert!(module.spawn_plan("item_nope", false, false, 0, false, false).is_err());
        // instagib removes non-key
        assert!(module.spawn_plan("item_health", false, true, 0, false, false).is_err());
        let touch = module.touch_plan("ammo_bullets", true, 100.0, true, true, true, false, None);
        assert!(matches!(touch, ItemTouchPlan::Grant { respawn: Some(30), .. }));
        // dropped items never respawn
        let touch = module.touch_plan("ammo_bullets", true, 100.0, true, true, true, true, None);
        assert!(matches!(touch, ItemTouchPlan::Grant { respawn: None, .. }));
        let touch = module.touch_plan("ammo_bullets", false, 100.0, true, true, false, false, None);
        assert_eq!(touch, ItemTouchPlan::Ignore);
        // use: quad activates timer
        let use_plan = module.use_plan(1, "item_quad", 1, None, 10, 0.0);
        assert!(matches!(use_plan, ItemUsePlan::ActivateTimer { slot: "quad", .. }));
        assert!(module.powerups(1).quad_until > 0.0);
        // power armor denies with no cells
        let armor = module.use_plan(1, "item_power_screen", 1, None, 0, 0.0);
        assert_eq!(armor, ItemUsePlan::Denied);
        let armor = module.use_plan(1, "item_power_screen", 1, None, 10, 0.0);
        assert!(matches!(armor, ItemUsePlan::ToggleArmor { .. }));
        assert!(module.megahealth_tick(110.0, 100.0));
        assert!(!module.megahealth_tick(100.0, 100.0));
    }
}

#[cfg(test)]
mod item_tests {
    use super::*;

    #[test]
    fn start_items_cases() {
        let items =
            parse_q2_start_items("weapon_blaster 1; ammo_bullets 50 ; key_data_cd").unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].classname, "weapon_blaster");
        assert_eq!(items[0].count, 1);
        assert_eq!(items[2].classname, "key_data_cd");
        assert_eq!(items[2].count, 1);
        assert!(parse_q2_start_items("").unwrap().is_empty());
        assert!(parse_q2_start_items("bad-name!").is_err());
        assert!(parse_q2_start_items("item 99999999999999999999").is_err());
    }

    #[test]
    fn start_items_parseint_trailing_junk() {
        // JS parseInt ignores trailing junk: "12abc" -> 12, "12.9" -> 12.
        let items = parse_q2_start_items("ammo_bullets 12abc").unwrap();
        assert_eq!(items[0].count, 12);
        let items = parse_q2_start_items("ammo_bullets 12.9").unwrap();
        assert_eq!(items[0].count, 12);
        let items = parse_q2_start_items("ammo_bullets 0x10").unwrap();
        assert_eq!(items[0].count, 0); // radix 10 stops at 'x'
        let items = parse_q2_start_items("ammo_bullets  50  junk").unwrap();
        assert_eq!(items[0].count, 50);
        // no-digit prefix is an error
        assert!(parse_q2_start_items("ammo_bullets abc").is_err());
        assert!(parse_q2_start_items("ammo_bullets - 12").is_err());
        // safe-integer boundary
        assert!(parse_q2_start_items("ammo_bullets 9007199254740991").is_ok());
        assert!(parse_q2_start_items("ammo_bullets 9007199254740992").is_err());
        assert!(parse_q2_start_items("ammo_bullets 9007199254740993").is_err());
    }

    #[test]
    fn ammo_cases() {
        assert!(no_infinite_ammo(true, "q2:ammo_trap"));
        assert!(no_infinite_ammo(true, "q2:ammo_tesla"));
        assert!(!no_infinite_ammo(false, "q2:ammo_trap"));
        assert!(!no_infinite_ammo(true, "q2:ammo_cells"));
        let limits = rerelease_ammo_limits("ammo_bullets").unwrap();
        assert_eq!(
            limits,
            Q2AmmoLimits {
                tag: 0,
                capacity: 200,
                bandolier: Some(250),
                pack: Some(300)
            }
        );
        assert_eq!(rerelease_ammo_limits("ammo_trap").unwrap().pack, None);
        assert_eq!(
            rerelease_ammo_limits("ammo_disruptor").unwrap().capacity,
            12
        );
        assert_eq!(rerelease_ammo_limits("nope"), None);
    }

    #[test]
    fn shadow_cases() {
        assert_eq!(shadow_color(0), [1.0, 1.0, 1.0]);
        let c = shadow_color(0x10203040);
        assert!((c[0] - 16.0 / 255.0).abs() < 1e-9 && (c[1] - 32.0 / 255.0).abs() < 1e-9);
        assert!((shadow_cone_cos(180.0) + 1.0).abs() < 1e-9);
        assert_eq!(shadow_lightstyle(None, -1), -1);
        assert_eq!(shadow_lightstyle(Some(4), -1), 4);
        assert!(shadow_visible(0, 0));
        assert!(!shadow_visible(0, 1));
        assert!(!shadow_visible(1, 0));
    }
}

// ---------------------------------------------------------------------------
// Q2ItemModule pickup/use/drop/sound orchestration (live layer over
// `q2_base_items` seams; inventory/combat writes stay with the host).
// ---------------------------------------------------------------------------

/// Pickup/use sound event (`touch` complete / `use` emit).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemSound {
    pub path: &'static str,
    pub channel: i32,
    pub volume: f64,
    pub attenuation: f64,
    pub loop_mode: &'static str,
}

/// `touch` completion decisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchCompletion {
    pub fire_targets: bool,
    pub remove: bool,
    pub emit_pickup: bool,
    pub emit_sound: bool,
}

/// Drop gate (`drop` in `items.ts`): instagib refuses weapons,
/// rerelease infinite-ammo refuses ammo, undroppable refuses, and
/// non-instanced coop refuses staying items.
pub fn drop_allows(
    kind: Option<&str>,
    droppable: bool,
    stay_coop: bool,
    coop: bool,
    instanced_coop: bool,
    instagib: bool,
    rerelease_infinite_refuse: bool,
) -> bool {
    if instagib && kind == Some("weapon") {
        return false;
    }
    if rerelease_infinite_refuse && kind == Some("ammo") {
        return false;
    }
    if kind.is_none() || !droppable {
        return false;
    }
    if coop && !instanced_coop && stay_coop {
        return false;
    }
    true
}

/// Pickup sound path (`touch` complete emit: `channel 3`, once).
pub fn pickup_sound(sound: &'static str) -> ItemSound {
    ItemSound {
        path: sound,
        channel: 3,
        volume: 1.0,
        attenuation: 1.0,
        loop_mode: "once",
    }
}

/// Use sound selection (`use` in `items.ts`).
pub fn use_sound(classname: &str, active_armor: bool) -> Option<ItemSound> {
    match classname {
        "item_quad" => Some(ItemSound {
            path: "items/damage.wav",
            channel: 3,
            volume: 1.0,
            attenuation: 1.0,
            loop_mode: "once",
        }),
        "item_invulnerability" => Some(ItemSound {
            path: "items/protect.wav",
            channel: 3,
            volume: 1.0,
            attenuation: 1.0,
            loop_mode: "once",
        }),
        "item_power_screen" | "item_power_shield" => Some(ItemSound {
            path: if active_armor {
                "misc/power2.wav"
            } else {
                "misc/power1.wav"
            },
            channel: 0,
            volume: 1.0,
            attenuation: 1.0,
            loop_mode: "once",
        }),
        _ => None,
    }
}

/// Powerup per-player quantity cap (`grant` case `"power"`).
pub fn powerup_capped(
    rerelease: bool,
    skill: i32,
    held: i64,
    coop: bool,
    instanced_coop: bool,
    coop_stay: bool,
) -> bool {
    if rerelease && skill == 0 && held >= 3 {
        return true;
    }
    if skill == 1 && held >= 2 {
        return true;
    }
    if skill >= 2 && held >= 1 {
        return true;
    }
    if coop && !instanced_coop && coop_stay && held > 0 {
        return true;
    }
    false
}

/// Ammo-pack capacity raise (`grant` case `"ammo-pack"`).
pub fn ammo_pack_capacity(classname: &str, full: bool) -> Option<i32> {
    match classname {
        "ammo_bullets" | "ammo_cells" => Some(if full { 300 } else { 250 }),
        "ammo_shells" => Some(if full { 200 } else { 150 }),
        "ammo_slugs" => Some(if full { 100 } else { 75 }),
        "ammo_rockets" | "ammo_grenades" => Some(if full { 100 } else { 50 }),
        _ => None,
    }
}

/// `finishGrant` respawn decision: keys keep, coop staying weapons keep
/// (with rerelease deathmatch schedule), timed megahealth goes to the
/// 5 s megahealth think, deathmatch respawns the definition row.
pub fn finish_grant_respawn(
    kind: &str,
    classname: &str,
    deathmatch: bool,
    coop: bool,
    dropped: bool,
) -> &'static str {
    if kind == "key" {
        return "keep";
    }
    if kind == "weapon" && !dropped && (coop || deathmatch) {
        return "keep-weapon";
    }
    if kind == "health" && classname == "item_health_mega" {
        return "megahealth";
    }
    if !dropped && deathmatch {
        return if kind == "weapon" {
            "respawn-weapon"
        } else {
            "respawn"
        };
    }
    "remove"
}

/// `touch` complete orchestration after a taken grant: pickup emit,
/// `pickedUp` hook, sound, targets on first attempt, then removal
/// when the pickup does not stay.
pub fn touch_completion(
    taken: bool,
    targets_used: bool,
    stays: bool,
    dropped: bool,
    retained: bool,
    keep_policy: bool,
) -> TouchCompletion {
    TouchCompletion {
        fire_targets: !targets_used,
        remove: taken && (!stays || dropped) && !retained && !keep_policy,
        emit_pickup: taken,
        emit_sound: taken,
    }
}
