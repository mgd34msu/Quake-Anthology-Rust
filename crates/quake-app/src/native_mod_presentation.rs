// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod presentation checkpoint.
//! Port of `src/app/bootstrap/simulation/native-mod-presentation.ts`:
//! fog recipient and native client presentation records.

use quake_content::q2_fog::Q2FogState;
use quake_persistence::save_image::SavedActorId;
use quake_persistence::save_value::{SaveFormatError, SaveReader};

/// Native client checkpoint configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModPresentationClient {
    pub actor: SavedActorId,
    pub layout: String,
    pub inventory: Vec<i64>,
}

/// Native mod presentation checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModPresentationCheckpoint {
    pub fog: Vec<(SavedActorId, Q2FogState)>,
    pub clients: Vec<NativeModPresentationClient>,
}

fn read_actor(value: &SaveReader<'_>) -> Result<SavedActorId, SaveFormatError> {
    quake_persistence::q1_foundation::read_saved_actor(value)
}

/// `readNativeModPresentation`.
pub fn read_native_mod_presentation(
    reader: &SaveReader<'_>,
) -> Result<NativeModPresentationCheckpoint, SaveFormatError> {
    let fog = reader.field("fog")?.list(|entry| {
        Ok((
            read_actor(&entry.field("actor")?)?,
            {
                let pair = quake_persistence::q2_rerelease_state::read_q2_fog_state(&entry.field("value")?)?;
                Q2FogState {
                    density: pair.fog.density as f32,
                    color: [pair.fog.color.0 as f32, pair.fog.color.1 as f32, pair.fog.color.2 as f32],
                    sky_factor: pair.fog.sky_factor as f32,
                    height_start_color: [
                        pair.height_fog.start_color.0 as f32,
                        pair.height_fog.start_color.1 as f32,
                        pair.height_fog.start_color.2 as f32,
                    ],
                    height_start_distance: pair.height_fog.start_distance,
                    height_end_color: [
                        pair.height_fog.end_color.0 as f32,
                        pair.height_fog.end_color.1 as f32,
                        pair.height_fog.end_color.2 as f32,
                    ],
                    height_end_distance: pair.height_fog.end_distance,
                    height_falloff: pair.height_fog.falloff as f32,
                    height_density: pair.height_fog.density as f32,
                }
            },
        ))
    })?;
    if fog
        .iter()
        .map(|(actor, _)| (actor.slot, actor.generation))
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != fog.len()
    {
        return reader.fail("Duplicate native mod presentation recipient");
    }
    let clients = if reader.field("clients")?.raw().is_none() {
        Vec::new()
    } else {
        reader.field("clients")?.list(|entry| {
            Ok(NativeModPresentationClient {
                actor: read_actor(&entry.field("actor")?)?,
                layout: entry.field("layout")?.string()?,
                inventory: entry
                    .field("inventory")?
                    .list(|value| value.integer(i64::MIN))?,
            })
        })?
    };
    if clients
        .iter()
        .map(|client| (client.actor.slot, client.actor.generation))
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != clients.len()
    {
        return reader.fail("Duplicate native client presentation");
    }
    Ok(NativeModPresentationCheckpoint { fog, clients })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fog() -> serde_json::Value {
        json!({
            "fog": {"density": 0.1, "color": {"x": 0.0, "y": 0.0, "z": 0.0}, "skyFactor": 0.5},
            "heightFog": {
                "startColor": {"x": 0.0, "y": 0.0, "z": 0.0},
                "startDistance": 0.0,
                "endColor": {"x": 1.0, "y": 1.0, "z": 1.0},
                "endDistance": 100.0,
                "falloff": 1.0,
                "density": 0.2,
            },
        })
    }

    #[test]
    fn checkpoint_round_trip_and_duplicates() {
        let checkpoint = json!({
            "fog": [{"actor": {"slot": 1, "generation": 2}, "value": fog()}],
            "clients": [{"actor": {"slot": 1, "generation": 2}, "layout": "q2:classic:34", "inventory": [3, 4]}],
        });
        let decoded = read_native_mod_presentation(&SaveReader::new(&checkpoint)).unwrap();
        assert_eq!(decoded.fog[0].0, SavedActorId { slot: 1, generation: 2 });
        assert_eq!(decoded.fog[0].1.density, 0.1);
        assert_eq!(decoded.clients[0].layout, "q2:classic:34");
        assert_eq!(decoded.clients[0].inventory, [3, 4]);

        let duplicate = json!({
            "fog": [
                {"actor": {"slot": 1, "generation": 2}, "value": fog()},
                {"actor": {"slot": 1, "generation": 2}, "value": fog()},
            ],
            "clients": [],
        });
        let error = read_native_mod_presentation(&SaveReader::new(&duplicate)).unwrap_err();
        assert!(error.message.contains("Duplicate native mod presentation recipient"));
    }
}
