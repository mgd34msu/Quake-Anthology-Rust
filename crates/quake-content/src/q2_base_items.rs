// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base item kernels. Pure core of
//! `src/content/q2/foundation/items.ts`.

/// Ammo definitions: (classname, name).
pub const AMMO_DEFS: [(&str, &str); 6] = [
    ("ammo_shells", "Shells"),
    ("ammo_bullets", "Bullets"),
    ("ammo_cells", "Cells"),
    ("ammo_rockets", "Rockets"),
    ("ammo_slugs", "Slugs"),
    ("ammo_grenades", "Grenades"),
];
/// Weapon names/icons: (key, name, icon).
pub const WEAPON_NAMES: [(&str, &str, &str); 11] = [
    ("blaster", "Blaster", "w_blaster"),
    ("shotgun", "Shotgun", "w_shotgun"),
    ("supershotgun", "Super Shotgun", "w_sshotgun"),
    ("machinegun", "Machinegun", "w_machinegun"),
    ("chaingun", "Chaingun", "w_chaingun"),
    ("grenades", "Grenades", "a_grenades"),
    ("grenadelauncher", "Grenade Launcher", "w_glauncher"),
    ("rocketlauncher", "Rocket Launcher", "w_rlauncher"),
    ("hyperblaster", "HyperBlaster", "w_hyperblaster"),
    ("railgun", "Railgun", "w_railgun"),
    ("bfg", "BFG10K", "w_bfg"),
];
/// Ammo icon ids from `ammunition` in `items.ts`.
pub const AMMO_ICONS: [&str; 6] = [
    "a_shells",
    "a_bullets",
    "a_cells",
    "a_rockets",
    "a_slugs",
    "a_grenades",
];

/// `q2BaseItemIcons`: ammo icons plus all base weapon icons.
pub fn q2_base_item_icons() -> Vec<(String, &'static str)> {
    let mut icons: Vec<(String, &'static str)> = AMMO_DEFS
        .iter()
        .zip(AMMO_ICONS.iter())
        .map(|(entry, icon)| (format!("q2:{}", entry.0), *icon))
        .collect();
    icons.extend(WEAPON_CLASSNAMES.iter().map(|classname| {
        let key = classname.strip_prefix("weapon_").unwrap_or(classname);
        let icon = weapon_name_icon(key).map(|entry| entry.1).unwrap_or("");
        (format!("q2:{classname}"), icon)
    }));
    // The grenades weapon row shares the ammo item id (`q2:ammo_grenades`).
    icons.push((
        "q2:ammo_grenades".to_string(),
        weapon_name_icon("grenades")
            .map(|entry| entry.1)
            .unwrap_or(""),
    ));
    icons
}

/// Weapon capacity.
pub const WEAPON_CAPACITY: usize = 32767;

/// Ammo capacities from `ammunition` in `items.ts`.
pub const AMMO_CAPACITIES: [(&str, usize); 6] = [
    ("ammo_shells", 100),
    ("ammo_bullets", 200),
    ("ammo_cells", 200),
    ("ammo_rockets", 50),
    ("ammo_slugs", 50),
    ("ammo_grenades", 50),
];

/// Weapon classnames from `Q2_BASE_WEAPONS` (grenades excluded: its row is
/// the ammo row).
pub const WEAPON_CLASSNAMES: [&str; 10] = [
    "weapon_blaster",
    "weapon_shotgun",
    "weapon_supershotgun",
    "weapon_machinegun",
    "weapon_chaingun",
    "weapon_grenadelauncher",
    "weapon_rocketlauncher",
    "weapon_hyperblaster",
    "weapon_railgun",
    "weapon_bfg",
];

/// Key pickup names from `keys` in `items.ts` (including N64 `key_explosive_charges`).
pub const KEY_NAMES: [(&str, &str); 10] = [
    ("key_data_cd", "Data CD"),
    ("key_power_cube", "Power Cube"),
    ("key_explosive_charges", "Explosive Charges"),
    ("key_pyramid", "Pyramid Key"),
    ("key_data_spinner", "Data Spinner"),
    ("key_pass", "Security Pass"),
    ("key_blue_key", "Blue Key"),
    ("key_red_key", "Red Key"),
    ("key_commander_head", "Commander's Head"),
    ("key_airstrike_target", "Airstrike Marker"),
];

/// `q2ItemPickupName`: pickup display name for a base classname.
pub fn q2_item_pickup_name(classname: &str) -> Option<&'static str> {
    if let Some(name) = ammo_name(classname) {
        return Some(name);
    }
    if let Some(key) = classname.strip_prefix("weapon_") {
        if let Some((name, _)) = weapon_name_icon(key) {
            return Some(name);
        }
    }
    KEY_NAMES
        .iter()
        .find(|entry| entry.0 == classname)
        .map(|entry| entry.1)
}

/// `q2BaseWeaponInventory`: ammo rows with their capacities plus weapon
/// rows at 32767.
pub fn q2_base_weapon_inventory() -> Vec<(String, usize)> {
    let mut inventory: Vec<(String, usize)> = AMMO_CAPACITIES
        .iter()
        .map(|(classname, capacity)| (format!("q2:{classname}"), *capacity))
        .collect();
    inventory.extend(
        WEAPON_CLASSNAMES
            .iter()
            .map(|classname| (format!("q2:{classname}"), WEAPON_CAPACITY)),
    );
    inventory
}

/// Ammo display name.
pub fn ammo_name(classname: &str) -> Option<&'static str> {
    AMMO_DEFS
        .iter()
        .find(|entry| entry.0 == classname)
        .map(|entry| entry.1)
}
/// Weapon name/icon.
pub fn weapon_name_icon(key: &str) -> Option<(&'static str, &'static str)> {
    WEAPON_NAMES
        .iter()
        .find(|entry| entry.0 == key)
        .map(|entry| (entry.1, entry.2))
}

// ---------------------------------------------------------------------------
// Live item spawn + touch dispatch (`Q2ItemModule` in
// `src/content/q2/foundation/items.ts`). The tables above are the exact
// source rows the live module registers; the functions below are the
// spawn routing (`spawn`/`spawnItem`), deathmatch suppression, touch
// eligibility and respawn decisions it dispatches per spawn. Inventory/
// combat writes stay host-owned; dispatch here is pure and fail-closed.

// ---------------------------------------------------------------------------

/// Item kind (`Q2ItemDefinition` discriminator).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2ItemKind {
    Ammo,
    Weapon,
    Health,
    Armor,
    Shard,
    Power,
    PowerArmor,
    MaximumHealth,
    Key,
    AmmoPack,
    Custom,
}

/// Spawn row registered by the live item module (`ItemVisual` plus the
/// kind-specific fields; `coop_stay`/`ammo` resolve TS optional fields).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2ItemSpawn {
    pub classname: &'static str,
    pub kind: Q2ItemKind,
    pub model: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
    pub sound: &'static str,
    pub rotate: bool,
    pub respawn: i32,
    pub quantity: i32,
    pub capacity: i32,
    pub amount: i32,
    pub points: i32,
    pub maximum: i32,
    pub normal: f64,
    pub energy: f64,
    pub ignore_maximum: bool,
    pub timed: bool,
    pub increase: i32,
    pub fill: bool,
    pub weapon_ammo: bool,
    pub full: bool,
    /// Weapon ammo item id (`q2:ammo_*`); None for non-weapons and blaster.
    pub ammo: Option<&'static str>,
    /// `coopStay` resolved: keys/weapons default true, powers as listed.
    pub coop_stay: bool,
}

fn base_row(
    classname: &'static str,
    kind: Q2ItemKind,
    model: &'static str,
    icon: &'static str,
    name: &'static str,
    sound: &'static str,
    rotate: bool,
    respawn: i32,
) -> Q2ItemSpawn {
    Q2ItemSpawn {
        classname,
        kind,
        model,
        icon,
        name,
        sound,
        rotate,
        respawn,
        quantity: 1,
        capacity: 1,
        amount: 0,
        points: 0,
        maximum: 0,
        normal: 0.0,
        energy: 0.0,
        ignore_maximum: false,
        timed: false,
        increase: 0,
        fill: false,
        weapon_ammo: false,
        full: false,
        ammo: None,
        coop_stay: false,
    }
}

fn ammo_row(
    classname: &'static str,
    model: &'static str,
    icon: &'static str,
    name: &'static str,
    quantity: i32,
    capacity: i32,
    weapon_ammo: bool,
) -> Q2ItemSpawn {
    Q2ItemSpawn {
        quantity,
        capacity,
        weapon_ammo,
        ..base_row(
            classname,
            Q2ItemKind::Ammo,
            model,
            icon,
            name,
            "misc/am_pkup.wav",
            false,
            30,
        )
    }
}

/// Spawn row for a base item classname, None for unknown classnames
/// (the host rejects them with an "unsupported" diagnostic).
pub fn item_spawn(classname: &str) -> Option<Q2ItemSpawn> {
    Some(match classname {
        "ammo_shells" => ammo_row(
            "ammo_shells",
            "models/items/ammo/shells/medium/tris.md2",
            "a_shells",
            "Shells",
            10,
            100,
            false,
        ),
        "ammo_bullets" => ammo_row(
            "ammo_bullets",
            "models/items/ammo/bullets/medium/tris.md2",
            "a_bullets",
            "Bullets",
            50,
            200,
            false,
        ),
        "ammo_cells" => ammo_row(
            "ammo_cells",
            "models/items/ammo/cells/medium/tris.md2",
            "a_cells",
            "Cells",
            50,
            200,
            false,
        ),
        "ammo_rockets" => ammo_row(
            "ammo_rockets",
            "models/items/ammo/rockets/medium/tris.md2",
            "a_rockets",
            "Rockets",
            5,
            50,
            false,
        ),
        "ammo_slugs" => ammo_row(
            "ammo_slugs",
            "models/items/ammo/slugs/medium/tris.md2",
            "a_slugs",
            "Slugs",
            10,
            50,
            false,
        ),
        "ammo_grenades" => ammo_row(
            "ammo_grenades",
            "models/items/ammo/grenades/medium/tris.md2",
            "a_grenades",
            "Grenades",
            5,
            50,
            true,
        ),
        "key_data_cd" => key_row(
            "key_data_cd",
            "models/items/keys/data_cd/tris.md2",
            "k_datacd",
            "Data CD",
        ),
        "key_power_cube" => key_row(
            "key_power_cube",
            "models/items/keys/power/tris.md2",
            "k_powercube",
            "Power Cube",
        ),
        "key_explosive_charges" => key_row(
            "key_explosive_charges",
            "models/items/n64/charge/tris.md2",
            "n64/i_charges",
            "Explosive Charges",
        ),
        "key_pyramid" => key_row(
            "key_pyramid",
            "models/items/keys/pyramid/tris.md2",
            "k_pyramid",
            "Pyramid Key",
        ),
        "key_data_spinner" => key_row(
            "key_data_spinner",
            "models/items/keys/spinner/tris.md2",
            "k_dataspin",
            "Data Spinner",
        ),
        "key_pass" => key_row(
            "key_pass",
            "models/items/keys/pass/tris.md2",
            "k_security",
            "Security Pass",
        ),
        "key_blue_key" => key_row(
            "key_blue_key",
            "models/items/keys/key/tris.md2",
            "k_bluekey",
            "Blue Key",
        ),
        "key_red_key" => key_row(
            "key_red_key",
            "models/items/keys/red_key/tris.md2",
            "k_redkey",
            "Red Key",
        ),
        "key_commander_head" => key_row(
            "key_commander_head",
            "models/monsters/commandr/head/tris.md2",
            "k_comhead",
            "Commander's Head",
        ),
        "key_airstrike_target" => key_row(
            "key_airstrike_target",
            "models/items/keys/target/tris.md2",
            "i_airstrike",
            "Airstrike Marker",
        ),
        "item_bandolier" => Q2ItemSpawn {
            full: false,
            respawn: 60,
            ..base_row(
                "item_bandolier",
                Q2ItemKind::AmmoPack,
                "models/items/band/tris.md2",
                "p_bandolier",
                "Bandolier",
                "items/pkup.wav",
                true,
                60,
            )
        },
        "item_pack" => Q2ItemSpawn {
            full: true,
            respawn: 180,
            ..base_row(
                "item_pack",
                Q2ItemKind::AmmoPack,
                "models/items/pack/tris.md2",
                "i_pack",
                "Ammo Pack",
                "items/pkup.wav",
                true,
                180,
            )
        },
        "item_health" => health_row(
            "item_health",
            "models/items/healing/medium/tris.md2",
            "items/n_health.wav",
            10,
            false,
            false,
            30,
        ),
        "item_health_small" => health_row(
            "item_health_small",
            "models/items/healing/stimpack/tris.md2",
            "items/s_health.wav",
            2,
            true,
            false,
            30,
        ),
        "item_health_large" => health_row(
            "item_health_large",
            "models/items/healing/large/tris.md2",
            "items/l_health.wav",
            25,
            false,
            false,
            30,
        ),
        "item_health_mega" => health_row(
            "item_health_mega",
            "models/items/mega_h/tris.md2",
            "items/m_health.wav",
            100,
            true,
            true,
            20,
        ),
        "item_armor_jacket" => armor_row(
            "item_armor_jacket",
            "models/items/armor/jacket/tris.md2",
            "i_jacketarmor",
            "Jacket Armor",
            25,
            50,
            0.3,
            0.0,
        ),
        "item_armor_combat" => armor_row(
            "item_armor_combat",
            "models/items/armor/combat/tris.md2",
            "i_combatarmor",
            "Combat Armor",
            50,
            100,
            0.6,
            0.3,
        ),
        "item_armor_body" => armor_row(
            "item_armor_body",
            "models/items/armor/body/tris.md2",
            "i_bodyarmor",
            "Body Armor",
            100,
            200,
            0.8,
            0.6,
        ),
        "item_armor_shard" => base_row(
            "item_armor_shard",
            Q2ItemKind::Shard,
            "models/items/armor/shard/tris.md2",
            "i_jacketarmor",
            "Armor Shard",
            "misc/ar2_pkup.wav",
            true,
            20,
        ),
        "item_quad" => power_row(
            "item_quad",
            "models/items/quaddama/tris.md2",
            "p_quad",
            "Quad Damage",
            60,
            false,
        ),
        "item_invulnerability" => power_row(
            "item_invulnerability",
            "models/items/invulner/tris.md2",
            "p_invulnerability",
            "Invulnerability",
            300,
            false,
        ),
        "item_silencer" => power_row(
            "item_silencer",
            "models/items/silencer/tris.md2",
            "p_silencer",
            "Silencer",
            60,
            false,
        ),
        "item_breather" => power_row(
            "item_breather",
            "models/items/breather/tris.md2",
            "p_rebreather",
            "Rebreather",
            60,
            true,
        ),
        "item_enviro" => power_row(
            "item_enviro",
            "models/items/enviro/tris.md2",
            "p_envirosuit",
            "Environment Suit",
            60,
            true,
        ),
        "item_power_screen" => power_armor_row(
            "item_power_screen",
            "models/items/armor/screen/tris.md2",
            "i_powerscreen",
            "Power Screen",
        ),
        "item_power_shield" => power_armor_row(
            "item_power_shield",
            "models/items/armor/shield/tris.md2",
            "i_powershield",
            "Power Shield",
        ),
        "item_adrenaline" => maximum_health_row(
            "item_adrenaline",
            "models/items/adrenal/tris.md2",
            "p_adrenaline",
            "Adrenaline",
            1,
            true,
        ),
        "item_ancient_head" => maximum_health_row(
            "item_ancient_head",
            "models/items/c_head/tris.md2",
            "i_fixme",
            "Ancient Head",
            2,
            false,
        ),
        "item_legacy_head" => maximum_health_row(
            "item_legacy_head",
            "models/items/legacyhead/tris.md2",
            "i_fixme",
            "Legacy Head",
            5,
            false,
        ),
        "weapon_blaster" => weapon_row("weapon_blaster", "", "w_blaster", "Blaster", None),
        "weapon_shotgun" => weapon_row(
            "weapon_shotgun",
            "models/weapons/g_shotg/tris.md2",
            "w_shotgun",
            "Shotgun",
            Some("q2:ammo_shells"),
        ),
        "weapon_supershotgun" => weapon_row(
            "weapon_supershotgun",
            "models/weapons/g_shotg2/tris.md2",
            "w_sshotgun",
            "Super Shotgun",
            Some("q2:ammo_shells"),
        ),
        "weapon_machinegun" => weapon_row(
            "weapon_machinegun",
            "models/weapons/g_machn/tris.md2",
            "w_machinegun",
            "Machinegun",
            Some("q2:ammo_bullets"),
        ),
        "weapon_chaingun" => weapon_row(
            "weapon_chaingun",
            "models/weapons/g_chain/tris.md2",
            "w_chaingun",
            "Chaingun",
            Some("q2:ammo_bullets"),
        ),
        "weapon_grenadelauncher" => weapon_row(
            "weapon_grenadelauncher",
            "models/weapons/g_launch/tris.md2",
            "w_glauncher",
            "Grenade Launcher",
            Some("q2:ammo_grenades"),
        ),
        "weapon_rocketlauncher" => weapon_row(
            "weapon_rocketlauncher",
            "models/weapons/g_rocket/tris.md2",
            "w_rlauncher",
            "Rocket Launcher",
            Some("q2:ammo_rockets"),
        ),
        "weapon_hyperblaster" => weapon_row(
            "weapon_hyperblaster",
            "models/weapons/g_hyperb/tris.md2",
            "w_hyperblaster",
            "HyperBlaster",
            Some("q2:ammo_cells"),
        ),
        "weapon_railgun" => weapon_row(
            "weapon_railgun",
            "models/weapons/g_rail/tris.md2",
            "w_railgun",
            "Railgun",
            Some("q2:ammo_slugs"),
        ),
        "weapon_bfg" => weapon_row(
            "weapon_bfg",
            "models/weapons/g_bfg/tris.md2",
            "w_bfg",
            "BFG10K",
            Some("q2:ammo_cells"),
        ),
        _ => return None,
    })
}

fn key_row(
    classname: &'static str,
    model: &'static str,
    icon: &'static str,
    name: &'static str,
) -> Q2ItemSpawn {
    Q2ItemSpawn {
        coop_stay: true,
        ..base_row(
            classname,
            Q2ItemKind::Key,
            model,
            icon,
            name,
            "items/pkup.wav",
            classname != "key_commander_head",
            0,
        )
    }
}

fn health_row(
    classname: &'static str,
    model: &'static str,
    sound: &'static str,
    amount: i32,
    ignore_maximum: bool,
    timed: bool,
    respawn: i32,
) -> Q2ItemSpawn {
    Q2ItemSpawn {
        amount,
        ignore_maximum,
        timed,
        ..base_row(
            classname,
            Q2ItemKind::Health,
            model,
            "i_health",
            "Health",
            sound,
            false,
            respawn,
        )
    }
}

fn armor_row(
    classname: &'static str,
    model: &'static str,
    icon: &'static str,
    name: &'static str,
    points: i32,
    maximum: i32,
    normal: f64,
    energy: f64,
) -> Q2ItemSpawn {
    Q2ItemSpawn {
        points,
        maximum,
        normal,
        energy,
        ..base_row(
            classname,
            Q2ItemKind::Armor,
            model,
            icon,
            name,
            "misc/ar1_pkup.wav",
            true,
            20,
        )
    }
}

