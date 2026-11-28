// SPDX-License-Identifier: GPL-2.0-or-later
//! Player userinfo cvars.
//! Port of `src/app/bootstrap/player-userinfo.ts`
//! (`registerPlayerUserinfo`, `playerUserinfo`,
//! `CharacterAppearance`, `applyCharacterAppearance`) plus the pure
//! NetQuake color-packing kernels.

use quake_contracts::common::CommandDialect;
use quake_core::cvars::{CvarFlag, CvarRegistry};
use quake_core::numeric::native_atoi;

/// NetQuake `playerUserinfo` color packing: `_cl_color` packs
/// `(top << 4) | bottom`, clamped to 13 per nibble but otherwise
/// unbounded above (the source masks the low nibble of each).
/// `color` here is the raw `_cl_color` value.
pub fn pack_netquake_color(top: i32, bottom: i32) -> i32 {
    ((top.min(13) << 4) | bottom.min(13)) & 0xff
}

/// The top/bottom nibbles of a packed `_cl_color` value
/// (`(color >> 4) & 15`, `color & 15` after the 13 clamp).
pub fn unpack_netquake_color(color: i32) -> (i32, i32) {
    ((color >> 4) & 15, color & 15)
}

/// `name` slice: the source keeps at most 15 UTF-16 code units
/// (`.slice(0, 15)` in `playerUserinfo`).
pub fn userinfo_name(name: &str) -> String {
    let units: Vec<u16> = name.encode_utf16().take(15).collect();
    String::from_utf16_lossy(&units)
}

/// NetQuake userinfo assembly without the registry: strips the
/// `name`/`topcolor`/`bottomcolor` fields from `info` and appends
/// the packed ones, like `playerUserinfo` in `app/bootstrap/player-userinfo.ts`.
/// The strip is an exact scan for the source regex
/// `/\\(?:name|topcolor|bottomcolor)\\[^\\]*/g`: a match anywhere in
/// the string (even spanning a value/key boundary) is dropped, while
/// a trailing `\key` without its value separator is kept.
pub fn netquake_player_userinfo(info: &str, name: &str, color: i32) -> String {
    const STRIPPED_KEYS: [&str; 3] = ["name", "topcolor", "bottomcolor"];
    let mut other = String::new();
    let mut cursor = 0usize;
    let mut search = 0usize;
    while let Some(relative) = info[search..].find('\\') {
        let start = search + relative;
        let tail = &info[start + 1..];
        let matched = STRIPPED_KEYS.iter().find_map(|key| {
            tail.strip_prefix(*key)
                .and_then(|rest| rest.strip_prefix('\\'))
                .map(|_| key.len())
        });
        match matched {
            Some(key_len) => {
                let value_start = start + 1 + key_len + 1;
                let value_end = info[value_start..]
                    .find('\\')
                    .map(|index| value_start + index)
                    .unwrap_or(info.len());
                other.push_str(&info[cursor..start]);
                cursor = value_end;
                search = value_end;
            }
            None => search = start + 1,
        }
    }
    other.push_str(&info[cursor..]);
    format!(
        "{}\\name\\{}\\topcolor\\{}\\bottomcolor\\{}",
        other,
        userinfo_name(name),
        unpack_netquake_color(color).0.min(13),
        unpack_netquake_color(color).1.min(13)
    )
}

/// Character appearance top/bottom colors are clamped to 0..=13 and
/// truncated, as in `applyCharacterAppearance`.
pub fn appearance_color(value: Option<f64>) -> i32 {
    (value.unwrap_or(0.0).trunc() as i32).clamp(0, 13)
}

/// Skin path for the q2/q3 character slots: `model/skin`.
pub fn character_skin_path(character_model: &str, skin: &str) -> String {
    format!("{character_model}/{skin}")
}

