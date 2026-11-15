// SPDX-License-Identifier: GPL-2.0-or-later
//! Component client checkpoints.
//! Port of `src/app/bootstrap/component-client-save.ts`
//! (`readComponentClients`, `saveComponentClients`,
//! `requireComponentClientPresentation`).

use serde_json::Value;

use crate::save_image::SaveImage;
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, SaveReader};
use crate::source_bytes::validate_save_provider_owner;

/// Component clients schema.
pub const COMPONENT_CLIENTS_SCHEMA: &str = "app:component-clients";

fn entity_provider(image: &SaveImage) -> &str {
    // The save image carries the entity provider in the recipe context;
    // provider rows identify their owner.
    image
        .providers
        .iter()
        .map(|row| row.provider.as_str())
        .find(|provider| !provider.is_empty())
        .unwrap_or("")
}

/// Filter provider rows for the component clients schema.
fn matching_rows<'a>(image: &'a SaveImage) -> Vec<&'a crate::save_image::ProviderCheckpoint> {
    image
        .providers
        .iter()
        .filter(|row| row.schema == COMPONENT_CLIENTS_SCHEMA)
        .collect()
}

/// Read the component clients checkpoint, if present.
pub fn read_component_clients(image: &SaveImage) -> Result<Option<Value>, String> {
    let rows = matching_rows(image);
    if rows.is_empty() {
        return Ok(None);
    }
    if rows.len() != 1 {
        return Err("Duplicate component client checkpoint".to_string());
    }
    let row = rows[0];
    validate_save_provider_owner(row, entity_provider(image))
        .map_err(|_| "Component client checkpoint has a different owner".to_string())?;
    let value = decode_checkpoint_value(&row.bytes).map_err(|err| err.to_string())?;
    SaveReader::with_path(&value, COMPONENT_CLIENTS_SCHEMA)
        .field("version")
        .and_then(|reader| reader.literal_i64(1))
        .map_err(|err| err.to_string())?;
    Ok(Some(value))
}

/// Attach a component clients checkpoint to the image.
pub fn save_component_clients(
    image: &mut SaveImage,
    value: &Value,
    provider: &str,
) -> Result<(), String> {
    if !matching_rows(image).is_empty() {
        return Err("Component client checkpoint is already attached".to_string());
    }
    image.providers.push(crate::save_image::ProviderCheckpoint {
        provider: provider.to_string(),
        schema: COMPONENT_CLIENTS_SCHEMA.to_string(),
        version: 1,
        bytes: encode_checkpoint_value(value).map_err(|err| err.to_string())?,
    });
    Ok(())
}

/// Require a graphical destination when saved viewing seats exist.
pub fn require_component_client_presentation(image: &SaveImage) -> Result<(), String> {
    if let Some(value) = read_component_clients(image)? {
        let reader = SaveReader::with_path(&value, COMPONENT_CLIENTS_SCHEMA);
        let seats = reader
            .field("seats")
            .and_then(|reader| reader.list(|entry| Ok::<_, crate::save_value::SaveFormatError>(entry.raw().cloned())))
            .unwrap_or_default();
        if !seats.is_empty() {
            return Err(
                "Saved component viewing clients require a graphical destination".to_string(),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn image() -> SaveImage {
        let mut image = SaveImage {
            schema_version: 1,
            legacy_armor_layout: false,
            next_event_sequence: 0,
            actors: Vec::new(),
            providers: Vec::new(),
            bodies: Vec::new(),
            combat: Vec::new(),
            inventories: Vec::new(),
            thinks: Vec::new(),
            raw: serde_json::Value::Null,
        };
        save_component_clients(&mut image, &json!({"version": 1, "seats": []}), "app:component-clients")
            .unwrap();
        image
    }

    #[test]
    fn reads_back_what_was_saved() {
        let image = image();
        let value = read_component_clients(&image).unwrap().unwrap();
        assert_eq!(value, json!({"version": 1, "seats": []}));
    }

    #[test]
    fn empty_image_has_no_checkpoint() {
        let image = SaveImage {
            schema_version: 1,
            legacy_armor_layout: false,
            next_event_sequence: 0,
            actors: Vec::new(),
            providers: Vec::new(),
            bodies: Vec::new(),
            combat: Vec::new(),
            inventories: Vec::new(),
            thinks: Vec::new(),
            raw: serde_json::Value::Null,
        };
        assert_eq!(read_component_clients(&image).unwrap(), None);
        assert_eq!(require_component_client_presentation(&image), Ok(()));
    }

    #[test]
    fn duplicate_attach_is_rejected() {
        let mut image = image();
        assert_eq!(
            save_component_clients(&mut image, &json!({"version": 1}), "app:component-clients"),
            Err("Component client checkpoint is already attached".to_string())
        );
    }

    #[test]
    fn seating_requires_graphical_destination() {
        let mut image = SaveImage {
            schema_version: 1,
            legacy_armor_layout: false,
            next_event_sequence: 0,
            actors: Vec::new(),
            providers: Vec::new(),
            bodies: Vec::new(),
            combat: Vec::new(),
            inventories: Vec::new(),
            thinks: Vec::new(),
            raw: serde_json::Value::Null,
        };
        save_component_clients(&mut image, &json!({"version": 1, "seats": [0]}), "app:component-clients")
            .unwrap();
        assert_eq!(
            require_component_client_presentation(&image),
            Err("Saved component viewing clients require a graphical destination".to_string())
        );
    }
}