fn power_row(
    classname: &'static str,
    model: &'static str,
    icon: &'static str,
    name: &'static str,
    respawn: i32,
    coop_stay: bool,
) -> Q2ItemSpawn {
    Q2ItemSpawn {
        coop_stay,
        ..base_row(
            classname,
            Q2ItemKind::Power,
            model,
            icon,
            name,
            "items/pkup.wav",
            true,
            respawn,
        )
    }
}

fn power_armor_row(
    classname: &'static str,
    model: &'static str,
    icon: &'static str,
    name: &'static str,
) -> Q2ItemSpawn {
    base_row(
        classname,
        Q2ItemKind::PowerArmor,
        model,
        icon,
        name,
        "misc/ar3_pkup.wav",
        true,
        60,
    )
}

fn maximum_health_row(
    classname: &'static str,
    model: &'static str,
    icon: &'static str,
    name: &'static str,
    increase: i32,
    fill: bool,
) -> Q2ItemSpawn {
    Q2ItemSpawn {
        increase,
        fill,
        ..base_row(
            classname,
            Q2ItemKind::MaximumHealth,
            model,
            icon,
            name,
            "items/pkup.wav",
            true,
            60,
        )
    }
}

fn weapon_row(
    classname: &'static str,
    model: &'static str,
    icon: &'static str,
    name: &'static str,
    ammo: Option<&'static str>,
) -> Q2ItemSpawn {
    Q2ItemSpawn {
        capacity: WEAPON_CAPACITY as i32,
        coop_stay: true,
        ammo,
        ..base_row(
            classname,
            Q2ItemKind::Weapon,
            model,
            icon,
            name,
            "misc/w_pkup.wav",
            true,
            30,
        )
    }
}

/// Every base item classname the live module registers (44 rows: 6 ammo,
/// 9 keys, 2 packs, 4 health, 3 armor, 1 shard, 5 powers, 2 power armor,
/// 2 maximum-health, 10 weapons).
pub fn base_item_classnames() -> Vec<&'static str> {
    [
        "ammo_shells",
        "ammo_bullets",
        "ammo_cells",
        "ammo_rockets",
        "ammo_slugs",
        "ammo_grenades",
        "key_data_cd",
        "key_power_cube",
        "key_pyramid",
        "key_data_spinner",
        "key_pass",
        "key_blue_key",
        "key_red_key",
        "key_commander_head",
        "key_airstrike_target",
        "item_bandolier",
        "item_pack",
        "item_health",
        "item_health_small",
        "item_health_large",
        "item_health_mega",
        "item_armor_jacket",
        "item_armor_combat",
        "item_armor_body",
        "item_armor_shard",
        "item_quad",
        "item_invulnerability",
        "item_silencer",
        "item_breather",
        "item_enviro",
        "item_power_screen",
        "item_power_shield",
        "item_adrenaline",
        "item_ancient_head",
        "weapon_blaster",
        "weapon_shotgun",
        "weapon_supershotgun",
        "weapon_machinegun",
        "weapon_chaingun",
        "weapon_grenadelauncher",
        "weapon_rocketlauncher",
        "weapon_hyperblaster",
        "weapon_railgun",
        "weapon_bfg",
    ]
    .to_vec()
}

/// `spawnItem` routing decision: the BFG becomes a disintegrator under
/// the rerelease DM disintegrator flag, instagib removes non-key items,
/// and deathmatch flags 1/2/2048/8192 suppress whole kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemSpawnDecision {
    Spawn,
    Remove,
    ReplaceDisintegrator,
}

pub fn item_spawn_decision(
    spec: &Q2ItemSpawn,
    deathmatch: bool,
    instagib: bool,
    deathmatch_flags: i32,
    rerelease: bool,
    has_disintegrator: bool,
) -> ItemSpawnDecision {
    if deathmatch
        && rerelease
        && deathmatch_flags & 8192 != 0
        && spec.classname == "weapon_bfg"
        && has_disintegrator
    {
        return ItemSpawnDecision::ReplaceDisintegrator;
    }
    if instagib && spec.kind != Q2ItemKind::Key {
        return ItemSpawnDecision::Remove;
    }
    if deathmatch {
        let no_infinite =
            crate::q2_items::no_infinite_ammo(rerelease, &format!("q2:{}", spec.classname));
        if deathmatch_flags & 1 != 0
            && matches!(spec.kind, Q2ItemKind::Health | Q2ItemKind::MaximumHealth)
        {
            return ItemSpawnDecision::Remove;
        }
        if deathmatch_flags & 2 != 0 && spec.kind == Q2ItemKind::Power {
            return ItemSpawnDecision::Remove;
        }
        if deathmatch_flags & 2048 != 0
            && matches!(
                spec.kind,
                Q2ItemKind::Armor | Q2ItemKind::Shard | Q2ItemKind::PowerArmor
            )
        {
            return ItemSpawnDecision::Remove;
        }
        if deathmatch_flags & 8192 != 0
            && ((spec.kind == Q2ItemKind::Ammo && !spec.weapon_ammo && !no_infinite)
                || spec.classname == "weapon_bfg")
        {
            return ItemSpawnDecision::Remove;
        }
    }
    ItemSpawnDecision::Spawn
}

/// `staysCoop`: keys always stay, weapons stay unless the host policy
/// declines, powers stay only when listed.
pub fn item_stays_coop(spec: &Q2ItemSpawn) -> bool {
    spec.kind == Q2ItemKind::Key
        || (spec.kind == Q2ItemKind::Weapon && spec.coop_stay)
        || (spec.kind == Q2ItemKind::Power && spec.coop_stay)
}

/// Touch dispatch gate (`touchPickup`): non-players, the dead, and
/// non-pickup bodies never grant; a denied host policy blocks the grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemTouchRoute {
    Grant,
    Ignore(&'static str),
}

pub fn item_touch_route(
    is_player: bool,
    health: f64,
    live_pickup: bool,
    policy_allows: bool,
) -> ItemTouchRoute {
    if !is_player {
        return ItemTouchRoute::Ignore("not-a-player");
    }
    if health < 1.0 {
        return ItemTouchRoute::Ignore("dead");
    }
    if !live_pickup {
        return ItemTouchRoute::Ignore("not-live-pickup");
    }
    if !policy_allows {
        return ItemTouchRoute::Ignore("policy-denied");
    }
    ItemTouchRoute::Grant
}

/// Offer amount for an ammo pickup (`ammoQuantity`): the spawn `count`
/// field when set, else the definition quantity.
pub fn item_offer_amount(spec: &Q2ItemSpawn, entity_count: i64) -> i64 {
    if entity_count != 0 {
        entity_count
    } else {
        spec.quantity as i64
    }
}

/// Respawn delay after a pickup (`setRespawn`): weapons use the host
/// override when present, everything defers to the definition row.
/// Dropped items never respawn on this path (host removes them).
pub fn item_respawn_seconds(
    spec: &Q2ItemSpawn,
    deathmatch: bool,
    dropped: bool,
    weapon_override: Option<i32>,
) -> Option<i32> {
    if !deathmatch || dropped {
        return None;
    }
    if spec.kind == Q2ItemKind::Weapon {
        Some(weapon_override.unwrap_or(spec.respawn))
    } else {
        Some(spec.respawn)
    }
}

/// `register` guard: duplicates and unknown classnames fail closed.
/// Foreign (composition-supplied) items are host rows and never pass
/// through this guard.
pub fn register_item(existing: &[&str], classname: &str) -> Result<(), String> {
    if existing.contains(&classname) {
        return Err(format!("Q2 item already registered: {}", classname));
    }
    if item_spawn(classname).is_none() {
        return Err(format!("Q2 item is not registered: {}", classname));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Live layer appended (W13-q2a-live2): rerelease rows, ammo packs, armor,
// health, power use, drops, and console inventory. Pure decisions only;
// host inventory/combat writes stay with the session.
// ---------------------------------------------------------------------------

/// Rerelease body-armor pickup sound (`applyRereleaseRows`).
pub fn rerelease_body_sound(rerelease: bool) -> &'static str {
    if rerelease {
        "misc/ar3_pkup.wav"
    } else {
        "misc/ar1_pkup.wav"
    }
}

/// Rerelease shard icon (`applyRereleaseRows`).
pub fn rerelease_shard_icon(rerelease: bool) -> &'static str {
    if rerelease {
        "i_armor_shard"
    } else {
        "i_jacketarmor"
    }
}

/// Ammo-pack capacity bump for one ammo row (`grant` ammo-pack branch).
/// Bandolier vs pack `full` selects the raised capacity.
pub fn ammo_pack_capacity(ammo_classname: &str, full: bool) -> i32 {
    match ammo_classname {
        "ammo_bullets" | "ammo_cells" => {
            if full {
                300
            } else {
                250
            }
        }
        "ammo_shells" => {
            if full {
                200
            } else {
                150
            }
        }
        "ammo_slugs" => {
            if full {
                100
            } else {
                75
            }
        }
        "ammo_rockets" | "ammo_grenades" => {
            if full {
                100
            } else {
                50
            }
        }
        _ => 0,
    }
}

/// Ammo-pack grant: full covers all rows; non-full only bullets/shells.
pub fn ammo_pack_grants(ammo_classname: &str, full: bool) -> bool {
    full || ammo_classname == "ammo_bullets" || ammo_classname == "ammo_shells"
}

/// `pickupQ2Armor` result: item id, points, normal, energy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmorPickup {
    pub item: &'static str,
    pub points: i32,
    pub normal: f64,
    pub energy: f64,
}

/// Pure armor pickup (`pickupQ2Armor`). `old_kind`: 0 none, 1 source, 2 q2.
/// Shard adds 2 points to an existing q2 vest or creates a jacket with 2.
/// Armor upgrades on normal protection, else pads toward its maximum.
pub fn armor_pickup(
    is_shard: bool,
    old_kind: u8,
    old_points: i32,
    old_normal: f64,
    old_item: &str,
    item_points: i32,
    item_maximum: i32,
    item_normal: f64,
    item_energy: f64,
    item_id: &'static str,
) -> Option<ArmorPickup> {
    if old_kind == 1 {
        return None;
    }
    if is_shard {
        if old_kind == 2 && old_points > 0 {
            let (item, energy) = match old_item {
                "q2:item_armor_combat" => ("q2:item_armor_combat", 0.3),
                "q2:item_armor_body" => ("q2:item_armor_body", 0.6),
                _ => ("q2:item_armor_jacket", 0.0),
            };
            return Some(ArmorPickup {
                item,
                points: old_points + 2,
                normal: old_normal,
                energy,
            });
        }
        return Some(ArmorPickup {
            item: "q2:item_armor_jacket",
            points: 2,
            normal: 0.3,
            energy: 0.0,
        });
    }
    if old_kind != 2 || old_points == 0 {
        return Some(ArmorPickup {
            item: item_id,
            points: item_points,
            normal: item_normal,
            energy: item_energy,
        });
    }
    if item_normal > old_normal {
        let points = (item_points as f64 + (old_points as f64 * old_normal / item_normal)) as i32;
        let points = points.min(item_maximum);
        return Some(ArmorPickup {
            item: item_id,
            points,
            normal: item_normal,
            energy: item_energy,
        });
    }
    let (maximum, item, energy) = match old_item {
        "q2:item_armor_jacket" => (50, "q2:item_armor_jacket", 0.0),
        "q2:item_armor_combat" => (100, "q2:item_armor_combat", 0.3),
        _ => (200, "q2:item_armor_body", 0.6),
    };
    let pad = (item_points as f64 * item_normal / old_normal) as i32;
    let points = (old_points + pad).min(maximum);
    if points <= old_points {
        None
    } else {
        Some(ArmorPickup {
            item,
            points,
            normal: old_normal,
            energy,
        })
    }
}

/// Health pickup eligibility (`grant` health branch).
pub fn health_pickup_allowed(current_health: f64, maximum: f64, ignore_maximum: bool) -> bool {
    ignore_maximum || current_health < maximum
}

/// Health after pickup.
pub fn health_after_pickup(current: f64, maximum: f64, ignore_maximum: bool, amount: i32) -> f64 {
    if ignore_maximum {
        current + amount as f64
    } else {
        (current + amount as f64).min(maximum)
    }
}

/// Power admission caps (`grant` power branch): skill and coop rules.
pub fn power_admission_blocked(
    quantity: i32,
    skill: i32,
    rerelease: bool,
    coop_stay: bool,
    held: bool,
    coop: bool,
    instanced_coop: bool,
) -> bool {
    if rerelease && skill == 0 && quantity >= 3 {
        return true;
    }
    if skill == 1 && quantity >= 2 {
        return true;
    }
    if skill >= 2 && quantity >= 1 {
        return true;
    }
    if coop && !instanced_coop && coop_stay && quantity > 0 {
        return true;
    }
    let _ = held;
    false
}

/// Power `use` duration: quad uses the call duration, others 30 s.
pub fn power_duration(classname: &str, call_duration: f64) -> f64 {
    if classname == "item_quad" {
        call_duration
    } else {
        30.0
    }
}

/// Silencer `use` grants 30 charges.
pub const SILENCER_CHARGES: i32 = 30;
/// Mega-health drain cadence: -1 per second.
pub const MEGA_HEALTH_DRAIN: f64 = 1.0;
/// Mega-health respawn in deathmatch.
pub const MEGA_HEALTH_RESPAWN: i32 = 20;
/// Regen heal: +5 per second up to 200.
pub const REGEN_PER_TICK: i32 = 5;
pub const REGEN_MAX: i32 = 200;

/// `maximum-health` pickup: increase applied first, then fill in deathmatch.
pub fn maximum_health_pickup(
    maximum: f64,
    increase: i32,
    fill: bool,
    deathmatch: bool,
    current: f64,
) -> (f64, f64) {
    let inc = if fill && deathmatch {
        0.0
    } else {
        increase as f64
    };
    let new_max = maximum + inc;
    let new_health = if fill && current < maximum + increase as f64 {
        maximum + increase as f64
    } else {
        current
    };
    (new_max, new_health)
}

/// Console inventory classification (`Q2InventoryItem` list row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleGive {
    Pickup,
    InventoryOnly,
    IndividualOnly,
    Forbidden,
}

/// Usable (`list`): custom with use, powers, power armor, weapons,
/// grenade ammo.
pub fn item_usable(kind: Q2ItemKind, classname: &str, custom_use: bool, weapon_ammo: bool) -> bool {
    match kind {
        Q2ItemKind::Custom => custom_use,
        Q2ItemKind::Power | Q2ItemKind::PowerArmor | Q2ItemKind::Weapon => true,
        Q2ItemKind::Ammo => weapon_ammo || classname == "ammo_grenades",
        _ => false,
    }
}

/// Droppable (`list`): keys, ammo, powers, power armor, non-blaster weapons.
pub fn item_droppable(kind: Q2ItemKind, classname: &str, custom_droppable: bool) -> bool {
    match kind {
        Q2ItemKind::Custom => custom_droppable,
        Q2ItemKind::Key | Q2ItemKind::Ammo | Q2ItemKind::Power | Q2ItemKind::PowerArmor => true,
        Q2ItemKind::Weapon => classname != "weapon_blaster",
        _ => false,
    }
}

/// Inventory capacity: ammo/custom use their row, else 32767.
pub fn item_capacity(kind: Q2ItemKind, capacity: i32) -> i32 {
    if kind == Q2ItemKind::Ammo || kind == Q2ItemKind::Custom {
        capacity
    } else {
        32767
    }
}

/// Weapon inventory row: ammo is a weapon, others are weapons.
pub fn item_is_weapon_row(kind: Q2ItemKind, classname: &str) -> bool {
    kind == Q2ItemKind::Weapon || (kind == Q2ItemKind::Ammo && classname == "ammo_grenades")
}

/// Drop guard (`drop`): instagib weapons, coop stay, and infinite-ammo
/// rerelease drops are refused. Returns false when refused.
pub fn drop_allowed(
    instagib: bool,
    kind: Q2ItemKind,
    coop: bool,
    instanced_coop: bool,
    stay_coop: bool,
    droppable: bool,
) -> bool {
    if instagib && kind == Q2ItemKind::Weapon {
        return false;
    }
    if !droppable {
        return false;
    }
    if coop && !instanced_coop && stay_coop {
        return false;
    }
    true
}

/// Coop power-cube spawnflag slots (1 << (8 + count)).
pub fn cube_spawnflag(count: u8) -> i32 {
    if count < 8 {
        1 << (8 + count as i32)
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// Full `Q2ItemModule` execution (`src/content/q2/foundation/items.ts`):
// owned catalog with register/foreign collision rules, pickup state,
// per-player powers/inventory/combat execution, spawn/touch/grant/use/
// drop/supply/checkpoint over the kernels above. Host geometry (traces),
// the `originalPickups` router and composition callback bodies stay
// seams: traces arrive as parameters, hook calls leave as `ItemEvent`s,
// custom pickup bodies arrive as closures. Deliberate kernel deviations
// kept faithful here: instagib spares `custom` as well as `key`,
// maximum-health fills to the *effective* increase, armor shard/pad
// preserves the old vest row, and coop cube flags use the unguarded
// TS shift (the `cube_spawnflag` kernel guards at 8).
// ---------------------------------------------------------------------------

use std::collections::{HashMap, HashSet};

/// Live actor key: `(slot, generation)` (`ActorId`).
pub type ItemActor = (i32, i32);

/// Item id for a classname (`id`): `q2:{classname}`.
pub fn item_id(classname: &str) -> String {
    format!("q2:{classname}")
}

/// Dropped-item test (`isDropped`): spawnflag bits `0x30000`.
pub fn is_dropped(spawnflags: i32) -> bool {
    (spawnflags & 0x30000) != 0
}

/// Q2 edition (`Q2GameOptions.edition`, hooks `edition`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemEdition {
    Classic,
    Rerelease,
}

/// Game mode (`Q2GameOptions.mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

/// Game options read by the item module (`game.options` subset plus the
/// host frame cadence used by spawn scheduling).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemGameOptions {
    pub mode: ItemMode,
    pub edition: ItemEdition,
    pub skill: i32,
    pub deathmatch_flags: i32,
    pub instagib: bool,
    pub frame_seconds: f64,
}

impl Default for ItemGameOptions {
    fn default() -> Self {
        ItemGameOptions {
            mode: ItemMode::Singleplayer,
            edition: ItemEdition::Classic,
            skill: 1,
            deathmatch_flags: 0,
            instagib: false,
            frame_seconds: 0.1,
        }
    }
}

impl ItemGameOptions {
    pub fn deathmatch(&self) -> bool {
        self.mode == ItemMode::Deathmatch
    }
    pub fn coop(&self) -> bool {
        self.mode == ItemMode::Coop
    }
    pub fn rerelease(&self) -> bool {
        self.edition == ItemEdition::Rerelease
    }
}

/// Ammo `infiniteAmmoQuantity?: number | null` (three TS states).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfiniteAmmoQuantity {
    /// Field absent (`undefined`): infinite leg yields 1000.
    Undefined,
    /// Field `null`: infinite leg never applies.
    Null,
    /// Field value: infinite leg yields it.
    Value(i32),
}

/// Power-armor kind (`"screen" | "shield"`; `None` models `"none"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerArmorKind {
    Screen,
    Shield,
}

impl PowerArmorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PowerArmorKind::Screen => "screen",
            PowerArmorKind::Shield => "shield",
        }
    }
}

/// `"none" | "screen" | "shield"` tag for a powered state.
pub fn power_armor_tag(kind: Option<PowerArmorKind>) -> &'static str {
    match kind {
        None => "none",
        Some(kind) => kind.as_str(),
    }
}

