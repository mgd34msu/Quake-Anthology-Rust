// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest item catalog loader over the mount reader seam.
//! Port of `src/content/q3/guest-items.ts` (`q3GuestWeapons`,
//! `catalogWeapons`) and `src/compat/qvm/item-catalog.ts`
//! (`parseQvmItemLayout`, `readQvmItemCatalog`): a `qvm-items.json`
//! declaration read through the mount reader yields the item-table
//! layout; weapon/ammo records read from initialized module data
//! resolve to canonical Q3 weapon items with guest fallback ids.
//!
//! The mount seam mirrors `MountedContent::open("qvm-items.json")`
//! (`mount_gate.rs`): the loader asks the reader for the raw bytes
//! only, keeping archive/loose resolution outside this module.

use crate::q3_weapon_items::{Q3_WEAPON_ITEMS, q3_weapon_item};

/// `sha256:9751bad9...` declared layout for the Threewave 1.7 module.
pub const THREEWAVE_DIGEST: &str =
    "sha256:9751bad99a2d138f96a9b0436d2ea2d965b86214175dc33e4cea95e059419337";

/// Item-table address locator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmItemAddress {
    Immediate(i32),
    Global(i32),
}

/// Item-table count locator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmItemCount {
    Immediate(i32),
    Global { global: i32, maximum: i32 },
}

/// Field offsets within one item record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmItemFields {
    pub class_name: i32,
    pub pickup_name: i32,
    pub item_type: i32,
    pub tag: i32,
}

/// `QvmItemLayout` in `compat/qvm/item-catalog.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmItemLayout {
    pub address: QvmItemAddress,
    pub count: QvmItemCount,
    pub source_live: bool,
    pub stride: i32,
    pub fields: QvmItemFields,
    pub weapon_type: i32,
    pub ammo_type: i32,
}

/// The declared Threewave layout (bg_itemlist, terminal record excluded).
pub fn threewave_layout() -> QvmItemLayout {
    QvmItemLayout {
        address: QvmItemAddress::Immediate(5356),
        count: QvmItemCount::Immediate(49),
        source_live: false,
        stride: 52,
        fields: QvmItemFields {
            class_name: 0,
            pickup_name: 28,
            item_type: 36,
            tag: 40,
        },
        weapon_type: 1,
        ammo_type: 2,
    }
}

/// Declared layout for a module digest, if one is known.
pub fn declared_layout_for_digest(digest: &str) -> Option<QvmItemLayout> {
    if digest == THREEWAVE_DIGEST {
        Some(threewave_layout())
    } else {
        None
    }
}

