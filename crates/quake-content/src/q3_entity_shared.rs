// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 entity-shared flags. Pure core of
//! `src/content/q3/base/shared/entity-shared.ts`: server entity flag bits.

pub const NOCLIENT: i32 = 1;
pub const CLIENTMASK: i32 = 2;
pub const BOT: i32 = 8;
pub const BROADCAST: i32 = 32;
pub const PORTAL: i32 = 64;
pub const USE_CURRENT_ORIGIN: i32 = 128;
pub const SINGLECLIENT: i32 = 256;
pub const NOSERVERINFO: i32 = 512;
pub const NOTSINGLECLIENT: i32 = 2048;

// ---------------------------------------------------------------------------
// Live layer: EntityShared full interface over a body binding.
// Ports `src/content/q3/base/shared/entity-shared.ts` (`EntityShared`).
// The TS `EntityBodyBinding` forwards to the shared authority; in Rust the
// backing store is the `GameEntity` record + link set in `game_state`.
// This module provides the pure metadata part (flags, bounds, origins)
// without needing the authority copy, so it can be tested without the world.
// ---------------------------------------------------------------------------

/// Collision model (mirrors `EntityCollisionModel`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EntityCollisionModel {
    Inline(i32),
    Box,
    Capsule,
}

impl Default for EntityCollisionModel {
    fn default() -> Self {
        EntityCollisionModel::Box
    }
}

/// Mutable body stored behind `EntityShared` (mirrors `BodyState` slice).
#[derive(Clone, Debug, PartialEq)]
pub struct EntityBody {
    pub origin: quake_contracts::math::Vec3,
    pub angles: quake_contracts::math::Vec3,
    pub mins: quake_contracts::math::Vec3,
    pub maxs: quake_contracts::math::Vec3,
    pub abs_mins: quake_contracts::math::Vec3,
    pub abs_maxs: quake_contracts::math::Vec3,
    pub link_count: i32,
    pub linked: bool,
}

impl Default for EntityBody {
    fn default() -> Self {
        Self {
            origin: quake_contracts::math::Vec3::default(),
            angles: quake_contracts::math::Vec3::default(),
            mins: quake_contracts::math::Vec3::default(),
            maxs: quake_contracts::math::Vec3::default(),
            abs_mins: quake_contracts::math::Vec3::default(),
            abs_maxs: quake_contracts::math::Vec3::default(),
            link_count: 0,
            linked: false,
        }
    }
}

/// `EntityShared` private save slice (`capturePrivateState` return).
#[derive(Clone, Debug, PartialEq)]
pub struct EntityPrivateState {
    pub previous_link_count: i32,
    pub previous_linked: bool,
    pub abs_min_override: Option<quake_contracts::math::Vec3>,
    pub abs_max_override: Option<quake_contracts::math::Vec3>,
}

/// `EntityShared` live struct. `svFlags`/`singleClient`/`contents`/
 /// `ownerNum`/`model` are plain fields; `mins`/`maxs`/`currentOrigin`/
/// `currentAngles`/`absmin`/`absmax`/`linked`/`linkcount` forward to the
/// backing `EntityBody` with the temporary-origin view and abs overrides.
#[derive(Clone, Debug)]
pub struct EntityShared {
    pub sv_flags: i32,
    pub single_client: i32,
    pub model: EntityCollisionModel,
    pub contents: i32,
    pub owner_num: i32,
    body: EntityBody,
    previous_link: Option<(i32, bool)>,
    current_origin_view: Option<quake_contracts::math::Vec3>,
    abs_min_override: Option<quake_contracts::math::Vec3>,
    abs_max_override: Option<quake_contracts::math::Vec3>,
}

impl EntityShared {
    pub fn new(body: EntityBody) -> Self {
        Self {
            sv_flags: 0,
            single_client: 0,
            model: EntityCollisionModel::Box,
            contents: 0,
            owner_num: 0,
            body,
            previous_link: None,
            current_origin_view: None,
            abs_min_override: None,
            abs_max_override: None,
        }
    }

    pub fn body(&self) -> &EntityBody {
        &self.body
    }

    pub fn body_mut(&mut self) -> &mut EntityBody {
        &mut self.body
    }

    /// `linked` getter.
    pub fn linked(&self) -> bool {
        self.body.linked
    }

    /// `captureLink()`: remember the current link if any.
    pub fn capture_link(&mut self) {
        if self.body.linked {
            self.previous_link = Some((self.body.link_count, true));
        }
    }

    /// `linkcount` getter: live count, else previous, else 0.
    pub fn link_count(&self) -> i32 {
        if self.body.linked {
            self.body.link_count
        } else if let Some((count, _)) = self.previous_link {
            count
        } else {
            0
        }
    }

