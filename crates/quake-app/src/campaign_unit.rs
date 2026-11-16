// SPDX-License-Identifier: GPL-2.0-or-later
//! Campaign unit.
//! Port of `src/app/bootstrap/campaign-unit.ts`: map path
//! reduction, the campaign world key, and the `CampaignUnit`
//! stage/checkpoint/attach/restore lifecycle over `SaveImage`.

use quake_contracts::content::is_content_id;
use quake_persistence::save_image::{
    decode_save_image as decode_image, encode_save_image as encode_image, ProviderCheckpoint,
    SaveImage,
};
use quake_persistence::save_value::{
    bytes_json, decode_checkpoint_value, encode_checkpoint_value, SaveReader,
};
use quake_persistence::source_bytes::{
    validate_save_provider_owner, ProviderError, CAMPAIGN_UNIT_CHECKPOINT,
};
use serde_json::{json, Value};

/// Map path reduction (`maps/<path>.bsp` → `<path>`).
pub fn campaign_path(value: &str) -> String {
    let stripped = value.strip_prefix("maps/").unwrap_or(value);
    stripped.strip_suffix(".bsp").unwrap_or(stripped).to_string()
}

/// Campaign world key: `<content>/<path>`.
pub fn campaign_key(content: &str, map_path: &str) -> String {
    format!("{content}/{}", campaign_path(map_path))
}

/// A map resource request (`ResourceRequest` in TS `contracts/content.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceRequest {
    pub content: String,
    pub path: String,
}

fn key(request: &ResourceRequest) -> String {
    campaign_key(&request.content, &request.path)
}

/// Save provider rows owning the campaign-unit checkpoint.
fn campaign_entries<'a>(image: &'a SaveImage) -> Result<Vec<&'a ProviderCheckpoint>, String> {
    let (provider, schema, _) = CAMPAIGN_UNIT_CHECKPOINT;
    let entries: Vec<&ProviderCheckpoint> = image
        .providers
        .iter()
        .filter(|entry| entry.provider == provider || entry.schema == schema)
        .collect();
    if entries.len() > 1 {
        return Err("Duplicate campaign unit checkpoint".to_string());
    }
    let source = entity_provider(image);
    for entry in &entries {
        validate_save_provider_owner(entry, source).map_err(|error| match error {
            ProviderError::UnsupportedSession => {
                format!("Unsupported session checkpoint {}", entry.schema)
            }
            ProviderError::DifferentOwner => {
                format!("Saved provider {} has a different owner", entry.schema)
            }
            ProviderError::UnsupportedVersion => {
                format!("Unsupported saved provider version {}", entry.schema)
            }
        })?;
    }
    Ok(entries)
}