/// Parse a `qvm-items.json` layout object (`parseQvmItemLayout`).
pub fn parse_qvm_item_layout(value: &serde_json::Value) -> Result<QvmItemLayout, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "qvm-items.json items: expected a record".to_string())?;
    let fields = object
        .get("fields")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "qvm-items.json items.fields: expected a record".to_string())?;
    let stride = field_integer(object, "stride", 4)?;
    let offset = |name: &str| -> Result<i32, String> {
        let offset = field_integer(fields, name, 0)?;
        if offset % 4 != 0 || offset + 4 > stride {
            return Err(format!(
                "qvm-items.json items.fields.{name}: item field exceeds its record or is unaligned"
            ));
        }
        Ok(offset)
    };
    let address_value = object
        .get("address")
        .ok_or_else(|| "qvm-items.json items.address: missing".to_string())?;
    let address = match address_value {
        serde_json::Value::Number(_) => QvmItemAddress::Immediate(field_integer(object, "address", 4)?),
        serde_json::Value::Object(_) => {
            let global = address_value
                .as_object()
                .and_then(|o| o.get("global"))
                .and_then(|v| v.as_i64())
                .ok_or_else(|| "qvm-items.json items.address.global: expected an integer".to_string())?;
            QvmItemAddress::Global(global as i32)
        }
        _ => return Err("qvm-items.json items.address: expected a number or record".to_string()),
    };
    let count_value = object
        .get("count")
        .ok_or_else(|| "qvm-items.json items.count: missing".to_string())?;
    let count = match count_value {
        serde_json::Value::Number(_) => QvmItemCount::Immediate(field_integer(object, "count", 1)?),
        serde_json::Value::Object(_) => {
            let count_object = count_value
                .as_object()
                .ok_or_else(|| "qvm-items.json items.count: expected an integer or record".to_string())?;
            QvmItemCount::Global {
                global: field_integer(count_object, "global", 0)?,
                maximum: field_integer(count_object, "maximum", 1)?,
            }
        }
        _ => return Err("qvm-items.json items.count: expected a number or record".to_string()),
    };
    let source_live = match object.get("source") {
        None | Some(serde_json::Value::Null) => false,
        Some(serde_json::Value::String(source)) if source == "live" => true,
        _ => {
            return Err(
                "qvm-items.json items.source: expected \"live\" when present".to_string(),
            )
        }
    };
    let layout = QvmItemLayout {
        address,
        count,
        source_live,
        stride,
        fields: QvmItemFields {
            class_name: offset("className")?,
            pickup_name: offset("pickupName")?,
            item_type: offset("type")?,
            tag: offset("tag")?,
        },
        weapon_type: field_integer(object, "weaponType", 0)?,
        ammo_type: field_integer(object, "ammoType", 0)?,
    };
    if layout.stride % 4 != 0 || layout.weapon_type == layout.ammo_type {
        return Err("qvm-items.json items: invalid item table layout".to_string());
    }
    let address_base = match layout.address {
        QvmItemAddress::Immediate(address) => address,
        QvmItemAddress::Global(global) => global,
    };
    if address_base % 4 != 0 {
        return Err("qvm-items.json items: invalid item table layout".to_string());
    }
    if let QvmItemCount::Global { global, .. } = layout.count {
        if global % 4 != 0 {
            return Err("qvm-items.json items: invalid item table layout".to_string());
        }
    }
    if !layout.source_live
        && (!matches!(layout.address, QvmItemAddress::Immediate(_))
            || !matches!(layout.count, QvmItemCount::Immediate(_)))
    {
        return Err(
            "qvm-items.json items: runtime item table locations require live source storage"
                .to_string(),
        );
    }
    Ok(layout)
}

fn field_integer(
    object: &serde_json::Map<String, serde_json::Value>,
    name: &str,
    minimum: i32,
) -> Result<i32, String> {
    let value = object
        .get(name)
        .and_then(|v| v.as_i64())
        .ok_or_else(|| format!("qvm-items.json items.{name}: expected an integer"))?;
    if value < i64::from(minimum) || value > i64::from(i32::MAX) {
        return Err(format!(
            "qvm-items.json items.{name}: expected an integer in range"
        ));
    }
    Ok(value as i32)
}

/// One weapon/ammo catalog record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmCatalogItem {
    pub class_name: String,
    pub pickup_name: String,
    pub item_type: i32,
    pub tag: i32,
}

fn read_word(data: &[u8], offset: usize) -> Result<i32, String> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| "QVM item table exceeds initialized module data".to_string())?;
    if end > data.len() {
        return Err("QVM item table exceeds initialized module data".to_string());
    }
    Ok(i32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ]))
}

fn read_global(data: &[u8], address: i32) -> Result<i32, String> {
    if address < 0 || address % 4 != 0 {
        return Err("QVM item table locator exceeds module data".to_string());
    }
    read_word(data, address as usize)
}

fn read_string(data: &[u8], pointer: i32) -> Result<String, String> {
    if pointer <= 0 || (pointer as usize) >= data.len() {
        return Err("QVM item string is outside initialized module data".to_string());
    }
    let start = pointer as usize;
    let end = data[start..]
        .iter()
        .position(|b| *b == 0)
        .map(|at| start + at)
        .ok_or_else(|| "QVM item string is unterminated".to_string())?;
    Ok(data[start..end]
        .iter()
        .map(|b| *b as char)
        .collect())
}