    pub fn mins(&self) -> quake_contracts::math::Vec3 {
        self.body.mins
    }

    pub fn set_mins(&mut self, value: quake_contracts::math::Vec3) {
        self.body.mins = value;
    }

    pub fn maxs(&self) -> quake_contracts::math::Vec3 {
        self.body.maxs
    }

    pub fn set_maxs(&mut self, value: quake_contracts::math::Vec3) {
        self.body.maxs = value;
    }

    /// `currentOrigin` with the temporary-view override.
    pub fn current_origin(&self) -> quake_contracts::math::Vec3 {
        self.current_origin_view.unwrap_or(self.body.origin)
    }

    pub fn set_current_origin(&mut self, value: quake_contracts::math::Vec3) {
        self.body.origin = value;
        if self.current_origin_view.is_some() {
            self.current_origin_view = Some(value);
        }
    }

    /// `withCurrentOrigin` scoped override.
    pub fn with_current_origin<R>(&mut self, origin: quake_contracts::math::Vec3, call: impl FnOnce(&mut Self) -> R) -> R {
        let previous = self.current_origin_view.take();
        self.current_origin_view = Some(origin);
        let result = call(self);
        self.current_origin_view = previous;
        result
    }

    pub fn current_angles(&self) -> quake_contracts::math::Vec3 {
        self.body.angles
    }

    pub fn set_current_angles(&mut self, value: quake_contracts::math::Vec3) {
        self.body.angles = value;
    }

    pub fn set_absmin(&mut self, value: quake_contracts::math::Vec3) {
        self.abs_min_override = Some(value);
    }

    pub fn set_absmax(&mut self, value: quake_contracts::math::Vec3) {
        self.abs_max_override = Some(value);
    }

    pub fn absmin(&self) -> quake_contracts::math::Vec3 {
        if let Some(v) = self.abs_min_override {
            return v;
        }
        if self.body.linked {
            return self.body.abs_mins;
        }
        if let Some(_) = self.previous_link {
            return self.body.abs_mins;
        }
        quake_contracts::math::Vec3::default()
    }

    pub fn absmax(&self) -> quake_contracts::math::Vec3 {
        if let Some(v) = self.abs_max_override {
            return v;
        }
        if self.body.linked {
            return self.body.abs_maxs;
        }
        if let Some(_) = self.previous_link {
            return self.body.abs_maxs;
        }
        quake_contracts::math::Vec3::default()
    }

    pub fn capture_private_state(&self) -> Result<EntityPrivateState, String> {
        if self.current_origin_view.is_some() {
            return Err("Cannot save inside a Q3 temporary origin view".to_string());
        }
        Ok(EntityPrivateState {
            previous_link_count: self.previous_link.map(|(c, _)| c).unwrap_or(0),
            previous_linked: self.previous_link.is_some(),
            abs_min_override: self.abs_min_override,
            abs_max_override: self.abs_max_override,
        })
    }

    pub fn restore_private_state(&mut self, state: EntityPrivateState) -> Result<(), String> {
        if self.current_origin_view.is_some() {
            return Err("Cannot restore inside a Q3 temporary origin view".to_string());
        }
        self.previous_link = if state.previous_linked {
            Some((state.previous_link_count, true))
        } else {
            None
        };
        self.abs_min_override = state.abs_min_override;
        self.abs_max_override = state.abs_max_override;
        Ok(())
    }

    pub fn clear_bounds_overrides(&mut self) {
        self.abs_min_override = None;
        self.abs_max_override = None;
    }
}

#[cfg(test)]
mod q3_entity_shared_tests {
    use super::*;

    #[test]
    fn flags() {
        assert_eq!(NOCLIENT, 1);
        assert_eq!(CLIENTMASK, 2);
        assert_eq!(BOT, 8);
        assert_eq!(BROADCAST, 32);
        assert_eq!(PORTAL, 64);
        assert_eq!(USE_CURRENT_ORIGIN, 128);
        assert_eq!(SINGLECLIENT, 256);
        assert_eq!(NOSERVERINFO, 512);
        assert_eq!(NOTSINGLECLIENT, 2048);
        // Bits are all distinct powers of two.
        let bits = [
            NOCLIENT,
            CLIENTMASK,
            BOT,
            BROADCAST,
            PORTAL,
            USE_CURRENT_ORIGIN,
            SINGLECLIENT,
            NOSERVERINFO,
            NOTSINGLECLIENT,
        ];
        for (index, bit) in bits.iter().enumerate() {
            for other in bits.iter().skip(index + 1) {
                assert_ne!(bit & other, *bit);
            }
        }
    }
}