/// `registerPlayerUserinfo` in `app/bootstrap/player-userinfo.ts`:
/// identity follows the source console, independently of movement
/// and appearance. Q3 returns without registering (Q3 client cvars
/// are initialized separately). Non-Q1 dialects always register;
/// Q1 registers only missing or console-created names and otherwise
/// adds the missing declaration flags.
pub fn register_player_userinfo(cvars: &mut CvarRegistry, index: u32, model: &str) {
    if cvars.dialect == CommandDialect::Q3 {
        return;
    }
    let is_q1 = matches!(
        cvars.dialect,
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
    );
    let flags = CvarFlag::Archive.as_u32() | CvarFlag::UserInfo.as_u32();
    let register = |cvars: &mut CvarRegistry, name: &str, value: &str, declaration_flags: u32| {
        let existing = cvars.find(name);
        if !is_q1 || existing.is_none() || cvars.is_console_created(name) {
            cvars.register(name, value, declaration_flags);
        } else if let Some(existing) = existing {
            if (existing.flags & declaration_flags) != declaration_flags {
                cvars.add_flags(name, declaration_flags);
            }
        }
    };
    if matches!(
        cvars.dialect,
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
    ) {
        register(cvars, "qts_weapon_autoswitch", "always", flags);
    }
    if cvars.dialect == CommandDialect::Q2Rerelease {
        register(cvars, "autoswitch", "0", flags);
    }
    if cvars.dialect == CommandDialect::Q1Netquake {
        let name_value = cvars
            .find("name")
            .map(|read| read.value)
            .unwrap_or_else(|| format!("Player {}", index as u64 + 1));
        register(cvars, "_cl_name", &name_value, CvarFlag::Archive.as_u32());
        let color_value = cvars
            .find("color")
            .map(|read| read.value)
            .unwrap_or_else(|| "0".to_string());
        register(cvars, "_cl_color", &color_value, CvarFlag::Archive.as_u32());
        return;
    }
    register(
        cvars,
        "name",
        &format!("Player {}", index as u64 + 1),
        flags,
    );
    if cvars.dialect == CommandDialect::Q1Quakeworld {
        for (name, value) in [
            ("topcolor", "0"),
            ("bottomcolor", "0"),
            ("team", ""),
            ("skin", ""),
        ] {
            register(cvars, name, value, flags);
        }
        return;
    }
    register(cvars, "spectator", "0", CvarFlag::UserInfo.as_u32());
    register(cvars, "password", "", CvarFlag::UserInfo.as_u32());
    let skin_default = match model {
        "female" => "athena",
        "cyborg" => "oni911",
        _ => "grunt",
    };
    let skin = format!("{model}/{skin_default}");
    register(cvars, "skin", &skin, flags);
    for (name, value) in [
        ("rate", "25000"),
        ("msg", "1"),
        ("hand", "0"),
        ("fov", "90"),
        ("gender", if model == "female" { "female" } else { "male" }),
    ] {
        register(cvars, name, value, flags);
    }
}

/// `playerUserinfo` in `app/bootstrap/player-userinfo.ts`: the
/// `UserInfo` info string, with the NetQuake identity folded back
/// into `name`/`topcolor`/`bottomcolor` from `name`/`_cl_name` and
/// `color`/`_cl_color`.
pub fn player_userinfo(cvars: &mut CvarRegistry) -> String {
    let info = cvars.info_string(CvarFlag::UserInfo.as_u32(), None);
    if cvars.dialect != CommandDialect::Q1Netquake {
        return info;
    }
    let color_name = if cvars.find("color").is_none() {
        "_cl_color"
    } else {
        "color"
    };
    let color = native_atoi(&cvars.variable_string(color_name));
    let name_name = if cvars.find("name").is_none() {
        "_cl_name"
    } else {
        "name"
    };
    let name = cvars.variable_string(name_name);
    netquake_player_userinfo(&info, &name, color)
}

/// `CharacterAppearance` in `app/bootstrap/player-userinfo.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterAppearance {
    pub character: String,
    pub character_model: String,
    pub character_skin: Option<String>,
    pub character_top_color: Option<f64>,
    pub character_bottom_color: Option<f64>,
}

/// `applyCharacterAppearance` in `app/bootstrap/player-userinfo.ts`:
/// apply the chosen character appearance to the seat's userinfo
/// cvars. Colors are always folded per dialect; the skin is trimmed
/// and ignored when absent or blank.
pub fn apply_character_appearance(cvars: &mut CvarRegistry, options: &CharacterAppearance) {
    let dialect = cvars.dialect;
    let top = appearance_color(options.character_top_color);
    let bottom = appearance_color(options.character_bottom_color);
    if dialect == CommandDialect::Q1Netquake {
        let packed = ((top << 4) | bottom).to_string();
        if cvars.find("_cl_color").is_some() {
            cvars.set_with_force("_cl_color", &packed, true);
        }
        if cvars.find("color").is_some() {
            cvars.set_with_force("color", &packed, true);
        }
    } else if dialect == CommandDialect::Q1Quakeworld {
        if cvars.find("topcolor").is_some() {
            cvars.set_with_force("topcolor", &top.to_string(), true);
        }
        if cvars.find("bottomcolor").is_some() {
            cvars.set_with_force("bottomcolor", &bottom.to_string(), true);
        }
    }
    let Some(skin) = options.character_skin.as_deref().map(str::trim) else {
        return;
    };
    if skin.is_empty() {
        return;
    }
    if matches!(
        dialect,
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
    ) && options.character == "q2"
        && cvars.find("skin").is_some()
    {
        let value = character_skin_path(&options.character_model, skin);
        cvars.set_with_force("skin", &value, true);
    }
    if dialect == CommandDialect::Q3 && options.character == "q3" {
        let value = character_skin_path(&options.character_model, skin);
        for name in ["model", "headmodel", "team_model", "team_headmodel"] {
            if cvars.find(name).is_some() {
                cvars.set_with_force(name, &value, true);
            }
        }
    }
    if dialect == CommandDialect::Q1Quakeworld
        && options.character == "q1"
        && cvars.find("skin").is_some()
    {
        cvars.set_with_force("skin", skin, true);
    }
}
