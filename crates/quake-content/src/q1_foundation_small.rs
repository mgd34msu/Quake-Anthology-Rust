// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 foundation small kernels. Pure core of
//! `src/content/q1/foundation/weapon-names.ts`, `held-weapons.ts`,
//! `shambler-damage.ts`, and `callbacks.ts`.

/// Base weapon display names.
pub const BASE_WEAPON_NAMES: [(&str, &str); 8] = [
    ("axe", "Axe"),
    ("shotgun", "Shotgun"),
    ("supershotgun", "Double-barrelled Shotgun"),
    ("nailgun", "Nailgun"),
    ("supernailgun", "Super Nailgun"),
    ("grenadelauncher", "Grenade Launcher"),
    ("rocketlauncher", "Rocket Launcher"),
    ("lightning", "Thunderbolt"),
];

/// Hipnotic display names.
pub const HIPNOTIC_WEAPON_NAMES: [(&str, &str); 3] = [
    ("hipnotic:laser", "Laser Cannon"),
    ("hipnotic:mjolnir", "Mjolnir"),
    ("hipnotic:proximity", "Proximity Gun"),
];

/// Weapon display name with the module fallback title-casing.
pub fn weapon_display_name(weapon: &str) -> String {
    if let Some((_, display)) = BASE_WEAPON_NAMES.iter().find(|(base, _)| *base == weapon) {
        return display.to_string();
    }
    if let Some((_, display)) = HIPNOTIC_WEAPON_NAMES.iter().find(|(id, _)| *id == weapon) {
        return display.to_string();
    }
    let name = weapon.rsplit(':').next().unwrap_or(weapon);
    title_case_words(&name.replace(['_', '-'], " "))
}

/// Title-case each word (first letter upper).
pub fn title_case_words(text: &str) -> String {
    text.split(' ')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// Held-weapon digests.
pub const HELD_DIGESTS: [&str; 2] = [
    "sha256:10cecfe08d312ff17c63529e280b976c50018f683f541cb03b2048c7a681ebf9",
    "sha256:7bd9988aa264d27cea670bbf280d9101d712cf27d87dbe774ac41d363bdf01d2",
];
/// Gun reference frame and vertices.
pub const GUN_FRAME: i32 = 12;
pub const GUN_VERTICES: [i32; 38] = [
    40, 41, 42, 100, 101, 102, 116, 117, 118, 142, 143, 144, 145, 146, 147, 148, 156, 157, 158,
    174, 175, 177, 178, 179, 185, 186, 187, 188, 189, 190, 191, 194, 195, 196, 199, 200, 201, 202,
];
/// Axe reference frame and vertices.
pub const AXE_FRAME: i32 = 17;
pub const AXE_VERTICES: [i32; 16] = [
    9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
];
/// Held model path.
pub const HELD_MODEL: &str = "progs/player.mdl";

/// Held-weapon grip: origin, 3x3 axis, unit scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldGrip {
    pub origin: (f64, f64, f64),
    pub axis: [(f64, f64, f64); 3],
}

/// One held-weapon model: frame, part vertices, grip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldWeaponModel {
    pub reference_frame: i32,
    pub vertices: &'static [i32],
    pub grip: HeldGrip,
}

/// Carried firearm (all viewmodels except the axe).
pub const GUN_MODEL: HeldWeaponModel = HeldWeaponModel {
    reference_frame: GUN_FRAME,
    vertices: &GUN_VERTICES,
    grip: HeldGrip {
        origin: (3.192499796549479, -5.947635650634766, 10.002536137898764),
        axis: [
            (0.7190015912055969, 0.6357764005661011, -0.280758261680603),
            (-0.608428418636322, 0.7710461020469666, 0.18789082765579224),
            (0.3359340727329254, 0.03572748228907585, 0.941207766532898),
        ],
    },
};

/// Axe.
pub const AXE_MODEL: HeldWeaponModel = HeldWeaponModel {
    reference_frame: AXE_FRAME,
    vertices: &AXE_VERTICES,
    grip: HeldGrip {
        origin: (-1.0801829099655151, -16.939233779907227, 3.4784603118896484),
        axis: [
            (0.8529600501060486, 0.34326276183128357, 0.3932298421859741),
            (
                -0.49903303384780884,
                0.31537508964538574,
                0.8071582913398743,
            ),
            (0.15305252373218536, -0.8847085237503052, 0.4403018355369568),
        ],
    },
};

/// Held weapon model for a viewmodel path.
pub fn q1_held_weapon(view_model: &str) -> Option<HeldWeaponModel> {
    if view_model.starts_with("progs/v_") && view_model.ends_with(".mdl") {
        if view_model == "progs/v_axe.mdl" {
            Some(AXE_MODEL)
        } else {
            Some(GUN_MODEL)
        }
    } else {
        None
    }
}

/// Held weapon: axe viewmodel -> axe, other v_ models -> gun.
pub fn held_weapon(view_model: &str) -> Option<&'static str> {
    if view_model.starts_with("progs/v_") && view_model.ends_with(".mdl") {
        if view_model == "progs/v_axe.mdl" {
            Some("axe")
        } else {
            Some("gun")
        }
    } else {
        None
    }
}

/// Shambler foreign damage: halved amount and knockback for rockets.
pub fn shambler_damage(
    is_shambler: bool,
    foreign: bool,
    means: i32,
    radius: bool,
    amount: f64,
    knockback: f64,
) -> Option<(f64, f64)> {
    let rocket = if foreign { means == 8 } else { means == 6 };
    if !is_shambler || !foreign {
        return None;
    }
    if !radius && !rocket {
        return None;
    }
    Some((
        (amount * 0.5) as f32 as f64,
        (knockback * 0.5) as f32 as f64,
    ))
}

/// Callback names for the typed handlers.
pub const CALLBACK_KINDS: [&str; 7] = [
    "trajectory",
    "action",
    "use",
    "touch",
    "pain",
    "die",
    "blocked",
];

/// Registry error messages.
pub fn duplicate_message(name: &str) -> String {
    format!("Duplicate Q1 callback: {name}")
}
pub fn unknown_message(name: &str) -> String {
    format!("Unknown Q1 saved callback: {name}")
}