/// Kind payload of a [`Q2ItemDefinition`] (`Q2ItemDefinition` union).
/// Custom pickup/use bodies are composition closures in TS; here they
/// are tags executed through caller closures (pickup) or reported for
/// host execution (use).
#[derive(Clone, Debug, PartialEq)]
pub enum ItemKindData {
    Ammo {
        quantity: i32,
        capacity: i32,
        weapon_ammo: bool,
        infinite_ammo_quantity: InfiniteAmmoQuantity,
    },
    Weapon {
        ammo: Option<String>,
        coop_stay: Option<bool>,
    },
    Health {
        amount: i32,
        ignore_maximum: bool,
        timed: bool,
    },
    Armor {
        points: i32,
        maximum: i32,
        normal: f64,
        energy: f64,
    },
    Shard,
    Power {
        coop_stay: bool,
    },
    PowerArmor {
        armor: PowerArmorKind,
    },
    MaximumHealth {
        increase: i32,
        fill: bool,
    },
    Key,
    AmmoPack {
        full: bool,
    },
    Custom {
        capacity: i32,
        quantity: i32,
        coop_stay: bool,
        droppable: bool,
        pickup_tag: String,
        use_tag: Option<String>,
    },
}

impl ItemKindData {
    /// TS `kind` tag.
    pub fn tag(&self) -> &'static str {
        match self {
            ItemKindData::Ammo { .. } => "ammo",
            ItemKindData::Weapon { .. } => "weapon",
            ItemKindData::Health { .. } => "health",
            ItemKindData::Armor { .. } => "armor",
            ItemKindData::Shard => "shard",
            ItemKindData::Power { .. } => "power",
            ItemKindData::PowerArmor { .. } => "power-armor",
            ItemKindData::MaximumHealth { .. } => "maximum-health",
            ItemKindData::Key => "key",
            ItemKindData::AmmoPack { .. } => "ammo-pack",
            ItemKindData::Custom { .. } => "custom",
        }
    }
}

/// Owned item definition (`Q2ItemDefinition` = `ItemVisual` + kind).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ItemDefinition {
    pub classname: String,
    pub model: String,
    pub icon: String,
    pub name: String,
    pub sound: String,
    pub rotate: bool,
    pub respawn: i32,
    pub console_give: ConsoleGive,
    pub kind: ItemKindData,
}

impl Q2ItemDefinition {
    /// `id(item)`.
    pub fn id(&self) -> String {
        item_id(&self.classname)
    }
    /// `list` quantity: ammo/custom quantity, else 1.
    pub fn list_quantity(&self) -> i32 {
        match &self.kind {
            ItemKindData::Ammo { quantity, .. } | ItemKindData::Custom { quantity, .. } => {
                *quantity
            }
            _ => 1,
        }
    }
    /// `list` capacity: ammo/custom capacity, else 32767.
    pub fn list_capacity(&self) -> i32 {
        match &self.kind {
            ItemKindData::Ammo { capacity, .. } | ItemKindData::Custom { capacity, .. } => {
                *capacity
            }
            _ => 32767,
        }
    }
    /// Whether the definition carries `weaponAmmo === true`.
    pub fn weapon_ammo(&self) -> bool {
        matches!(
            &self.kind,
            ItemKindData::Ammo {
                weapon_ammo: true,
                ..
            }
        )
    }
}

/// `staysCoop`: keys stay, weapons stay unless `coopStay === false`,
/// powers/customs stay only when listed.
pub fn stays_coop(definition: &Q2ItemDefinition) -> bool {
    match &definition.kind {
        ItemKindData::Key => true,
        ItemKindData::Weapon { coop_stay, .. } => coop_stay.unwrap_or(true),
        ItemKindData::Power { coop_stay } | ItemKindData::Custom { coop_stay, .. } => *coop_stay,
        _ => false,
    }
}

/// Convert a kernel spawn row to an owned definition. Base rows carry
/// no `consoleGive` (pickup) and no `infiniteAmmoQuantity`
/// (undefined); weapon `coopStay` stays undefined as in TS.
pub fn definition_from_spawn(spawn: &Q2ItemSpawn) -> Q2ItemDefinition {
    let kind = match spawn.kind {
        Q2ItemKind::Ammo => ItemKindData::Ammo {
            quantity: spawn.quantity,
            capacity: spawn.capacity,
            weapon_ammo: spawn.weapon_ammo,
            infinite_ammo_quantity: InfiniteAmmoQuantity::Undefined,
        },
        Q2ItemKind::Weapon => ItemKindData::Weapon {
            ammo: spawn.ammo.map(|ammo| ammo.to_string()),
            coop_stay: None,
        },
        Q2ItemKind::Health => ItemKindData::Health {
            amount: spawn.amount,
            ignore_maximum: spawn.ignore_maximum,
            timed: spawn.timed,
        },
        Q2ItemKind::Armor => ItemKindData::Armor {
            points: spawn.points,
            maximum: spawn.maximum,
            normal: spawn.normal,
            energy: spawn.energy,
        },
        Q2ItemKind::Shard => ItemKindData::Shard,
        Q2ItemKind::Power => ItemKindData::Power {
            coop_stay: spawn.coop_stay,
        },
        Q2ItemKind::PowerArmor => ItemKindData::PowerArmor {
            armor: if spawn.classname == "item_power_shield" {
                PowerArmorKind::Shield
            } else {
                PowerArmorKind::Screen
            },
        },
        Q2ItemKind::MaximumHealth => ItemKindData::MaximumHealth {
            increase: spawn.increase,
            fill: spawn.fill,
        },
        Q2ItemKind::Key => ItemKindData::Key,
        Q2ItemKind::AmmoPack => ItemKindData::AmmoPack { full: spawn.full },
        Q2ItemKind::Custom => ItemKindData::Custom {
            capacity: spawn.capacity,
            quantity: spawn.quantity,
            coop_stay: spawn.coop_stay,
            droppable: false,
            pickup_tag: String::new(),
            use_tag: None,
        },
    };
    Q2ItemDefinition {
        classname: spawn.classname.to_string(),
        model: spawn.model.to_string(),
        icon: spawn.icon.to_string(),
        name: spawn.name.to_string(),
        sound: spawn.sound.to_string(),
        rotate: spawn.rotate,
        respawn: spawn.respawn,
        console_give: ConsoleGive::Pickup,
        kind,
    }
}

/// Base definitions in TS `items` order (44 rows over [`item_spawn`]).
pub fn base_definitions() -> Vec<Q2ItemDefinition> {
    base_item_classnames()
        .iter()
        .filter_map(|classname| item_spawn(classname))
        .map(|spawn| definition_from_spawn(&spawn))
        .collect()
}

/// `q2BaseWeaponDisplayName`: display name for a base weapon item id.
pub fn q2_base_weapon_display_name(item: &str) -> Option<&'static str> {
    let classname = item.strip_prefix("q2:")?;
    let key = if classname == "ammo_grenades" {
        "grenades"
    } else {
        classname.strip_prefix("weapon_")?
    };
    if !WEAPON_CLASSNAMES.contains(&classname) && classname != "ammo_grenades" {
        return None;
    }
    weapon_name_icon(key).map(|(name, _)| name)
}

/// Regular armor vest (`RegularArmorState` legs `pickupQ2Armor`
/// reads: none / foreign source / q2 vest).
#[derive(Clone, Debug, PartialEq)]
pub enum RegularArmor {
    None,
    Source,
    Q2 {
        item: String,
        points: i32,
        normal: f64,
        energy: f64,
    },
}

/// Faithful `pickupQ2Armor`: source vests refuse; shards pad a live q2
/// vest in place (keeping its row) or mint a 2-point jacket; armor
/// upgrades on normal protection, else pads toward the old maximum.
pub fn pickup_q2_armor(definition: &Q2ItemDefinition, old: &RegularArmor) -> Option<RegularArmor> {
    if matches!(old, RegularArmor::Source) {
        return None;
    }
    if matches!(definition.kind, ItemKindData::Shard) {
        if let RegularArmor::Q2 {
            item,
            points,
            normal,
            energy,
        } = old
        {
            if *points > 0 {
                return Some(RegularArmor::Q2 {
                    item: item.clone(),
                    points: points + 2,
                    normal: *normal,
                    energy: *energy,
                });
            }
        }
        return Some(RegularArmor::Q2 {
            item: "q2:item_armor_jacket".to_string(),
            points: 2,
            normal: 0.3,
            energy: 0.0,
        });
    }
    let ItemKindData::Armor {
        points,
        maximum,
        normal,
        energy,
    } = definition.kind
    else {
        return None;
    };
    let old_vest = match old {
        RegularArmor::Q2 {
            item,
            points,
            normal,
            energy,
        } if *points != 0 => Some((item.clone(), *points, *normal, *energy)),
        _ => None,
    };
    let Some((old_item, old_points, old_normal, old_energy)) = old_vest else {
        return Some(RegularArmor::Q2 {
            item: definition.id(),
            points,
            normal,
            energy,
        });
    };
    if normal > old_normal {
        let carried = (old_points as f64 * old_normal / normal).trunc() as i32;
        return Some(RegularArmor::Q2 {
            item: definition.id(),
            points: (points + carried).min(maximum),
            normal,
            energy,
        });
    }
    let ceiling = match old_item.as_str() {
        "q2:item_armor_jacket" => 50,
        "q2:item_armor_combat" => 100,
        _ => 200,
    };
    let padded = (old_points + (points as f64 * normal / old_normal).trunc() as i32).min(ceiling);
    if padded <= old_points {
        None
    } else {
        Some(RegularArmor::Q2 {
            item: old_item,
            points: padded,
            normal: old_normal,
            energy: old_energy,
        })
    }
}

/// Per-player powerup expiries (`Q2PlayerPowerups`, seconds).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q2PlayerPowerups {
    pub quad_until: f64,
    pub invulnerability_until: f64,
    pub breather_until: f64,
    pub enviro_until: f64,
    pub haste_until: f64,
    pub regen_until: f64,
    pub flight_until: f64,
    pub invis_until: f64,
}

impl Q2PlayerPowerups {
    /// Zero every timer (`removePowerupsUse` body).
    pub fn clear(&mut self) {
        *self = Q2PlayerPowerups::default();
    }
}

/// One inventory row (`InventoryEntry` legs the module writes).
/// `source_counter` marks the int32 source-counter policy
/// `giveAmmoCount` distinguishes.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemInventoryEntry {
    pub item: String,
    pub count: i32,
    pub capacity: i32,
    pub source_counter: bool,
}

/// Player combat + source fields `grant` reads/writes
/// (`host.combat` plus `maxHealth`/`powerCubes` entity fields).
/// `max_health_raw == 0` reads as 100 (`|| 100`).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemPlayerState {
    pub health: f64,
    pub max_health_raw: f64,
    pub regular: RegularArmor,
    pub powered: Option<PowerArmorKind>,
    pub powered_cells: i32,
    pub invulnerable: bool,
    pub power_cubes: i32,
    pub has_player_entity: bool,
}

impl Default for ItemPlayerState {
    fn default() -> Self {
        ItemPlayerState {
            health: 100.0,
            max_health_raw: 0.0,
            regular: RegularArmor::None,
            powered: None,
            powered_cells: 0,
            invulnerable: false,
            power_cubes: 0,
            has_player_entity: true,
        }
    }
}

impl ItemPlayerState {
    /// Effective maximum (`maxHealth || 100`).
    pub fn maximum_health(&self) -> f64 {
        if self.max_health_raw == 0.0 {
            100.0
        } else {
            self.max_health_raw
        }
    }
}

/// Entity solidity (`game.solid` values items use).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemSolid {
    None,
    Trigger,
    Box,
}

/// Entity touch binding (identity checks in `observeSupply`/`touch`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemTouch {
    None,
    /// `touchPickup` (`Touch_Item`).
    Pickup,
    /// `temporaryTouch` (`drop_temp_touch`).
    Temporary,
    /// Any other touch callback.
    Other,
}

/// Think callback names (`callbacks.think` keys + entity think tags).
pub const THINK_RESPAWN: &str = "q2_items_respawn";
pub const THINK_DROP_TO_FLOOR: &str = "q2_items_drop_to_floor";
pub const THINK_MAKE_TOUCHABLE: &str = "q2_items_make_touchable";
pub const THINK_MEGA_HEALTH: &str = "q2_items_mega_health";
pub const THINK_INVULNERABILITY_EXPIRY: &str = "q2_items_invulnerability_expiry";
pub const THINK_REGEN: &str = "q2_items_regen";
/// `freeQ2Entity` schedule tag (`makeTouchable` expiry).
pub const THINK_FREE: &str = "freeQ2Entity";
/// Touch callback names (`callbacks.touch` keys).
pub const TOUCH_ITEM: &str = "Touch_Item";
pub const TOUCH_TEMP: &str = "drop_temp_touch";
/// Use callback names (`callbacks.use` keys).
pub const USE_ITEM: &str = "Use_Item";
pub const USE_REMOVE_POWERUPS: &str = "q2_items_remove_powerups";

/// Pickup entity fields the module reads/writes (`Q2Entity` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupEntity {
    pub classname: String,
    pub model: String,
    pub count: i32,
    pub spawnflags: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub flags: i32,
    pub visible: bool,
    pub solid: ItemSolid,
    pub touch: ItemTouch,
    pub use_tag: Option<&'static str>,
    pub think: Option<&'static str>,
    pub next_think: Option<f64>,
    pub owner: Option<ItemActor>,
    pub team: Option<String>,
    pub team_master: Option<ItemActor>,
    pub team_chain: Option<ItemActor>,
    pub chain: Option<ItemActor>,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub motion: &'static str,
}

impl PickupEntity {
    /// Fresh entity for `classname` (visible, unsolid, untouched).
    pub fn new(classname: &str) -> Self {
        PickupEntity {
            classname: classname.to_string(),
            model: String::new(),
            count: 0,
            spawnflags: 0,
            effects: 0,
            render_flags: 0,
            flags: 0,
            visible: true,
            solid: ItemSolid::None,
            touch: ItemTouch::None,
            use_tag: None,
            think: None,
            next_think: None,
            owner: None,
            team: None,
            team_master: None,
            team_chain: None,
            chain: None,
            origin: [0.0; 3],
            angles: [0.0; 3],
            velocity: [0.0; 3],
            bounds_min: [0.0; 3],
            bounds_max: [0.0; 3],
            motion: "",
        }
    }
}

/// Pickup bookkeeping (`PickupState`, item by classname).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupState {
    pub item_classname: String,
    pub targets_used: bool,
    pub retained: bool,
    pub expires_at: Option<f64>,
}

/// Console/inventory row (`Q2InventoryItem`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2InventoryItem {
    pub id: String,
    pub classname: String,
    pub name: String,
    pub kind: &'static str,
    pub quantity: i32,
    pub usable: bool,
    pub droppable: bool,
    pub stay_coop: bool,
    pub capacity: i32,
    pub weapon: bool,
    pub console_give: ConsoleGive,
}

/// Drop request options (`Q2DropOptions`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q2DropOptions {
    pub immediate_touch: bool,
    pub player_death: bool,
    pub yaw_offset: f64,
    pub expires_at: Option<f64>,
}

/// Checkpoint pickup row (`Q2ItemsCheckpoint.pickups[]`).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemsCheckpointPickup {
    pub actor: crate::q2_checkpoint::SavedActor,
    pub classname: String,
    pub targets_used: bool,
    pub retained: bool,
    pub expires_at: Option<f64>,
}

/// Checkpoint power row (`Q2ItemsCheckpoint.powers[]`).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemsCheckpointPower {
    pub actor: crate::q2_checkpoint::SavedActor,
    pub state: Q2PlayerPowerups,
}

/// Module checkpoint (`Q2ItemsCheckpoint`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2ItemsCheckpoint {
    pub power_cube_count: i32,
    pub pickups: Vec<ItemsCheckpointPickup>,
    pub powers: Vec<ItemsCheckpointPower>,
    pub power_armor_bindings: Vec<crate::q2_checkpoint::SavedActor>,
}

/// One ammo grant (`PickupAmmoGrant`).
#[derive(Clone, Debug, PartialEq)]
pub struct SupplyAmmoGrant {
    pub item: String,
    pub amount: i32,
}

/// One weapon grant (`PickupWeaponGrant`).
#[derive(Clone, Debug, PartialEq)]
pub struct SupplyWeaponGrant {
    pub item: String,
    pub ammo: Vec<SupplyAmmoGrant>,
}

/// Supply offer (`PickupSupplyOffer`).
#[derive(Clone, Debug, PartialEq)]
pub enum SupplyOffer {
    Ammo(SupplyAmmoGrant),
    AmmoWeapon {
        grant: SupplyAmmoGrant,
        weapon: String,
    },
    Weapon(SupplyWeaponGrant),
}

/// Supply availability (`PickupSupplyObservation.availability`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SupplyAvailability {
    Ready { eligible: bool },
    Respawning { at_seconds: f64 },
    Inactive,
}

/// Supply observation (`PickupSupplyObservation`).
#[derive(Clone, Debug, PartialEq)]
pub struct SupplyObservation {
    pub actor: ItemActor,
    pub offer: SupplyOffer,
    pub availability: SupplyAvailability,
}

/// One supply receipt (`PickupAmmoReceipt`).
#[derive(Clone, Debug, PartialEq)]
pub struct SupplyReceipt {
    pub item: String,
    pub before: i32,
    pub given: i32,
}

/// Supply preview (`PickupSupplyPreview`).
#[derive(Clone, Debug, PartialEq)]
pub struct SupplyPreview {
    pub accepted: bool,
    pub ammo: Vec<SupplyReceipt>,
    pub weapons: Vec<SupplyReceipt>,
}

/// Cross-game supply admission (`PickupAdmission` over item actors).
/// `ammo_weapon` always carries the TS selection
/// `{ mode: "always", when: "empty-ammo" }`; `weapon` carries
/// `"always"` on first pickup, `"never"` afterwards (`first`).
pub trait Q2PickupAdmission {
    fn maps(&self, kind: &str, item: &str) -> bool;
    fn preview(&self, recipient: ItemActor, offer: &SupplyOffer) -> SupplyPreview;
    fn owns(&self, actor: ItemActor, source_weapon: &str) -> bool;
    fn ammo(&mut self, actor: ItemActor, offer: &SupplyAmmoGrant) -> bool;
    fn ammo_weapon(&mut self, actor: ItemActor, grant: &SupplyAmmoGrant, weapon: &str) -> bool;
    fn weapon(&mut self, actor: ItemActor, offer: &SupplyWeaponGrant, first: bool) -> bool;
}

/// Recipient/world facts `observeSupply` reads from the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SupplyWorld {
    pub recipient_is_player: bool,
    pub recipient_live: bool,
    pub recipient_health: Option<f64>,
    pub can_pickup: bool,
    pub has_random_respawn: bool,
}

impl Default for SupplyWorld {
    fn default() -> Self {
        SupplyWorld {
            recipient_is_player: true,
            recipient_live: true,
            recipient_health: Some(100.0),
            can_pickup: true,
            has_random_respawn: false,
        }
    }
}

