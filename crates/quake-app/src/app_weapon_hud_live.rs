// NEEDS-LIB-REGISTRATION: pub mod app_weapon_hud_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon HUD asset live layer.
//! Port of `src/app/bootstrap/weapon-hud.ts` (`ApplicationWeaponHudAssets`):
//! pending-load dedupe keys, picture/aspect caches, and the
//! `prepare` icon selection. Decoding (`decodeQpic` / `decodeWad` /
//! texture upload) and provider mounts stay host-bound behind
//! [`WeaponHudHost`]; icon keys, aspect defaults, and cached
//! refresh semantics live here and reuse the [`crate::scores`]
//! aspect kernels.

use std::collections::HashMap;

use quake_contracts::content::GameFamily;
use quake_contracts::ui::WeaponHudIcon;

use crate::scores;

/// `weapon-hud:<key>` resource prefix in TS.
pub const RESOURCE_PREFIX: &str = "resource:weapon-hud:";

/// Pending-load key for an icon (`{content}/{name}` for shaders,
/// `{content}/{path}/{lump}` for WAD pictures).
pub fn icon_key(icon: &WeaponHudIcon) -> String {
    match icon {
        WeaponHudIcon::Shader { content, name } => scores::shader_icon_key(content, name),
        WeaponHudIcon::WadPicture { resource, lump } => {
            scores::resource_icon_key(&resource.content, &resource.path, true, lump)
        }
        WeaponHudIcon::Image { resource } => {
            scores::resource_icon_key(&resource.content, &resource.path, false, "")
        }
    }
}

/// Resource id for an icon key.
pub fn icon_resource(key: &str) -> String {
    format!("{RESOURCE_PREFIX}{key}")
}

/// Image aspect (`width / height`), default 1 when unknown.
pub fn image_aspect(width: f64, height: f64) -> f64 {
    if height == 0.0 {
        return scores::ASPECT_DEFAULT;
    }
    scores::image_aspect(width, height)
}

/// Host seam for provider families and picture loading. The host
/// owns mounts, palettes, and texture upload; failures propagate as
/// `Err` and evict the pending key (TS `cacheEvictingRejection`).
pub trait WeaponHudHost {
    fn provider_family(&self, content: &str) -> Result<GameFamily, String>;
    /// Load one icon picture, returning its logical aspect when the
    /// texture path records one (`width / height`).
    fn load_picture(&mut self, icon: &WeaponHudIcon, key: &str) -> Result<Option<f64>, String>;
}

/// `ApplicationWeaponHudAssets` cache state.
#[derive(Clone, Debug, Default)]
pub struct ApplicationWeaponHudAssets {
    pending: HashMap<String, String>,
    aspects: HashMap<String, f64>,
}

impl ApplicationWeaponHudAssets {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pending_keys(&self) -> Vec<String> {
        self.pending.keys().cloned().collect()
    }

    pub fn aspect_of(&self, resource: &str) -> Option<f64> {
        self.aspects.get(resource).copied()
    }

    pub fn aspect_or_default(&self, resource: Option<&str>) -> f64 {
        resource
            .and_then(|id| self.aspect_of(id))
            .unwrap_or(scores::ASPECT_DEFAULT)
    }

    /// `load` in TS: dedupe by key, then load and cache the aspect.
    pub fn load(
        &mut self,
        icon: &WeaponHudIcon,
        host: &mut impl WeaponHudHost,
    ) -> Result<String, String> {
        let key = icon_key(icon);
        if let Some(existing) = self.pending.get(&key) {
            return Ok(existing.clone());
        }
        let resource = icon_resource(&key);
        match host.load_picture(icon, &key) {
            Ok(aspect) => {
                self.pending.insert(key, resource.clone());
                if let Some(aspect) = aspect {
                    self.aspects.insert(resource.clone(), aspect);
                }
                Ok(resource)
            }
            Err(error) => {
                self.pending.remove(&key);
                Err(error)
            }
        }
    }

    /// `prepare` in TS: icons are the selected weapon (or weapon)
    /// plus ammo; `None` icons load nothing.
    pub fn prepare_icons(
        &mut self,
        weapon: Option<&WeaponHudIcon>,
        selected_weapon: Option<&WeaponHudIcon>,
        ammo: Option<&WeaponHudIcon>,
        host: &mut impl WeaponHudHost,
    ) -> Result<(Option<String>, Option<String>), String> {
        let weapon_icon = selected_weapon.or(weapon);
        let weapon_id = match weapon_icon {
            Some(icon) => Some(self.load(icon, host)?),
            None => None,
        };
        let ammo_id = match ammo {
            Some(icon) => Some(self.load(icon, host)?),
            None => None,
        };
        Ok((weapon_id, ammo_id))
    }

    /// `prepareImageRefresh` commit in TS: fold staged aspects into
    /// the live cache (caller stages then commits).
    pub fn commit_refresh(&mut self, staged: HashMap<String, f64>) {
        for (id, aspect) in staged {
            self.aspects.insert(id, aspect);
        }
    }
}
