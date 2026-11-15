// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q3_weapon_profile;` to lib.rs (orchestrator step).
//! Q3 primary weapon profile.
//! Port of `src/content/q3/equipment/weapon-profile.ts`
//! (`q3PrimaryWeaponProfile`): the Threewave PM_Weapon attack
//! decision runs after its original cooldown and change traversal.
//! Gated on the Threewave grapple digest.

use crate::q3_grapple_profile::THREEWAVE_GRAPPLE_DIGEST;

/// Guest weapon selection input (`Q3GuestWeapon` in
/// `src/content/q3/guest-items.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestWeapon {
    pub weapon: i32,
    pub item: String,
}

/// One selectable weapon (`stage.selection.values`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionValue {
    pub value: i32,
    pub item: String,
}

/// Equipment movement tuple (`equipmentMovement`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BodyTrace {
    pub callback: i32,
    pub mask: i32,
}

/// Locomotion entry/join (`equipmentMovement.locomotion`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Join {
    pub entry: i32,
    pub join: i32,
}

/// Equipment movement (`equipmentMovement`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EquipmentMovement {
    pub move_: i32,
    pub slice: i32,
    pub duck: i32,
    pub movement_global: i32,
    pub locomotion: Join,
    pub mins: i32,
    pub maxs: i32,
    pub body_trace: BodyTrace,
}

/// Spawn availability (`availability`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Availability {
    pub movement_type: i32,
    pub excluded: Vec<i32>,
    pub health: i32,
    pub team: i32,
    pub spectator_team: i32,
    pub flags: i32,
    pub respawn_flag: i32,
}

/// Powerup stats (`powerups`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerupStats {
    pub quad: i32,
    pub haste: i32,
    pub flight: i32,
}

/// Torso animation (`torsoAnimation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TorsoAnimation {
    pub entry: i32,
    pub attack: i32,
    pub melee: i32,
}

/// Water level (`waterLevel`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaterLevel {
    pub entity_offset: i32,
    pub movement_offset: i32,
}

/// A client-record field reference (`field` helper).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientField {
    pub record: &'static str,
    pub offset: i32,
}

fn client_field(offset: i32) -> ClientField {
    ClientField { record: "client", offset }
}

/// One settled comparison (`stage.settled`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettledCheck {
    pub field: ClientField,
    pub mask: Option<i32>,
    pub comparison: &'static str,
    pub value: i32,
}

/// Region with optional input/result (`delay`, `teleport` fields).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub entry: i32,
    pub join: i32,
    pub inputs: Vec<i32>,
    pub result: Option<i32>,
}

/// Drop callback (`drop`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drop {
    pub entry: i32,
    pub argument: i32,
    pub weapon: i32,
    pub ammo: i32,
    pub region: Join,
}

/// Give callback (`give`, including the named-weapon lookup).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Give {
    pub entry: i32,
    pub argument: i32,
    pub weapons: i32,
    pub ammo: i32,
    pub named_entry: i32,
    pub named_join: i32,
    pub named_name: i32,
    pub named_item: i32,
}

/// Damage factor (`damageFactor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageFactor {
    pub entry: i32,
    pub result: i32,
    pub stop: Join,
}

/// Equipment context (`equipmentContexts` entries).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquipmentContext {
    pub provider: &'static str,
    pub item: Option<&'static str>,
}

/// Delay (`delay`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delay {
    pub entry: i32,
    pub join: i32,
    pub inputs: Vec<i32>,
    pub result: i32,
}

/// Delay player (`delayPlayer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DelayPlayer {
    pub movement_global: i32,
    pub player_offset: i32,
}

/// Teleport (`teleport`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Teleport {
    pub entry: i32,
    pub region: Region,
    pub objectives: Region,
    pub spawn: i32,
    pub view: i32,
}

/// Dispatcher actor pointer (`stage.dispatcher.actor`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DispatcherActor {
    pub record: &'static str,
    pub address: i32,
    pub indirections: Vec<i32>,
    pub offset: i32,
}

/// Dispatcher (`stage.dispatcher`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dispatcher {
    pub entry: i32,
    pub actor: DispatcherActor,
}

/// Stage predicate (`stage.predicates`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Predicate {
    pub instruction: i32,
    pub unselected: bool,
}

