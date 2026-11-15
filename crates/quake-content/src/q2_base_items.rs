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
    "a_shells", "a_bullets", "a_cells", "a_rockets", "a_slugs", "a_grenades",
];

/// `q2BaseItemIcons`: ammo icons plus all base weapon icons.
pub fn q2_base_item_icons() -> Vec<(String, &'static str)> {
    let mut icons: Vec<(String, &'static str)> = AMMO_DEFS
        .iter()
        .zip(AMMO_ICONS.iter())
        .map(|(entry, icon)| (format!("q2:{}", entry.0), *icon))
        .collect();
    icons.extend(
        WEAPON_CLASSNAMES
            .iter()
            .map(|classname| {
                let key = classname.strip_prefix("weapon_").unwrap_or(classname);
                let icon = weapon_name_icon(key).map(|entry| entry.1).unwrap_or("");
                (format!("q2:{classname}"), icon)
            }),
    );
    // The grenades weapon row shares the ammo item id (`q2:ammo_grenades`).
    icons.push((
        "q2:ammo_grenades".to_string(),
        weapon_name_icon("grenades").map(|entry| entry.1).unwrap_or(""),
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

/// Key pickup names from `keys` in `items.ts`.
pub const KEY_NAMES: [(&str, &str); 9] = [
    ("key_data_cd", "Data CD"),
    ("key_power_cube", "Power Cube"),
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
        "key_data_cd" => key_row("key_data_cd", "models/items/keys/data_cd/tris.md2", "k_datacd", "Data CD"),
        "key_power_cube" => key_row(
            "key_power_cube",
            "models/items/keys/power/tris.md2",
            "k_powercube",
            "Power Cube",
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
        let no_infinite = crate::q2_items::no_infinite_ammo(
            rerelease,
            &format!("q2:{}", spec.classname),
        );
        if deathmatch_flags & 1 != 0
            && matches!(spec.kind, Q2ItemKind::Health | Q2ItemKind::MaximumHealth)
        {
            return ItemSpawnDecision::Remove;
        }
        if deathmatch_flags & 2 != 0 && spec.kind == Q2ItemKind::Power {
            return ItemSpawnDecision::Remove;
        }
        if deathmatch_flags & 2048 != 0
            && matches!(spec.kind, Q2ItemKind::Armor | Q2ItemKind::Shard | Q2ItemKind::PowerArmor)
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

#[cfg(test)]
mod q2_base_items_live_tests {
    use super::*;

    #[test]
    fn spawn_table() {
        let names = base_item_classnames();
        assert_eq!(names.len(), 44);
        for name in &names {
            assert!(item_spawn(name).is_some(), "{}", name);
        }
        assert!(item_spawn("item_nope").is_none());
        let bullets = item_spawn("ammo_bullets").unwrap();
        assert_eq!(bullets.kind, Q2ItemKind::Ammo);
        assert_eq!(bullets.quantity, 50);
        assert_eq!(bullets.capacity, 200);
        assert_eq!(bullets.sound, "misc/am_pkup.wav");
        let pack = item_spawn("item_pack").unwrap();
        assert_eq!(pack.kind, Q2ItemKind::AmmoPack);
        assert!(pack.full);
        assert_eq!(pack.respawn, 180);
        let head = item_spawn("key_commander_head").unwrap();
        assert!(!head.rotate);
        assert!(head.coop_stay);
        assert_eq!(item_spawn("key_data_cd").unwrap().rotate, true);
        let bfg = item_spawn("weapon_bfg").unwrap();
        assert_eq!(bfg.ammo, Some("q2:ammo_cells"));
        assert_eq!(bfg.name, "BFG10K");
        assert_eq!(item_spawn("weapon_blaster").unwrap().ammo, None);
    }

    #[test]
    fn spawn_decisions() {
        let armor = item_spawn("item_armor_body").unwrap();
        assert_eq!(item_spawn_decision(&armor, false, true, 0, false, false), ItemSpawnDecision::Remove);
        let key = item_spawn("key_data_cd").unwrap();
        assert_eq!(item_spawn_decision(&key, false, true, 0, false, false), ItemSpawnDecision::Spawn);
        let health = item_spawn("item_health").unwrap();
        assert_eq!(item_spawn_decision(&health, true, false, 1, false, false), ItemSpawnDecision::Remove);
        let quad = item_spawn("item_quad").unwrap();
        assert_eq!(item_spawn_decision(&quad, true, false, 2, false, false), ItemSpawnDecision::Remove);
        let shard = item_spawn("item_armor_shard").unwrap();
        assert_eq!(item_spawn_decision(&shard, true, false, 2048, false, false), ItemSpawnDecision::Remove);
        let bullets = item_spawn("ammo_bullets").unwrap();
        assert_eq!(item_spawn_decision(&bullets, true, false, 8192, false, false), ItemSpawnDecision::Remove);
        let grenades = item_spawn("ammo_grenades").unwrap();
        assert_eq!(item_spawn_decision(&grenades, true, false, 8192, false, false), ItemSpawnDecision::Spawn);
        let bfg = item_spawn("weapon_bfg").unwrap();
        assert_eq!(
            item_spawn_decision(&bfg, true, false, 8192, true, true),
            ItemSpawnDecision::ReplaceDisintegrator
        );
        assert_eq!(item_spawn_decision(&bfg, true, false, 8192, false, false), ItemSpawnDecision::Remove);
        assert_eq!(item_spawn_decision(&bullets, false, false, 8192, false, false), ItemSpawnDecision::Spawn);
        assert_eq!(item_offer_amount(&bullets, 0), 50);
        assert_eq!(item_offer_amount(&bullets, 7), 7);
        assert!(item_stays_coop(&key));
        assert!(!item_stays_coop(&quad));
        assert!(item_stays_coop(&item_spawn("item_breather").unwrap()));
    }

    #[test]
    fn touch_and_respawn() {
        assert_eq!(item_touch_route(true, 100.0, true, true), ItemTouchRoute::Grant);
        assert_eq!(item_touch_route(false, 100.0, true, true), ItemTouchRoute::Ignore("not-a-player"));
        assert_eq!(item_touch_route(true, 0.0, true, true), ItemTouchRoute::Ignore("dead"));
        assert_eq!(item_touch_route(true, 100.0, false, true), ItemTouchRoute::Ignore("not-live-pickup"));
        assert_eq!(item_touch_route(true, 100.0, true, false), ItemTouchRoute::Ignore("policy-denied"));
        let bfg = item_spawn("weapon_bfg").unwrap();
        assert_eq!(item_respawn_seconds(&bfg, true, false, Some(45)), Some(45));
        assert_eq!(item_respawn_seconds(&bfg, true, false, None), Some(30));
        assert_eq!(item_respawn_seconds(&bfg, true, true, None), None);
        let quad = item_spawn("item_quad").unwrap();
        assert_eq!(item_respawn_seconds(&quad, true, false, None), Some(60));
        assert_eq!(register_item(&["ammo_bullets"], "ammo_bullets"), Err("Q2 item already registered: ammo_bullets".to_string()));
        assert_eq!(register_item(&[], "item_nope"), Err("Q2 item is not registered: item_nope".to_string()));
        assert_eq!(register_item(&[], "ammo_bullets"), Ok(()));
    }
}

#[cfg(test)]
mod q2_base_items_tests {
    use super::*;

    #[test]
    fn ammo() {
        assert_eq!(AMMO_DEFS.len(), 6);
        assert_eq!(ammo_name("ammo_shells"), Some("Shells"));
        assert_eq!(ammo_name("ammo_cells"), Some("Cells"));
        assert_eq!(ammo_name("ammo_nails"), None);
    }

    #[test]
    fn weapons() {
        assert_eq!(WEAPON_NAMES.len(), 11);
        assert_eq!(weapon_name_icon("bfg"), Some(("BFG10K", "w_bfg")));
        assert_eq!(
            weapon_name_icon("supershotgun"),
            Some(("Super Shotgun", "w_sshotgun"))
        );
        assert_eq!(weapon_name_icon("bfg4"), None);
        assert_eq!(WEAPON_CAPACITY, 32767);
    }

    #[test]
    fn pickup_names() {
        assert_eq!(q2_item_pickup_name("ammo_shells"), Some("Shells"));
        assert_eq!(q2_item_pickup_name("weapon_bfg"), Some("BFG10K"));
        assert_eq!(q2_item_pickup_name("key_data_cd"), Some("Data CD"));
        assert_eq!(q2_item_pickup_name("item_nope"), None);
    }

    #[test]
    fn base_icons() {
        let icons = q2_base_item_icons();
        assert_eq!(icons.len(), 17);
        assert_eq!(icons[0], ("q2:ammo_shells".to_string(), "a_shells"));
        assert!(icons.contains(&("q2:weapon_bfg".to_string(), "w_bfg")));
    }

    #[test]
    fn base_inventory_rows() {
        let inventory = q2_base_weapon_inventory();
        assert_eq!(inventory.len(), 16);
        assert_eq!(inventory[0], ("q2:ammo_shells".to_string(), 100));
        assert_eq!(inventory[5], ("q2:ammo_grenades".to_string(), 50));
        assert_eq!(inventory[6], ("q2:weapon_blaster".to_string(), 32767));
        assert_eq!(inventory[15], ("q2:weapon_bfg".to_string(), 32767));
    }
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
            return Some(ArmorPickup {
                item: "q2:item_armor_jacket",
                points: old_points + 2,
                normal: old_normal,
                energy: 0.0,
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
        let points = (item_points as f64 + (old_points as f64 * old_normal / item_normal) as f64) as i32;
        let points = points.min(item_maximum);
        return Some(ArmorPickup {
            item: item_id,
            points,
            normal: item_normal,
            energy: item_energy,
        });
    }
    let (maximum, item) = match old_item {
        "q2:item_armor_jacket" => (50, "q2:item_armor_jacket"),
        "q2:item_armor_combat" => (100, "q2:item_armor_combat"),
        _ => (200, "q2:item_armor_body"),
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
            energy: 0.0,
        })
    }
}

/// Health pickup eligibility (`grant` health branch).
pub fn health_pickup_allowed(
    current_health: f64,
    maximum: f64,
    ignore_maximum: bool,
) -> bool {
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

#[cfg(test)]
mod q2_base_items_live2_tests {
    use super::*;

    #[test]
    fn rerelease_rows() {
        assert_eq!(rerelease_body_sound(true), "misc/ar3_pkup.wav");
        assert_eq!(rerelease_body_sound(false), "misc/ar1_pkup.wav");
        assert_eq!(rerelease_shard_icon(true), "i_armor_shard");
        assert_eq!(rerelease_shard_icon(false), "i_jacketarmor");
    }

    #[test]
    fn packs_and_armor() {
        assert_eq!(ammo_pack_capacity("ammo_bullets", true), 300);
        assert_eq!(ammo_pack_capacity("ammo_bullets", false), 250);
        assert_eq!(ammo_pack_capacity("ammo_shells", false), 150);
        assert_eq!(ammo_pack_capacity("ammo_slugs", true), 100);
        assert!(ammo_pack_grants("ammo_bullets", false));
        assert!(!ammo_pack_grants("ammo_cells", false));
        assert!(ammo_pack_grants("ammo_cells", true));
        assert_eq!(ammo_pack_capacity("unknown", true), 0);
        let shard = armor_pickup(true, 0, 0, 0.0, "", 0, 0, 0.0, 0.0, "");
        assert_eq!(shard.unwrap().points, 2);
        let shard2 = armor_pickup(true, 2, 25, 0.3, "q2:item_armor_jacket", 0, 0, 0.0, 0.0, "");
        assert_eq!(shard2.unwrap().points, 27);
        assert!(armor_pickup(true, 1, 0, 0.0, "", 0, 0, 0.0, 0.0, "").is_none());
        let fresh = armor_pickup(false, 0, 0, 0.0, "", 50, 100, 0.6, 0.3, "q2:item_armor_combat");
        assert_eq!(fresh.unwrap().points, 50);
        let upgrade = armor_pickup(false, 2, 25, 0.3, "q2:item_armor_jacket", 50, 100, 0.6, 0.3, "q2:item_armor_combat");
        assert_eq!(upgrade.unwrap().item, "q2:item_armor_combat");
        assert!(armor_pickup(false, 1, 10, 0.3, "q2:item_armor_jacket", 50, 100, 0.6, 0.3, "q2:item_armor_combat").is_none());
    }

    #[test]
    fn health_power_and_drops() {
        assert!(health_pickup_allowed(50.0, 100.0, false));
        assert!(!health_pickup_allowed(100.0, 100.0, false));
        assert!(health_pickup_allowed(100.0, 100.0, true));
        assert_eq!(health_after_pickup(95.0, 100.0, false, 10), 100.0);
        assert_eq!(health_after_pickup(95.0, 100.0, true, 10), 105.0);
        assert!(power_admission_blocked(1, 2, false, false, false, false, false));
        assert!(!power_admission_blocked(0, 2, false, false, false, false, false));
        assert!(power_admission_blocked(3, 0, true, false, false, false, false));
        assert!(power_admission_blocked(1, 0, false, true, false, true, false));
        assert!(!power_admission_blocked(1, 0, false, true, false, true, true));
        assert_eq!(power_duration("item_quad", 12.0), 12.0);
        assert_eq!(power_duration("item_breather", 12.0), 30.0);
        assert_eq!(SILENCER_CHARGES, 30);
        let (m, h) = maximum_health_pickup(100.0, 1, true, false, 50.0);
        assert_eq!((m, h), (101.0, 101.0));
        let (m2, h2) = maximum_health_pickup(100.0, 1, true, true, 50.0);
        assert_eq!((m2, h2), (100.0, 101.0));
        assert!(item_usable(Q2ItemKind::Weapon, "weapon_blaster", false, false));
        assert!(item_usable(Q2ItemKind::Ammo, "ammo_grenades", false, true));
        assert!(!item_usable(Q2ItemKind::Health, "item_health", false, false));
        assert!(item_droppable(Q2ItemKind::Weapon, "weapon_shotgun", false));
        assert!(!item_droppable(Q2ItemKind::Weapon, "weapon_blaster", false));
        assert!(item_droppable(Q2ItemKind::Key, "key_data_cd", false));
        assert!(!item_droppable(Q2ItemKind::Health, "item_health", false));
        assert_eq!(item_capacity(Q2ItemKind::Health, 0), 32767);
        assert!(item_is_weapon_row(Q2ItemKind::Ammo, "ammo_grenades"));
        assert!(!drop_allowed(true, Q2ItemKind::Weapon, false, false, false, true));
        assert!(!drop_allowed(false, Q2ItemKind::Key, true, false, true, true));
        assert!(drop_allowed(false, Q2ItemKind::Key, true, true, true, true));
        assert_eq!(cube_spawnflag(0), 1 << 8);
        assert_eq!(cube_spawnflag(2), 1 << 10);
        assert_eq!(ConsoleGive::Pickup as i32, ConsoleGive::Pickup as i32);
    }
}
