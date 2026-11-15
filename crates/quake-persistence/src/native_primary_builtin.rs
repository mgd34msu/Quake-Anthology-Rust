// SPDX-License-Identifier: GPL-2.0-or-later
//! Built-in native primary profiles.
//! Port of the digest-dispatched data tables in
//! `compat/q2/native-primary-weapon-profile.ts`
//! (`nativePrimaryWeaponProfile` + the xatrix/xatrix1998/retail
//! constants). Only the weapons profile is ported; the player /
//! commands / inventory / drop / pickups counterparts live in
//! their own files.

use crate::native_primary_profiles::{
    EquipmentContext, NativePrimaryWeapons, WeaponDecision,
};
use crate::native_primary_reader::{NativeField, NativeTest};

fn f(record: &str, offset: u32, encoding: &str) -> NativeField {
    NativeField {
        record: record.to_owned(),
        offset,
        encoding: encoding.to_owned(),
    }
}

fn t(record: &str, offset: u32, encoding: &str, value: f64) -> NativeTest {
    NativeTest {
        kind: "scalar".to_owned(),
        field: f(record, offset, encoding),
        mask: None,
        comparison: "equals".to_owned(),
        value,
        rva: None,
        indirections: Vec::new(),
    }
}

fn decisions(
    both: &[(u32, u32)],
    single: &[(u32, u32)],
    buttons: &NativeField,
    latched: &NativeField,
) -> Vec<WeaponDecision> {
    let mut out: Vec<WeaponDecision> = both
        .iter()
        .map(|(entry, join)| WeaponDecision {
            entry: *entry,
            join: *join,
            fields: vec![
                (buttons.clone(), 1),
                (latched.clone(), 1),
            ],
        })
        .collect();
    out.extend(single.iter().map(|(entry, join)| WeaponDecision {
        entry: *entry,
        join: *join,
        fields: vec![(buttons.clone(), 1)],
    }));
    out
}

const CLASSIC_BUTTONS: (u32, &str) = (0xdcc, "int32");
const CLASSIC_LATCHED: (u32, &str) = (0xdd4, "int32");
const RETAIL_BUTTONS: (u32, &str) = (0x1860, "uint8");
const RETAIL_LATCHED: (u32, &str) = (0x1862, "uint8");
const XATRIX98_BUTTONS: (u32, &str) = (0xdc0, "int32");
const XATRIX98_LATCHED: (u32, &str) = (0xdc8, "int32");

/// `xatrixCombatProfile.digest` in `compat/q2/classic/combat-profile.ts`.
pub const XATRIX_DIGEST: &str = "sha256:8187df3fd5b4d435d8227434d3351aad2b47e546236403e52adcd4d275810c45";
/// `xatrix1998CombatProfile.digest`.
pub const XATRIX1998_DIGEST: &str = "sha256:0b0d119ea9ed1abbce02f32fe1243bcb69457d10a34a49b775c473210bcb65a3";
/// Retail rerelease digest.
pub const RETAIL_DIGEST: &str =
    "sha256:045d49c53722d9b922caf14f168dd28a97d4c514a6e443a3140560f8668baccd";