/// Stage selection (`stage.selection`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub field: ClientField,
    pub values: Vec<SelectionValue>,
}

/// Stage request (`stage.request`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub entry: i32,
    pub argument: i32,
    pub accepted: Vec<SettledCheck>,
}

/// Stage (`stage`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage {
    pub dispatcher: Dispatcher,
    pub predicates: Vec<Predicate>,
    pub settled: Vec<SettledCheck>,
    pub selection: Selection,
    pub request: Request,
}

/// One match team (`match.teams`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchTeam {
    pub source: Option<&'static str>,
    pub team: Option<&'static str>,
    pub arguments: Vec<&'static str>,
}

/// Match (`match`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub score: i32,
    pub teams: Vec<MatchTeam>,
}

/// Module identity passed through from the artifact
/// (`module: artifact.module`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleView {
    pub digest: String,
    pub artifact_path: String,
}

/// The full `QvmPrimaryWeaponProfile` value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3PrimaryWeaponProfile {
    pub match_: Match,
    pub module: ModuleView,
    pub abi_profile: &'static str,
    pub entity_stride: i32,
    pub client_stride: i32,
    pub client_pointer: i32,
    pub max_health: i32,
    pub persistent_max_health: i32,
    pub equipment_movement: EquipmentMovement,
    pub availability: Availability,
    pub powerups: PowerupStats,
    pub torso_animation: TorsoAnimation,
    pub water_level: WaterLevel,
    pub drop: Drop,
    pub give: Give,
    pub damage_factor: DamageFactor,
    pub equipment_contexts: Vec<EquipmentContext>,
    pub delay: Delay,
    pub delay_player: DelayPlayer,
    pub teleport: Teleport,
    pub stage: Stage,
}

