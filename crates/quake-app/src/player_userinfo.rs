// SPDX-License-Identifier: GPL-2.0-or-later
//! Player userinfo kernels (NetQuake color packing).
//! Port of the pure color/skin halves of
//! `src/app/bootstrap/player-userinfo.ts`. The `CvarRegistry` host
//! is modelled as closures.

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

/// `name` slice: the source keeps at most 15 bytes of the player
/// name in userinfo.
pub fn userinfo_name(name: &str) -> String {
    name.chars().take(15).collect()
}

/// NetQuake userinfo assembly without the registry: strips the
/// `name`/`topcolor`/`bottomcolor` fields from `info` and appends
/// the packed ones, like `playerUserinfo` in `app/bootstrap/player-userinfo.ts`.
pub fn netquake_player_userinfo(info: &str, name: &str, color: i32) -> String {
    let mut other = String::new();
    let mut rest = info;
    while let Some(start) = rest.find('\\') {
        let tail = &rest[start..];
        let mut iter = tail.char_indices();
        iter.next();
        let key_start = iter.next().map(|(index, _)| start + index);
        let Some(key_start) = key_start else {
            other.push_str(&rest[..start]);
            break;
        };
        let key_end = rest[start + 1..]
            .find('\\')
            .map(|index| start + 1 + index)
            .unwrap_or(rest.len());
        let key = &rest[key_start..key_end];
        let value_end = rest[key_end + 1..]
            .find('\\')
            .map(|index| key_end + 1 + index)
            .unwrap_or(rest.len());
        if key == "name" || key == "topcolor" || key == "bottomcolor" {
            other.push_str(&rest[..start]);
            rest = &rest[value_end..];
        } else {
            other.push_str(&rest[..value_end]);
            rest = &rest[value_end..];
        }
    }
    other.push_str(rest);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_packing() {
        assert_eq!(pack_netquake_color(4, 11), 0x4b);
        assert_eq!(pack_netquake_color(20, 20), 0xdd);
        assert_eq!(unpack_netquake_color(0x4b), (4, 11));
    }

    #[test]
    fn userinfo_rewrite() {
        let info = "\\name\\Old\\color\\0\\skin\\x";
        let rewritten = netquake_player_userinfo(info, "New", 0x2a);
        assert!(rewritten.contains("\\name\\New"));
        assert!(rewritten.contains("\\topcolor\\2"));
        assert!(rewritten.contains("\\bottomcolor\\10"));
        assert!(!rewritten.contains("Old"));
    }

    #[test]
    fn appearance() {
        assert_eq!(appearance_color(None), 0);
        assert_eq!(appearance_color(Some(5.9)), 5);
        assert_eq!(appearance_color(Some(99.0)), 13);
        assert_eq!(character_skin_path("male", "grunt"), "male/grunt");
    }
}