/// `readQvmItemCatalog` in `compat/qvm/item-catalog.ts` over the
/// initialized module image.
pub fn read_qvm_item_catalog(
    data: &[u8],
    layout: QvmItemLayout,
    private_inventory: bool,
) -> Result<Vec<QvmCatalogItem>, String> {
    let table = match layout.address {
        QvmItemAddress::Immediate(address) => address,
        QvmItemAddress::Global(global) => read_global(data, global)?,
    };
    let count = match layout.count {
        QvmItemCount::Immediate(count) => count,
        QvmItemCount::Global { global, maximum } => {
            let count = read_global(data, global)?;
            if count > maximum {
                return Err("QVM item table exceeds initialized module data".to_string());
            }
            count
        }
    };
    if count < 0 || table < 0 || table % 4 != 0 || (count > 0 && table == 0) {
        return Err("QVM item table exceeds initialized module data".to_string());
    }
    let table_usize = table as usize;
    let stride_usize = layout.stride as usize;
    let total = (count as usize)
        .checked_mul(stride_usize)
        .ok_or_else(|| "QVM item table exceeds initialized module data".to_string())?;
    if table_usize.checked_add(total).is_none_or(|end| end > data.len()) {
        return Err("QVM item table exceeds initialized module data".to_string());
    }
    let mut items = Vec::new();
    for index in 0..count {
        let record = table_usize + index as usize * stride_usize;
        let class_pointer = read_word(data, record + layout.fields.class_name as usize)?;
        if class_pointer == 0 {
            continue;
        }
        let item_type = read_word(data, record + layout.fields.item_type as usize)?;
        if item_type != layout.weapon_type && item_type != layout.ammo_type {
            continue;
        }
        let tag = read_word(data, record + layout.fields.tag as usize)?;
        let class_name = read_string(data, class_pointer)?;
        let pickup_name = read_string(
            data,
            read_word(data, record + layout.fields.pickup_name as usize)?,
        )?;
        if class_name.is_empty() || pickup_name.is_empty() {
            return Err("QVM item has no source name".to_string());
        }
        if tag < 1 || (!private_inventory && tag > 15) {
            return Err(
                "QVM item cannot be represented by its public weapon/ammo state".to_string(),
            );
        }
        items.push(QvmCatalogItem {
            class_name,
            pickup_name,
            item_type,
            tag,
        });
    }
    Ok(items)
}

/// Q3 guest weapon (`Q3GuestWeapon` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3GuestWeapon {
    pub weapon: i32,
    pub item: String,
    pub ammo: Option<String>,
    pub label: String,
}

/// Standard weapons with source pickup labels.
pub fn standard_guest_weapons() -> Vec<Q3GuestWeapon> {
    Q3_WEAPON_ITEMS
        .iter()
        .map(|weapon| Q3GuestWeapon {
            weapon: weapon.weapon,
            item: weapon.item.to_string(),
            ammo: weapon.ammo.map(|a| a.to_string()),
            label: source_weapon_label(weapon.weapon).unwrap_or_else(|| weapon.item.to_string()),
        })
        .collect()
}

/// Base weapons (weapon <= 10).
pub fn base_guest_weapons() -> Vec<Q3GuestWeapon> {
    standard_guest_weapons()
        .into_iter()
        .filter(|weapon| weapon.weapon <= 10)
        .collect()
}

fn weapon_tag_number(tag: &str) -> Option<i32> {
    Some(match tag {
        "Weapon.WP_GAUNTLET" => 1,
        "Weapon.WP_MACHINEGUN" => 2,
        "Weapon.WP_SHOTGUN" => 3,
        "Weapon.WP_GRENADE_LAUNCHER" => 4,
        "Weapon.WP_ROCKET_LAUNCHER" => 5,
        "Weapon.WP_LIGHTNING" => 6,
        "Weapon.WP_RAILGUN" => 7,
        "Weapon.WP_PLASMAGUN" => 8,
        "Weapon.WP_BFG" => 9,
        "Weapon.WP_GRAPPLING_HOOK" => 10,
        "Weapon.WP_NAILGUN" => 11,
        "Weapon.WP_PROX_LAUNCHER" => 12,
        "Weapon.WP_CHAINGUN" => 13,
        _ => return None,
    })
}

fn source_weapon_label(weapon: i32) -> Option<String> {
    crate::q3_items::ITEMS
        .iter()
        .find(|item| {
            item.item_type == "IT_WEAPON"
                && weapon_tag_number(item.tag).is_some_and(|tag| tag == weapon)
        })
        .and_then(|item| item.pickup_name.map(|name| name.to_string()))
}

