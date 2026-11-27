// SPDX-License-Identifier: GPL-2.0-or-later
//! Map rotation helpers.
//! Port of the helpers of `src/settings/server/rotation.ts`
//! (`rotationMapName`, `moveRotationMap`): ordered map names
//! for the Q2 rotation setting.

/// Normalizes a rotation entry to its map name.
pub fn rotation_map_name(value: &str) -> Result<String, String> {
    let mut name = value.trim().to_string();
    if let Some(stripped) = name.strip_prefix("maps/") {
        name = stripped.to_string();
    }
    if name.to_lowercase().ends_with(".bsp") {
        name.truncate(name.len() - 4);
    }
    if name.is_empty() || name.len() > 127 || !is_map_name(&name) {
        return Err("Enter a map name, such as q2dm1 or q64/outpost".to_string());
    }
    Ok(name)
}

fn is_map_name(name: &str) -> bool {
    name.split('/').all(|part| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

/// Moves one rotation entry by a single step.
pub fn move_rotation_map(maps: &[String], index: usize, direction: i32) -> Vec<String> {
    let destination = index as i64 + direction as i64;
    if destination < 0 || destination as usize >= maps.len() {
        return maps.to_vec();
    }
    let destination = destination as usize;
    if maps.get(index).is_none() || maps.get(destination).is_none() {
        return maps.to_vec();
    }
    let mut result = maps.to_vec();
    result.swap(index, destination);
    result
}

use crate::lmctf_settings::ServerSettingCollection;
use crate::server_common::{server_toggle, ServerSettingDefinition, ServerSettingTarget};

/// `q2RotationSettings`: the map rotation collection; rerelease adds the
/// reshuffle toggle.
pub fn q2_rotation_settings(rerelease: bool) -> ServerSettingCollection {
    let mut definitions = vec![ServerSettingDefinition::TextEntry {
        id: "server:map-rotation".to_string(),
        target: ServerSettingTarget::Value {
            name: if rerelease {
                "g_map_list"
            } else {
                "sv_maplist"
            }
            .to_string(),
        },
        label: "Map rotation".to_string(),
        default_value: String::new(),
        description: "Ordered map names. An empty list follows each map's authored exit."
            .to_string(),
        apply_at: "live".to_string(),
        maximum_length: 2048,
    }];
    if rerelease {
        definitions.push(server_toggle(
            "server:map-rotation-shuffle",
            ServerSettingTarget::Value {
                name: "g_map_list_shuffle".to_string(),
            },
            "Shuffle after last map",
            false,
            "Reshuffle at the end of the rotation and keep the new order for the next cycle.",
            None,
        ));
    }
    ServerSettingCollection {
        id: "q2:rotation",
        definitions,
    }
}
