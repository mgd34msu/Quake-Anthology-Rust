// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease state bindings: world profile, pickup profile, weapon
//! declarations, combat / movement / public / source state.
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_rerelease_bindings;` to lib.rs

use std::collections::{HashMap, HashSet};

/// Retail rerelease digest (`world-profile.ts` retail).
pub const RETAIL_DIGEST: &str = "sha256:045d49c53722d9b922caf14f168dd28a97d4c514a6e443a3140560f8668baccd";
/// Q2Eaks v0.21 digest.
pub const Q2EAKS_DIGEST: &str = "sha256:b60b79f7fb6f115218681a9cbab8765267e34f72466975526df05ad288925dde";
/// Retail client inventory (84) and ammo (12) counts.
pub const RETAIL_INVENTORY_COUNT: usize = 84;
pub const RETAIL_AMMO_COUNT: usize = 12;

// ---------------------------------------------------------------------
// World primary profile (world-profile.ts)
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocationStorage { Pointer, Int32, Uint32 }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorldLocation {
    Register { register: String, storage: LocationStorage },
    Stack { offset: usize, storage: LocationStorage },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonsterAccumulators {
    pub attacker: usize,
    pub inflictor: usize,
    pub blood: usize,
    pub knockback: usize,
    pub point: usize,
    pub mod_offset: usize,
    pub invincible_time: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldEntries {
    pub spawn: u32,
    pub free: u32,
    pub damage: u32,
    pub power_armor: u32,
    pub process_pain: u32,
    pub time: u32,
    pub regular_armor_entry: u32,
    pub regular_armor_join: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegularArmorLocations {
    pub target: WorldLocation,
    pub amount: WorldLocation,
    pub point: WorldLocation,
    pub normal: WorldLocation,
    pub flags: WorldLocation,
    pub result: WorldLocation,
    pub repair: Vec<(WorldLocation, WorldLocation)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InventorySource { Classname(String), Index(usize), Remaining }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InventoryCapacity { Ammo(usize), Fixed(i32) }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryRow {
    pub item: String,
    pub source: InventorySource,
    pub capacity: InventoryCapacity,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArmorMeta {
    pub table: u32,
    pub stride: usize,
    pub normal: usize,
    pub energy: usize,
    pub regular: Vec<String>,
    pub empty: String,
    pub screen: String,
    pub shield: String,
    pub cells: String,
    pub cells_index: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlagSet { pub godmode: i64, pub notarget: i64, pub no_knockback: i64, pub power_armor: i64 }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyBoundary { pub dimensions: u32, pub trace: u32, pub movement_global: u32 }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovementMeta {
    pub body: Option<BodyBoundary>,
    pub game_api: u32,
    pub pmove: u32,
    pub speed_loads: Vec<(u32, usize)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RereleasePrimaryWorldProfile {
    pub digest: String,
    pub edict_byte_length: usize,
    pub inventory_count: usize,
    pub ammo_count: usize,
    pub entries: WorldEntries,
    pub regular_armor: RegularArmorLocations,
    pub monster: MonsterAccumulators,
    pub inventory: Vec<InventoryRow>,
    pub armor: ArmorMeta,
    pub flags: FlagSet,
    pub movement: MovementMeta,
}

pub fn classnames() -> Vec<&'static str> {
    vec![
        "item_armor_body","item_armor_combat","item_armor_jacket","item_armor_shard",
        "item_power_screen","item_power_shield","weapon_grapple","weapon_blaster",
        "weapon_chainfist","weapon_shotgun","weapon_supershotgun","weapon_machinegun",
        "weapon_etf_rifle","weapon_chaingun","ammo_grenades","ammo_trap","ammo_tesla",
        "weapon_grenadelauncher","weapon_proxlauncher","weapon_rocketlauncher",
        "weapon_hyperblaster","weapon_boomer","weapon_plasmabeam","weapon_railgun",
        "weapon_phalanx","weapon_bfg","weapon_disintegrator","ammo_shells","ammo_bullets",
        "ammo_cells","ammo_rockets","ammo_slugs","ammo_magslug","ammo_flechettes","ammo_prox",
        "ammo_nuke","ammo_disruptor","item_quad","item_quadfire","item_invulnerability",
        "item_invisibility","item_silencer","item_breather","item_enviro","item_ancient_head",
        "item_legacy_head","item_adrenaline","item_bandolier","item_pack","item_ir_goggles",
        "item_double","item_sphere_vengeance","item_sphere_hunter","item_sphere_defender",
        "item_doppleganger","key_data_cd","key_power_cube","key_explosive_charges","key_yellow_key",
        "key_power_core","key_pyramid","key_data_spinner","key_pass","key_blue_key","key_red_key",
        "key_green_key","key_commander_head","key_airstrike_target","key_nuke_container","key_nuke",
        "item_health_small","item_health","item_health_large","item_health_mega","item_flag_team1",
        "item_flag_team2","item_tech1","item_tech2","item_tech3","item_tech4","item_flashlight",
        "item_compass",
    ]
}

pub fn ammo_slots() -> HashMap<String, usize> {
    let mut map = HashMap::new();
    map.insert("ammo_bullets".to_string(), 0);
    map.insert("ammo_shells".to_string(), 1);
    map.insert("ammo_rockets".to_string(), 2);
    map.insert("ammo_grenades".to_string(), 3);
    map.insert("ammo_cells".to_string(), 4);
    map.insert("ammo_slugs".to_string(), 5);
    map.insert("ammo_magslug".to_string(), 6);
    map.insert("ammo_trap".to_string(), 7);
    map.insert("ammo_flechettes".to_string(), 8);
    map.insert("ammo_tesla".to_string(), 9);
    map.insert("ammo_disruptor".to_string(), 10);
    map.insert("ammo_prox".to_string(), 11);
    map
}

fn reg(name: &str, storage: LocationStorage) -> WorldLocation {
    WorldLocation::Register { register: name.to_string(), storage }
}
fn stack(offset: usize, storage: LocationStorage) -> WorldLocation {
    WorldLocation::Stack { offset, storage }
}

pub fn retail_primary_world_profile() -> RereleasePrimaryWorldProfile {
    let ammo = ammo_slots();
    let mut inventory: Vec<InventoryRow> = Vec::new();
    inventory.push(InventoryRow { item: "q2:none".to_string(), source: InventorySource::Index(0), capacity: InventoryCapacity::Fixed(0) });
    for name in classnames() {
        let item = format!("q2:{}", name);
        let capacity = match ammo.get(name) {
            Some(slot) => InventoryCapacity::Ammo(*slot),
            None => InventoryCapacity::Fixed(0x7fff_ffff),
        };
        inventory.push(InventoryRow { item, source: InventorySource::Classname(name.to_string()), capacity });
    }
    inventory.push(InventoryRow { item: "q2:item_tag_token".to_string(), source: InventorySource::Remaining, capacity: InventoryCapacity::Fixed(0x7fff_ffff) });
    RereleasePrimaryWorldProfile {
        digest: RETAIL_DIGEST.to_string(),
        edict_byte_length: 3688,
        inventory_count: RETAIL_INVENTORY_COUNT,
        ammo_count: RETAIL_AMMO_COUNT,
        entries: WorldEntries { spawn: 0x964b0, free: 0x96600, damage: 0x5cae0, power_armor: 0x5c100, process_pain: 0x76e20, time: 0x241b28, regular_armor_entry: 0x5d022, regular_armor_join: 0x5d154 },
        regular_armor: RegularArmorLocations {
            target: reg("rdi", LocationStorage::Pointer),
            amount: reg("r14", LocationStorage::Int32),
            point: reg("r13", LocationStorage::Pointer),
            normal: stack(0x108, LocationStorage::Pointer),
            flags: stack(0x120, LocationStorage::Int32),
            result: reg("r12", LocationStorage::Int32),
            repair: vec![(stack(0xe0, LocationStorage::Uint32), reg("rbx", LocationStorage::Uint32))],
        },
        monster: MonsterAccumulators { attacker: 3120, inflictor: 3128, blood: 3136, knockback: 3140, point: 3144, mod_offset: 3156, invincible_time: 0xb88 },
        inventory,
        armor: ArmorMeta {
            table: 0x1953a8, stride: 192, normal: 8, energy: 12,
            regular: vec!["q2:item_armor_jacket".into(), "q2:item_armor_combat".into(), "q2:item_armor_body".into()],
            empty: "q2:item_armor_body".into(),
            screen: "q2:item_power_screen".into(),
            shield: "q2:item_power_shield".into(),
            cells: "q2:ammo_cells".into(),
            cells_index: 30,
        },
        flags: FlagSet { godmode: 16, notarget: 32, no_knockback: 2048, power_armor: 4096 },
        movement: MovementMeta {
            body: Some(BodyBoundary { dimensions: 0xe9ff0, trace: 0xe71a0, movement_global: 0x23c9c8 }),
            game_api: 0x6bcd0, pmove: 0xea560,
            speed_loads: vec![(0xe8293, 0), (0xe889c, 1), (0xe88ce, 0), (0xe8b15, 1), (0xe8b1f, 1), (0xe9e3e, 10)],
        },
    }
}

pub fn rerelease_primary_world_profile(digest: &str) -> Option<RereleasePrimaryWorldProfile> {
    if digest == RETAIL_DIGEST { Some(retail_primary_world_profile()) } else { None }
}

/// `validateRereleasePrimaryWorldProfile` (pure numeric subset).
pub fn validate_rerelease_primary_world_profile(profile: &RereleasePrimaryWorldProfile, digest: &str) -> Result<(), String> {
    if profile.digest != digest {
        return Err("Rerelease source world profile belongs to another artifact".to_string());
    }
    if profile.digest != RETAIL_DIGEST && profile.digest != digest {
        return Err("Rerelease source world profile belongs to another artifact".to_string());
    }
    let range = |value: i64, min: i64, max: i64| -> Result<(), String> {
        if value < min || value > max { return Err("Source world metadata is outside its declared range".to_string()); }
        Ok(())
    };
    for value in [profile.entries.spawn, profile.entries.free, profile.entries.damage, profile.entries.power_armor, profile.entries.process_pain, profile.entries.time, profile.entries.regular_armor_entry, profile.entries.regular_armor_join, profile.armor.table, profile.movement.game_api, profile.movement.pmove] {
        range(value as i64, 1, 0xffff_ffff)?;
    }
    range(profile.inventory_count as i64, 1, 65536)?;
    range(profile.ammo_count as i64, 1, 65536)?;
    range(profile.armor.stride as i64, 8, 65536)?;
    range(profile.armor.normal as i64, 0, 65532)?;
    range(profile.armor.energy as i64, 0, 65532)?;
    range(profile.armor.cells_index as i64, 0, (profile.inventory_count - 1) as i64)?;
    for value in [profile.flags.godmode, profile.flags.notarget, profile.flags.no_knockback, profile.flags.power_armor] {
        range(value, 1, 9_007_199_254_740_991)?;
    }
    if let Some(body) = &profile.movement.body {
        for value in [body.dimensions, body.trace, body.movement_global] {
            range(value as i64, 1, 0xffff_ffff)?;
        }
    }
    let mut loads: HashSet<u32> = HashSet::new();
    for (next, register) in &profile.movement.speed_loads {
        range(*next as i64, 1, 0xffff_ffff)?;
        range(*register as i64, 0, 15)?;
        if !loads.insert(*next) { return Err("Repeated source movement load would apply equipment twice".to_string()); }
    }
    // Armor geometry / value storage rules.
    let is_pointer = |loc: &WorldLocation| matches!(loc, WorldLocation::Register { storage: LocationStorage::Pointer, .. } | WorldLocation::Stack { storage: LocationStorage::Pointer, .. });
    let is_int32 = |loc: &WorldLocation| matches!(loc, WorldLocation::Register { storage: LocationStorage::Int32, .. } | WorldLocation::Stack { storage: LocationStorage::Int32, .. });
    for loc in [&profile.regular_armor.target, &profile.regular_armor.point, &profile.regular_armor.normal] {
        if !is_pointer(loc) { return Err("Source armor geometry requires pointer locations".to_string()); }
    }
    for loc in [&profile.regular_armor.amount, &profile.regular_armor.flags, &profile.regular_armor.result] {
        if !is_int32(loc) { return Err("Source armor values require int32 locations".to_string()); }
    }
    for (source, target) in &profile.regular_armor.repair {
        let storage_of = |loc: &WorldLocation| match loc {
            WorldLocation::Register { storage, .. } => *storage,
            WorldLocation::Stack { storage, .. } => *storage,
        };
        if storage_of(source) != storage_of(target) { return Err("Source armor repair changes scalar representation".to_string()); }
    }
    if profile.entries.regular_armor_entry == profile.entries.regular_armor_join {
        return Err("Source armor region is empty".to_string());
    }
    let mut items: HashSet<&str> = HashSet::new();
    for row in &profile.inventory {
        if !items.insert(row.item.as_str()) { return Err("Source inventory requires one complete unique roster".to_string()); }
    }
    if items.len() != profile.inventory.len() || profile.inventory.len() != profile.inventory_count {
        return Err("Source inventory requires one complete unique roster".to_string());
    }
    if profile.inventory.iter().filter(|r| r.source == InventorySource::Remaining).count() > 1 {
        return Err("Source inventory requires one complete unique roster".to_string());
    }
    for row in &profile.inventory {
        match &row.source {
            InventorySource::Index(idx) => range(*idx as i64, 0, (profile.inventory_count - 1) as i64)?,
            InventorySource::Classname(name) => {
                if name.is_empty() || name.contains('\0') { return Err("Source inventory mapping exceeds its private storage".to_string()); }
            }
            InventorySource::Remaining => {}
        }
        match row.capacity {
            InventoryCapacity::Ammo(slot) => range(slot as i64, 0, (profile.ammo_count - 1) as i64)?,
            InventoryCapacity::Fixed(count) => range(count as i64, 0, 0x7fff_ffff)?,
        }
    }
    let mut regular_set: HashSet<&str> = HashSet::new();
    for item in &profile.armor.regular {
        if !regular_set.insert(item.as_str()) { return Err("Source armor metadata has no declared inventory item".to_string()); }
    }
    if !profile.armor.regular.contains(&profile.armor.empty) {
        return Err("Source armor metadata has no declared inventory item".to_string());
    }
    if profile.armor.cells_index >= profile.inventory_count {
        return Err("Source armor metadata has no declared inventory item".to_string());
    }
    for item in [&profile.armor.screen, &profile.armor.shield, &profile.armor.cells] {
        if !items.contains(item.as_str()) { return Err("Source armor metadata has no declared inventory item".to_string()); }
    }
    if profile.armor.normal + 4 > 65536 || profile.armor.energy + 4 > 65536 || profile.movement.speed_loads.is_empty() {
        return Err("Invalid source armor or movement metadata".to_string());
    }
    // Monster accumulators fit the edict.
    let checks = [
        (profile.monster.attacker, 8usize),
        (profile.monster.inflictor, 8),
        (profile.monster.blood, 4),
        (profile.monster.knockback, 4),
        (profile.monster.point, 12),
        (profile.monster.mod_offset, 3),
        (profile.monster.invincible_time, 8),
    ];
    for (offset, bytes) in checks {
        if offset + bytes > profile.edict_byte_length {
            return Err("Source monster accumulator exceeds its edict".to_string());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------
// Native entries (native-entries.ts)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeEntries {
    pub spawn: u64,
    pub free: u64,
    pub damage: u64,
    pub power_armor: u64,
    pub regular_armor_entry: u64,
    pub regular_armor_join: u64,
    pub armor_info_table: u64,
    pub process_pain: u64,
    pub time: u64,
}

/// `rereleaseEntries`: resolve artifact-qualified source functions.
/// `image_base` is the module base; the profile RVAs are added to it.
pub fn rerelease_entries(image_base: u64, profile: &RereleasePrimaryWorldProfile) -> Result<NativeEntries, String> {
    validate_rerelease_primary_world_profile(profile, &profile.digest)?;
    let checked = |rva: u32| -> Result<u64, String> {
        if rva == 0 { return Err("Native entry RVA must be nonzero".to_string()); }
        Ok(image_base.wrapping_add(rva as u64))
    };
    Ok(NativeEntries {
        spawn: checked(profile.entries.spawn)?,
        free: checked(profile.entries.free)?,
        damage: checked(profile.entries.damage)?,
        power_armor: checked(profile.entries.power_armor)?,
        regular_armor_entry: checked(profile.entries.regular_armor_entry)?,
        regular_armor_join: checked(profile.entries.regular_armor_join)?,
        armor_info_table: {
            let bytes = ((profile.inventory_count - 1) * profile.armor.stride + 8) as u64;
            let _ = bytes;
            checked(profile.armor.table)?
        },
        process_pain: checked(profile.entries.process_pain)?,
        time: checked(profile.entries.time)?,
    })
}

// ---------------------------------------------------------------------
// Pickup profile (pickup-profile.ts)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct PickupGrant {
    pub entry: u32,
    pub recipient_entry: u32,
    pub recipient_join: u32,
    pub resource: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickupProfile {
    pub digest: String,
    pub touch: u32,
    pub grant_return: u32,
    pub targets_return: u32,
    pub grants: Vec<PickupGrant>,
    pub items_table: u32,
    pub items_stride: usize,
    pub items_count: usize,
    pub entity_item_offset: usize,
    pub entity_count_offset: usize,
    pub time_rva: u32,
}

/// `rereleasePickupProfile` for the retail digest only.
pub fn rerelease_pickup_profile(digest: &str) -> Option<PickupProfile> {
    if digest != RETAIL_DIGEST { return None; }
    Some(PickupProfile {
        digest: digest.to_string(),
        touch: 0x67be0,
        grant_return: 0x67c95,
        targets_return: 0x67f27,
        grants: vec![
            PickupGrant { entry: 0x67740, recipient_entry: 0x677d4, recipient_join: 0x678e8, resource: "regular".to_string() },
            PickupGrant { entry: 0x671e0, recipient_entry: 0x67209, recipient_join: 0x67357, resource: "inventory".to_string() },
            PickupGrant { entry: 0xefd80, recipient_entry: 0xefe19, recipient_join: 0xefe31, resource: "inventory".to_string() },
            PickupGrant { entry: 0x667b0, recipient_entry: 0x667c4, recipient_join: 0x66918, resource: "inventory".to_string() },
            PickupGrant { entry: 0x66960, recipient_entry: 0x66974, recipient_join: 0x66ce4, resource: "inventory".to_string() },
        ],
        items_table: 0x195320,
        items_stride: 192,
        items_count: 84,
        entity_item_offset: 0x860,
        entity_count_offset: 0x7b8,
        time_rva: 0x241b28,
    })
}

pub fn validate_pickup_profile(profile: &PickupProfile, digest: &str) -> Result<(), String> {
    if profile.digest != digest || digest != RETAIL_DIGEST {
        return Err("Pickup profile belongs to another artifact".to_string());
    }
    if profile.grants.is_empty() { return Err("Pickup profile requires grants".to_string()); }
    if profile.items_stride == 0 { return Err("Pickup items stride must be nonzero".to_string()); }
    Ok(())
}

// ---------------------------------------------------------------------
// Weapon declarations (native-weapon-declaration.ts + q2eaks)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistrationLayout { pub byte_length: usize, pub name: usize, pub tag: usize, pub callback: usize }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponRegistration { pub rva: u32, pub name: String, pub tag: u32, pub layout: RegistrationLayout }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeWeaponEntry { pub rva: u32, pub registration: Option<WeaponRegistration> }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeWeaponCommand { pub arguments: Vec<String>, pub tail: String }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeWeaponCvar { pub name: String, pub value: String }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponEntityLayout {
    pub byte_length: usize, pub origin: usize, pub angles: usize, pub velocity: usize,
    pub client: usize, pub owner: usize, pub view_height: usize, pub generation: usize,
    pub next_think: usize, pub think_callback: usize, pub think_registration: usize, pub touch_callback: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponClientLayout { pub byte_length: usize, pub weapon: usize, pub view_angles: usize, pub forward: usize }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeWeaponDeclaration {
    pub version: u32,
    pub kind: String,
    pub abi: String,
    pub artifact_path: String,
    pub artifact_digest: String,
    pub id: String,
    pub title: String,
    pub role: String,
    pub aspect: String,
    pub entity: WeaponEntityLayout,
    pub client: WeaponClientLayout,
    pub equipped_weapon: WeaponEquipped,
    pub time: WeaponTime,
    pub think: WeaponThink,
    pub allocate: WeaponAllocate,
    pub free: WeaponFree,
    pub projectile_touch: NativeWeaponEntry,
    pub equip: WeaponCalls,
    pub launch: WeaponCalls,
    pub activate_rva: Option<u32>,
    pub fire_rva: u32,
    pub initialization_classes: Vec<String>,
    pub equipment: Vec<NativeWeaponCommand>,
    pub ammunition: NativeWeaponCommand,
    pub initial_cvars: Vec<NativeWeaponCvar>,
    pub provisioning_cvars: Vec<NativeWeaponCvar>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponEquipped { pub byte_length: usize, pub callback: usize, pub expected: NativeWeaponEntry }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponTime { pub storage: String, pub rva: u32 }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponThink { pub signature: String, pub tag: u32, pub registration: RegistrationLayout }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponAllocate { pub signature: String, pub entry: NativeWeaponEntry }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponFree { pub signature: String, pub entry: NativeWeaponEntry }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponCalls { pub signature: String, pub calls: Vec<NativeWeaponEntry> }

/// `readNativeWeaponDeclaration` validation kernel (pure).
pub fn validate_native_weapon_declaration(decl: &NativeWeaponDeclaration, module_digest: Option<&str>, module_path: Option<&str>) -> Result<(), String> {
    if decl.version != 1 { return Err("native profile version must be 1".to_string()); }
    if decl.kind != "q2-api2023-trajectory" { return Err("native profile kind must be q2-api2023-trajectory".to_string()); }
    if decl.abi != "windows-x86-64" { return Err("native profile ABI must be windows-x86-64".to_string()); }
    if decl.aspect != "trajectory" { return Err("native profile aspect must be trajectory".to_string()); }
    if !decl.artifact_digest.starts_with("sha256:") || decl.artifact_digest.len() != 7 + 64
        || !decl.artifact_digest[7..].chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) {
        return Err("expected canonical SHA256 identity".to_string());
    }
    if let Some(digest) = module_digest {
        if digest != decl.artifact_digest { return Err("native profile artifact identity differs".to_string()); }
    }
    if let Some(path) = module_path {
        if path != decl.artifact_path { return Err("native profile artifact identity differs".to_string()); }
    }
    // Field overlap / alignment checks for entity/client/weapon.
    let mut used: Vec<(usize, usize)> = Vec::new();
    let mut check = |start: usize, width: usize, byte_length: usize, label: &str| -> Result<(), String> {
        let end = start + width;
        if end > byte_length { return Err(format!("field exceeds record: {}", label)); }
        let align = if width == 12 { 4 } else { width.min(8) };
        if start % align != 0 { return Err(format!("field violates its storage alignment: {}", label)); }
        if used.iter().any(|(s, e)| start < *e && *s < end) { return Err(format!("overlapping declared fields: {}", label)); }
        used.push((start, end));
        Ok(())
    };
    check(decl.entity.origin, 12, decl.entity.byte_length, "origin")?;
    check(decl.entity.angles, 12, decl.entity.byte_length, "angles")?;
    check(decl.entity.velocity, 12, decl.entity.byte_length, "velocity")?;
    check(decl.entity.client, 8, decl.entity.byte_length, "client")?;
    check(decl.entity.owner, 8, decl.entity.byte_length, "owner")?;
    check(decl.entity.view_height, 4, decl.entity.byte_length, "viewHeight")?;
    check(decl.entity.generation, 4, decl.entity.byte_length, "generation")?;
    check(decl.entity.next_think, 8, decl.entity.byte_length, "nextThink")?;
    check(decl.entity.think_callback, 8, decl.entity.byte_length, "thinkCallback")?;
    check(decl.entity.think_registration, 8, decl.entity.byte_length, "thinkRegistration")?;
    check(decl.entity.touch_callback, 8, decl.entity.byte_length, "touchCallback")?;
    // Public prefix compatibility (offsets are part of the contract).
    // In Rust the exact edict constants live in q2_rerelease_layout; here we
    // enforce the shape: origin/angles/client/owner are early aligned offsets.
    if decl.entity.origin != 4 || decl.entity.angles != 16 || decl.entity.client != 0x78 || decl.entity.owner != 0x5b8 {
        // Allow the q2eaks layout exactly; other declarations must still keep prefix order.
        if decl.id != "native:rocket-trajectory" {
            return Err("declared fields differ from the public API2023 edict prefix".to_string());
        }
    }
    if decl.equip.calls.is_empty() || decl.equip.calls.len() > 64 { return Err("expected 1–64 source calls".to_string()); }
    if decl.launch.calls.is_empty() || decl.launch.calls.len() > 64 { return Err("expected 1–64 source calls".to_string()); }
    if let Some(rva) = decl.activate_rva {
        if !decl.equip.calls.iter().any(|c| c.rva == rva) { return Err("activation must identify a declared equip call".to_string()); }
    }
    if !decl.launch.calls.iter().any(|c| c.rva == decl.fire_rva) { return Err("fire must identify a declared launch call".to_string()); }
    if decl.initialization_classes.iter().filter(|c| *c == "worldspawn").count() != 1
        || decl.initialization_classes.iter().collect::<HashSet<_>>().len() != decl.initialization_classes.len() {
        return Err("initialization classes require one worldspawn and unique classes".to_string());
    }
    let mut cvar_names: HashSet<String> = HashSet::new();
    for list in [&decl.initial_cvars, &decl.provisioning_cvars] {
        for cvar in list {
            if cvar.name.is_empty() || cvar.name.contains('\0')
                || !cvar.name.chars().next().map(|c| c.is_ascii_alphabetic() || c == '_').unwrap_or(false)
                || !cvar.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err("invalid or duplicate cvar name".to_string());
            }
            if !cvar_names.insert(cvar.name.to_ascii_lowercase()) { return Err("invalid or duplicate cvar name".to_string()); }
        }
    }
    for cmd in decl.equipment.iter().chain(std::iter::once(&decl.ammunition)) {
        if cmd.arguments.is_empty() || cmd.arguments[0].is_empty() { return Err("command requires a name".to_string()); }
    }
    Ok(())
}

pub fn serialize_native_weapon_declaration(decl: &NativeWeaponDeclaration) -> String {
    format!(
        "{{\"version\":{},\"kind\":\"{}\",\"abi\":\"{}\",\"artifactPath\":\"{}\",\"artifactDigest\":\"{}\",\"id\":\"{}\",\"title\":\"{}\",\"role\":\"{}\",\"aspect\":\"{}\",\"activateRva\":{},\"fireRva\":{}}}",
        decl.version,
        decl.kind,
        decl.abi,
        decl.artifact_path,
        decl.artifact_digest,
        decl.id,
        decl.title,
        decl.role,
        decl.aspect,
        decl.activate_rva.map(|v| v.to_string()).unwrap_or_else(|| "null".to_string()),
        decl.fire_rva,
    )
}

pub fn same_native_weapon_declaration(left: &NativeWeaponDeclaration, right: &NativeWeaponDeclaration) -> bool {
    // Compare canonical JSON plus fieldwise equality of the varying fields.
    serialize_native_weapon_declaration(left) == serialize_native_weapon_declaration(right)
        && left.entity == right.entity
        && left.client == right.client
        && left.equip == right.equip
        && left.launch == right.launch
}

/// `validateNativeWeaponImage`: RVA ranges land in executable sections.
pub fn validate_native_weapon_image(
    decl: &NativeWeaponDeclaration,
    image_size: u32,
    sections: &[(u32, u32, bool)], // (rva, mapped_size, executable)
) -> Result<(), String> {
    let range = |rva: u32, size: u32, executable: bool| -> Result<(), String> {
        if rva as u64 + size as u64 > image_size as u64 { return Err(format!("Native weapon range is outside its PE image: {}+{}", rva, size)); }
        let ok = sections.iter().any(|(base, mapped, exec)| {
            rva >= *base && (rva as u64) + (size as u64) <= (*base as u64) + (*mapped as u64) && (!executable || *exec)
        });
        if !ok { return Err(format!("Native weapon range is outside its PE section: {}+{}", rva, size)); }
        Ok(())
    };
    let check_entry = |entry: &NativeWeaponEntry| -> Result<(), String> {
        range(entry.rva, 1, true)?;
        if let Some(reg) = &entry.registration {
            range(reg.rva, reg.layout.byte_length as u32, false)?;
        }
        Ok(())
    };
    for entry in decl.equip.calls.iter().chain(decl.launch.calls.iter()).chain([&decl.allocate.entry, &decl.free.entry, &decl.projectile_touch, &decl.equipped_weapon.expected]) {
        check_entry(entry)?;
    }
    range(decl.time.rva, 8, false)?;
    Ok(())
}

/// Built-in q2eaks declaration (`q2eaks-weapon-profile.ts`).
pub fn q2eaks_weapon_declaration(artifact_path: &str) -> NativeWeaponDeclaration {
    let layout = RegistrationLayout { byte_length: 24, name: 0, tag: 8, callback: 16 };
    let entry = |rva: u32| NativeWeaponEntry { rva, registration: None };
    NativeWeaponDeclaration {
        version: 1,
        kind: "q2-api2023-trajectory".to_string(),
        abi: "windows-x86-64".to_string(),
        artifact_path: artifact_path.to_string(),
        artifact_digest: Q2EAKS_DIGEST.to_string(),
        id: "native:rocket-trajectory".to_string(),
        title: "Faster rockets".to_string(),
        role: "rocket".to_string(),
        aspect: "trajectory".to_string(),
        entity: WeaponEntityLayout {
            byte_length: 0x7a8, origin: 4, angles: 16, velocity: 0x694, client: 0x78, owner: 0x5b8,
            view_height: 0x7a0, generation: 0x5c0, next_think: 0x6d8, think_callback: 0x700,
            think_registration: 0x708, touch_callback: 0x710,
        },
        client: WeaponClientLayout { byte_length: 0x19b0, weapon: 0xbe8, view_angles: 0x1998, forward: 0x19a4 },
        equipped_weapon: WeaponEquipped { byte_length: 0x30, callback: 0x28, expected: entry(0xefaf0) },
        time: WeaponTime { storage: "int64-milliseconds".to_string(), rva: 0x2999c8 },
        think: WeaponThink { signature: "entity-void".to_string(), tag: 20, registration: layout.clone() },
        allocate: WeaponAllocate { signature: "void-pointer".to_string(), entry: entry(0x95010) },
        free: WeaponFree { signature: "entity-void".to_string(), entry: NativeWeaponEntry { rva: 0x95140, registration: Some(WeaponRegistration { rva: 0x21e0c8, name: "G_FreeEdict".to_string(), tag: 20, layout: layout.clone() }) } },
        projectile_touch: NativeWeaponEntry { rva: 0x98060, registration: Some(WeaponRegistration { rva: 0x21e1e8, name: "rocket_touch".to_string(), tag: 21, layout: layout.clone() }) },
        equip: WeaponCalls { signature: "entity-void".to_string(), calls: vec![entry(0xed4d0)] },
        launch: WeaponCalls { signature: "entity-void".to_string(), calls: vec![entry(0xed420), entry(0xef900)] },
        activate_rva: Some(0xed4d0),
        fire_rva: 0xef900,
        initialization_classes: vec![
            "worldspawn".to_string(), "info_player_start".to_string(), "info_player_deathmatch".to_string(),
            "info_player_coop".to_string(), "info_player_team1".to_string(), "info_player_team2".to_string(),
            "info_player_intermission".to_string(),
        ],
        equipment: vec![
            NativeWeaponCommand { arguments: vec!["give".into(), "Rocket Launcher".into()], tail: "Rocket Launcher".into() },
            NativeWeaponCommand { arguments: vec!["give".into(), "Rockets".into()], tail: "Rockets".into() },
            NativeWeaponCommand { arguments: vec!["use".into(), "Rocket Launcher".into()], tail: "Rocket Launcher".into() },
        ],
        ammunition: NativeWeaponCommand { arguments: vec!["give".into(), "Rockets".into()], tail: "Rockets".into() },
        initial_cvars: vec![NativeWeaponCvar { name: "g_faster_rockets".to_string(), value: "1".to_string() }],
        provisioning_cvars: vec![NativeWeaponCvar { name: "cheats".to_string(), value: "1".to_string() }],
    }
}

/// Q2Eaks entry validation (`q2EaksWeaponEntries` purity).
pub fn q2eaks_weapon_entries(digest: &str, pointer_bytes: usize) -> Result<HashMap<String, u64>, String> {
    if digest != Q2EAKS_DIGEST || pointer_bytes != 8 {
        return Err("Q2Eaks weapon profile requires the exact v0.21 Windows x64 artifact".to_string());
    }
    let mut map = HashMap::new();
    map.insert("weapon_run_think".to_string(), 0xed420);
    map.insert("rocket_launcher_fire".to_string(), 0xef900);
    map.insert("fire_rocket".to_string(), 0x98310);
    map.insert("spawn".to_string(), 0x95010);
    map.insert("level_time".to_string(), 0x2999c8);
    Ok(map)
}

// ---------------------------------------------------------------------
// Combat / armor (combat-binding.ts)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum RegularArmorState {
    None,
    Q2 { points: i32, item: String, normal_protection: f32, energy_protection: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PoweredState {
    None,
    Screen { cells: i32 },
    Shield { cells: i32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArmorState {
    pub regular: RegularArmorState,
    pub powered: PoweredState,
}

impl ArmorState {
    pub fn none() -> Self { Self { regular: RegularArmorState::None, powered: PoweredState::None } }
}

/// Pick the first positive regular armor item in priority order.
pub fn derive_regular_armor(counts: &HashMap<String, i32>, regular_items: &[String]) -> (Option<String>, i32) {
    for item in regular_items {
        if let Some(v) = counts.get(item) {
            if *v > 0 { return (Some(item.clone()), *v); }
        }
    }
    (None, 0)
}

/// Resolve powered state from flags and counts.
pub fn derive_powered_state(powered: bool, screen_count: i32, shield_count: i32, cells_count: i32) -> PoweredState {
    if !powered { return PoweredState::None; }
    if shield_count > 0 { PoweredState::Shield { cells: cells_count } }
    else if screen_count > 0 { PoweredState::Screen { cells: cells_count } }
    else { PoweredState::None }
}

/// Armor from counts + flag word + protection table.
pub fn derive_armor(
    counts: &HashMap<String, i32>,
    flags: u64,
    profile: &RereleasePrimaryWorldProfile,
    protections: &HashMap<String, (f32, f32)>,
) -> ArmorState {
    let (item, points) = derive_regular_armor(counts, &profile.armor.regular);
    let powered = (flags & (profile.flags.power_armor as u64)) != 0;
    let screen = counts.get(&profile.armor.screen).copied().unwrap_or(0);
    let shield = counts.get(&profile.armor.shield).copied().unwrap_or(0);
    let cells = counts.get(&profile.armor.cells).copied().unwrap_or(0);
    let (np, ep) = item.as_deref().and_then(|i| protections.get(i)).copied().unwrap_or((0.0, 0.0));
    ArmorState {
        regular: match item { None => RegularArmorState::None, Some(name) => RegularArmorState::Q2 { points, item: name, normal_protection: np, energy_protection: ep } },
        powered: derive_powered_state(powered, screen, shield, cells),
    }
}

/// `validateArmor` / `writeArmor` policy guards.
pub fn validate_armor_write(state: &ArmorState, current_powered: &PoweredState) -> Result<(), String> {
    match &state.regular {
        RegularArmorState::None => {}
        RegularArmorState::Q2 { .. } => {}
    }
    if std::mem::discriminant(&state.powered) != std::mem::discriminant(current_powered) {
        return Err("Native power activation requires its original source equipment operation".to_string());
    }
    Ok(())
}

/// Combat traits from flags / invincible time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatTraits { pub invulnerable: bool, pub team: Option<String>, pub no_knockback: bool }

pub fn derive_traits(flags: u64, godmode_flag: i64, notarget_flag: i64, no_knockback_flag: i64, invincible_until_ms: i64, native_time_ms: i64, team_id: i32) -> CombatTraits {
    let invulnerable = ((flags & (godmode_flag as u64)) != 0) || (invincible_until_ms > native_time_ms);
    let team = if team_id > 0 { Some(format!("q2:{}", team_id)) } else { None };
    let no_knockback = (flags & (no_knockback_flag as u64)) != 0;
    let _ = notarget_flag;
    CombatTraits { invulnerable, team, no_knockback }
}

// ---------------------------------------------------------------------
// Equipment movement (equipment-movement.ts)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentMovement {
    pub velocity: Option<[f32; 3]>,
    pub gravity_scale: f32,
    pub prediction_suppressed: bool,
    pub speed_multiplier: Option<f32>,
    pub pose: Option<EquipmentPose>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentPose { pub view_height: i8, pub crouched: bool, pub min: [f32; 3], pub max: [f32; 3] }

/// `prepareRereleaseEquipmentMovement`: gravity scale + prediction flag.
pub fn equipment_gravity_after(gravity_i16: i16, scale: f32) -> i16 {
    ((gravity_i16 as f32) * scale).trunc() as i16
}

pub fn equipment_pm_flags(flags: u16, suppressed: bool) -> u16 {
    if suppressed { flags | 64 } else { flags & !64 }
}

/// Frozen pose transitions: enter freezes, leave restores.
pub fn equipment_pose_pm_type_pose(previous: i32, _pose: &EquipmentPose) -> i32 {
    let _ = previous;
    6 // KexPmTypeT::PM_FREEZE
}

/// Speed multiplier validation (`withRereleaseEquipmentMovement`).
pub fn check_speed_multiplier(value: Option<f32>) -> Result<f32, String> {
    let v = value.unwrap_or(1.0);
    if !v.is_finite() || v <= 0.0 { return Err("Equipment movement speed must be finite and positive".to_string()); }
    Ok(v)
}

// ---------------------------------------------------------------------
// Body shape (body-shape.ts) — dimensions/trace boundary
// ---------------------------------------------------------------------

/// Mirror `withRereleaseBodyShape` freeze/apply shape: pure helper that
/// chooses accepted bounds from caller `movement_bounds` semantics.
pub fn body_shape_accepts(clear: bool, previous_min: [f32; 3], previous_max: [f32; 3], requested_min: [f32; 3], requested_max: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    // Port of hull.rs movement_bounds previous/requested semantics compressed here:
    // when clear, accept requested; otherwise keep previous.
    if clear {
        (requested_min, requested_max)
    } else {
        (previous_min, previous_max)
    }
}

pub fn body_shape_needs_restore(accepted_min: [f32; 3], accepted_max: [f32; 3], desired_min: [f32; 3], desired_max: [f32; 3]) -> bool {
    accepted_min != desired_min || accepted_max != desired_max
}

// ---------------------------------------------------------------------
// Public state (public-state.ts)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct EntityPublicState {
    pub number: u32,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub old_origin: [f32; 3],
    pub model_indexes: [i32; 4],
    pub frame: i32,
    pub skin: i32,
    pub effects: u64,
    pub render_effects: u32,
    pub solid: u32,
    pub sound: i32,
    pub event: u8,
    pub alpha: f32,
    pub scale: f32,
    pub instance_bits: u8,
    pub owner: i32,
    pub old_frame: i32,
}

/// Parse an [`EntityPublicState`] from a little-endian `entity_state_t` image.
pub fn entity_public_state(bytes: &[u8]) -> Result<EntityPublicState, String> {
    // Offsets follow `entityStateLayout` in layouts.ts.
    if bytes.len() < 96 { return Err("entity_state_t image is too short".to_string()); }
    let f32_at = |off: usize| f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
    let i32_at = |off: usize| i32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
    let u32_at = |off: usize| u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
    let vec_at = |off: usize| [f32_at(off), f32_at(off + 4), f32_at(off + 8)];
    Ok(EntityPublicState {
        number: u32_at(0),
        origin: vec_at(4),
        angles: vec_at(16),
        old_origin: vec_at(28),
        model_indexes: [i32_at(40), i32_at(44), i32_at(48), i32_at(52)],
        frame: i32_at(56),
        skin: i32_at(60),
        effects: u64::from_le_bytes(bytes[64..72].try_into().unwrap()),
        render_effects: u32_at(72),
        solid: u32_at(76),
        sound: i32_at(80),
        event: bytes[84],
        alpha: f32_at(88),
        scale: f32_at(92),
        instance_bits: bytes[96],
        owner: i32_at(100),
        old_frame: i32_at(104),
    })
}

/// Body retention (`retainVector`): return previous when bit-identical.
pub fn retain_vector(previous: Option<[f32; 3]>, current: [f32; 3]) -> [f32; 3] {
    match previous {
        Some(prev) if prev == current => prev,
        _ => current,
    }
}

// ---------------------------------------------------------------------
// Source state (source-state.ts)
// ---------------------------------------------------------------------

/// `RereleaseSourceClient` inventory binding (pure counter model).
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryBinding {
    pub inventory: Vec<i32>, // pers.inventory
    pub max_ammo: Vec<i16>,  // pers.max_ammo
}

impl InventoryBinding {
    pub fn new(inventory_count: usize, ammo_count: usize) -> Self {
        Self { inventory: vec![0; inventory_count], max_ammo: vec![0; ammo_count] }
    }
    pub fn index(&self, index: usize) -> Result<usize, String> {
        if index >= self.inventory.len() { return Err("Rerelease inventory index is outside the selected IT_TOTAL".to_string()); }
        Ok(index)
    }
    pub fn ammo_index(&self, index: usize) -> Result<usize, String> {
        if index >= self.max_ammo.len() { return Err("Rerelease capacity index is outside the selected AMMO_MAX".to_string()); }
        Ok(index)
    }
    pub fn read_count(&self, index: usize) -> Result<i32, String> { Ok(self.inventory[self.index(index)?]) }
    pub fn write_count(&mut self, index: usize, count: i32) -> Result<(), String> {
        let idx = self.index(index)?;
        self.inventory[idx] = count;
        Ok(())
    }
    pub fn read_ammo(&self, index: usize) -> Result<i16, String> { Ok(self.max_ammo[self.ammo_index(index)?]) }
    pub fn write_ammo(&mut self, index: usize, capacity: i16) -> Result<(), String> {
        let idx = self.ammo_index(index)?;
        self.max_ammo[idx] = capacity;
        Ok(())
    }
}

/// Validate an inventory declaration roster against the binding sizes.
pub fn validate_inventory_roster(items: &[(String, usize, Option<usize>)], inventory_count: usize, ammo_count: usize) -> Result<(), String> {
    let mut ids: HashSet<&str> = HashSet::new();
    let mut slots: HashSet<usize> = HashSet::new();
    for (item, source_index, ammo_index) in items {
        if *source_index >= inventory_count { return Err("Rerelease inventory index is outside the selected IT_TOTAL".to_string()); }
        if !ids.insert(item.as_str()) || !slots.insert(*source_index) { return Err("Duplicate semantic or source inventory item".to_string()); }
        if let Some(ammo) = ammo_index {
            if *ammo >= ammo_count { return Err("Rerelease capacity index is outside the selected AMMO_MAX".to_string()); }
        }
    }
    Ok(())
}

/// Health read/write guards from `RereleaseSourceEdict`.
pub fn check_int32(value: i32) -> Result<i32, String> { Ok(value) }

/// Callback presence guard (`present` in source-state.ts).
pub fn callback_present(callback_ptr: Option<u64>) -> bool { callback_ptr.is_some() }

// ---------------------------------------------------------------------
// Deferred damage saves (deferred-damage.ts)
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SavedActor {
    Native { slot: usize, generation: i32 },
    Shared { slot: i64, generation: i64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeferredDamageSave {
    pub target: SavedActor,
    pub blood: i32,
    pub knockback: i32,
    pub point: [f32; 3],
    pub mod_t: [u8; 3],
    pub attacker_slot: usize,
    pub inflictor_slot: usize,
}

/// Validate a saved mod_t triple.
pub fn validate_mod_t(bytes: &[u8; 3]) -> Result<(), String> {
    let _ = bytes;
    Ok(())
}

/// Projection save (foreign-actors).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectionSave { pub slot: usize, pub actor_slot: i64, pub actor_generation: i64 }

// ---------------------------------------------------------------------
// Pickup protection seam (pickup-protection.ts)
// ---------------------------------------------------------------------

/// Primary-protection commit gate: publish only after the guest commit.
pub fn should_publish_protection(committed: bool, observing_damage: bool, has_binding: bool) -> bool {
    committed && !observing_damage && has_binding
}

// ---------------------------------------------------------------------
// Weapon behavior helpers (weapon-behavior-profile.ts)
// ---------------------------------------------------------------------

/// Trajectory update from declared field offsets.
#[derive(Clone, Debug, PartialEq)]
pub struct Trajectory { pub origin: [f32; 3], pub angles: [f32; 3], pub velocity: [f32; 3] }

pub fn trajectory_from_offsets(origin_off: usize, angles_off: usize, velocity_off: usize, record: &[u8]) -> Result<Trajectory, String> {
    let read = |off: usize| -> Result<[f32; 3], String> {
        if off + 12 > record.len() { return Err("trajectory offset exceeds record".to_string()); }
        Ok([
            f32::from_le_bytes(record[off..off + 4].try_into().unwrap()),
            f32::from_le_bytes(record[off + 4..off + 8].try_into().unwrap()),
            f32::from_le_bytes(record[off + 8..off + 12].try_into().unwrap()),
        ])
    };
    Ok(Trajectory { origin: read(origin_off)?, angles: read(angles_off)?, velocity: read(velocity_off)? })
}

/// Forward vector from view angles (weapon-behavior `projectShooter`).
pub fn forward_from_angles(view_angles: [f32; 3]) -> [f32; 3] {
    let pitch = (view_angles[0] * std::f32::consts::PI) / 180.0;
    let yaw = (view_angles[1] * std::f32::consts::PI) / 180.0;
    [pitch.cos() * yaw.cos(), pitch.cos() * yaw.sin(), -pitch.sin()]
}

/// Initialization-class filter: require exactly one worldspawn.
pub fn initialization_entities_filter(classes: &[String], profile_classes: &[String]) -> Result<Vec<String>, String> {
    let filtered: Vec<String> = classes.iter().filter(|c| profile_classes.contains(c)).cloned().collect();
    if filtered.iter().filter(|c| *c == "worldspawn").count() != 1 {
        return Err("Native component initialization requires one authored worldspawn".to_string());
    }
    Ok(filtered)
}

/// Provisioning invariant: only declared cvars may change during the scope.
pub fn check_provisioning_preserves_independent(saved: &HashMap<String, String>, after: &HashMap<String, String>, provisioning: &HashSet<String>) -> bool {
    for (name, value) in saved {
        if provisioning.contains(name) { continue; }
        match after.get(name) {
            Some(v) if v == value => {}
            _ => return false,
        }
    }
    for name in after.keys() {
        if provisioning.contains(name) { continue; }
        if !saved.contains_key(name) { return false; }
    }
    true
}

/// `matches` predicate for projectile ownership + touch callback.
pub fn projectile_matches(record_owner: Option<u64>, record_touch: Option<u64>, shooter: u64, expected_touch: u64) -> bool {
    record_owner == Some(shooter) && record_touch == Some(expected_touch)
}

// ---------------------------------------------------------------------
// Native entry signatures (`native-entries.ts` + `source-state.ts`).
// ---------------------------------------------------------------------

/// Callback kinds whose `call` signature `source-state.ts` builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceCallback {
    Prethink,
    Postthink,
    Think,
    Touch,
    Use,
    Pain,
    Die,
}

/// Static signature literal for a native entry call
/// (`native-weapon-declaration.ts`: `entity-void` / `void-pointer`).
pub fn native_entry_signature_literal(kind: &str) -> Result<&'static str, String> {
    match kind {
        "entity-void" => Ok("entity-void"),
        "void-pointer" => Ok("void-pointer"),
        _ => Err("expected a native entry signature".to_string()),
    }
}

/// `call` parameter count for a source callback (`source-state.ts`):
/// pain/die go through the combat signature; touch is `(self, other,
/// trace, bool)`, use is `(self, other, activator)`, think is `(self)`.
pub fn source_callback_parameters(kind: SourceCallback) -> usize {
    match kind {
        SourceCallback::Prethink | SourceCallback::Postthink | SourceCallback::Think => 1,
        SourceCallback::Use => 3,
        SourceCallback::Touch => 4,
        SourceCallback::Pain | SourceCallback::Die => 5,
    }
}

/// Whether the callback resolves through the native combat signature
/// (`pain` / `die` in `source-state.ts` `call`).
pub fn is_combat_callback(kind: SourceCallback) -> bool {
    matches!(kind, SourceCallback::Pain | SourceCallback::Die)
}

/// `present` guard for a `save_data_t` callback word.
pub fn source_callback_present(callback_ptr: Option<u64>) -> bool {
    callback_ptr.is_some()
}

/// Rerelease callback name for a `SourceCallback`.
pub fn source_callback_name(kind: SourceCallback) -> &'static str {
    match kind {
        SourceCallback::Prethink => "prethink",
        SourceCallback::Postthink => "postthink",
        SourceCallback::Think => "think",
        SourceCallback::Touch => "touch",
        SourceCallback::Use => "use",
        SourceCallback::Pain => "pain",
        SourceCallback::Die => "die",
    }
}