fn xatrix() -> NativePrimaryWeapons {
    let buttons = f("client", CLASSIC_BUTTONS.0, CLASSIC_BUTTONS.1);
    let latched = f("client", CLASSIC_LATCHED.0, CLASSIC_LATCHED.1);
    NativePrimaryWeapons {
        equipment_contexts: vec![EquipmentContext {
            provider: "q2:equipment/hand-grenades".to_owned(),
            item: Some("q2:ammo_grenades".to_owned()),
        }],
        dispatcher_rva: 0x36710,
        dispatcher_record: "entity".to_owned(),
        dispatcher_argument: 0,
        dispatcher_arguments: 1,
        decisions: decisions(
            &[(0x36c96, 0x36ca6), (0x370bd, 0x370ce), (0x3927d, 0x3928e)],
            &[(0x378f2, 0x378f9), (0x37b28, 0x37b2f), (0x37f6d, 0x37f74), (0x37f97, 0x37f9e)],
            &buttons,
            &latched,
        ),
        spawn_entry: 0x319d0,
        accepted: Vec::new(),
        active: vec![
            t("image", 0x768c8, "float32", 0.0),
            t("client", 0xd98, "int32", 0.0),
            t("entity", 0x1ec, "int32", 0.0),
        ],
        committed_input: Vec::new(),
        continuations: vec![vec![t("client", 0xe00, "int32", 3.0)]],
        time_address: 0x76804,
        time_encoding: "float32".to_owned(),
        milliseconds: 1000.0,
        entity_client: 84,
        entity_water_level: f("entity", 0x264, "int32"),
        entity_view_height: f("entity", 0x1fc, "int32"),
        entity_max_health: f("entity", 0x1e4, "int32"),
        client_byte_length: 3832,
        client_view_angles: 0xe44,
        client_buttons: buttons,
        client_latched_buttons: latched,
        attack_entry: 0x36b60,
        attack_skip: vec![(0x36b6b, 0x36be5), (0x36bea, 0x36de6), (0x36d31, 0x36dcc)],
        animation_frame: f("entity", 56, "int32"),
        animation_end: f("client", 0xe7c, "int32"),
        animation_priority: f("client", 0xe80, "int32"),
        animation_duck: f("client", 0xe84, "int32"),
        animation_run: f("client", 0xe88, "int32"),
        delay_flag: f("image", 0x6b694, "int32"),
        delay_region: (0x3676f, 0x36793),
        delay_kind: "source-flag".to_owned(),
        delay_factors: vec![1.0, 0.5],
        base_line_milliseconds: None,
        damage_kind: "source-flag".to_owned(),
        damage_entry: None,
        damage_result: None,
        damage_address: Some(0x6b690),
        damage_encoding: Some("int32".to_owned()),
        damage_factors: vec![1.0, 4.0],
        damage_region: Some((0x36748, 0x3676f)),
    }
}

fn xatrix1998() -> NativePrimaryWeapons {
    let buttons = f("client", XATRIX98_BUTTONS.0, XATRIX98_BUTTONS.1);
    let latched = f("client", XATRIX98_LATCHED.0, XATRIX98_LATCHED.1);
    NativePrimaryWeapons {
        equipment_contexts: vec![EquipmentContext {
            provider: "q2:equipment/hand-grenades".to_owned(),
            item: Some("q2:ammo_grenades".to_owned()),
        }],
        dispatcher_rva: 0x352c0,
        dispatcher_record: "entity".to_owned(),
        dispatcher_argument: 0,
        dispatcher_arguments: 1,
        decisions: decisions(
            &[(0x35846, 0x35856), (0x35c6d, 0x35c7e), (0x37e2d, 0x37e3e)],
            &[(0x364a2, 0x364a9), (0x366d8, 0x366df), (0x36b1d, 0x36b24), (0x36b47, 0x36b4e)],
            &buttons,
            &latched,
        ),
        spawn_entry: 0x30bd0,
        accepted: Vec::new(),
        active: vec![
            t("image", 0x740a8, "float32", 0.0),
            t("entity", 0x1ec, "int32", 0.0),
        ],
        committed_input: Vec::new(),
        continuations: vec![vec![t("client", 0xdf4, "int32", 3.0)]],
        time_address: 0x73fe4,
        time_encoding: "float32".to_owned(),
        milliseconds: 1000.0,
        entity_client: 84,
        entity_water_level: f("entity", 0x264, "int32"),
        entity_view_height: f("entity", 0x1fc, "int32"),
        entity_max_health: f("entity", 0x1e4, "int32"),
        client_byte_length: 3812,
        client_view_angles: 0xe38,
        client_buttons: buttons,
        client_latched_buttons: latched,
        attack_entry: 0x35710,
        attack_skip: vec![(0x3571b, 0x35795), (0x3579a, 0x35996), (0x358e1, 0x3597c)],
        animation_frame: f("entity", 56, "int32"),
        animation_end: f("client", 0xe70, "int32"),
        animation_priority: f("client", 0xe74, "int32"),
        animation_duck: f("client", 0xe78, "int32"),
        animation_run: f("client", 0xe7c, "int32"),
        delay_flag: f("image", 0x68e74, "int32"),
        delay_region: (0x3531f, 0x35343),
        delay_kind: "source-flag".to_owned(),
        delay_factors: vec![1.0, 0.5],
        base_line_milliseconds: None,
        damage_kind: "source-flag".to_owned(),
        damage_entry: None,
        damage_result: None,
        damage_address: Some(0x68e70),
        damage_encoding: Some("int32".to_owned()),
        damage_factors: vec![1.0, 4.0],
        damage_region: Some((0x352f8, 0x3531f)),
    }
}

