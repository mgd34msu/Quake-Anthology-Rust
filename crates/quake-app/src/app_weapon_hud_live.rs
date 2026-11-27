// NEEDS-LIB-REGISTRATION: pub mod app_weapon_hud_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon HUD asset live layer.
//! Port of `src/app/bootstrap/weapon-hud.ts` (`ApplicationWeaponHudAssets`):
//! pending-load dedupe keys, picture/aspect caches, retained texture
//! icons with staged image refresh, and the `prepare` icon selection.
//! Decoding (`decodeQpic` / `decodeWad` / texture upload) and provider
//! mounts stay host-bound behind [`WeaponHudHost`]; icon keys,
//! aspect defaults, and cached refresh semantics live here and reuse
//! the [`crate::scores`] aspect kernels. The host reports the loaded
//! picture's image aspect (`width / height`) for every branch; the
//! shader / Q1 / texture branch itself is classified here from the
//! provider family, matching TS `loadIcon`, so retained texture icons
//! (and image refresh) cover only the texture branch while aspects
//! are recorded for every loaded icon (TS `aspect` reads logical
//! aspects first, then picture dimensions).

use std::collections::HashMap;

use quake_content::catalog_products::InstalledCatalog;
use quake_contracts::content::{GameFamily, ResourceRequest};
use quake_contracts::ui::{WeaponHudIcon, WeaponHudStatus};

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
    /// Load one icon picture, returning the picture's image aspect
    /// (`width / height`) when known. For shader and Q1 pictures this
    /// feeds the picture-dimension leg of TS `aspect`; for texture
    /// loads it is the logical aspect. `None` leaves the aspect at
    /// the default, matching a loaded picture with no usable stage.
    fn load_picture(&mut self, icon: &WeaponHudIcon, key: &str) -> Result<Option<f64>, String>;
}

/// Whether an icon takes the texture branch of TS `loadIcon`
/// (not a shader, and not the Q1 family). Only this branch retains
/// the icon for image refresh (`textureIcons.set`).
fn is_texture_branch(icon: &WeaponHudIcon, host: &impl WeaponHudHost) -> Result<bool, String> {
    match icon {
        WeaponHudIcon::Shader { .. } => Ok(false),
        WeaponHudIcon::WadPicture { resource, .. } => {
            Ok(host.provider_family(&resource.content)? != GameFamily::Q1)
        }
        WeaponHudIcon::Image { resource } => {
            Ok(host.provider_family(&resource.content)? != GameFamily::Q1)
        }
    }
}

/// `ApplicationWeaponHudAssets` cache state.
#[derive(Clone, Debug, Default)]
pub struct ApplicationWeaponHudAssets {
    pending: HashMap<String, String>,
    aspects: HashMap<String, f64>,
    texture_icons: HashMap<String, WeaponHudIcon>,
}

impl ApplicationWeaponHudAssets {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pending_keys(&self) -> Vec<String> {
        self.pending.keys().cloned().collect()
    }

    /// Keys of icons retained for image refresh (`textureIcons` in
    /// TS: only texture loads record an icon), sorted for
    /// deterministic refresh order.
    pub fn texture_icon_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.texture_icons.keys().cloned().collect();
        keys.sort();
        keys
    }

    pub fn aspect_of(&self, resource: &str) -> Option<f64> {
        self.aspects.get(resource).copied()
    }

    pub fn aspect_or_default(&self, resource: Option<&str>) -> f64 {
        resource
            .and_then(|id| self.aspect_of(id))
            .unwrap_or(scores::ASPECT_DEFAULT)
    }

    /// `load` in TS: dedupe by key, resolve the provider, then run
    /// the branch (`loadIcon`): shader, Q1, or texture. Every branch
    /// caches the picture aspect when the host reports one (TS
    /// `aspect` reads logical aspects, then picture dimensions);
    /// only the texture branch retains the icon for refresh.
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
        let texture_branch = is_texture_branch(icon, host)?;
        match host.load_picture(icon, &key) {
            Ok(aspect) => {
                self.pending.insert(key.clone(), resource.clone());
                if let Some(aspect) = aspect {
                    self.aspects.insert(resource.clone(), aspect);
                }
                if texture_branch {
                    self.texture_icons.insert(key, icon.clone());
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

    /// `prepare` in TS: resolve the status icons through the
    /// installed catalog (`weaponHudIcons` with the product
    /// expectation for `status.source.content`) and load the
    /// selected weapon (or weapon) plus ammo. A missing status, or
    /// a status with no icons for its item, loads nothing. The
    /// catalog arms live in `quake-content` (`weapon_hud` /
    /// `catalog_products`); this entry only wires them to `load`.
    pub fn prepare_status(
        &mut self,
        status: Option<&WeaponHudStatus>,
        catalog: &InstalledCatalog,
        host: &mut impl WeaponHudHost,
    ) -> Result<(Option<String>, Option<String>), String> {
        let status = match status {
            Some(status) => status,
            None => return Ok((None, None)),
        };
        let product = catalog.require(&status.source.content)?;
        let expectation = quake_content::weapon_hud::ProductExpectation {
            family: product.family.clone(),
            campaign: product.campaign.clone(),
            edition: product.edition.clone(),
        };
        let icons = match quake_content::weapon_hud::weapon_hud_icons(&expectation, &status.item) {
            Some(icons) => icons,
            None => return Ok((None, None)),
        };
        let content = status.source.content.clone();
        let convert = |icon: &quake_content::weapon_hud::WeaponHudIcon| -> WeaponHudIcon {
            let resource = ResourceRequest {
                content: content.clone(),
                path: icon.path.clone(),
            };
            match icon.kind.as_str() {
                "shader" => WeaponHudIcon::Shader {
                    content: content.clone(),
                    name: icon.name.clone().unwrap_or_default(),
                },
                "wad-picture" => WeaponHudIcon::WadPicture {
                    resource,
                    lump: icon.lump.clone().unwrap_or_default(),
                },
                _ => WeaponHudIcon::Image { resource },
            }
        };
        let weapon = icons.weapon.as_ref().map(&convert);
        let selected_weapon = icons.selected_weapon.as_ref().map(&convert);
        let ammo = icons.ammo.as_ref().map(&convert);
        self.prepare_icons(
            weapon.as_ref(),
            selected_weapon.as_ref(),
            ammo.as_ref(),
            host,
        )
    }

    /// `prepareImageRefresh` staging in TS: reload every retained
    /// texture icon into a staged map without touching the live
    /// caches. A failed reload aborts staging, so nothing is
    /// committed partially (TS `prepareImageRefresh` likewise throws
    /// before returning its commit closure). The caller commits the
    /// staged map with [`Self::commit_refresh`].
    pub fn prepare_image_refresh(
        &self,
        host: &mut impl WeaponHudHost,
    ) -> Result<HashMap<String, f64>, String> {
        let mut staged = HashMap::new();
        for key in self.texture_icon_keys() {
            let icon = &self.texture_icons[&key];
            if let Some(aspect) = host.load_picture(icon, &key)? {
                staged.insert(icon_resource(&key), aspect);
            }
        }
        Ok(staged)
    }

    /// `prepareImageRefresh` commit in TS: fold staged aspects into
    /// the live cache (caller stages then commits).
    pub fn commit_refresh(&mut self, staged: HashMap<String, f64>) {
        for (id, aspect) in staged {
            self.aspects.insert(id, aspect);
        }
    }
}