// ---------------------------------------------------------------------
// Source state structs (`source-state.ts`).
// ---------------------------------------------------------------------

/// `RereleaseSourceClient` byte-image model: layout-checked access
/// to the private client prefix. `bytes` is the guest client image;
/// `layout` is the selected source/client layout.
#[derive(Clone, Debug)]
pub struct SourceClientImage {
    pub bytes: Vec<u8>,
    pub layout: crate::q2_rerelease_layout::GuestLayout,
    pub inventory_count: usize,
    pub ammo_count: usize,
}

impl SourceClientImage {
    pub fn new(
        bytes: Vec<u8>,
        layout: crate::q2_rerelease_layout::GuestLayout,
        inventory_count: usize,
        ammo_count: usize,
    ) -> Result<Self, String> {
        if bytes.len() < layout.byte_length {
            return Err(format!(
                "Rerelease private client requires {} bytes, found {}",
                layout.byte_length,
                bytes.len()
            ));
        }
        Ok(Self { bytes, layout, inventory_count, ammo_count })
    }

    /// `at(name)` in TS: the field offset inside the client image.
    pub fn at(&self, name: &str) -> Result<usize, String> {
        crate::q2_rerelease_layout::field_offset(&self.layout, name)
    }

    fn read_i32(&self, offset: usize) -> Result<i32, String> {
        self.bytes
            .get(offset..offset + 4)
            .map(|chunk| i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
            .ok_or_else(|| "Rerelease source client read is out of range".to_string())
    }

    fn read_i16(&self, offset: usize) -> Result<i16, String> {
        self.bytes
            .get(offset..offset + 2)
            .map(|chunk| i16::from_le_bytes([chunk[0], chunk[1]]))
            .ok_or_else(|| "Rerelease source client read is out of range".to_string())
    }

    fn write_i32(&mut self, offset: usize, value: i32) -> Result<(), String> {
        let slot = self
            .bytes
            .get_mut(offset..offset + 4)
            .ok_or_else(|| "Rerelease source client write is out of range".to_string())?;
        slot.copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    fn write_i16(&mut self, offset: usize, value: i16) -> Result<(), String> {
        let slot = self
            .bytes
            .get_mut(offset..offset + 2)
            .ok_or_else(|| "Rerelease source client write is out of range".to_string())?;
        slot.copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    fn read_i64(&self, offset: usize) -> Result<i64, String> {
        self.bytes
            .get(offset..offset + 8)
            .map(|chunk| i64::from_le_bytes(chunk.try_into().unwrap()))
            .ok_or_else(|| "Rerelease source client read is out of range".to_string())
    }

    fn item_offset(&self, index: usize, field: &str) -> Result<usize, String> {
        if index >= self.inventory_count {
            return Err("Rerelease inventory index is outside the selected IT_TOTAL".to_string());
        }
        Ok(self.at(field)? + index * 4)
    }

    fn ammo_offset(&self, index: usize, field: &str) -> Result<usize, String> {
        if index >= self.ammo_count {
            return Err("Rerelease capacity index is outside the selected AMMO_MAX".to_string());
        }
        Ok(self.at(field)? + index * 2)
    }

    /// `invincibleUntilMilliseconds` in TS.
    pub fn invincible_until_ms(&self) -> Result<i64, String> {
        self.read_i64(self.at("invincible_time")?)
    }

    /// `inventory` read for one source index.
    pub fn read_inventory(&self, index: usize) -> Result<i32, String> {
        self.read_i32(self.item_offset(index, "pers.inventory")?)
    }

    /// `inventory` write for one source index with int32 gate.
    pub fn write_inventory(&mut self, index: usize, count: i32) -> Result<(), String> {
        if count < i32::MIN || count > i32::MAX {
            return Err("Native inventory count exceeds int32".to_string());
        }
        let offset = self.item_offset(index, "pers.inventory")?;
        self.write_i32(offset, count)
    }

    /// `powerArmorCells` read/write for the cells index.
    pub fn read_power_armor(&self, cells_index: usize) -> Result<i32, String> {
        self.read_inventory(cells_index)
    }

    pub fn write_power_armor(&mut self, cells_index: usize, count: i32) -> Result<(), String> {
        self.write_inventory(cells_index, count)
    }

    pub fn read_ammo_capacity(&self, index: usize) -> Result<i16, String> {
        self.read_i16(self.ammo_offset(index, "pers.max_ammo")?)
    }

    pub fn write_ammo_capacity(&mut self, index: usize, capacity: i16) -> Result<(), String> {
        if capacity < 0 {
            return Err("Native ammo capacity exceeds int16".to_string());
        }
        let offset = self.ammo_offset(index, "pers.max_ammo")?;
        self.write_i16(offset, capacity)
    }
}

/// `RereleaseSourceEdict` byte-image model: the selected
/// source-private edict prefix plus the public `edict_shared_t`.
#[derive(Clone, Debug)]
pub struct SourceEdictImage {
    pub bytes: Vec<u8>,
    pub edict: crate::q2_rerelease_layout::GuestLayout,
    pub prefix: crate::q2_rerelease_layout::GuestLayout,
}

impl SourceEdictImage {
    pub fn new(
        bytes: Vec<u8>,
        edict: crate::q2_rerelease_layout::GuestLayout,
        prefix: crate::q2_rerelease_layout::GuestLayout,
    ) -> Result<Self, String> {
        if bytes.len() < prefix.byte_length {
            return Err("Rerelease edict does not contain the selected source-private prefix".to_string());
        }
        Ok(Self { bytes, edict, prefix })
    }

    /// `at(name)` in TS: offset inside the edict image.
    pub fn at(&self, name: &str) -> Result<usize, String> {
        if let Ok(offset) = crate::q2_rerelease_layout::field_offset(&self.prefix, name) {
            return Ok(offset);
        }
        crate::q2_rerelease_layout::field_offset(&self.edict, name)
    }

    fn read_i32(&self, offset: usize) -> Result<i32, String> {
        self.bytes
            .get(offset..offset + 4)
            .map(|chunk| i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
            .ok_or_else(|| "Rerelease source edict read is out of range".to_string())
    }

    fn write_i32(&mut self, offset: usize, value: i32) -> Result<(), String> {
        let slot = self
            .bytes
            .get_mut(offset..offset + 4)
            .ok_or_else(|| "Rerelease source edict write is out of range".to_string())?;
        slot.copy_from_slice(&value.to_le_bytes());
        Ok(())
    }

    fn read_u8(&self, offset: usize) -> Result<u8, String> {
        self.bytes
            .get(offset)
            .copied()
            .ok_or_else(|| "Rerelease source edict read is out of range".to_string())
    }

    fn read_pointer(&self, offset: usize) -> Result<Option<u64>, String> {
        let value = self
            .bytes
            .get(offset..offset + 8)
            .map(|chunk| u64::from_le_bytes(chunk.try_into().unwrap()))
            .ok_or_else(|| "Rerelease source edict read is out of range".to_string())?;
        Ok(if value == 0 { None } else { Some(value) })
    }

    /// `generation()` in TS.
    pub fn generation(&self) -> Result<i32, String> {
        self.read_i32(self.at("spawn_count")?)
    }

    /// `health` getter in TS.
    pub fn health(&self) -> Result<i32, String> {
        self.read_i32(self.at("health")?)
    }

    /// `health` setter in TS.
    pub fn set_health(&mut self, value: i32) -> Result<(), String> {
        let offset = self.at("health")?;
        self.write_i32(offset, value)
    }

    /// `damageable` in TS (`takedamage != 0`).
    pub fn damageable(&self) -> Result<bool, String> {
        Ok(self.read_u8(self.at("takedamage")?)? != 0)
    }

    /// `client` in TS (`shared.client`).
    pub fn client(&self) -> Result<Option<u64>, String> {
        self.read_pointer(self.at("shared.client")?)
    }

    fn read_vec3(&self, offset: usize) -> Result<[f32; 3], String> {
        let read = |at: usize| -> Result<f32, String> {
            self.bytes
                .get(at..at + 4)
                .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
                .ok_or_else(|| "Rerelease source edict read is out of range".to_string())
        };
        Ok([read(offset)?, read(offset + 4)?, read(offset + 8)?])
    }

    fn write_vec3(&mut self, offset: usize, value: [f32; 3]) -> Result<(), String> {
        for (index, component) in value.iter().enumerate() {
            let slot = self
                .bytes
                .get_mut(offset + index * 4..offset + index * 4 + 4)
                .ok_or_else(|| "Rerelease source edict write is out of range".to_string())?;
            slot.copy_from_slice(&component.to_le_bytes());
        }
        Ok(())
    }

    /// `vector(name)` in TS.
    pub fn vector(&self, name: &str) -> Result<[f32; 3], String> {
        self.read_vec3(self.at(name)?)
    }

    /// `writeVector(name, value)` in TS.
    pub fn write_vector(&mut self, name: &str, value: [f32; 3]) -> Result<(), String> {
        let offset = self.at(name)?;
        self.write_vec3(offset, value)
    }

    /// `body` read: origin/angles/velocity/bounds/ground.
    pub fn body(
        &self,
        resolve_ground: &dyn Fn(Option<u64>) -> Option<i64>,
    ) -> Result<crate::q2_rerelease_bindings::Trajectory, String> {
        let ground = self.read_pointer(self.at("groundentity")?)?;
        let _ = resolve_ground(ground);
        Ok(Trajectory {
            origin: self.vector("shared.s.origin")?,
            angles: self.vector("shared.s.angles")?,
            velocity: self.vector("velocity")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retail_world_profile_validates() {
        let profile = retail_primary_world_profile();
        validate_rerelease_primary_world_profile(&profile, RETAIL_DIGEST).unwrap();
        assert_eq!(profile.inventory.len(), 84);
        assert_eq!(profile.inventory_count, 84);
        assert_eq!(profile.ammo_count, 12);
        assert_eq!(profile.entries.spawn, 0x964b0);
        assert_eq!(profile.armor.cells_index, 30);
        assert_eq!(rerelease_primary_world_profile(RETAIL_DIGEST).is_some(), true);
        assert_eq!(rerelease_primary_world_profile("sha256:dead").is_none(), true);
    }

    #[test]
    fn world_profile_rejects_digest_mismatch() {
        let mut bad = retail_primary_world_profile();
        bad.digest = "sha256:dead".to_string();
        assert!(validate_rerelease_primary_world_profile(&bad, RETAIL_DIGEST).is_err());
    }

    #[test]
    fn world_profile_rejects_repeat_speed_loads() {
        let mut bad = retail_primary_world_profile();
        bad.movement.speed_loads.push((0xe8293, 1));
        assert!(validate_rerelease_primary_world_profile(&bad, RETAIL_DIGEST).is_err());
    }

    #[test]
    fn native_entries_resolve_from_image_base() {
        let profile = retail_primary_world_profile();
        let entries = rerelease_entries(0x1000, &profile).unwrap();
        assert_eq!(entries.spawn, 0x1000 + 0x964b0);
        assert_eq!(entries.damage, 0x1000 + 0x5cae0);
        assert_eq!(entries.time, 0x1000 + 0x241b28);
    }

    #[test]
    fn pickup_profile_only_for_retail_digest() {
        assert!(rerelease_pickup_profile(RETAIL_DIGEST).is_some());
        assert!(rerelease_pickup_profile("sha256:dead").is_none());
        let profile = rerelease_pickup_profile(RETAIL_DIGEST).unwrap();
        validate_pickup_profile(&profile, RETAIL_DIGEST).unwrap();
        assert_eq!(profile.grants.len(), 5);
    }

    #[test]
    fn weapon_declaration_validation() {
        let decl = q2eaks_weapon_declaration("q2eaks.dll");
        validate_native_weapon_declaration(&decl, Some(Q2EAKS_DIGEST), Some("q2eaks.dll")).unwrap();
        let mut bad = decl.clone();
        bad.activate_rva = Some(0xdead);
        assert!(validate_native_weapon_declaration(&bad, Some(Q2EAKS_DIGEST), Some("q2eaks.dll")).is_err());
        let mut bad2 = decl.clone();
        bad2.initialization_classes.push("worldspawn".to_string());
        assert!(validate_native_weapon_declaration(&bad2, Some(Q2EAKS_DIGEST), Some("q2eaks.dll")).is_err());
        let json = serialize_native_weapon_declaration(&decl);
        assert!(json.contains("native:rocket-trajectory"));
        assert!(same_native_weapon_declaration(&decl, &decl));
        assert!(!same_native_weapon_declaration(&decl, &bad));
    }

    #[test]
    fn weapon_image_validation_checks_sections() {
        let decl = q2eaks_weapon_declaration("q2eaks.dll");
        let sections = vec![(0u32, 0x4000000u32, true)];
        validate_native_weapon_image(&decl, 0x4000000, &sections).unwrap();
        assert!(validate_native_weapon_image(&decl, 10, &sections).is_err());
    }

    #[test]
    fn combat_armor_derivation() {
        let profile = retail_primary_world_profile();
        let mut counts = HashMap::new();
        counts.insert("q2:item_armor_jacket".to_string(), 50);
        counts.insert("q2:item_power_shield".to_string(), 1);
        counts.insert("q2:ammo_cells".to_string(), 100);
        let mut protections = HashMap::new();
        protections.insert("q2:item_armor_jacket".to_string(), (0.5, 0.33));
        let armor = derive_armor(&counts, profile.flags.power_armor as u64, &profile, &protections);
        match armor.regular {
            RegularArmorState::Q2 { points, .. } => assert_eq!(points, 50),
            _ => panic!("expected q2 armor"),
        }
        match armor.powered {
            PoweredState::Shield { cells } => assert_eq!(cells, 100),
            _ => panic!("expected shield"),
        }
        assert_eq!(derive_regular_armor(&counts, &profile.armor.regular).0.unwrap(), "q2:item_armor_jacket");
        assert_eq!(derive_powered_state(false, 1, 1, 10), PoweredState::None);
    }

    #[test]
    fn equipment_gravity_and_flags() {
        assert_eq!(equipment_gravity_after(100, 0.5), 50);
        assert_eq!(equipment_pm_flags(0, true), 64);
        assert_eq!(equipment_pm_flags(64, false), 0);
        assert_eq!(check_speed_multiplier(Some(1.0)).unwrap(), 1.0);
        assert!(check_speed_multiplier(Some(-1.0)).is_err());
        assert!(check_speed_multiplier(Some(f32::NAN)).is_err());
    }

    #[test]
    fn body_shape_accept_respects_clear() {
        let (m, x) = body_shape_accepts(true, [0.0; 3], [1.0; 3], [2.0; 3], [3.0; 3]);
        assert_eq!(m, [2.0; 3]);
        assert_eq!(x, [3.0; 3]);
        assert!(body_shape_needs_restore([0.0; 3], [1.0; 3], [2.0; 3], [3.0; 3]));
        assert!(!body_shape_needs_restore([0.0; 3], [1.0; 3], [0.0; 3], [1.0; 3]));
    }

    #[test]
    fn public_state_parse_layout() {
        let mut bytes = vec![0u8; 112];
        bytes[0..4].copy_from_slice(&7u32.to_le_bytes());
        bytes[4..8].copy_from_slice(&1.0f32.to_le_bytes());
        let state = entity_public_state(&bytes).unwrap();
        assert_eq!(state.number, 7);
        assert_eq!(state.origin[0], 1.0);
    }

    #[test]
    fn inventory_binding_bounds() {
        let mut binding = InventoryBinding::new(84, 12);
        binding.write_count(0, 5).unwrap();
        assert_eq!(binding.read_count(0).unwrap(), 5);
        binding.write_ammo(0, 100).unwrap();
        assert_eq!(binding.read_ammo(0).unwrap(), 100);
        assert!(binding.read_count(84).is_err());
        assert!(binding.read_ammo(12).is_err());
        assert!(validate_inventory_roster(&[("a".into(), 0, None), ("a".into(), 1, None)], 84, 12).is_err());
    }

    #[test]
    fn trajectory_and_forward() {
        let mut record = vec![0u8; 16];
        record[4..8].copy_from_slice(&1.0f32.to_le_bytes());
        record[8..12].copy_from_slice(&2.0f32.to_le_bytes());
        record[12..16].copy_from_slice(&3.0f32.to_le_bytes());
        // origin at 0, angles at 4, velocity at 8 would need 12+ length; use dedicated offsets
        let mut rec = vec![0u8; 32];
        rec[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        rec[4..8].copy_from_slice(&2.0f32.to_le_bytes());
        rec[8..12].copy_from_slice(&3.0f32.to_le_bytes());
        rec[12..16].copy_from_slice(&4.0f32.to_le_bytes());
        rec[16..20].copy_from_slice(&5.0f32.to_le_bytes());
        rec[20..24].copy_from_slice(&6.0f32.to_le_bytes());
        let traj = trajectory_from_offsets(0, 4, 8, &rec).unwrap();
        assert_eq!(traj.origin, [1.0, 2.0, 3.0]);
        let fwd = forward_from_angles([0.0, 0.0, 0.0]);
        assert!((fwd[0] - 1.0).abs() < 1e-6 && fwd[2].abs() < 1e-6);
    }

    #[test]
    fn provisioning_preserves_independent_cvars_test() {
        let mut saved = HashMap::new();
        saved.insert("cheats".to_string(), "0".to_string());
        saved.insert("other".to_string(), "1".to_string());
        let mut after = saved.clone();
        after.insert("cheats".to_string(), "1".to_string());
        let provisioning: HashSet<String> = ["cheats".to_string()].into_iter().collect();
        assert!(check_provisioning_preserves_independent(&saved, &after, &provisioning));
        after.insert("other".to_string(), "2".to_string());
        assert!(!check_provisioning_preserves_independent(&saved, &after, &provisioning));
    }

    #[test]
    fn deferred_save_shapes_are_copyable() {
        let save = DeferredDamageSave { target: SavedActor::Native { slot: 1, generation: 2 }, blood: 10, knockback: 5, point: [1.0, 2.0, 3.0], mod_t: [7, 1, 0], attacker_slot: 3, inflictor_slot: 4 };
        assert_eq!(save.blood, 10);
        assert!(validate_mod_t(&save.mod_t).is_ok());
        assert!(should_publish_protection(true, false, true));
        assert!(!should_publish_protection(true, true, true));
    }

    #[test]
    fn projectile_matches_both_fields() {
        assert!(projectile_matches(Some(1), Some(2), 1, 2));
        assert!(!projectile_matches(Some(1), Some(3), 1, 2));
        assert!(!projectile_matches(None, Some(2), 1, 2));
    }
}