/// `q3PrimaryWeaponProfile`: gated on the Threewave grapple digest;
/// any other artifact digest yields `None`.
pub fn q3_primary_weapon_profile(
    module_digest: &str,
    module_artifact_path: &str,
    weapons: &[GuestWeapon],
) -> Option<Q3PrimaryWeaponProfile> {
    if module_digest != THREEWAVE_GRAPPLE_DIGEST {
        return None;
    }
    let selection_values: Vec<SelectionValue> = weapons
        .iter()
        .map(|weapon| SelectionValue { value: weapon.weapon, item: weapon.item.clone() })
        .collect();
    Some(Q3PrimaryWeaponProfile {
        match_: Match {
            score: 248,
            teams: vec![
                MatchTeam { source: Some("q3:1"), team: Some("team:red"), arguments: vec!["team", "red"] },
                MatchTeam { source: Some("q3:2"), team: Some("team:blue"), arguments: vec!["team", "blue"] },
                MatchTeam { source: None, team: None, arguments: vec!["team", "free"] },
            ],
        },
        module: ModuleView { digest: module_digest.to_string(), artifact_path: module_artifact_path.to_string() },
        abi_profile: "q3-modern",
        entity_stride: 876,
        client_stride: 944,
        client_pointer: 516,
        max_health: 220,
        persistent_max_health: 548,
        equipment_movement: EquipmentMovement {
            move_: 35535,
            slice: 34707,
            duck: 32561,
            movement_global: 1091860,
            locomotion: Join { entry: 35397, join: 35503 },
            mins: 180,
            maxs: 192,
            body_trace: BodyTrace { callback: 224, mask: 28 },
        },
        availability: Availability {
            movement_type: 4,
            excluded: vec![1, 2, 4, 7, 8],
            health: 184,
            team: 260,
            spectator_team: 3,
            flags: 12,
            respawn_flag: 512,
        },
        powerups: PowerupStats { quad: 312, haste: 320, flight: 332 },
        torso_animation: TorsoAnimation { entry: 27646, attack: 7, melee: 8 },
        water_level: WaterLevel { entity_offset: 788, movement_offset: 208 },
        drop: Drop { entry: 158347, argument: 0, weapon: 192, ammo: 376, region: Join { entry: 158571, join: 158674 } },
        give: Give {
            entry: 139391,
            argument: 0,
            weapons: 139524,
            ammo: 139574,
            named_entry: 139936,
            named_join: 139947,
            named_name: 24,
            named_item: 36,
        },
        damage_factor: DamageFactor { entry: 217003, result: 1616724, stop: Join { entry: 217081, join: 217113 } },
        equipment_contexts: vec![EquipmentContext { provider: "q2:equipment/hand-grenades", item: None }],
        delay: Delay { entry: 34318, join: 34350, inputs: vec![12], result: 12 },
        delay_player: DelayPlayer { movement_global: 1091860, player_offset: 0 },
        teleport: Teleport {
            entry: 118339,
            region: Region { entry: 118552, join: 118726, inputs: vec![], result: None },
            objectives: Region { entry: 118552, join: 118701, inputs: vec![], result: None },
            spawn: 127849,
            view: 128463,
        },
        stage: Stage {
            dispatcher: Dispatcher {
                entry: 33648,
                actor: DispatcherActor { record: "client", address: 1091860, indirections: vec![0], offset: 0 },
            },
            predicates: vec![Predicate { instruction: 34044, unselected: false }],
            settled: vec![
                SettledCheck { field: client_field(44), mask: None, comparison: "at-most", value: 0 },
                SettledCheck { field: client_field(148), mask: None, comparison: "equals", value: 0 },
            ],
            selection: Selection { field: client_field(144), values: selection_values },
            request: Request {
                entry: 33226,
                argument: 0,
                accepted: vec![SettledCheck { field: client_field(148), mask: None, comparison: "equals", value: 2 }],
            },
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_is_digest_gated() {
        assert!(q3_primary_weapon_profile("sha256:nope", "vm/qagame.qvm", &[]).is_none());
        let weapons = vec![
            GuestWeapon { weapon: 3, item: "q3:weapon/shotgun".to_string() },
            GuestWeapon { weapon: 5, item: "q3:weapon/rocketlauncher".to_string() },
        ];
        let profile = q3_primary_weapon_profile(THREEWAVE_GRAPPLE_DIGEST, "vm/qagame.qvm", &weapons).unwrap();
        assert_eq!(profile.module.digest, THREEWAVE_GRAPPLE_DIGEST);
        assert_eq!(profile.abi_profile, "q3-modern");
        assert_eq!(profile.entity_stride, 876);
        assert_eq!(profile.client_stride, 944);
        assert_eq!(profile.client_pointer, 516);
        assert_eq!(profile.max_health, 220);
        assert_eq!(profile.persistent_max_health, 548);
        assert_eq!(profile.match_.score, 248);
        assert_eq!(profile.match_.teams.len(), 3);
        assert_eq!(profile.match_.teams[2].source, None);
        assert_eq!(profile.equipment_movement.movement_global, 1091860);
        assert_eq!(profile.equipment_movement.locomotion, Join { entry: 35397, join: 35503 });
        assert_eq!(profile.equipment_movement.body_trace, BodyTrace { callback: 224, mask: 28 });
        assert_eq!(profile.availability.excluded, vec![1, 2, 4, 7, 8]);
        assert_eq!(profile.availability.respawn_flag, 512);
        assert_eq!(profile.powerups, PowerupStats { quad: 312, haste: 320, flight: 332 });
        assert_eq!(profile.torso_animation.entry, 27646);
        assert_eq!(profile.water_level, WaterLevel { entity_offset: 788, movement_offset: 208 });
        assert_eq!(profile.drop.region, Join { entry: 158571, join: 158674 });
        assert_eq!(profile.give.named_item, 36);
        assert_eq!(profile.damage_factor.stop, Join { entry: 217081, join: 217113 });
        assert_eq!(profile.delay.inputs, vec![12]);
        assert_eq!(profile.teleport.region.result, None);
        assert_eq!(profile.stage.dispatcher.actor.address, 1091860);
        assert_eq!(profile.stage.predicates[0].instruction, 34044);
        assert_eq!(profile.stage.settled[0].comparison, "at-most");
        assert_eq!(profile.stage.selection.field.offset, 144);
        assert_eq!(profile.stage.selection.values.len(), 2);
        assert_eq!(profile.stage.selection.values[1].value, 5);
        assert_eq!(profile.stage.request.accepted[0].value, 2);
        assert_eq!(profile.equipment_contexts.len(), 1);
        assert_eq!(profile.equipment_contexts[0].provider, "q2:equipment/hand-grenades");
        assert_eq!(client_field(44).record, "client");
    }
}
