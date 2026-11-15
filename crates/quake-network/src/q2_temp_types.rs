// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 temp-entity types.
//! Port of `Q2TempType` in
//! `src/network/q2/temp-types.ts` (q2proto_internal_protocol.h).

/// One temp-entity type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2TempType(pub i32);

/// Aliases for the enumeration.
impl Q2TempType {
    pub const TE_GUNSHOT: i32 = 0;
    pub const TE_BLOOD: i32 = 1;
    pub const TE_BLASTER: i32 = 2;
    pub const TE_RAILTRAIL: i32 = 3;
    pub const TE_SHOTGUN: i32 = 4;
    pub const TE_EXPLOSION1: i32 = 5;
    pub const TE_EXPLOSION2: i32 = 6;
    pub const TE_ROCKET_EXPLOSION: i32 = 7;
    pub const TE_GRENADE_EXPLOSION: i32 = 8;
    pub const TE_SPARKS: i32 = 9;
    pub const TE_SPLASH: i32 = 10;
    pub const TE_BUBBLETRAIL: i32 = 11;
    pub const TE_SCREEN_SPARKS: i32 = 12;
    pub const TE_SHIELD_SPARKS: i32 = 13;
    pub const TE_BULLET_SPARKS: i32 = 14;
    pub const TE_LASER_SPARKS: i32 = 15;
    pub const TE_PARASITE_ATTACK: i32 = 16;
    pub const TE_ROCKET_EXPLOSION_WATER: i32 = 17;
    pub const TE_GRENADE_EXPLOSION_WATER: i32 = 18;
    pub const TE_MEDIC_CABLE_ATTACK: i32 = 19;
    pub const TE_BFG_EXPLOSION: i32 = 20;
    pub const TE_BFG_BIGEXPLOSION: i32 = 21;
    pub const TE_BOSSTPORT: i32 = 22;
    pub const TE_BFG_LASER: i32 = 23;
    pub const TE_GRAPPLE_CABLE: i32 = 24;
    pub const TE_WELDING_SPARKS: i32 = 25;
    pub const TE_GREENBLOOD: i32 = 26;
    pub const TE_BLUEHYPERBLASTER: i32 = 27;
    pub const TE_PLASMA_EXPLOSION: i32 = 28;
    pub const TE_TUNNEL_SPARKS: i32 = 29;
    pub const TE_BLASTER2: i32 = 30;
    pub const TE_RAILTRAIL2: i32 = 31;
    pub const TE_FLAME: i32 = 32;
    pub const TE_LIGHTNING: i32 = 33;
    pub const TE_DEBUGTRAIL: i32 = 34;
    pub const TE_PLAIN_EXPLOSION: i32 = 35;
    pub const TE_FLASHLIGHT: i32 = 36;
    pub const TE_FORCEWALL: i32 = 37;
    pub const TE_HEATBEAM: i32 = 38;
    pub const TE_MONSTER_HEATBEAM: i32 = 39;
    pub const TE_STEAM: i32 = 40;
    pub const TE_BUBBLETRAIL2: i32 = 41;
    pub const TE_MOREBLOOD: i32 = 42;
    pub const TE_HEATBEAM_SPARKS: i32 = 43;
    pub const TE_HEATBEAM_STEAM: i32 = 44;
    pub const TE_CHAINFIST_SMOKE: i32 = 45;
    pub const TE_ELECTRIC_SPARKS: i32 = 46;
    pub const TE_TRACKER_EXPLOSION: i32 = 47;
    pub const TE_TELEPORT_EFFECT: i32 = 48;
    pub const TE_DBALL_GOAL: i32 = 49;
    pub const TE_WIDOWBEAMOUT: i32 = 50;
    pub const TE_NUKEBLAST: i32 = 51;
    pub const TE_WIDOWSPLASH: i32 = 52;
    pub const TE_EXPLOSION1_BIG: i32 = 53;
    pub const TE_EXPLOSION1_NP: i32 = 54;
    pub const TE_FLECHETTE: i32 = 55;
    pub const TE_BLUEHYPERBLASTER_2: i32 = 56;
    pub const TE_BFG_ZAP: i32 = 57;
    pub const TE_BERSERK_SLAM: i32 = 58;
    pub const TE_GRAPPLE_CABLE_2: i32 = 59;
    pub const TE_POWER_SPLASH: i32 = 60;
    pub const TE_LIGHTNING_BEAM: i32 = 61;
    pub const TE_EXPLOSION1_NL: i32 = 62;
    pub const TE_EXPLOSION2_NL: i32 = 63;
    pub const TE_Q2PRO_DAMAGE_DEALT: i32 = 128;
    pub const TE_NUM_ENTITIES: i32 = 129;
}

#[cfg(test)]
mod q2_temp_types_tests {
    use super::*;

    #[test]
    fn enumeration() {
        assert_eq!(Q2TempType::TE_GUNSHOT, 0);
        assert_eq!(Q2TempType::TE_BFG_LASER, 23);
        assert_eq!(Q2TempType::TE_EXPLOSION2_NL, 63);
        assert_eq!(Q2TempType::TE_Q2PRO_DAMAGE_DEALT, 128);
        assert_eq!(Q2TempType::TE_NUM_ENTITIES, 129);
        assert_eq!(Q2TempType(33).0, Q2TempType::TE_LIGHTNING);
    }
}
