// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 equipment presentation profile.
//! Port of `src/content/q3/equipment/cgame-weapon-hud.ts`:
//! the two qualified cgame profiles and their digests.

/// HUD status regions.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusRegion {
    pub entry: i32,
    pub decision: i32,
    pub taken: bool,
    pub ammo: Vec<(i32, i32)>,
}

/// HUD status.
#[derive(Clone, Debug, PartialEq)]
pub enum HudStatus {
    Functions(Vec<i32>),
    Regions(Vec<StatusRegion>),
}

/// Held-weapon presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HudHeld {
    pub entry: i32,
    pub gun: i32,
    pub parent_argument: i32,
    pub state_argument: i32,
    pub entity_argument: i32,
    pub entity_number_offset: i32,
}

/// `QvmEquipmentPresentationProfile`.
#[derive(Clone, Debug, PartialEq)]
pub struct EquipmentPresentance {
    pub hud: i32,
    pub warning_entry: i32,
    pub warning_state: i32,
    pub warning_states: (i32, i32, i32),
    pub status: HudStatus,
    pub held: HudHeld,
    pub view_entry: i32,
    pub view_decision: i32,
    pub view_taken: bool,
}

/// `q3EquipmentPresentationProfile`: stock cgame.
pub fn stock_presentation() -> EquipmentPresentance {
    EquipmentPresentance {
        hud: 108261,
        warning_entry: 22881,
        warning_state: 1084512,
        warning_states: (0, 1, 2),
        status: HudStatus::Functions(vec![24534, 24736]),
        held: HudHeld {
            entry: 106742,
            gun: 28,
            parent_argument: 0,
            state_argument: 1,
            entity_argument: 2,
            entity_number_offset: 0,
        },
        view_entry: 107738,
        view_decision: 107828,
        view_taken: true,
    }
}

/// `q3EquipmentPresentationProfile`: second qualified cgame.
pub fn alternate_presentation() -> EquipmentPresentance {
    EquipmentPresentance {
        hud: 106815,
        warning_entry: 26123,
        warning_state: 1012656,
        warning_states: (0, 1, 2),
        status: HudStatus::Regions(vec![
            StatusRegion {
                entry: 10083,
                decision: 10087,
                taken: true,
                ammo: vec![(10141, 10228), (10402, 10525)],
            },
            StatusRegion {
                entry: 13793,
                decision: 13797,
                taken: true,
                ammo: vec![(14011, 14098), (14833, 14960)],
            },
        ]),
        held: HudHeld {
            entry: 103468,
            gun: 184,
            parent_argument: 0,
            state_argument: 1,
            entity_argument: 2,
            entity_number_offset: 0,
        },
        view_entry: 105885,
        view_decision: 105975,
        view_taken: true,
    }
}

/// Qualified cgame digests.
pub const STOCK_CGAME_DIGEST: &str =
    "sha256:a4744482c9b93852cc71f4d7ce03b3e4337e5d89844d27d272c2c16d74df07fa";
pub const ALTERNATE_CGAME_DIGEST: &str =
    "sha256:14858804fb98609ed8b3b3c3b825f0a7cb544063f7e43735c884cd5e4a51157c";

/// `q3EquipmentPresentationProfile`: cgame role only.
pub fn equipment_presentation(role: &str, digest: &str) -> Option<EquipmentPresentance> {
    if role != "cgame" {
        return None;
    }
    match digest {
        STOCK_CGAME_DIGEST => Some(stock_presentation()),
        ALTERNATE_CGAME_DIGEST => Some(alternate_presentation()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_profiles() {
        assert_eq!(STOCK_CGAME_DIGEST.len(), 71);
        let stock = stock_presentation();
        assert_eq!(stock.hud, 108261);
        match &stock.status {
            HudStatus::Functions(entries) => assert_eq!(entries.len(), 2),
            _ => unreachable!(),
        }
        let alternate = alternate_presentation();
        match &alternate.status {
            HudStatus::Regions(regions) => assert_eq!(regions.len(), 2),
            _ => unreachable!(),
        }
        assert!(equipment_presentation("cgame", STOCK_CGAME_DIGEST).is_some());
        assert!(equipment_presentation("qagame", STOCK_CGAME_DIGEST).is_none());
        assert!(equipment_presentation("cgame", "other").is_none());
    }
}