/// `catalogWeapons` in `content/q3/guest-items.ts`: dedupe by weapon
/// tag, resolve canonical item/ammo ids, else guest ids.
pub fn catalog_weapons(
    digest: &str,
    layout: QvmItemLayout,
    entries: &[QvmCatalogItem],
    selection: Option<&[(i32, String)]>,
) -> Vec<Q3GuestWeapon> {
    let mut seen: Vec<i32> = Vec::new();
    let mut weapons = Vec::new();
    for entry in entries {
        if entry.item_type != layout.weapon_type || seen.contains(&entry.tag) {
            continue;
        }
        seen.push(entry.tag);
        let original = crate::q3_items::ITEMS.iter().find(|item| {
            item.item_type == "IT_WEAPON"
                && item.classname.is_some_and(|c| c == entry.class_name)
        });
        let canonical = original.and_then(|item| weapon_tag_number(item.tag));
        let canonical_weapon = canonical.and_then(q3_weapon_item);
        let ammo_entry = entries
            .iter()
            .find(|a| a.item_type == layout.ammo_type && a.tag == entry.tag);
        let canonical_ammo = ammo_entry.and_then(|ammo| {
            let original_ammo = crate::q3_items::ITEMS.iter().find(|item| {
                item.item_type == "IT_AMMO"
                    && item.classname.is_some_and(|c| c == ammo.class_name)
            });
            original_ammo
                .and_then(|item| weapon_tag_number(item.tag))
                .and_then(q3_weapon_item)
                .and_then(|weapon| weapon.ammo.map(|a| a.to_string()))
        });
        let selected = selection.and_then(|choices| {
            choices
                .iter()
                .find(|(value, _)| *value == entry.tag)
                .map(|(_, item)| item.clone())
        });
        let item = selected.unwrap_or_else(|| {
            canonical_weapon
                .map(|weapon| weapon.item.to_string())
                .unwrap_or_else(|| format!("q3:guest/{digest}/{}", entry.class_name))
        });
        let ammo = match ammo_entry {
            None => None,
            Some(ammo) => Some(
                canonical_ammo
                    .unwrap_or_else(|| format!("q3:guest/{digest}/{}", ammo.class_name)),
            ),
        };
        weapons.push(Q3GuestWeapon {
            weapon: entry.tag,
            item,
            ammo,
            label: entry.pickup_name.clone(),
        });
    }
    weapons
}

/// Mount reader seam (`MountedContent::open`): returns the bytes for
/// `qvm-items.json`, or `None` on a mount miss.
pub trait MountReader {
    fn open_bytes(&mut self, path: &str) -> Result<Option<Vec<u8>>, String>;
}

/// Selection value pair for `catalogWeapons` (`selection` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactInfo {
    pub digest: String,
    pub product: String,
}

/// `q3GuestWeapons` in `content/q3/guest-items.ts` over the mount seam:
/// declared layout wins, else `qvm-items.json` when the mount carries
/// it, else the product default list.
pub fn q3_guest_weapons<R: MountReader>(
    artifact: &ArtifactInfo,
    mounts: &mut R,
    declared_layout: Option<QvmItemLayout>,
    initialized_data: &[u8],
    private_inventory: bool,
    selection: Option<&[(i32, String)]>,
) -> Result<Vec<Q3GuestWeapon>, String> {
    let mut layout = declared_layout.or_else(|| declared_layout_for_digest(artifact.digest.as_str()));
    if declared_layout.is_none() {
        if let Some(bytes) = mounts.open_bytes("qvm-items.json")? {
            let text = String::from_utf8(bytes)
                .map_err(|_| "qvm-items.json: invalid UTF-8".to_string())?;
            let value: serde_json::Value = serde_json::from_str(&text)
                .map_err(|error| format!("qvm-items.json: {error}"))?;
            if value.get("version").and_then(|v| v.as_i64()) != Some(1) {
                return Err("qvm-items.json.version: expected 1".to_string());
            }
            let digest = value
                .get("artifactDigest")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "qvm-items.json.artifactDigest: expected a string".to_string())?;
            if digest != artifact.digest {
                return Err(
                    "qvm-items.json: item declaration belongs to different qagame bytes"
                        .to_string(),
                );
            }
            let items = value
                .get("items")
                .ok_or_else(|| "qvm-items.json.items: missing".to_string())?;
            layout = Some(parse_qvm_item_layout(items)?);
        }
    }
    let Some(layout) = layout else {
        return Ok(if artifact.product == "missionpack" {
            standard_guest_weapons()
        } else {
            base_guest_weapons()
        });
    };
    if layout.source_live {
        if declared_layout.is_none() {
            return Err(
                "Live QVM catalogs require the complete declared primary interface".to_string(),
            );
        }
        return Ok(Vec::new());
    }
    let entries = read_qvm_item_catalog(initialized_data, layout, private_inventory)?;
    Ok(catalog_weapons(&artifact.digest, layout, &entries, selection))
}