/// `image.recipe.map.entities.provider` in the `SaveImage` raw JSON.
fn entity_provider(image: &SaveImage) -> &str {
    image
        .raw
        .pointer("/recipe/map/entities/provider")
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// The map the save image is on
/// (`recipe.map.geometryContent` + `recipe.map.geometry.requestedPath`).
fn location(image: &SaveImage) -> Result<ResourceRequest, String> {
    let content = image
        .raw
        .pointer("/recipe/map/geometryContent")
        .and_then(Value::as_str)
        .ok_or_else(|| "Missing save map geometry content".to_string())?;
    let path = image
        .raw
        .pointer("/recipe/map/geometry/requestedPath")
        .and_then(Value::as_str)
        .ok_or_else(|| "Missing save map requested path".to_string())?;
    Ok(ResourceRequest {
        content: content.to_string(),
        path: path.to_string(),
    })
}

/// Keep the raw JSON providers in sync with the struct rows (the
/// envelope encoder reads `raw`).
fn sync_raw_providers(image: &mut SaveImage) {
    if let Value::Object(map) = &mut image.raw {
        map.insert(
            "providers".to_string(),
            Value::Array(
                image
                    .providers
                    .iter()
                    .map(|row| {
                        json!({
                            "provider": row.provider,
                            "schema": row.schema,
                            "version": row.version,
                            "bytes": bytes_json(&row.bytes),
                        })
                    })
                    .collect(),
            ),
        );
    }
}

/// The image without its campaign-unit row (`worldOnly` in TS).
fn world_only(image: &SaveImage) -> Result<SaveImage, String> {
    campaign_entries(image)?;
    let mut world = image.clone();
    world.providers.retain(|entry| entry.schema != CAMPAIGN_UNIT_CHECKPOINT.1);
    sync_raw_providers(&mut world);
    Ok(world)
}

fn worlds_get(worlds: &[(String, Vec<u8>)], map: &str) -> Option<Vec<u8>> {
    worlds
        .iter()
        .find(|(queued, _)| queued == map)
        .map(|(_, bytes)| bytes.clone())
}

fn worlds_set(worlds: &mut Vec<(String, Vec<u8>)>, map: String, bytes: Vec<u8>) {
    if let Some(entry) = worlds.iter_mut().find(|(queued, _)| *queued == map) {
        entry.1 = bytes;
    } else {
        worlds.push((map, bytes));
    }
}

fn worlds_delete(worlds: &mut Vec<(String, Vec<u8>)>, map: &str) {
    worlds.retain(|(queued, _)| queued != map);
}

/// A staged campaign transition (`CampaignUnitVisit` in TS).
/// Publish only after the destination world has been admitted
/// successfully via [`CampaignUnitVisit::commit`].
pub struct CampaignUnitVisit {
    pub restore: Option<SaveImage>,
    destination: ResourceRequest,
    worlds: Vec<(String, Vec<u8>)>,
    revision: u64,
}

impl CampaignUnitVisit {
    /// Commit the staged visit; fails when a later visit superseded it.
    pub fn commit(&mut self, unit: &mut CampaignUnit) -> Result<(), String> {
        if self.revision != unit.revision {
            return Err("Campaign visit was superseded".to_string());
        }
        unit.current = Some(self.destination.clone());
        unit.worlds = std::mem::take(&mut self.worlds);
        unit.revision += 1;
        Ok(())
    }
}

/// A unit owns departed worlds; the active world remains owned by the
/// simulation (`CampaignUnit` in TS).
#[derive(Clone, Debug, Default)]
pub struct CampaignUnit {
    current: Option<ResourceRequest>,
    worlds: Vec<(String, Vec<u8>)>,
    revision: u64,
}

impl CampaignUnit {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current(&self) -> Option<&ResourceRequest> {
        self.current.as_ref()
    }

    pub fn worlds_len(&self) -> usize {
        self.worlds.len()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Stage a transition to `destination`, parking the `departure`
    /// world and returning the previously parked destination world.
    pub fn stage(
        &self,
        destination: &ResourceRequest,
        new_unit: bool,
        departure: Option<&SaveImage>,
    ) -> Result<CampaignUnitVisit, String> {
        if let Some(departure) = departure {
            if let Some(current) = &self.current {
                if key(&location(departure)?) != key(current) {
                    return Err("Campaign departure does not match the active map".to_string());
                }
            }
        }
        let reset = new_unit
            || (self.current.as_ref().is_some_and(|current| {
                current.content != destination.content
            }));
        let mut worlds = if reset { Vec::new() } else { self.worlds.clone() };
        if !reset {
            if let Some(departure) = departure {
                let bytes = encode_image(&world_only(departure)?)
                    .map_err(|error| error.message.clone())?;
                worlds_set(&mut worlds, key(&location(departure)?), bytes);
            }
        }
        let saved = worlds_get(&worlds, &key(destination));
        let restore = saved
            .as_ref()
            .map(|bytes| decode_image(bytes).map_err(|error| error.message.clone()))
            .transpose()?;
        worlds_delete(&mut worlds, &key(destination));
        Ok(CampaignUnitVisit {
            restore,
            destination: destination.clone(),
            worlds,
            revision: self.revision,
        })
    }

    /// Checkpoint the unit (TS `checkpoint(current = this.current)`).
    pub fn checkpoint(&self) -> Result<ProviderCheckpoint, String> {
        self.checkpoint_with(self.current.clone())
    }

    /// Checkpoint with an explicit active map.
    pub fn checkpoint_with(
        &self,
        current: Option<ResourceRequest>,
    ) -> Result<ProviderCheckpoint, String> {
        let (provider, schema, version) = CAMPAIGN_UNIT_CHECKPOINT;
        let value = json!({
            "current": current.map(|request| json!({
                "content": request.content,
                "path": request.path,
            })),
            "worlds": self.worlds.iter().map(|(map, bytes)| json!({
                "map": map,
                "bytes": bytes_json(bytes),
            })).collect::<Vec<_>>(),
        });
        Ok(ProviderCheckpoint {
            provider: provider.to_string(),
            schema: schema.to_string(),
            version,
            bytes: encode_checkpoint_value(&value).map_err(|error| error.message.clone())?,
        })
    }

    /// Attach the unit checkpoint to a save image of the active world.
    pub fn attach(&self, image: &SaveImage) -> Result<SaveImage, String> {
        let current = location(image)?;
        let mut world = world_only(image)?;
        if let Some(active) = &self.current {
            if key(active) != key(&current) {
                return Err("Campaign save does not match the active map".to_string());
            }
        }
        world.providers.push(self.checkpoint_with(Some(current))?);
        sync_raw_providers(&mut world);
        Ok(world)
    }

    /// Restore the unit from a save image, validating the parked worlds.
    pub fn restore(&mut self, image: &SaveImage) -> Result<(), String> {
        let entries = campaign_entries(image)?;
        let checkpoint = entries.first();
        let mut current = Some(location(image)?);
        let mut worlds: Vec<(String, Vec<u8>)> = Vec::new();
        if let Some(row) = checkpoint {
            let value =
                decode_checkpoint_value(&row.bytes).map_err(|error| error.message.clone())?;
            let reader = SaveReader::with_path(&value, "campaign-unit");
            current = reader
                .field("current")
                .map_err(|error| error.message.clone())?
                .nullable(|entry| {
                    let content = entry.field("content")?.string()?;
                    if !is_content_id(&content) {
                        return entry.fail("expected a content identity");
                    }
                    Ok(ResourceRequest {
                        path: entry.field("path")?.string()?,
                        content,
                    })
                })
                .map_err(|error| error.message.clone())?;
            let active = current.clone().ok_or_else(|| {
                "Campaign checkpoint active map does not match its world".to_string()
            })?;
            if key(&active) != key(&location(image)?) {
                return Err("Campaign checkpoint active map does not match its world".to_string());
            }
            let queued = reader
                .field("worlds")
                .map_err(|error| error.message.clone())?
                .list(|value| {
                    Ok((
                        value.field("map")?.string()?,
                        value.field("bytes")?.bytes()?,
                    ))
                })
                .map_err(|error| error.message.clone())?;
            for entry in queued {
                let saved = decode_image(&entry.1).map_err(|error| error.message.clone())?;
                let map = location(&saved)?;
                if entry.0 != key(&map)
                    || map.content != active.content
                    || entry.0 == key(&active)
                    || worlds.iter().any(|(queued, _)| *queued == entry.0)
                    || !campaign_entries(&saved)?.is_empty()
                {
                    return Err("Invalid campaign unit world checkpoint".to_string());
                }
                worlds.push((entry.0.clone(), entry.1.clone()));
            }
        }
        self.current = current;
        self.worlds = worlds;
        self.revision += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_keys() {
        assert_eq!(campaign_path("maps/start.bsp"), "start");
        assert_eq!(campaign_path("start"), "start");
        assert_eq!(campaign_key("q1:base", "maps/start.bsp"), "q1:base/start");
    }
}