/// Hook / host emissions produced by module execution
/// (`Q2ItemHooks` calls plus pickup/sound/print/effect emits).
#[derive(Clone, Debug, PartialEq)]
pub enum ItemEvent {
    WeaponPicked {
        player: ItemActor,
        item: String,
        first: bool,
    },
    Silencer {
        player: ItemActor,
        charges: i32,
    },
    PowerArmor {
        player: ItemActor,
        kind: &'static str,
    },
    PickedUp {
        player: ItemActor,
        item: String,
        usable: bool,
    },
    AmmoPack {
        player: ItemActor,
        full: bool,
    },
    Pickup {
        player: ItemActor,
        item: String,
        icon: String,
        name: String,
    },
    Sound {
        actor: ItemActor,
        origin: Option<[f64; 3]>,
        path: String,
        channel: i32,
    },
    Print {
        actor: ItemActor,
        text: String,
    },
    RespawnEffect {
        origin: [f64; 3],
    },
    Diagnostic(String),
}

/// One scheduled think (`game.schedule`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScheduledThink {
    pub actor: ItemActor,
    pub delay: f64,
    pub think: &'static str,
}

/// Spawn inputs preset on the entity before `spawnItem`
/// (`entity.model` empty keeps the `||=` fallback open).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpawnInput {
    pub model: String,
    pub count: i32,
    pub spawnflags: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub flags: i32,
    pub team: Option<String>,
    pub team_master: Option<ItemActor>,
    pub team_chain: Option<ItemActor>,
    pub chain: Option<ItemActor>,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
}

/// `spawn` / `spawnItem` outcome (`false` = not an item classname).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpawnOutcome {
    NotRegistered,
    Removed,
    RemovePowerupsTarget,
    Spawned { drop_to_floor_delay: f64 },
}

/// `grant` outcome.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GrantOutcome {
    pub taken: bool,
    pub events: Vec<ItemEvent>,
    pub scheduled: Vec<ScheduledThink>,
}

/// `touch` outcome (native path; see `original_touch_request`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TouchOutcome {
    pub ignored: bool,
    pub taken: bool,
    pub events: Vec<ItemEvent>,
    pub scheduled: Vec<ScheduledThink>,
    pub before_targets: bool,
    pub fired_targets: bool,
    pub after_pickup: bool,
    pub removed: bool,
}

/// Touch host/policy facts (`isPlayer`, owned resolution,
/// `Q2PickupPolicy` touch legs, sound body origin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchContext {
    pub is_player: bool,
    pub player_resolved: bool,
    pub before_pickup: bool,
    pub keep_after_pickup: bool,
    pub body_origin: Option<[f64; 3]>,
}

impl Default for TouchContext {
    fn default() -> Self {
        TouchContext {
            is_player: true,
            player_resolved: true,
            before_pickup: true,
            keep_after_pickup: false,
            body_origin: None,
        }
    }
}

/// Default original-pickup resource (`defaultResource` in `touch`).
#[derive(Clone, Debug, PartialEq)]
pub enum DefaultResource {
    ProtectionRegular,
    ProtectionPowered,
    Inventory(String),
}

/// Request handed to `host.originalPickups.touch` (provider `source`
/// omitted: no provider identity in-crate).
#[derive(Clone, Debug, PartialEq)]
pub struct OriginalTouchRequest {
    pub recipient: ItemActor,
    pub pickup: ItemActor,
    pub item: String,
    pub default_resource: Option<DefaultResource>,
    pub count_override: Option<i32>,
    pub dropped: bool,
    pub time_seconds: f64,
}

/// `use` outcome; `custom_tag` reports a custom use body for the host
/// (TS returns the body result directly; `used` stays false then).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UseOutcome {
    pub used: bool,
    pub custom_tag: Option<String>,
    pub events: Vec<ItemEvent>,
    pub scheduled: Vec<ScheduledThink>,
}

/// Drop placement geometry (`dropSource` body/view/trace reads;
/// `trace_end` is the host toss-trace result for players).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropGeometry {
    pub body_origin: Option<[f64; 3]>,
    pub body_angles: [f64; 3],
    pub view_angles: Option<[f64; 3]>,
    pub is_player: bool,
    pub trace_end: Option<[f64; 3]>,
}

/// Created drop (`drop` / `dropMonster` return entity).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropResult {
    pub actor: ItemActor,
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub scheduled: Option<ScheduledThink>,
}

/// `configurePlayer` outcome.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfigureOutcome {
    pub ensured: Vec<String>,
    pub gave: Option<String>,
    pub slugs_raised: bool,
    pub bound_newly: bool,
}

/// `respawn` think outcome.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RespawnThinkOutcome {
    pub selected: Option<ItemActor>,
    pub removed_replaced: Option<ItemActor>,
    pub events: Vec<ItemEvent>,
}

/// `dropToFloor` think outcome.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FloorOutcome {
    pub removed: bool,
    pub diagnostic: Option<String>,
    pub scheduled: Vec<ScheduledThink>,
}

/// Per-entity world inputs a think body reads from the host
/// (`dropToFloor` floor trace, `respawn` random draw); legs a body
/// does not read stay at their defaults.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ThinkWorldInput {
    pub start_solid: bool,
    pub trace_end: [f64; 3],
    pub random01: f64,
}

/// Aggregated result of firing one think body over the world
/// (events + follow-up schedules across every think leg).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThinkRunOutcome {
    pub events: Vec<ItemEvent>,
    pub scheduled: Vec<ScheduledThink>,
    pub diagnostic: Option<String>,
    pub selected: Option<ItemActor>,
    pub removed: bool,
}

/// Custom pickup body (`custom.pickup`): (definition, entity, player).
pub type CustomPickup<'a> = &'a mut dyn FnMut(&Q2ItemDefinition, ItemActor, ItemActor) -> bool;

/// `movedir`: up/down sentinels, else native forward vectors.
fn item_movedir(angles: [f64; 3]) -> [f64; 3] {
    if angles == [0.0, -1.0, 0.0] {
        return [0.0, 0.0, 1.0];
    }
    if angles == [0.0, -2.0, 0.0] {
        return [0.0, 0.0, -1.0];
    }
    let yaw = angles[1] * std::f64::consts::PI / 180.0;
    let pitch = angles[0] * std::f64::consts::PI / 180.0;
    [
        pitch.cos() * yaw.cos(),
        pitch.cos() * yaw.sin(),
        -pitch.sin(),
    ]
}