fn retail() -> NativePrimaryWeapons {
    let buttons = f("client", RETAIL_BUTTONS.0, RETAIL_BUTTONS.1);
    let latched = f("client", RETAIL_LATCHED.0, RETAIL_LATCHED.1);
    NativePrimaryWeapons {
        equipment_contexts: vec![EquipmentContext {
            provider: "q2:equipment/hand-grenades".to_owned(),
            item: Some("q2:ammo_grenades".to_owned()),
        }],
        dispatcher_rva: 0xf05d0,
        dispatcher_record: "entity".to_owned(),
        dispatcher_argument: 0,
        dispatcher_arguments: 1,
        decisions: decisions(
            &[(0xf0f3d, 0xf0f4d), (0xf1a4b, 0xf1a5a)],
            &[
                (0xf28d1, 0xf28d8),
                (0xf2967, 0xf296e),
                (0xf2b7e, 0xf2b85),
                (0xf3076, 0xf307d),
                (0xf30be, 0xf30c5),
                (0x118fe0, 0x118fe7),
                (0x11913f, 0x119146),
                (0x119873, 0x11987a),
                (0x119cd9, 0x119ce0),
            ],
            &buttons,
            &latched,
        ),
        spawn_entry: 0xda4b0,
        accepted: vec![t("client", 0x1c54, "uint8", 0.0)],
        active: vec![
            t("image", 0x241c30, "int64", 0.0),
            t("client", 0x17d8, "uint8", 0.0),
            t("client", 0x1c54, "uint8", 0.0),
            t("entity", 0x7a4, "uint8", 0.0),
        ],
        committed_input: vec![vec![t("client", 0x1890, "uint8", 1.0)]],
        continuations: vec![
            vec![t("client", 0x1924, "int32", 3.0)],
            vec![t("client", 0x1890, "uint8", 1.0)],
        ],
        time_address: 0x241b28,
        time_encoding: "int64".to_owned(),
        milliseconds: 1.0,
        entity_client: 0x78,
        entity_water_level: f("entity", 0x83c, "uint8"),
        entity_view_height: f("entity", 0x7a0, "int32"),
        entity_max_health: f("entity", 0x77c, "int32"),
        client_byte_length: 7344,
        client_view_angles: 0x1998,
        client_buttons: buttons,
        client_latched_buttons: latched,
        attack_entry: 0xf1180,
        attack_skip: vec![(0xf11c3, 0xf12d8)],
        animation_frame: f("entity", 56, "int32"),
        animation_end: f("client", 0x19f4, "int32"),
        animation_priority: f("client", 0x19f8, "int32"),
        animation_duck: f("client", 0x19fc, "uint8"),
        animation_run: f("client", 0x19fd, "uint8"),
        delay_flag: f("image", 0x1d634d, "uint8"),
        delay_region: (0xeff75, 0xeff8a),
        delay_kind: "source-animation".to_owned(),
        delay_factors: Vec::new(),
        base_line_milliseconds: Some(100.0),
        damage_kind: "source-result".to_owned(),
        damage_entry: Some(0xef5f0),
        damage_result: Some("uint8".to_owned()),
        damage_address: None,
        damage_encoding: None,
        damage_factors: Vec::new(),
        damage_region: None,
    }
}

/// `nativePrimaryWeaponProfile` in
/// `compat/q2/native-primary-weapon-profile.ts`.
pub fn native_primary_weapon_profile(digest: &str) -> Option<NativePrimaryWeapons> {
    match digest {
        XATRIX_DIGEST => Some(xatrix()),
        XATRIX1998_DIGEST => Some(xatrix1998()),
        RETAIL_DIGEST => Some(retail()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch() {
        assert!(native_primary_weapon_profile("sha256:unknown").is_none());
        let xatrix_profile = native_primary_weapon_profile(XATRIX_DIGEST).unwrap();
        assert_eq!(xatrix_profile.spawn_entry, 0x319d0);
        assert_eq!(xatrix_profile.decisions.len(), 7);
        let retail_profile = native_primary_weapon_profile(RETAIL_DIGEST).unwrap();
        assert_eq!(retail_profile.client_byte_length, 7344);
        assert_eq!(retail_profile.damage_kind, "source-result");
        assert_eq!(retail_profile.delay_kind, "source-animation");
    }
}