fn vec_add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn vec_scale3(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// Capacity-clamped give over a preview entry list (kernel
/// `previewPickupGrants` give leg, integer item counts).
fn preview_give(entries: &mut [ItemInventoryEntry], grant: &SupplyAmmoGrant) -> SupplyReceipt {
    let entry = entries
        .iter_mut()
        .find(|entry| entry.item == grant.item)
        .expect("preview destination ensured");
    let before = entry.count;
    let given = grant.amount.min((entry.capacity - entry.count).max(0));
    entry.count += given;
    SupplyReceipt {
        item: grant.item.clone(),
        before,
        given,
    }
}

/// Callback name tables (`callbacks` getter: think/touch/use keys).
pub struct ItemCallbacks {
    pub think: Vec<(&'static str, &'static str)>,
    pub touch: Vec<(&'static str, &'static str)>,
    pub use_: Vec<(&'static str, &'static str)>,
}

/// Full item module (`Q2ItemModule`). Catalog order is insertion
/// order exactly as the TS `Map`; entities/pickups/powers/inventory/
/// combat execute in-crate (see file header note for seams).
pub struct Q2ItemModule {
    catalog: Vec<Q2ItemDefinition>,
    index: HashMap<String, usize>,
    foreign: HashSet<String>,
    pickups: HashMap<ItemActor, PickupState>,
    entities: HashMap<ItemActor, PickupEntity>,
    powers: HashMap<ItemActor, Q2PlayerPowerups>,
    power_armor_bindings: HashSet<ItemActor>,
    power_cube_count: i32,
    instanced_coop: bool,
    admission: Option<Box<dyn Q2PickupAdmission>>,
    inventories: HashMap<ItemActor, Vec<ItemInventoryEntry>>,
    players: HashMap<ItemActor, ItemPlayerState>,
    next_slot: i32,
}

impl Q2ItemModule {
    /// Constructor without foreign items (`new Q2ItemModule`).
    pub fn new(edition: ItemEdition) -> Self {
        Q2ItemModule::with_foreign(edition, Vec::new())
    }

    /// Constructor (`new Q2ItemModule` + `createQ2ItemModule`):
    /// foreign registration first, rerelease rows second.
    pub fn with_foreign(edition: ItemEdition, foreign: Vec<Q2ItemDefinition>) -> Self {
        let mut module = Q2ItemModule {
            catalog: Vec::new(),
            index: HashMap::new(),
            foreign: HashSet::new(),
            pickups: HashMap::new(),
            entities: HashMap::new(),
            powers: HashMap::new(),
            power_armor_bindings: HashSet::new(),
            power_cube_count: 0,
            instanced_coop: false,
            admission: None,
            inventories: HashMap::new(),
            players: HashMap::new(),
            next_slot: 100_000,
        };
        for definition in base_definitions() {
            module
                .index
                .insert(definition.classname.clone(), module.catalog.len());
            module.catalog.push(definition);
        }
        module.register_foreign_items(foreign);
        if edition == ItemEdition::Rerelease {
            module.apply_rerelease_rows();
        }
        module
    }

    /// `applyRereleaseRows`: body-armor sound, shard icon, Rerelease
    /// `Pickup_LegacyHead` (`+5` max/current HP) on `item_ancient_head` +
    /// `item_legacy_head`, and N64 `key_explosive_charges`.
    fn apply_rerelease_rows(&mut self) {
        if let Some(body) = self.definition_mut("item_armor_body") {
            body.sound = "misc/ar3_pkup.wav".to_string();
        }
        if let Some(shard) = self.definition_mut("item_armor_shard") {
            shard.icon = "i_armor_shard".to_string();
        }
        if let Some(ancient) = self.definition_mut("item_ancient_head") {
            ancient.kind = ItemKindData::MaximumHealth {
                increase: 5,
                fill: false,
            };
        }
        for classname in ["item_legacy_head", "key_explosive_charges"] {
            if !self.index.contains_key(classname) {
                if let Some(spawn) = item_spawn(classname) {
                    let definition = definition_from_spawn(&spawn);
                    self.index.insert(classname.to_string(), self.catalog.len());
                    self.catalog.push(definition);
                }
            }
        }
    }

    fn definition_mut(&mut self, classname: &str) -> Option<&mut Q2ItemDefinition> {
        let slot = *self.index.get(classname)?;
        self.catalog.get_mut(slot)
    }

    /// Catalog lookup (`catalog.get`, foreign services `item`).
    pub fn definition(&self, classname: &str) -> Option<&Q2ItemDefinition> {
        self.index
            .get(classname)
            .and_then(|slot| self.catalog.get(*slot))
    }

    /// Whether a classname was supplied as foreign.
    pub fn is_foreign(&self, classname: &str) -> bool {
        self.foreign.contains(classname)
    }

    /// Registered definition count (base + foreign + `register`).
    pub fn catalog_len(&self) -> usize {
        self.catalog.len()
    }

    /// Base ammunition definitions (foreign services `ammunition`:
    /// the six `ammunition` rows, never catalog ammo at large).
    pub fn ammunition(&self) -> Vec<Q2ItemDefinition> {
        AMMO_DEFS
            .iter()
            .filter_map(|(classname, _)| self.definition(classname).cloned())
            .collect()
    }

    /// `register`: duplicates fail closed with the TS message.
    pub fn register(&mut self, definition: Q2ItemDefinition) -> Result<(), String> {
        if self.index.contains_key(&definition.classname) {
            return Err(format!(
                "Q2 item already registered: {}",
                definition.classname
            ));
        }
        self.index
            .insert(definition.classname.clone(), self.catalog.len());
        self.catalog.push(definition);
        Ok(())
    }

    /// `registerForeignItems`: classnames Q2 already owns keep their
    /// native definitions; the rest register as foreign. Returns the
    /// number added.
    pub fn register_foreign_items(&mut self, definitions: Vec<Q2ItemDefinition>) -> usize {
        let mut added = 0;
        for definition in definitions {
            if self.index.contains_key(&definition.classname) {
                continue;
            }
            self.foreign.insert(definition.classname.clone());
            self.index
                .insert(definition.classname.clone(), self.catalog.len());
            self.catalog.push(definition);
            added += 1;
        }
        added
    }

    /// `itemName`.
    pub fn item_name(&self, classname: &str) -> Option<String> {
        self.definition(classname)
            .map(|definition| definition.name.clone())
    }

    /// `resourcePaths`: `[model, sound/{sound}]` per wanted row,
    /// catalog order (foreign rows included).
    pub fn resource_paths(&self, classnames: &HashSet<String>) -> Vec<String> {
        let mut paths = Vec::new();
        for definition in &self.catalog {
            if classnames.contains(&definition.classname) {
                paths.push(definition.model.clone());
                paths.push(format!("sound/{}", definition.sound));
            }
        }
        paths
    }

    /// `setPickupPolicy` (`instancedCoop` leg; touch legs arrive via
    /// [`TouchContext`] and leave via [`TouchOutcome`]).
    pub fn set_pickup_policy(&mut self, instanced_coop: bool) {
        self.instanced_coop = instanced_coop;
    }

    /// Stored `instancedCoop` value (`?? false` when unset).
    pub fn instanced_coop(&self) -> bool {
        self.instanced_coop
    }

    /// `setPickupAdmission`.
    pub fn set_pickup_admission(&mut self, admission: Option<Box<dyn Q2PickupAdmission>>) {
        self.admission = admission;
    }

    /// `mapsSupply`.
    pub fn maps_supply(&self, item: &str) -> bool {
        match &self.admission {
            Some(admission) => admission.maps("ammo", item) || admission.maps("weapons", item),
            None => false,
        }
    }

    /// `callbacks` name tables (think/touch/use keys to think tags).
    pub fn callbacks(&self) -> ItemCallbacks {
        ItemCallbacks {
            think: vec![
                (THINK_RESPAWN, THINK_RESPAWN),
                (THINK_DROP_TO_FLOOR, THINK_DROP_TO_FLOOR),
                (THINK_MAKE_TOUCHABLE, THINK_MAKE_TOUCHABLE),
                (THINK_MEGA_HEALTH, THINK_MEGA_HEALTH),
                (THINK_INVULNERABILITY_EXPIRY, THINK_INVULNERABILITY_EXPIRY),
                (THINK_REGEN, THINK_REGEN),
            ],
            touch: vec![(TOUCH_ITEM, TOUCH_ITEM), (TOUCH_TEMP, TOUCH_TEMP)],
            use_: vec![
                (USE_ITEM, USE_ITEM),
                (USE_REMOVE_POWERUPS, USE_REMOVE_POWERUPS),
            ],
        }
    }

    /// `list`: console/inventory rows, foreign items excluded.
    pub fn list(&self) -> Vec<Q2InventoryItem> {
        self.catalog
            .iter()
            .filter(|definition| !self.foreign.contains(&definition.classname))
            .map(|definition| {
                let usable = match &definition.kind {
                    ItemKindData::Custom { use_tag, .. } => use_tag.is_some(),
                    ItemKindData::Power { .. }
                    | ItemKindData::PowerArmor { .. }
                    | ItemKindData::Weapon { .. } => true,
                    ItemKindData::Ammo { weapon_ammo, .. } => *weapon_ammo,
                    _ => false,
                };
                let droppable = match &definition.kind {
                    ItemKindData::Custom { droppable, .. } => *droppable,
                    ItemKindData::Key
                    | ItemKindData::Ammo { .. }
                    | ItemKindData::Power { .. }
                    | ItemKindData::PowerArmor { .. } => true,
                    ItemKindData::Weapon { .. } => definition.classname != "weapon_blaster",
                    _ => false,
                };
                Q2InventoryItem {
                    id: definition.id(),
                    classname: definition.classname.clone(),
                    name: definition.name.clone(),
                    kind: definition.kind.tag(),
                    quantity: definition.list_quantity(),
                    usable,
                    droppable,
                    stay_coop: stays_coop(definition),
                    capacity: definition.list_capacity(),
                    weapon: matches!(definition.kind, ItemKindData::Weapon { .. })
                        || definition.weapon_ammo(),
                    console_give: definition.console_give,
                }
            })
            .collect()
    }

    /// `lookup`: case-insensitive id/classname/name over `list`.
    pub fn lookup(&self, value: &str) -> Option<Q2InventoryItem> {
        let key = value.to_lowercase();
        self.list().into_iter().find(|row| {
            row.id.to_lowercase() == key
                || row.classname.to_lowercase() == key
                || row.name.to_lowercase() == key
        })
    }

    /// `weaponInventory`: ammo capacities + weapon slots, catalog
    /// order (foreign rows included).
    pub fn weapon_inventory(&self) -> Vec<(String, i32)> {
        let mut rows = Vec::new();
        for definition in &self.catalog {
            match &definition.kind {
                ItemKindData::Ammo { capacity, .. } => rows.push((definition.id(), *capacity)),
                ItemKindData::Weapon { .. } => rows.push((definition.id(), 32767)),
                _ => {}
            }
        }
        rows
    }

    /// Coop power-cube counter (`powerCubeCount`).
    pub fn power_cube_count(&self) -> i32 {
        self.power_cube_count
    }

    /// Track/replace an entity (host entity table seam for thinks,
    /// supply observation and restore resolution).
    pub fn track_entity(&mut self, actor: ItemActor, entity: PickupEntity) {
        self.entities.insert(actor, entity);
    }

    /// Tracked entity read.
    pub fn entity(&self, actor: ItemActor) -> Option<&PickupEntity> {
        self.entities.get(&actor)
    }

    /// Tracked entity write.
    pub fn entity_mut(&mut self, actor: ItemActor) -> Option<&mut PickupEntity> {
        self.entities.get_mut(&actor)
    }

    /// Remove an entity and its pickup state (`game.remove`).
    pub fn remove_entity(&mut self, actor: ItemActor) {
        self.entities.remove(&actor);
        self.pickups.remove(&actor);
    }

    /// Pickup state read.
    pub fn pickup_state(&self, actor: ItemActor) -> Option<&PickupState> {
        self.pickups.get(&actor)
    }

    fn pickup(&self, actor: ItemActor) -> Result<PickupState, String> {
        self.pickups
            .get(&actor)
            .cloned()
            .ok_or_else(|| "Q2 item callback has no pickup state".to_string())
    }

    fn alloc_actor(&mut self) -> ItemActor {
        loop {
            let actor = (self.next_slot, 0);
            self.next_slot += 1;
            if !self.entities.contains_key(&actor) && !self.pickups.contains_key(&actor) {
                return actor;
            }
        }
    }

    /// Seed/replace player combat state (host combat table seam).
    pub fn seed_player(&mut self, actor: ItemActor, state: ItemPlayerState) {
        self.players.insert(actor, state);
    }

    /// Player combat state read (`host.combat.read`).
    pub fn player_state(&self, actor: ItemActor) -> Option<&ItemPlayerState> {
        self.players.get(&actor)
    }

    /// Player combat state write.
    pub fn player_state_mut(&mut self, actor: ItemActor) -> Option<&mut ItemPlayerState> {
        self.players.get_mut(&actor)
    }

    /// Inventory rows for an actor (`host.inventory.entries`).
    pub fn inventory_entries(&self, actor: ItemActor) -> Vec<ItemInventoryEntry> {
        self.inventories.get(&actor).cloned().unwrap_or_default()
    }

    /// Inventory count (`host.inventory.count`, 0 when unadmitted).
    pub fn inventory_count(&self, actor: ItemActor, item: &str) -> i32 {
        self.inventories
            .get(&actor)
            .and_then(|entries| entries.iter().find(|entry| entry.item == item))
            .map(|entry| entry.count)
            .unwrap_or(0)
    }

    /// Upsert an inventory row (`host.inventory.configure`).
    pub fn configure_inventory(&mut self, actor: ItemActor, entry: ItemInventoryEntry) {
        let entries = self.inventories.entry(actor).or_default();
        if let Some(existing) = entries.iter_mut().find(|row| row.item == entry.item) {
            *existing = entry;
        } else {
            entries.push(entry);
        }
    }

    /// `ensure`: configure a zero row when the item is unadmitted.
    pub fn ensure_inventory(&mut self, actor: ItemActor, item: &str, capacity: i32) {
        let admitted = self
            .inventories
            .get(&actor)
            .is_some_and(|entries| entries.iter().any(|entry| entry.item == item));
        if !admitted {
            self.configure_inventory(
                actor,
                ItemInventoryEntry {
                    item: item.to_string(),
                    count: 0,
                    capacity,
                    source_counter: false,
                },
            );
        }
    }

    /// Capacity-clamped give (`host.inventory.give` return: given).
    pub fn give_inventory(&mut self, actor: ItemActor, item: &str, count: i32) -> i32 {
        let Some(entries) = self.inventories.get_mut(&actor) else {
            return 0;
        };
        let Some(entry) = entries.iter_mut().find(|row| row.item == item) else {
            return 0;
        };
        let given = count.min((entry.capacity - entry.count).max(0));
        entry.count += given;
        given
    }

    /// Consume (`host.inventory.consume`): false when short.
    pub fn consume_inventory(&mut self, actor: ItemActor, item: &str, count: i32) -> bool {
        let Some(entries) = self.inventories.get_mut(&actor) else {
            return false;
        };
        let Some(entry) = entries.iter_mut().find(|row| row.item == item) else {
            return false;
        };
        if entry.count < count {
            return false;
        }
        entry.count -= count;
        true
    }

    /// `playerPowerups` (zeros when absent; never creates state).
    pub fn player_powerups(&self, player: ItemActor) -> Q2PlayerPowerups {
        self.powers.get(&player).copied().unwrap_or_default()
    }

    /// `powersFor` (foreign services `powers`): get-or-create.
    pub fn powers_mut(&mut self, player: ItemActor) -> &mut Q2PlayerPowerups {
        self.powers.entry(player).or_default()
    }

    /// `clearPowerups`.
    pub fn clear_powerups(&mut self, player: ItemActor) {
        self.powers.remove(&player);
    }

    /// `removePowerupsUse` body: zero the activator timers when
    /// present. Returns whether state existed.
    pub fn remove_powerups(&mut self, activator: Option<ItemActor>) -> bool {
        let Some(activator) = activator else {
            return false;
        };
        match self.powers.get_mut(&activator) {
            Some(state) => {
                state.clear();
                true
            }
            None => false,
        }
    }

    /// Whether power-armor cells are bound for an actor.
    pub fn is_power_armor_bound(&self, actor: ItemActor) -> bool {
        self.power_armor_bindings.contains(&actor)
    }

    /// `bindPowerArmor`: bind once. Returns true when newly bound.
    pub fn bind_power_armor(&mut self, actor: ItemActor) -> bool {
        self.power_armor_bindings.insert(actor)
    }

    /// Bound cells read (`bindPowerArmorCells.read`).
    pub fn power_armor_cells(&self, actor: ItemActor) -> i32 {
        self.inventory_count(actor, "q2:ammo_cells")
    }

    /// Bound cells write (`bindPowerArmorCells.write`): the admitted
    /// cell row must exist.
    pub fn set_power_armor_cells(&mut self, actor: ItemActor, count: i32) -> Result<(), String> {
        let entries = self
            .inventories
            .get_mut(&actor)
            .and_then(|rows| rows.iter_mut().find(|row| row.item == "q2:ammo_cells"));
        match entries {
            Some(entry) => {
                entry.count = count;
                Ok(())
            }
            None => Err("Q2 power armor requires its admitted cell inventory".to_string()),
        }
    }

    /// `configurePlayer`: admit every carryable row, instagib
    /// railgun/99-slug start or blaster start, then bind power armor.
    pub fn configure_player(
        &mut self,
        actor: ItemActor,
        options: &ItemGameOptions,
        give_blaster: bool,
    ) -> ConfigureOutcome {
        let weapons: HashMap<String, i32> = self.weapon_inventory().into_iter().collect();
        let classnames: Vec<String> = self
            .catalog
            .iter()
            .map(|row| row.classname.clone())
            .collect();
        let mut outcome = ConfigureOutcome::default();
        for classname in classnames {
            let Some(definition) = self.definition(&classname).cloned() else {
                continue;
            };
            let carryable = matches!(
                definition.kind,
                ItemKindData::Ammo { .. }
                    | ItemKindData::Weapon { .. }
                    | ItemKindData::Power { .. }
                    | ItemKindData::PowerArmor { .. }
                    | ItemKindData::Key
                    | ItemKindData::Custom { .. }
            );
            if !carryable {
                continue;
            }
            let id = definition.id();
            let capacity = weapons.get(&id).copied().unwrap_or(match &definition.kind {
                ItemKindData::Custom { capacity, .. } => *capacity,
                _ => 32767,
            });
            let admitted = self
                .inventories
                .get(&actor)
                .is_some_and(|entries| entries.iter().any(|row| row.item == id));
            self.ensure_inventory(actor, &id, capacity);
            if !admitted {
                outcome.ensured.push(id);
            }
        }
        if options.instagib {
            if give_blaster && self.inventory_count(actor, "q2:weapon_railgun") == 0 {
                self.give_inventory(actor, "q2:weapon_railgun", 1);
                outcome.gave = Some("q2:weapon_railgun".to_string());
            }
            if give_blaster {
                let slugs = self
                    .inventories
                    .get(&actor)
                    .and_then(|rows| rows.iter().find(|row| row.item == "q2:ammo_slugs"))
                    .cloned();
                if let Some(slugs) = slugs {
                    if slugs.count < 99 {
                        self.configure_inventory(
                            actor,
                            ItemInventoryEntry {
                                count: 99,
                                capacity: slugs.capacity.max(99),
                                ..slugs
                            },
                        );
                        outcome.slugs_raised = true;
                    }
                }
            }
        } else if give_blaster && self.inventory_count(actor, "q2:weapon_blaster") == 0 {
            self.give_inventory(actor, "q2:weapon_blaster", 1);
            outcome.gave = Some("q2:weapon_blaster".to_string());
        }
        outcome.bound_newly = self.bind_power_armor(actor);
        outcome
    }

    /// `capture` over the caller's live-entity order
    /// (`game.entities.values()`): pickups/powers/bindings per actor.
    pub fn capture(&self, live: &[ItemActor]) -> Q2ItemsCheckpoint {
        let mut checkpoint = Q2ItemsCheckpoint {
            power_cube_count: self.power_cube_count,
            ..Default::default()
        };
        for &actor in live {
            let saved = crate::q2_checkpoint::SavedActor {
                slot: actor.0,
                generation: actor.1,
            };
            if let Some(pickup) = self.pickups.get(&actor) {
                checkpoint.pickups.push(ItemsCheckpointPickup {
                    actor: saved,
                    classname: pickup.item_classname.clone(),
                    targets_used: pickup.targets_used,
                    retained: pickup.retained,
                    expires_at: pickup.expires_at,
                });
            }
            if let Some(state) = self.powers.get(&actor) {
                checkpoint.powers.push(ItemsCheckpointPower {
                    actor: saved,
                    state: *state,
                });
            }
            if self.power_armor_bindings.contains(&actor) {
                checkpoint.power_armor_bindings.push(saved);
            }
        }
        checkpoint
    }

    /// `restore`: clear, then rebind every saved row; unresolvable
    /// actors/items/entities fail closed with the TS messages.
    pub fn restore(
        &mut self,
        checkpoint: &Q2ItemsCheckpoint,
        resolve: &dyn Fn(&crate::q2_checkpoint::SavedActor) -> Option<ItemActor>,
    ) -> Result<(), String> {
        self.pickups.clear();
        self.powers.clear();
        self.power_armor_bindings.clear();
        self.power_cube_count = checkpoint.power_cube_count;
        for saved in &checkpoint.pickups {
            let actor = resolve(&saved.actor)
                .ok_or_else(|| crate::q2_checkpoint::checkpoint_error(&saved.actor))?;
            if !self.entities.contains_key(&actor) || self.definition(&saved.classname).is_none() {
                return Err(format!(
                    "Q2 item checkpoint cannot resolve {}",
                    saved.classname
                ));
            }
            self.pickups.insert(
                actor,
                PickupState {
                    item_classname: saved.classname.clone(),
                    targets_used: saved.targets_used,
                    retained: saved.retained,
                    expires_at: saved.expires_at,
                },
            );
        }
        for saved in &checkpoint.powers {
            let actor = resolve(&saved.actor)
                .ok_or_else(|| crate::q2_checkpoint::checkpoint_error(&saved.actor))?;
            self.powers.insert(actor, saved.state);
        }
        for saved in &checkpoint.power_armor_bindings {
            let actor =
                resolve(saved).ok_or_else(|| crate::q2_checkpoint::checkpoint_error(saved))?;
            self.bind_power_armor(actor);
        }
        Ok(())
    }

    /// `spawn`: `target_remove_powerups` binds the clear use, every
    /// other classname routes to `spawnItem`.
    pub fn spawn(
        &mut self,
        actor: ItemActor,
        classname: &str,
        input: SpawnInput,
        options: &ItemGameOptions,
    ) -> SpawnOutcome {
        if classname == "target_remove_powerups" {
            let mut entity = entity_from_input(classname, &input);
            entity.use_tag = Some(USE_REMOVE_POWERUPS);
            self.entities.insert(actor, entity);
            return SpawnOutcome::RemovePowerupsTarget;
        }
        self.spawn_item(actor, classname, input, options)
    }

    /// `spawnItem`: disintegrator replacement, instagib/deathmatch
    /// suppression, coop cube bits, visuals, drop-to-floor schedule.
    pub fn spawn_item(
        &mut self,
        actor: ItemActor,
        descriptor_classname: &str,
        input: SpawnInput,
        options: &ItemGameOptions,
    ) -> SpawnOutcome {
        let mut descriptor = descriptor_classname.to_string();
        let mut entity_classname = descriptor_classname.to_string();
        let definition = loop {
            let Some(definition) = self.definition(&descriptor).cloned() else {
                return SpawnOutcome::NotRegistered;
            };
            let flags = options.deathmatch_flags;
            if options.deathmatch()
                && options.rerelease()
                && (flags & 8192) != 0
                && definition.classname == "weapon_bfg"
                && self.definition("weapon_disintegrator").is_some()
            {
                entity_classname = "weapon_disintegrator".to_string();
                descriptor = "weapon_disintegrator".to_string();
                continue;
            }
            break definition;
        };
        let flags = options.deathmatch_flags;
        let remove = (options.instagib
            && !matches!(
                definition.kind,
                ItemKindData::Key | ItemKindData::Custom { .. }
            ))
            || (options.deathmatch()
                && (((flags & 1) != 0
                    && matches!(
                        definition.kind,
                        ItemKindData::Health { .. } | ItemKindData::MaximumHealth { .. }
                    ))
                    || ((flags & 2) != 0
                        && matches!(definition.kind, ItemKindData::Power { .. }))
                    || ((flags & 2048) != 0
                        && matches!(
                            definition.kind,
                            ItemKindData::Armor { .. }
                                | ItemKindData::Shard
                                | ItemKindData::PowerArmor { .. }
                        ))
                    || ((flags & 8192) != 0
                        && ((matches!(definition.kind, ItemKindData::Ammo { .. })
                            && !definition.weapon_ammo()
                            && !crate::q2_items::no_infinite_ammo(
                                options.rerelease(),
                                &definition.id(),
                            ))
                            || definition.classname == "weapon_bfg"))));
        if remove {
            self.remove_entity(actor);
            return SpawnOutcome::Removed;
        }
        let mut entity = entity_from_input(&entity_classname, &input);
        if options.coop()
            && (definition.classname == "key_power_cube"
                || (options.rerelease() && definition.classname == "key_explosive_charges"))
        {
            entity.spawnflags |= 1i32.wrapping_shl((8 + self.power_cube_count) as u32);
            self.power_cube_count += 1;
        }
        if entity.model.is_empty() {
            entity.model = definition.model.clone();
        }
        entity.effects |= if definition.rotate { 1 } else { 0 };
        entity.render_flags |= 512;
        if definition.classname == "key_commander_head" {
            entity.effects |= 2;
        }
        entity.think = Some(THINK_DROP_TO_FLOOR);
        self.entities.insert(actor, entity);
        self.pickups.insert(
            actor,
            PickupState {
                item_classname: definition.classname.clone(),
                targets_used: false,
                retained: false,
                expires_at: None,
            },
        );
        SpawnOutcome::Spawned {
            drop_to_floor_delay: 2.0 * options.frame_seconds,
        }
    }

    /// `itemDefinition`.
    pub fn item_definition(&self, actor: ItemActor) -> Option<Q2ItemDefinition> {
        let state = self.pickups.get(&actor)?;
        self.definition(&state.item_classname).cloned()
    }

    /// `replaceItem`: swap the pickup definition and visuals.
    pub fn replace_item(
        &mut self,
        actor: ItemActor,
        descriptor_classname: &str,
    ) -> Result<(), String> {
        let definition = self
            .definition(descriptor_classname)
            .cloned()
            .ok_or_else(|| {
                format!("Q2 replacement item is not registered: {descriptor_classname}")
            })?;
        let mut state = self.pickup(actor)?;
        state.item_classname = definition.classname.clone();
        self.pickups.insert(actor, state);
        if let Some(entity) = self.entities.get_mut(&actor) {
            entity.classname = definition.classname.clone();
            entity.model = definition.model.clone();
            entity.effects = if definition.rotate { 1 } else { 0 };
        }
        Ok(())
    }

    /// `ammoQuantity`: infinite-ammo leg, else `count || quantity`.
    pub fn ammo_quantity(&self, actor: ItemActor, options: &ItemGameOptions) -> Option<i32> {
        let entity = self.entities.get(&actor)?;
        let definition = self.item_definition(actor)?;
        let ItemKindData::Ammo {
            quantity,
            weapon_ammo,
            infinite_ammo_quantity,
            ..
        } = definition.kind
        else {
            return None;
        };
        if weapon_ammo
            && infinite_ammo_quantity != InfiniteAmmoQuantity::Null
            && (options.deathmatch_flags & 8192) != 0
            && !crate::q2_items::no_infinite_ammo(options.rerelease(), &definition.id())
        {
            return Some(match infinite_ammo_quantity {
                InfiniteAmmoQuantity::Value(value) => value,
                _ => 1000,
            });
        }
        Some(if entity.count != 0 {
            entity.count
        } else {
            quantity
        })
    }

    /// `weaponAmmo`: bundled ammo grants (empty for dropped pickups
    /// carrying the `0x10000` bit and for ammofree weapons).
    pub fn weapon_ammo_grants(
        &self,
        actor: ItemActor,
        options: &ItemGameOptions,
    ) -> Vec<SupplyAmmoGrant> {
        let Some(entity) = self.entities.get(&actor) else {
            return Vec::new();
        };
        let Some(definition) = self.item_definition(actor) else {
            return Vec::new();
        };
        let ItemKindData::Weapon { ammo, .. } = &definition.kind else {
            return Vec::new();
        };
        if (entity.spawnflags & 0x10000) != 0 {
            return Vec::new();
        }
        let Some(ammo_id) = ammo else {
            return Vec::new();
        };
        let ammo_classname = ammo_id.strip_prefix("q2:").unwrap_or(ammo_id);
        let Some(ammo) = self.definition(ammo_classname) else {
            return Vec::new();
        };
        let ItemKindData::Ammo { quantity, .. } = ammo.kind else {
            return Vec::new();
        };
        let amount = if (options.deathmatch_flags & 8192) != 0
            && !crate::q2_items::no_infinite_ammo(options.rerelease(), &ammo.id())
        {
            1000
        } else {
            quantity
        };
        vec![SupplyAmmoGrant {
            item: ammo.id(),
            amount,
        }]
    }

    /// `weaponOwned` (foreign services leg included).
    pub fn weapon_owned(&self, player: ItemActor, item: &str) -> i32 {
        let mapped = self
            .admission
            .as_ref()
            .is_some_and(|admission| admission.maps("weapons", item));
        match &self.admission {
            Some(admission) if mapped => {
                if admission.owns(player, item) {
                    1
                } else {
                    0
                }
            }
            _ => self.inventory_count(player, item),
        }
    }

    /// `weaponEligible`.
    pub fn weapon_eligible(
        &self,
        actor: ItemActor,
        definition: &Q2ItemDefinition,
        options: &ItemGameOptions,
        previous: i32,
    ) -> bool {
        if self
            .admission
            .as_ref()
            .is_some_and(|admission| admission.maps("weapons", &definition.id()))
            && definition.id() == "q2:weapon_blaster"
        {
            return false;
        }
        let stays = if options.coop() {
            !self.instanced_coop
        } else {
            options.deathmatch() && (options.deathmatch_flags & 4) != 0
        };
        let dropped = self
            .entities
            .get(&actor)
            .is_some_and(|entity| is_dropped(entity.spawnflags));
        !stays || previous <= 0 || dropped
    }

    /// `ownerCanTouch`: everyone but the drop owner.
    pub fn owner_can_touch(&self, actor: ItemActor, player: ItemActor) -> bool {
        self.entities.get(&actor).and_then(|entity| entity.owner) != Some(player)
    }

    /// `observeSupply`.
    pub fn observe_supply(
        &self,
        pickup_actor: ItemActor,
        recipient: ItemActor,
        options: &ItemGameOptions,
        world: &SupplyWorld,
    ) -> Option<SupplyObservation> {
        let entity = self.entities.get(&pickup_actor)?;
        let definition = self.item_definition(pickup_actor)?;
        let offer = match &definition.kind {
            ItemKindData::Ammo { weapon_ammo, .. } => {
                let grant = SupplyAmmoGrant {
                    item: definition.id(),
                    amount: self.ammo_quantity(pickup_actor, options)?,
                };
                if *weapon_ammo {
                    SupplyOffer::AmmoWeapon {
                        weapon: definition.id(),
                        grant,
                    }
                } else {
                    SupplyOffer::Ammo(grant)
                }
            }
            ItemKindData::Weapon { .. } => SupplyOffer::Weapon(SupplyWeaponGrant {
                item: definition.id(),
                ammo: self.weapon_ammo_grants(pickup_actor, options),
            }),
            _ => return None,
        };
        let inactive = SupplyObservation {
            actor: pickup_actor,
            offer: offer.clone(),
            availability: SupplyAvailability::Inactive,
        };
        if !entity.visible || entity.solid != ItemSolid::Trigger {
            if entity.team.is_some() || world.has_random_respawn {
                return Some(inactive);
            }
            return Some(if entity.think == Some(THINK_RESPAWN) {
                match entity.next_think {
                    Some(at_seconds) => SupplyObservation {
                        actor: pickup_actor,
                        offer,
                        availability: SupplyAvailability::Respawning { at_seconds },
                    },
                    None => inactive,
                }
            } else {
                inactive
            });
        }
        if entity.touch != ItemTouch::Pickup && entity.touch != ItemTouch::Temporary {
            return Some(inactive);
        }
        let eligible = world.recipient_is_player
            && world.recipient_live
            && world.recipient_health.unwrap_or(0.0) >= 1.0
            && (entity.touch != ItemTouch::Temporary
                || self.owner_can_touch(pickup_actor, recipient))
            && world.can_pickup
            && (!matches!(definition.kind, ItemKindData::Weapon { .. })
                || self.weapon_eligible(
                    pickup_actor,
                    &definition,
                    options,
                    self.weapon_owned(recipient, &definition.id()),
                ));
        Some(SupplyObservation {
            actor: pickup_actor,
            offer,
            availability: SupplyAvailability::Ready { eligible },
        })
    }

    /// `previewSupply`: admission preview when mapped, else the
    /// native inventory preview (weapon grants need source ammo).
    pub fn preview_supply(
        &self,
        pickup_actor: ItemActor,
        recipient: ItemActor,
        options: &ItemGameOptions,
        world: &SupplyWorld,
    ) -> Result<Option<SupplyPreview>, String> {
        let Some(observation) = self.observe_supply(pickup_actor, recipient, options, world) else {
            return Ok(None);
        };
        let offer = observation.offer;
        if let Some(admission) = &self.admission {
            if let SupplyOffer::Weapon(grant) = &offer {
                if grant.item == "q2:weapon_blaster" {
                    return Ok(Some(SupplyPreview {
                        accepted: false,
                        ammo: Vec::new(),
                        weapons: Vec::new(),
                    }));
                }
            }
            return Ok(Some(admission.preview(recipient, &offer)));
        }
        let mut inventory = self.inventory_entries(recipient);
        let ensure = |inventory: &mut Vec<ItemInventoryEntry>, item: &str, capacity: i32| {
            if !inventory.iter().any(|entry| entry.item == item) {
                inventory.push(ItemInventoryEntry {
                    item: item.to_string(),
                    count: 0,
                    capacity,
                    source_counter: false,
                });
            }
        };
        let ammo: Vec<SupplyAmmoGrant> = match &offer {
            SupplyOffer::Weapon(grant) => grant.ammo.clone(),
            SupplyOffer::Ammo(grant) | SupplyOffer::AmmoWeapon { grant, .. } => vec![grant.clone()],
        };
        for grant in &ammo {
            let classname = grant.item.strip_prefix("q2:").unwrap_or(&grant.item);
            let capacity = match self.definition(classname) {
                Some(descriptor) => match descriptor.kind {
                    ItemKindData::Ammo { capacity, .. } => capacity,
                    _ => return Err("Weapon grant has no source ammo descriptor".to_string()),
                },
                None => return Err("Weapon grant has no source ammo descriptor".to_string()),
            };
            ensure(&mut inventory, &grant.item, capacity);
        }
        if let SupplyOffer::Weapon(grant) = &offer {
            ensure(&mut inventory, &grant.item, 32767);
            let weapon_grant = SupplyAmmoGrant {
                item: grant.item.clone(),
                amount: 1,
            };
            let weapons = vec![preview_give(&mut inventory, &weapon_grant)];
            let ammo_receipts: Vec<SupplyReceipt> = ammo
                .iter()
                .map(|grant| preview_give(&mut inventory, grant))
                .collect();
            return Ok(Some(SupplyPreview {
                accepted: true,
                weapons,
                ammo: ammo_receipts,
            }));
        }
        let shared: Vec<String> = match &offer {
            SupplyOffer::AmmoWeapon { weapon, .. } => vec![weapon.clone()],
            _ => Vec::new(),
        };
        let ammo_receipts: Vec<SupplyReceipt> = ammo
            .iter()
            .map(|grant| preview_give(&mut inventory, grant))
            .collect();
        let accepted = ammo_receipts.iter().any(|receipt| receipt.given != 0);
        let weapons = if accepted {
            ammo_receipts
                .iter()
                .filter(|receipt| shared.contains(&receipt.item))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        Ok(Some(SupplyPreview {
            accepted,
            weapons,
            ammo: ammo_receipts,
        }))
    }

    /// `drop`: instagib/infinite-ammo/coop-stay guards, then create
    /// the physical pickup (inventory consumption stays the caller's).
    pub fn drop(
        &mut self,
        dropper: ItemActor,
        item_id_value: &str,
        drop_options: Q2DropOptions,
        options: &ItemGameOptions,
        now: f64,
        geometry: &DropGeometry,
    ) -> Result<Option<DropResult>, String> {
        let definition = item_id_value
            .strip_prefix("q2:")
            .and_then(|classname| self.definition(classname).cloned());
        let descriptor = self.lookup(item_id_value);
        if options.instagib
            && definition
                .as_ref()
                .is_some_and(|row| matches!(row.kind, ItemKindData::Weapon { .. }))
        {
            return Ok(None);
        }
        if let Some(row) = &definition {
            if matches!(row.kind, ItemKindData::Ammo { .. })
                && options.rerelease()
                && (options.deathmatch_flags & 8192) != 0
                && !crate::q2_items::no_infinite_ammo(options.rerelease(), &row.id())
            {
                return Ok(None);
            }
        }
        let (Some(definition), Some(descriptor)) = (definition, descriptor) else {
            return Ok(None);
        };
        if !descriptor.droppable || (options.coop() && !self.instanced_coop && descriptor.stay_coop)
        {
            return Ok(None);
        }
        let held = self.inventory_count(dropper, item_id_value);
        let count = match &definition.kind {
            ItemKindData::Ammo { quantity, .. } => held.min(*quantity),
            _ => 0,
        };
        Ok(Some(self.drop_source(
            dropper,
            &definition,
            drop_options,
            count,
            options,
            now,
            geometry,
        )?))
    }

    /// `dropMonster`: lookup by value, no droppable/coop guards.
    pub fn drop_monster(
        &mut self,
        actor: ItemActor,
        classname: &str,
        options: &ItemGameOptions,
        now: f64,
        geometry: &DropGeometry,
    ) -> Result<Option<DropResult>, String> {
        let Some(descriptor) = self.lookup(classname) else {
            return Ok(None);
        };
        let Some(definition) = self.definition(&descriptor.classname).cloned() else {
            return Ok(None);
        };
        Ok(Some(self.drop_source(
            actor,
            &definition,
            Q2DropOptions {
                player_death: false,
                ..Default::default()
            },
            0,
            options,
            now,
            geometry,
        )?))
    }

    /// `dropSource`: create the tossed pickup ahead of the owner.
    fn drop_source(
        &mut self,
        actor: ItemActor,
        definition: &Q2ItemDefinition,
        drop_options: Q2DropOptions,
        count: i32,
        options: &ItemGameOptions,
        now: f64,
        geometry: &DropGeometry,
    ) -> Result<DropResult, String> {
        let body_origin = geometry
            .body_origin
            .ok_or_else(|| "Item drop owner has no shared body".to_string())?;
        let dropped_actor = self.alloc_actor();
        let view = geometry.view_angles.unwrap_or(geometry.body_angles);
        let forward = item_movedir([view[0], view[1] + drop_options.yaw_offset, view[2]]);
        let origin = if geometry.is_player {
            geometry.trace_end.unwrap_or_else(|| {
                vec_add3(
                    vec_add3(body_origin, vec_scale3(forward, 24.0)),
                    [0.0, 0.0, -16.0],
                )
            })
        } else {
            body_origin
        };
        let scaled = vec_scale3(forward, 100.0);
        let velocity = [scaled[0], scaled[1], 300.0];
        let mut entity = PickupEntity::new(&definition.classname);
        entity.model = definition.model.clone();
        entity.owner = Some(actor);
        entity.spawnflags = if drop_options.player_death {
            0x20000
        } else {
            0x10000
        };
        entity.effects = if definition.rotate { 1 } else { 0 };
        entity.render_flags = 512 | 0x8000;
        entity.count = count;
        entity.origin = origin;
        entity.velocity = velocity;
        entity.bounds_min = [-15.0; 3];
        entity.bounds_max = [15.0; 3];
        entity.touch = ItemTouch::Temporary;
        entity.solid = ItemSolid::Trigger;
        entity.motion = "toss";
        self.entities.insert(dropped_actor, entity);
        self.pickups.insert(
            dropped_actor,
            PickupState {
                item_classname: definition.classname.clone(),
                targets_used: false,
                retained: false,
                expires_at: drop_options.expires_at,
            },
        );
        let scheduled = if drop_options.immediate_touch {
            self.make_touchable_now(dropped_actor, options, now)?
        } else {
            if let Some(entity) = self.entities.get_mut(&dropped_actor) {
                entity.think = Some(THINK_MAKE_TOUCHABLE);
                entity.next_think = Some(now + 1.0);
            }
            Some(ScheduledThink {
                actor: dropped_actor,
                delay: 1.0,
                think: THINK_MAKE_TOUCHABLE,
            })
        };
        Ok(DropResult {
            actor: dropped_actor,
            origin,
            velocity,
            scheduled,
        })
    }

    /// `makeTouchable` think body (also the immediate-touch leg):
    /// arm the pickup touch and schedule expiry/deathmatch cleanup.
    pub fn make_touchable_now(
        &mut self,
        actor: ItemActor,
        options: &ItemGameOptions,
        now: f64,
    ) -> Result<Option<ScheduledThink>, String> {
        let state = self.pickup(actor)?;
        if let Some(entity) = self.entities.get_mut(&actor) {
            entity.touch = ItemTouch::Pickup;
        }
        let delay = match state.expires_at {
            Some(expires) => Some((expires - now).max(0.0)),
            None if options.deathmatch() => Some(29.0),
            None => None,
        };
        Ok(delay.map(|delay| {
            if let Some(entity) = self.entities.get_mut(&actor) {
                entity.think = Some(THINK_FREE);
                entity.next_think = Some(now + delay);
            }
            ScheduledThink {
                actor,
                delay,
                think: THINK_FREE,
            }
        }))
    }

    /// `freeQ2Entity` think: remove the entity outright.
    pub fn free_think(&mut self, actor: ItemActor) {
        self.remove_entity(actor);
    }

    /// `setRespawn`: retain, hide, unsolid, schedule the respawn think.
    fn set_respawn(&mut self, actor: ItemActor, seconds: i32, now: f64) -> Option<ScheduledThink> {
        if let Some(state) = self.pickups.get_mut(&actor) {
            state.retained = true;
        }
        let entity = self.entities.get_mut(&actor)?;
        entity.visible = false;
        entity.solid = ItemSolid::None;
        entity.think = Some(THINK_RESPAWN);
        entity.next_think = Some(now + seconds as f64);
        Some(ScheduledThink {
            actor,
            delay: seconds as f64,
            think: THINK_RESPAWN,
        })
    }

    /// `finishGrant`: key/weapon-stay/megahealth/deathmatch respawn
    /// retention after a taken grant.
    pub fn finish_grant(
        &mut self,
        actor: ItemActor,
        player: ItemActor,
        options: &ItemGameOptions,
        now: f64,
        weapon_respawn_seconds: Option<i32>,
    ) -> Vec<ScheduledThink> {
        let Some(definition) = self.item_definition(actor) else {
            return Vec::new();
        };
        let Some(entity) = self.entities.get(&actor).cloned() else {
            return Vec::new();
        };
        let dropped = is_dropped(entity.spawnflags);
        if matches!(definition.kind, ItemKindData::Key) {
            return Vec::new();
        }
        if matches!(definition.kind, ItemKindData::Weapon { .. })
            && !dropped
            && (options.coop() || (options.deathmatch() && (options.deathmatch_flags & 4) != 0))
        {
            if let Some(state) = self.pickups.get_mut(&actor) {
                state.retained = true;
            }
            if options.rerelease() && options.deathmatch() {
                let delay = weapon_respawn_seconds.unwrap_or(definition.respawn);
                if let Some(entity) = self.entities.get_mut(&actor) {
                    entity.think = Some(THINK_RESPAWN);
                    entity.next_think = Some(now + delay as f64);
                }
                return vec![ScheduledThink {
                    actor,
                    delay: delay as f64,
                    think: THINK_RESPAWN,
                }];
            }
            return Vec::new();
        }
        if let ItemKindData::Health { timed: true, .. } = definition.kind {
            // `ctf/g_items.c`: skip `MegaHealth_think` drain when player holds Regeneration tech (`item_tech4`).
            let has_regen_tech = self.inventory_count(player, "q2:item_tech4") > 0
                || self.inventory_count(player, "item_tech4") > 0;
            if has_regen_tech {
                if !dropped && options.deathmatch() {
                    return self.set_respawn(actor, 20, now).into_iter().collect();
                }
                return Vec::new();
            }
            if let Some(state) = self.pickups.get_mut(&actor) {
                state.retained = true;
            }
            if let Some(entity) = self.entities.get_mut(&actor) {
                entity.owner = Some(player);
                entity.visible = false;
                entity.solid = ItemSolid::None;
                entity.think = Some(THINK_MEGA_HEALTH);
                entity.next_think = Some(now + 5.0);
            }
            return vec![ScheduledThink {
                actor,
                delay: 5.0,
                think: THINK_MEGA_HEALTH,
            }];
        }
        let respawn = if matches!(definition.kind, ItemKindData::Weapon { .. }) {
            weapon_respawn_seconds.unwrap_or(definition.respawn)
        } else {
            definition.respawn
        };
        if !dropped && options.deathmatch() {
            return self.set_respawn(actor, respawn, now).into_iter().collect();
        }
        Vec::new()
    }

    /// `setPowerArmor`: write powered protection + hook event.
    fn set_power_armor(
        &mut self,
        player: ItemActor,
        kind: Option<PowerArmorKind>,
        events: &mut Vec<ItemEvent>,
    ) {
        let cells = if kind.is_some() {
            self.inventory_count(player, "q2:ammo_cells")
        } else {
            0
        };
        let state = self.players.entry(player).or_default();
        state.powered = kind;
        state.powered_cells = cells;
        events.push(ItemEvent::PowerArmor {
            player,
            kind: power_armor_tag(kind),
        });
    }

    /// `syncPowerArmor`: derive the active kind shield-first; armor
    /// stops once neither is held (unless a kind is requested).
    pub fn sync_power_armor(
        &mut self,
        player: ItemActor,
        requested: Option<PowerArmorKind>,
    ) -> Vec<ItemEvent> {
        let current = self.players.get(&player).map(|state| state.powered);
        if requested.is_none() && (current.is_none() || current == Some(None)) {
            return Vec::new();
        }
        let held = if self.inventory_count(player, "q2:item_power_shield") > 0 {
            Some(PowerArmorKind::Shield)
        } else if self.inventory_count(player, "q2:item_power_screen") > 0 {
            Some(PowerArmorKind::Screen)
        } else {
            None
        };
        let kind = held.or(requested);
        if current == Some(kind) {
            return Vec::new();
        }
        let mut events = Vec::new();
        self.set_power_armor(player, kind, &mut events);
        events
    }

    /// `use` with the TS default duration (30 s quad leg).
    pub fn use_item_default(
        &mut self,
        player: ItemActor,
        item_id_value: &str,
        now: f64,
    ) -> UseOutcome {
        self.use_item(player, item_id_value, now, 30.0)
    }

    /// `use`: power-armor toggle, power timers, silencer charges,
    /// invulnerability trait + expiry timer. Custom use bodies are
    /// reported via `custom_tag` without consuming.
    pub fn use_item(
        &mut self,
        player: ItemActor,
        item_id_value: &str,
        now: f64,
        duration: f64,
    ) -> UseOutcome {
        let mut outcome = UseOutcome::default();
        let Some(classname) = item_id_value.strip_prefix("q2:") else {
            return outcome;
        };
        let Some(definition) = self.definition(classname).cloned() else {
            return outcome;
        };
        if self.inventory_count(player, item_id_value) == 0 {
            return outcome;
        }
        match &definition.kind {
            ItemKindData::Custom { use_tag, .. } => {
                outcome.custom_tag = use_tag.clone();
                outcome
            }
            ItemKindData::PowerArmor { armor } => {
                let active = self
                    .players
                    .get(&player)
                    .is_some_and(|state| state.powered.is_some());
                if !active && self.inventory_count(player, "q2:ammo_cells") == 0 {
                    outcome.events.push(ItemEvent::Print {
                        actor: player,
                        text: "No cells for power armor.\n".to_string(),
                    });
                    return outcome;
                }
                outcome.events.push(ItemEvent::Sound {
                    actor: player,
                    origin: None,
                    path: if active {
                        "misc/power2.wav"
                    } else {
                        "misc/power1.wav"
                    }
                    .to_string(),
                    channel: 0,
                });
                if active {
                    self.set_power_armor(player, None, &mut outcome.events);
                } else {
                    outcome
                        .events
                        .extend(self.sync_power_armor(player, Some(*armor)));
                }
                outcome.used = true;
                outcome
            }
            ItemKindData::Power { .. } => {
                if !self.consume_inventory(player, item_id_value, 1) {
                    return outcome;
                }
                if definition.classname == "item_quad" {
                    outcome.events.push(ItemEvent::Sound {
                        actor: player,
                        origin: None,
                        path: "items/damage.wav".to_string(),
                        channel: 3,
                    });
                } else if definition.classname == "item_invulnerability" {
                    outcome.events.push(ItemEvent::Sound {
                        actor: player,
                        origin: None,
                        path: "items/protect.wav".to_string(),
                        channel: 3,
                    });
                }
                match definition.classname.as_str() {
                    "item_quad" => {
                        let state = self.powers_mut(player);
                        state.quad_until = state.quad_until.max(now) + duration;
                    }
                    "item_silencer" => {
                        outcome.events.push(ItemEvent::Silencer {
                            player,
                            charges: 30,
                        });
                    }
                    "item_breather" => {
                        let state = self.powers_mut(player);
                        state.breather_until = state.breather_until.max(now) + 30.0;
                    }
                    "item_enviro" => {
                        let state = self.powers_mut(player);
                        state.enviro_until = state.enviro_until.max(now) + 30.0;
                    }
                    "item_invulnerability" => {
                        let until = {
                            let state = self.powers_mut(player);
                            state.invulnerability_until =
                                state.invulnerability_until.max(now) + 30.0;
                            state.invulnerability_until
                        };
                        self.players.entry(player).or_default().invulnerable = true;
                        let timer = self.alloc_actor();
                        let mut entity = PickupEntity::new("invulnerability_expiry");
                        entity.owner = Some(player);
                        entity.think = Some(THINK_INVULNERABILITY_EXPIRY);
                        entity.next_think = Some(until);
                        self.entities.insert(timer, entity);
                        outcome.scheduled.push(ScheduledThink {
                            actor: timer,
                            delay: until - now,
                            think: THINK_INVULNERABILITY_EXPIRY,
                        });
                    }
                    _ => {}
                }
                outcome.used = true;
                outcome
            }
            _ => outcome,
        }
    }

    /// `grant`: every kind leg over inventory/combat state. TS throws
    /// (unadmitted pack ammo, missing weapon ammo descriptor, coop
    /// cube without player fields) return `Err`.
    pub fn grant(
        &mut self,
        actor: ItemActor,
        player: ItemActor,
        options: &ItemGameOptions,
        now: f64,
        custom_pickup: CustomPickup<'_>,
    ) -> Result<GrantOutcome, String> {
        let mut outcome = GrantOutcome::default();
        let Some(current) = self.players.get(&player).cloned() else {
            return Ok(outcome);
        };
        let Some(definition) = self.item_definition(actor) else {
            return Ok(outcome);
        };
        let Some(entity) = self.entities.get(&actor).cloned() else {
            return Ok(outcome);
        };
        let maximum = current.maximum_health();
        let id = definition.id();
        match &definition.kind {
            ItemKindData::Custom { capacity, .. } => {
                self.ensure_inventory(player, &id, *capacity);
                if !custom_pickup(&definition, actor, player) {
                    return Ok(outcome);
                }
            }
            ItemKindData::Key => {
                self.ensure_inventory(player, &id, 32767);
                if options.coop() {
                    let cube_key = definition.classname == "key_power_cube"
                        || (options.rerelease() && definition.classname == "key_explosive_charges");
                    if cube_key {
                        if !current.has_player_entity {
                            return Err(
                                "Q2 cooperative key pickup requires admitted source player fields"
                                    .to_string(),
                            );
                        }
                        let cubes = (entity.spawnflags & 0xff00) >> 8;
                        if (current.power_cubes & cubes) != 0 {
                            return Ok(outcome);
                        }
                        if let Some(state) = self.players.get_mut(&player) {
                            state.power_cubes |= cubes;
                        }
                    } else if self.inventory_count(player, &id) != 0 {
                        return Ok(outcome);
                    }
                }
                self.give_inventory(player, &id, 1);
                outcome.taken = true;
                return Ok(outcome);
            }
            ItemKindData::AmmoPack { full } => {
                for ammo in self.ammunition() {
                    let ItemKindData::Ammo {
                        quantity, capacity, ..
                    } = ammo.kind
                    else {
                        continue;
                    };
                    let raised = match ammo.classname.as_str() {
                        "ammo_bullets" | "ammo_cells" => {
                            if *full {
                                300
                            } else {
                                250
                            }
                        }
                        "ammo_shells" => {
                            if *full {
                                200
                            } else {
                                150
                            }
                        }
                        "ammo_slugs" => {
                            if *full {
                                100
                            } else {
                                75
                            }
                        }
                        _ => {
                            if *full {
                                100
                            } else {
                                capacity
                            }
                        }
                    };
                    self.ensure_inventory(player, &ammo.id(), capacity);
                    let entry = self
                        .inventories
                        .get(&player)
                        .and_then(|rows| rows.iter().find(|row| row.item == ammo.id()))
                        .cloned()
                        .ok_or_else(|| "Q2 ammo pack has no admitted ammo inventory".to_string())?;
                    self.configure_inventory(
                        player,
                        ItemInventoryEntry {
                            capacity: entry.capacity.max(raised),
                            ..entry
                        },
                    );
                    if *full || ammo.classname == "ammo_bullets" || ammo.classname == "ammo_shells"
                    {
                        self.give_inventory(player, &ammo.id(), quantity);
                    }
                }
                outcome.events.push(ItemEvent::AmmoPack {
                    player,
                    full: *full,
                });
            }
            ItemKindData::Ammo {
                capacity,
                weapon_ammo,
                ..
            } => {
                let quantity = self.ammo_quantity(actor, options).unwrap_or(0);
                let mapped = self
                    .admission
                    .as_ref()
                    .is_some_and(|admission| admission.maps("ammo", &id));
                if mapped {
                    let grant = SupplyAmmoGrant {
                        item: id.clone(),
                        amount: quantity,
                    };
                    let taken = match &mut self.admission {
                        Some(admission) => {
                            if *weapon_ammo {
                                admission.ammo_weapon(player, &grant, &id)
                            } else {
                                admission.ammo(player, &grant)
                            }
                        }
                        None => false,
                    };
                    if !taken {
                        return Ok(outcome);
                    }
                } else {
                    self.ensure_inventory(player, &id, *capacity);
                    let old = self.inventory_count(player, &id);
                    if self.give_inventory(player, &id, quantity) == 0 {
                        return Ok(outcome);
                    }
                    if *weapon_ammo && old == 0 {
                        outcome.events.push(ItemEvent::WeaponPicked {
                            player,
                            item: id.clone(),
                            first: true,
                        });
                    }
                }
            }
            ItemKindData::Weapon { .. } => {
                let mapped = self
                    .admission
                    .as_ref()
                    .is_some_and(|admission| admission.maps("weapons", &id));
                if mapped && id == "q2:weapon_blaster" {
                    return Ok(outcome);
                }
                if !mapped {
                    self.ensure_inventory(player, &id, 32767);
                }
                let previous = self.weapon_owned(player, &id);
                if !self.weapon_eligible(actor, &definition, options, previous) {
                    return Ok(outcome);
                }
                if !mapped {
                    self.give_inventory(player, &id, 1);
                }
                let grants = self.weapon_ammo_grants(actor, options);
                if !mapped {
                    for grant in &grants {
                        let classname = grant.item.strip_prefix("q2:").unwrap_or(&grant.item);
                        let capacity = match self.definition(classname) {
                            Some(ammo) => match ammo.kind {
                                ItemKindData::Ammo { capacity, .. } => capacity,
                                _ => {
                                    return Err(
                                        "Weapon grant has no source ammo descriptor".to_string()
                                    )
                                }
                            },
                            None => {
                                return Err("Weapon grant has no source ammo descriptor".to_string())
                            }
                        };
                        self.ensure_inventory(player, &grant.item, capacity);
                        self.give_inventory(player, &grant.item, grant.amount);
                    }
                    outcome.events.push(ItemEvent::WeaponPicked {
                        player,
                        item: id.clone(),
                        first: previous == 0,
                    });
                } else {
                    let offer = SupplyWeaponGrant {
                        item: id.clone(),
                        ammo: grants,
                    };
                    let taken = match &mut self.admission {
                        Some(admission) => admission.weapon(player, &offer, previous == 0),
                        None => false,
                    };
                    if !taken {
                        // TS returns false after the native give legs
                        // were skipped; no rollback applies here.
                        return Ok(outcome);
                    }
                }
            }
            ItemKindData::Health {
                amount,
                ignore_maximum,
                ..
            } => {
                if !ignore_maximum && current.health >= maximum {
                    return Ok(outcome);
                }
                let healed = if entity.count != 0 {
                    entity.count
                } else {
                    *amount
                };
                // `ctf/g_items.c:544-590`: Megahealth (`count > 25`) is rejected at
                // `health >= 250` and clamped to `250` when `ignore_maximum` is set.
                if *ignore_maximum && healed > 25 && current.health >= 250.0 {
                    return Ok(outcome);
                }
                if let Some(state) = self.players.get_mut(&player) {
                    state.health = if *ignore_maximum {
                        let added = current.health + healed as f64;
                        if healed > 25 {
                            added.min(250.0)
                        } else {
                            added
                        }
                    } else {
                        (current.health + healed as f64).min(maximum)
                    };
                }
            }
            ItemKindData::Armor { .. } | ItemKindData::Shard => {
                let Some(next) = pickup_q2_armor(&definition, &current.regular) else {
                    return Ok(outcome);
                };
                if let Some(state) = self.players.get_mut(&player) {
                    state.regular = next;
                }
            }
            ItemKindData::MaximumHealth { increase, fill } => {
                let is_legacy_head = definition.classname == "item_legacy_head"
                    || (definition.classname == "item_ancient_head" && options.rerelease());
                let effective = if is_legacy_head {
                    5
                } else if *fill && options.deathmatch() {
                    0
                } else {
                    *increase
                };
                if current.has_player_entity {
                    if let Some(state) = self.players.get_mut(&player) {
                        state.max_health_raw = maximum + effective as f64;
                    }
                }
                if is_legacy_head {
                    if let Some(state) = self.players.get_mut(&player) {
                        state.health = current.health + effective as f64;
                    }
                } else if *fill && current.health < maximum + effective as f64 {
                    if let Some(state) = self.players.get_mut(&player) {
                        state.health = maximum + effective as f64;
                    }
                }
            }
            ItemKindData::Power { coop_stay } => {
                self.ensure_inventory(player, &id, 32767);
                let quantity = self.inventory_count(player, &id);
                let blocked = (options.rerelease() && options.skill == 0 && quantity >= 3)
                    || (options.skill == 1 && quantity >= 2)
                    || (options.skill >= 2 && quantity >= 1)
                    || (options.coop() && !self.instanced_coop && *coop_stay && quantity > 0);
                if blocked {
                    return Ok(outcome);
                }
                self.give_inventory(player, &id, 1);
                if options.deathmatch()
                    && ((options.deathmatch_flags & 16) != 0
                        || (definition.classname == "item_quad"
                            && (entity.spawnflags & 0x20000) != 0))
                {
                    let expires = self.pickups.get(&actor).and_then(|state| state.expires_at);
                    let duration = expires.map_or(30.0, |at| (at - now).max(0.0));
                    let used = self.use_item(player, &id, now, duration);
                    outcome.events.extend(used.events);
                    outcome.scheduled.extend(used.scheduled);
                }
            }
            ItemKindData::PowerArmor { .. } => {
                self.ensure_inventory(player, &id, 32767);
                let old = self.inventory_count(player, &id);
                self.give_inventory(player, &id, 1);
                if options.deathmatch() && old == 0 {
                    let used = self.use_item_default(player, &id, now);
                    outcome.events.extend(used.events);
                    outcome.scheduled.extend(used.scheduled);
                } else {
                    outcome.events.extend(self.sync_power_armor(player, None));
                }
            }
        }
        outcome.taken = true;
        Ok(outcome)
    }

    /// `defaultResource` for the original-pickups router.
    pub fn touch_default_resource(definition: &Q2ItemDefinition) -> Option<DefaultResource> {
        match &definition.kind {
            ItemKindData::Armor { .. } | ItemKindData::Shard => {
                Some(DefaultResource::ProtectionRegular)
            }
            ItemKindData::PowerArmor { .. } => Some(DefaultResource::ProtectionPowered),
            ItemKindData::Ammo { .. } | ItemKindData::Weapon { .. } | ItemKindData::Key => {
                Some(DefaultResource::Inventory(definition.id()))
            }
            _ => None,
        }
    }

    /// Request `touch` hands to `host.originalPickups` when present;
    /// hosts without it use [`Q2ItemModule::touch`] directly.
    pub fn original_touch_request(
        &self,
        actor: ItemActor,
        player: ItemActor,
        now: f64,
    ) -> Result<Option<OriginalTouchRequest>, String> {
        let Some(definition) = self.item_definition(actor) else {
            return Ok(None);
        };
        let Some(entity) = self.entities.get(&actor) else {
            return Ok(None);
        };
        Ok(Some(OriginalTouchRequest {
            recipient: player,
            pickup: actor,
            item: definition.id(),
            default_resource: Q2ItemModule::touch_default_resource(&definition),
            count_override: if entity.count == 0 {
                None
            } else {
                Some(entity.count)
            },
            dropped: is_dropped(entity.spawnflags),
            time_seconds: now,
        }))
    }

    /// `touch` native path (no `originalPickups` host): eligibility,
    /// grant, finish, emits, first-touch targets, stay/remove.
    pub fn touch(
        &mut self,
        actor: ItemActor,
        player: ItemActor,
        options: &ItemGameOptions,
        now: f64,
        context: &TouchContext,
        weapon_respawn_seconds: Option<i32>,
        custom_pickup: CustomPickup<'_>,
    ) -> Result<TouchOutcome, String> {
        let mut outcome = TouchOutcome::default();
        let health = self
            .players
            .get(&player)
            .map(|state| state.health)
            .unwrap_or(0.0);
        if !context.is_player || health < 1.0 {
            outcome.ignored = true;
            return Ok(outcome);
        }
        let state = self.pickup(actor)?;
        let definition = self
            .definition(&state.item_classname)
            .cloned()
            .ok_or_else(|| "Q2 item callback has no pickup state".to_string())?;
        if !context.player_resolved {
            outcome.ignored = true;
            return Ok(outcome);
        }
        let live = self.entities.contains_key(&actor) && context.player_resolved;
        if !(context.before_pickup && live) {
            outcome.ignored = true;
            return Ok(outcome);
        }
        if let Some(pickup) = self.pickups.get_mut(&actor) {
            pickup.retained = false;
        }
        let granted = self.grant(actor, player, options, now, custom_pickup)?;
        outcome.events.extend(granted.events);
        outcome.scheduled.extend(granted.scheduled);
        outcome.taken = granted.taken;
        if !self.entities.contains_key(&actor) {
            return Ok(outcome);
        }
        if granted.taken {
            outcome.scheduled.extend(self.finish_grant(
                actor,
                player,
                options,
                now,
                weapon_respawn_seconds,
            ));
            if self.entities.contains_key(&actor) {
                outcome.events.push(ItemEvent::Pickup {
                    player,
                    item: definition.id(),
                    icon: definition.icon.clone(),
                    name: definition.name.clone(),
                });
                let usable = self
                    .lookup(&definition.classname)
                    .is_some_and(|row| row.usable)
                    && self.inventory_count(player, &definition.id()) != 0;
                outcome.events.push(ItemEvent::PickedUp {
                    player,
                    item: definition.id(),
                    usable,
                });
                if let Some(origin) = context.body_origin {
                    outcome.events.push(ItemEvent::Sound {
                        actor: player,
                        origin: Some(origin),
                        path: definition.sound.clone(),
                        channel: 3,
                    });
                }
            }
        }
        if !self.entities.contains_key(&actor) {
            return Ok(outcome);
        }
        outcome.before_targets = true;
        let targets_used = self
            .pickups
            .get(&actor)
            .is_some_and(|pickup| pickup.targets_used);
        if !targets_used {
            outcome.fired_targets = true;
            if let Some(pickup) = self.pickups.get_mut(&actor) {
                pickup.targets_used = true;
            }
        }
        outcome.after_pickup = true;
        if granted.taken && self.entities.contains_key(&actor) {
            let stays = options.coop() && stays_coop(&definition);
            let dropped = self
                .entities
                .get(&actor)
                .is_some_and(|entity| is_dropped(entity.spawnflags));
            let retained = self
                .pickups
                .get(&actor)
                .is_some_and(|pickup| pickup.retained);
            if (!stays || dropped) && !retained && !context.keep_after_pickup {
                self.remove_entity(actor);
                outcome.removed = true;
            }
        }
        Ok(outcome)
    }

    /// `touchPickup` (`Touch_Item`): direct touch.
    pub fn touch_pickup(
        &mut self,
        actor: ItemActor,
        player: ItemActor,
        options: &ItemGameOptions,
        now: f64,
        context: &TouchContext,
        weapon_respawn_seconds: Option<i32>,
        custom_pickup: CustomPickup<'_>,
    ) -> Result<TouchOutcome, String> {
        self.touch(
            actor,
            player,
            options,
            now,
            context,
            weapon_respawn_seconds,
            custom_pickup,
        )
    }

    /// `temporaryTouch` (`drop_temp_touch`): owner cannot re-touch.
    pub fn temporary_touch(
        &mut self,
        actor: ItemActor,
        player: ItemActor,
        options: &ItemGameOptions,
        now: f64,
        context: &TouchContext,
        weapon_respawn_seconds: Option<i32>,
        custom_pickup: CustomPickup<'_>,
    ) -> Result<TouchOutcome, String> {
        if !self.owner_can_touch(actor, player) {
            return Ok(TouchOutcome {
                ignored: true,
                ..Default::default()
            });
        }
        self.touch(
            actor,
            player,
            options,
            now,
            context,
            weapon_respawn_seconds,
            custom_pickup,
        )
    }

    /// `giveStartItems`: validate every grant first, zero-count
    /// clearing through admission destinations, else grant through a
    /// temporary dropped pickup removed in `finally`.
    pub fn give_start_items(
        &mut self,
        player: ItemActor,
        expression: &str,
        options: &ItemGameOptions,
        now: f64,
        weapon_respawn_seconds: Option<i32>,
        custom_pickup: CustomPickup<'_>,
    ) -> Result<GrantOutcome, String> {
        let parsed = crate::q2_items::parse_q2_start_items(expression)?;
        let mut grants: Vec<(Q2ItemDefinition, i64)> = Vec::new();
        for grant in &parsed {
            let definition = self.definition(&grant.classname.to_lowercase()).cloned();
            match definition {
                Some(definition) if definition.console_give != ConsoleGive::InventoryOnly => {
                    grants.push((definition, grant.count));
                }
                _ => return Err(format!("Invalid Q2 starting item: {}", grant.classname)),
            }
        }
        let mut outcome = GrantOutcome::default();
        for (definition, count) in grants {
            if count == 0 {
                let mut destinations = vec![definition.id()];
                if let Some(admission) = &self.admission {
                    if matches!(definition.kind, ItemKindData::Ammo { .. })
                        && admission.maps("ammo", &definition.id())
                    {
                        let offer = SupplyOffer::Ammo(SupplyAmmoGrant {
                            item: definition.id(),
                            amount: 0,
                        });
                        destinations = admission
                            .preview(player, &offer)
                            .ammo
                            .iter()
                            .map(|row| row.item.clone())
                            .collect();
                        if definition.weapon_ammo() {
                            let weapon_offer = SupplyOffer::Weapon(SupplyWeaponGrant {
                                item: definition.id(),
                                ammo: Vec::new(),
                            });
                            destinations.extend(
                                admission
                                    .preview(player, &weapon_offer)
                                    .weapons
                                    .iter()
                                    .map(|row| row.item.clone()),
                            );
                        }
                    } else if matches!(definition.kind, ItemKindData::Weapon { .. })
                        && admission.maps("weapons", &definition.id())
                        && definition.id() != "q2:weapon_blaster"
                    {
                        let offer = SupplyOffer::Weapon(SupplyWeaponGrant {
                            item: definition.id(),
                            ammo: Vec::new(),
                        });
                        destinations = admission
                            .preview(player, &offer)
                            .weapons
                            .iter()
                            .map(|row| row.item.clone())
                            .collect();
                    }
                }
                let mut seen: Vec<String> = Vec::new();
                for destination in destinations {
                    if seen.contains(&destination) {
                        continue;
                    }
                    seen.push(destination.clone());
                    let entry = self
                        .inventories
                        .get(&player)
                        .and_then(|rows| rows.iter().find(|row| row.item == destination))
                        .cloned();
                    if let Some(entry) = entry {
                        self.configure_inventory(player, ItemInventoryEntry { count: 0, ..entry });
                    }
                }
                continue;
            }
            let temporary = self.alloc_actor();
            let mut entity = PickupEntity::new(&definition.classname);
            entity.count = count as i32;
            entity.spawnflags |= 0x10000;
            self.entities.insert(temporary, entity);
            self.pickups.insert(
                temporary,
                PickupState {
                    item_classname: definition.classname.clone(),
                    targets_used: false,
                    retained: false,
                    expires_at: None,
                },
            );
            let granted = self.grant(temporary, player, options, now, &mut *custom_pickup);
            let granted = match granted {
                Ok(granted) => granted,
                Err(error) => {
                    self.remove_entity(temporary);
                    return Err(error);
                }
            };
            outcome.events.extend(granted.events);
            outcome.scheduled.extend(granted.scheduled);
            outcome.taken = outcome.taken || granted.taken;
            if granted.taken {
                outcome.scheduled.extend(self.finish_grant(
                    temporary,
                    player,
                    options,
                    now,
                    weapon_respawn_seconds,
                ));
            }
            self.remove_entity(temporary);
        }
        Ok(outcome)
    }

    /// `giveAmmoCount`: console ammo write over admission
    /// destinations or a fresh source-counter row.
    pub fn give_ammo_count(
        &mut self,
        player: ItemActor,
        item_id_value: &str,
        count: Option<i32>,
    ) -> Result<(), String> {
        let row = self.lookup(item_id_value);
        let Some(row) = row.filter(|row| row.kind == "ammo") else {
            return Err("Console ammo grant requires a source ammo item".to_string());
        };
        let mapped = self
            .admission
            .as_ref()
            .is_some_and(|admission| admission.maps("ammo", &row.id));
        let destinations = if mapped {
            match &self.admission {
                Some(admission) => {
                    let offer = SupplyOffer::Ammo(SupplyAmmoGrant {
                        item: row.id.clone(),
                        amount: 0,
                    });
                    admission
                        .preview(player, &offer)
                        .ammo
                        .iter()
                        .map(|receipt| receipt.item.clone())
                        .collect()
                }
                None => vec![row.id.clone()],
            }
        } else {
            vec![row.id.clone()]
        };
        for destination in destinations {
            let entry = self
                .inventories
                .get(&player)
                .and_then(|rows| rows.iter().find(|candidate| candidate.item == destination))
                .cloned();
            if mapped && entry.is_none() {
                return Err("Console ammo destination was not admitted".to_string());
            }
            let next = count.unwrap_or_else(|| {
                entry.as_ref().map_or(0, |row_entry| row_entry.count) + row.quantity
            });
            if mapped {
                if let Some(entry) = entry {
                    let written = if entry.source_counter {
                        next
                    } else {
                        next.max(0)
                    };
                    self.configure_inventory(
                        player,
                        ItemInventoryEntry {
                            count: written,
                            ..entry
                        },
                    );
                    continue;
                }
            }
            self.configure_inventory(
                player,
                ItemInventoryEntry {
                    item: destination,
                    count: next,
                    capacity: entry.map_or(row.capacity, |row_entry| row_entry.capacity),
                    source_counter: true,
                },
            );
        }
        Ok(())
    }

    /// `respawn` think: random team member, classic replacement hook,
    /// show + respawn effect, rerelease replacement hook.
    pub fn respawn_think(
        &mut self,
        actor: ItemActor,
        options: &ItemGameOptions,
        random01: f64,
        random_respawn: &mut dyn FnMut(ItemActor) -> Option<ItemActor>,
    ) -> RespawnThinkOutcome {
        let mut outcome = RespawnThinkOutcome::default();
        let Some(entity) = self.entities.get(&actor).cloned() else {
            return outcome;
        };
        let mut candidates: Vec<ItemActor> = Vec::new();
        let weapons_stay_team_master = (options.deathmatch_flags & 4) != 0
            && entity.team.is_some()
            && self
                .item_definition(actor)
                .is_some_and(|def| matches!(def.kind, ItemKindData::Weapon { .. }));
        if weapons_stay_team_master {
            candidates.push(entity.team_master.unwrap_or(actor));
        } else if entity.team.is_none() {
            candidates.push(actor);
        } else {
            let mut member = entity.team_master;
            let mut guard = 0;
            while let Some(current) = member {
                if candidates.contains(&current) || guard > 1024 {
                    break;
                }
                candidates.push(current);
                member = self.entities.get(&current).and_then(|row| row.chain);
                guard += 1;
            }
        }
        let mut selected = if candidates.is_empty() {
            actor
        } else {
            let index =
                ((random01 * candidates.len() as f64).floor() as usize).min(candidates.len() - 1);
            candidates[index]
        };
        if !options.rerelease() {
            if let Some(replacement) = random_respawn(selected) {
                if replacement != selected {
                    self.remove_entity(selected);
                    outcome.removed_replaced = Some(selected);
                    selected = replacement;
                }
            }
        }
        let Some(entity) = self.entities.get_mut(&selected) else {
            return outcome;
        };
        entity.visible = true;
        entity.solid = ItemSolid::Trigger;
        let origin = entity.origin;
        outcome.selected = Some(selected);
        outcome.events.push(ItemEvent::RespawnEffect { origin });
        if options.rerelease() {
            let _ = random_respawn(selected);
        }
        outcome
    }

    /// `dropToFloor` think over the host floor trace (`trace_end`,
    /// `start_solid`): settle, arm touch, team/suspended/no-touch legs.
    pub fn drop_to_floor_think(
        &mut self,
        actor: ItemActor,
        start_solid: bool,
        trace_end: [f64; 3],
        options: &ItemGameOptions,
        now: f64,
    ) -> FloorOutcome {
        let mut outcome = FloorOutcome::default();
        let Some(entity) = self.entities.get(&actor).cloned() else {
            return outcome;
        };
        if start_solid {
            outcome.diagnostic = Some(Q2ItemModule::starts_solid_diagnostic(&entity.classname));
            outcome.removed = true;
            self.remove_entity(actor);
            return outcome;
        }
        let is_master = entity.team_master == Some(actor);
        let entity = self.entities.get_mut(&actor).expect("entity cloned above");
        entity.bounds_min = [-15.0; 3];
        entity.bounds_max = [15.0; 3];
        entity.origin = trace_end;
        entity.touch = ItemTouch::Pickup;
        entity.solid = ItemSolid::Trigger;
        entity.motion = "toss";
        if entity.team.is_some() {
            entity.flags &= !0x400;
            entity.chain = entity.team_chain;
            entity.team_chain = None;
            entity.visible = false;
            entity.solid = ItemSolid::None;
            if is_master {
                entity.think = Some(THINK_RESPAWN);
                entity.next_think = Some(now + options.frame_seconds);
                outcome.scheduled.push(ScheduledThink {
                    actor,
                    delay: options.frame_seconds,
                    think: THINK_RESPAWN,
                });
            }
        }
        if (entity.spawnflags & 2) != 0 {
            entity.touch = ItemTouch::None;
            entity.effects &= !1;
            entity.render_flags &= !512;
            entity.solid = ItemSolid::Box;
        }
        if (entity.spawnflags & 1) != 0 {
            entity.visible = false;
            entity.solid = ItemSolid::None;
            entity.use_tag = Some(USE_ITEM);
        }
        outcome
    }

    /// Starts-solid diagnostic text (`dropToFloor` removal leg).
    pub fn starts_solid_diagnostic(classname: &str) -> String {
        format!("Q2 {classname} starts solid")
    }

    /// `megaHealth` think: drain 1 hp/s to maximum, then deathmatch
    /// respawn (20 s) or removal. Returns scheduled follow-ups.
    pub fn mega_health_think(
        &mut self,
        actor: ItemActor,
        options: &ItemGameOptions,
        now: f64,
    ) -> Vec<ScheduledThink> {
        let Some(entity) = self.entities.get(&actor).cloned() else {
            return Vec::new();
        };
        let owner = entity.owner;
        let health = owner
            .and_then(|owner| self.players.get(&owner))
            .map(|state| state.health);
        let maximum = owner
            .and_then(|owner| self.players.get(&owner))
            .map(|state| state.maximum_health())
            .unwrap_or(100.0);
        if let (Some(owner), Some(health)) = (owner, health) {
            let has_regen_tech = self.inventory_count(owner, "q2:item_tech4") > 0
                || self.inventory_count(owner, "item_tech4") > 0;
            if !has_regen_tech && health > maximum {
                if let Some(state) = self.players.get_mut(&owner) {
                    state.health = health - 1.0;
                }
                if let Some(entity) = self.entities.get_mut(&actor) {
                    entity.think = Some(THINK_MEGA_HEALTH);
                    entity.next_think = Some(now + 1.0);
                }
                return vec![ScheduledThink {
                    actor,
                    delay: 1.0,
                    think: THINK_MEGA_HEALTH,
                }];
            }
        }
        if !is_dropped(entity.spawnflags) && options.deathmatch() {
            return self.set_respawn(actor, 20, now).into_iter().collect();
        }
        self.remove_entity(actor);
        Vec::new()
    }

    /// `regenHealth` think (foreign `regenThink`): +5 hp/s to 200
    /// while the regen timer runs, else remove the timer entity.
    pub fn regen_think(&mut self, actor: ItemActor, now: f64) -> Vec<ScheduledThink> {
        let Some(entity) = self.entities.get(&actor).cloned() else {
            return Vec::new();
        };
        let Some(owner) = entity.owner else {
            self.remove_entity(actor);
            return Vec::new();
        };
        let state = self.powers.get(&owner).copied();
        let health = self
            .players
            .get(&owner)
            .map(|player| player.health)
            .unwrap_or(0.0);
        if state.is_none_or(|powers| powers.regen_until <= now) || health < 1.0 {
            self.remove_entity(actor);
            return Vec::new();
        }
        if health < 200.0 {
            if let Some(player) = self.players.get_mut(&owner) {
                player.health = (health + 5.0).min(200.0);
            }
        }
        if let Some(entity) = self.entities.get_mut(&actor) {
            entity.think = Some(THINK_REGEN);
            entity.next_think = Some(now + 1.0);
        }
        vec![ScheduledThink {
            actor,
            delay: 1.0,
            think: THINK_REGEN,
        }]
    }

    /// `invulnerabilityExpiry` think: clear the trait at expiry,
    /// always remove the timer entity.
    pub fn invulnerability_expiry_think(&mut self, actor: ItemActor, now: f64) {
        let owner = self.entities.get(&actor).and_then(|entity| entity.owner);
        if let Some(owner) = owner {
            if now >= self.player_powerups(owner).invulnerability_until {
                if let Some(player) = self.players.get_mut(&owner) {
                    player.invulnerable = false;
                }
            }
        }
        self.remove_entity(actor);
    }

    /// `useItem` (`Use_Item`): reveal a suspended pickup.
    pub fn use_item_callback(&mut self, actor: ItemActor) {
        if let Some(entity) = self.entities.get_mut(&actor) {
            entity.visible = true;
            entity.use_tag = None;
            entity.solid = if (entity.spawnflags & 2) != 0 {
                ItemSolid::Box
            } else {
                ItemSolid::Trigger
            };
        }
    }

    // -- live orchestration over the tracked entity world ------------------
    //
    // The TS host owns the loop around `Q2ItemModule`: it spawns every
    // map entity through `spawn`, applies `game.schedule` by stamping
    // think/nextThink, fires due thinks and resolves touch/use through
    // the `callbacks` name tables. The methods below are that loop over
    // this module's entity table; per-entity trace/random legs arrive
    // through `ThinkWorldInput`, hook emissions leave as `ItemEvent`s.

    /// `game.schedule`: stamp a returned schedule onto its entity
    /// (think tag + `now + delay`); false when the entity is gone.
    pub fn schedule_think(&mut self, scheduled: &ScheduledThink, now: f64) -> bool {
        match self.entities.get_mut(&scheduled.actor) {
            Some(entity) => {
                entity.think = Some(scheduled.think);
                entity.next_think = Some(now + scheduled.delay);
                true
            }
            None => false,
        }
    }

    /// Apply a batch of returned schedules; returns how many landed.
    pub fn apply_scheduled(&mut self, scheduled: &[ScheduledThink], now: f64) -> usize {
        scheduled
            .iter()
            .filter(|row| self.schedule_think(row, now))
            .count()
    }

    /// Spawn a whole map's item entities (`Q2SpawnModule.spawn` per
    /// entity, in order), stamping each spawned pickup's
    /// drop-to-floor think at `now + 2 * frameSeconds`.
    pub fn spawn_all(
        &mut self,
        spawns: &[(ItemActor, String, SpawnInput)],
        options: &ItemGameOptions,
        now: f64,
    ) -> Vec<(ItemActor, SpawnOutcome)> {
        let mut outcomes = Vec::with_capacity(spawns.len());
        for (actor, classname, input) in spawns {
            let outcome = self.spawn(*actor, classname, input.clone(), options);
            if let SpawnOutcome::Spawned {
                drop_to_floor_delay,
            } = outcome
            {
                self.schedule_think(
                    &ScheduledThink {
                        actor: *actor,
                        delay: drop_to_floor_delay,
                        think: THINK_DROP_TO_FLOOR,
                    },
                    now,
                );
            }
            outcomes.push((*actor, outcome));
        }
        outcomes
    }

    /// Fire a think callback by name (`callbacks.think` keys plus the
    /// `freeQ2Entity` schedule tag). `None` when the name is not owned
    /// by this module; the caller keeps ownership of unknown names.
    pub fn dispatch_think(
        &mut self,
        name: &str,
        actor: ItemActor,
        options: &ItemGameOptions,
        now: f64,
        input: &ThinkWorldInput,
        random_respawn: &mut dyn FnMut(ItemActor) -> Option<ItemActor>,
    ) -> Option<Result<ThinkRunOutcome, String>> {
        let mut outcome = ThinkRunOutcome::default();
        match name {
            THINK_RESPAWN => {
                let ran = self.respawn_think(actor, options, input.random01, random_respawn);
                outcome.events = ran.events;
                outcome.selected = ran.selected;
                outcome.removed = ran.removed_replaced.is_some();
            }
            THINK_DROP_TO_FLOOR => {
                let ran = self.drop_to_floor_think(
                    actor,
                    input.start_solid,
                    input.trace_end,
                    options,
                    now,
                );
                outcome.scheduled = ran.scheduled;
                outcome.diagnostic = ran.diagnostic;
                outcome.removed = ran.removed;
            }
            THINK_MAKE_TOUCHABLE => match self.make_touchable_now(actor, options, now) {
                Ok(Some(scheduled)) => outcome.scheduled = vec![scheduled],
                Ok(None) => {}
                Err(error) => return Some(Err(error)),
            },
            THINK_MEGA_HEALTH => {
                outcome.scheduled = self.mega_health_think(actor, options, now);
                outcome.removed = !self.entities.contains_key(&actor);
            }
            THINK_INVULNERABILITY_EXPIRY => {
                self.invulnerability_expiry_think(actor, now);
                outcome.removed = true;
            }
            THINK_REGEN => {
                outcome.scheduled = self.regen_think(actor, now);
                outcome.removed = !self.entities.contains_key(&actor);
            }
            THINK_FREE => {
                self.free_think(actor);
                outcome.removed = true;
            }
            _ => return None,
        }
        Some(Ok(outcome))
    }

    /// Entities whose scheduled think is due at `now`, in actor order
    /// (deterministic world sweep; TS iterates its entity table).
    pub fn due_thinks(&self, now: f64) -> Vec<(ItemActor, &'static str)> {
        let mut due: Vec<(ItemActor, &'static str)> = self
            .entities
            .iter()
            .filter_map(|(actor, entity)| match (entity.think, entity.next_think) {
                (Some(think), Some(at)) if at <= now => Some((*actor, think)),
                _ => None,
            })
            .collect();
        due.sort();
        due
    }

    /// World step: fire every due think until none remain due at
    /// `now` (follow-up schedules a body stamps with a zero/past delay
    /// run in the same step, bounded against think cycles). The
    /// pending think is cleared before its body runs, so a body that
    /// does not reschedule leaves the entity think-free; returned
    /// follow-up schedules are applied back onto their entities.
    pub fn run_due_thinks(
        &mut self,
        options: &ItemGameOptions,
        now: f64,
        input_for: &mut dyn FnMut(ItemActor, &'static str) -> ThinkWorldInput,
        random_respawn: &mut dyn FnMut(ItemActor) -> Option<ItemActor>,
    ) -> Result<Vec<(ItemActor, &'static str, ThinkRunOutcome)>, String> {
        let mut ran = Vec::new();
        for _ in 0..8192 {
            let due = self.due_thinks(now);
            if due.is_empty() {
                return Ok(ran);
            }
            for (actor, think) in due {
                let Some(entity) = self.entities.get_mut(&actor) else {
                    continue;
                };
                if entity.think != Some(think) {
                    continue;
                }
                entity.think = None;
                entity.next_think = None;
                let input = input_for(actor, think);
                let Some(result) =
                    self.dispatch_think(think, actor, options, now, &input, random_respawn)
                else {
                    continue;
                };
                let outcome = result?;
                self.apply_scheduled(&outcome.scheduled.clone(), now);
                ran.push((actor, think, outcome));
            }
        }
        Ok(ran)
    }

    /// Fire a touch callback by name (`callbacks.touch` keys).
    /// `None` when the name is not owned by this module.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_touch(
        &mut self,
        name: &str,
        actor: ItemActor,
        player: ItemActor,
        options: &ItemGameOptions,
        now: f64,
        context: &TouchContext,
        weapon_respawn_seconds: Option<i32>,
        custom_pickup: CustomPickup<'_>,
    ) -> Option<Result<TouchOutcome, String>> {
        match name {
            TOUCH_ITEM => Some(self.touch_pickup(
                actor,
                player,
                options,
                now,
                context,
                weapon_respawn_seconds,
                custom_pickup,
            )),
            TOUCH_TEMP => Some(self.temporary_touch(
                actor,
                player,
                options,
                now,
                context,
                weapon_respawn_seconds,
                custom_pickup,
            )),
            _ => None,
        }
    }

    /// Live contact: route a touch through the entity's own binding
    /// (`Touch_Item` / `drop_temp_touch`); unbound or foreign touches
    /// and missing entities are ignored, as in the host touch sweep.
    #[allow(clippy::too_many_arguments)]
    pub fn touch_entity(
        &mut self,
        actor: ItemActor,
        player: ItemActor,
        options: &ItemGameOptions,
        now: f64,
        context: &TouchContext,
        weapon_respawn_seconds: Option<i32>,
        custom_pickup: CustomPickup<'_>,
    ) -> Result<TouchOutcome, String> {
        match self.entities.get(&actor).map(|entity| entity.touch) {
            Some(ItemTouch::Pickup) => self.touch_pickup(
                actor,
                player,
                options,
                now,
                context,
                weapon_respawn_seconds,
                custom_pickup,
            ),
            Some(ItemTouch::Temporary) => self.temporary_touch(
                actor,
                player,
                options,
                now,
                context,
                weapon_respawn_seconds,
                custom_pickup,
            ),
            _ => Ok(TouchOutcome {
                ignored: true,
                ..Default::default()
            }),
        }
    }

    /// Fire a use callback by name (`callbacks.use` keys); true when
    /// the name belongs to this module.
    pub fn dispatch_use(
        &mut self,
        name: &str,
        actor: ItemActor,
        activator: Option<ItemActor>,
    ) -> bool {
        match name {
            USE_ITEM => self.use_item_callback(actor),
            USE_REMOVE_POWERUPS => {
                self.remove_powerups(activator);
            }
            _ => return false,
        }
        true
    }

    /// Live use: fire the entity's own use binding (`entity.use`);
    /// false when the entity is gone or carries no item use.
    pub fn use_entity(&mut self, actor: ItemActor, activator: Option<ItemActor>) -> bool {
        let Some(tag) = self.entities.get(&actor).and_then(|entity| entity.use_tag) else {
            return false;
        };
        self.dispatch_use(tag, actor, activator)
    }
}

/// Build a tracked entity from spawn inputs.
fn entity_from_input(classname: &str, input: &SpawnInput) -> PickupEntity {
    let mut entity = PickupEntity::new(classname);
    entity.model = input.model.clone();
    entity.count = input.count;
    entity.spawnflags = input.spawnflags;
    entity.effects = input.effects;
    entity.render_flags = input.render_flags;
    entity.flags = input.flags;
    entity.team = input.team.clone();
    entity.team_master = input.team_master;
    entity.team_chain = input.team_chain;
    entity.chain = input.chain;
    entity.origin = input.origin;
    entity.angles = input.angles;
    entity
}

/// `createQ2ItemModule`.
pub fn create_q2_item_module(edition: ItemEdition, foreign: Vec<Q2ItemDefinition>) -> Q2ItemModule {
    Q2ItemModule::with_foreign(edition, foreign)
}
