// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 guest movement projection.
//! Port of `guestMovementProjection` from
//! `src/app/bootstrap/simulation/q3/guest-movement.ts`: public VM
//! player records are read at use time; navigation never owns a
//! second gameplay player.

use quake_content::q3_arsenal::{ExternalSlot, Q3ArsenalRuntimeState};
use quake_content::q3_weapon_items::Q3_WEAPON_ITEMS;
use quake_content::PlayerStateRecord;
use quake_contracts::gameplay::InventoryEntry;
use quake_contracts::identity::ActorId;
use quake_contracts::math::Bounds;
use quake_contracts::movement::{
    ActorAnimationState, AnimationState, ArsenalState, MovementEnvironment, Q3MovementState,
    WeaponState,
};
use quake_core::cvars::CvarRegistry;
use quake_movement::constants::Powerup;
use quake_persistence::recipe::ExecutableRecipe;

use crate::player_movement_helpers::{locomotion_template, LocomotionPlayer};
use crate::q3_player_state::{
    read_q3_arsenal_runtime, read_q3_movement_environment, read_q3_movement_state,
    Q3EntityRecords, Q3PlayerEntity,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourceMovementSettings {
    pub trace_mask: i32,
    pub fixed_msec: Option<i32>,
    pub no_footsteps: bool,
}

/// Q3 guest movement projection: navigation-only view over the public
/// VM player record and source entity records.
#[derive(Clone, Debug)]
pub struct Q3GuestMovementProjection {
    pub template: LocomotionPlayer,
    pub player: Q3PlayerEntity,
    pub records: Q3EntityRecords,
    pub source_movement: Q3SourceMovementSettings,
    pub bounds: Bounds,
    pub external_arsenal: Option<ArsenalState>,
    pub previous_arsenal_runtime: Q3ArsenalRuntimeState,
}

fn player_state(player: &Q3PlayerEntity) -> Result<&PlayerStateRecord, String> {
    player
        .client
        .as_ref()
        .map(|client| &client.ps)
        .ok_or_else(|| "Q3 guest movement requires an admitted client".to_string())
}

/// `guestMovementProjection`.
pub fn guest_movement_projection(
    recipe: &ExecutableRecipe,
    player: Q3PlayerEntity,
    records: Q3EntityRecords,
    cvars: &CvarRegistry,
    bounds: Bounds,
    external_arsenal: Option<ArsenalState>,
    previous_arsenal_runtime: Q3ArsenalRuntimeState,
) -> Result<Q3GuestMovementProjection, String> {
    let template = locomotion_template(recipe)?;
    if template.profile.kind() != "q3" {
        return Err("QVM movement projection requires its selected movement adapter".to_string());
    }
    let state = player_state(&player)?.clone();
    let trace_mask = if state.stats.get(0) <= 0 {
        0x10001
    } else {
        0x02010001
    };
    let fixed_msec = if cvars.variable_value("pmove_fixed") == 0.0 {
        None
    } else {
        Some(cvars.variable_value("pmove_msec").clamp(8.0, 33.0) as i32)
    };
    let dmflags = cvars.variable_value("dmflags");
    let no_footsteps = dmflags != 0.0 && dmflags as i32 & 32 != 0;
    Ok(Q3GuestMovementProjection {
        template,
        player,
        records,
        source_movement: Q3SourceMovementSettings {
            trace_mask,
            fixed_msec,
            no_footsteps,
        },
        bounds,
        external_arsenal,
        previous_arsenal_runtime,
    })
}

impl Q3GuestMovementProjection {
    pub fn environment(&self) -> Result<MovementEnvironment, String> {
        read_q3_movement_environment(
            &self.player,
            MovementEnvironment {
                client_outputs: None,
                speed_multiplier: Some(1.0),
                pose: None,
                health: 0,
                flight: false,
                haste: false,
                invulnerable: false,
                gravity_multiplier: 1.0,
            },
        )
    }

    pub fn state(&self) -> Result<Q3MovementState, String> {
        read_q3_movement_state(&self.player, &self.records)
    }

    pub fn arsenal(&self) -> Result<ArsenalState, String> {
        if let Some(arsenal) = self.external_arsenal.clone() {
            return Ok(arsenal);
        }
        let state = player_state(&self.player)?.clone();
        let product = if state.product == "missionpack" {
            "missionpack"
        } else {
            "baseq3"
        };
        let provider = self
            .template
            .source_movement_profile
            .as_ref()
            .map(|profile| match profile {
                quake_contracts::movement::Q3Product::Baseq3 => "q3:baseq3".to_string(),
                quake_contracts::movement::Q3Product::Missionpack => "q3:missionpack".to_string(),
            })
            .unwrap_or_else(|| "q3:baseq3".to_string());
        let mut ammo = Vec::new();
        for item in Q3_WEAPON_ITEMS {
            if product != "missionpack" && item.weapon >= 11 {
                continue;
            }
            ammo.push(InventoryEntry {
                item: item.item.to_string(),
                count: if state.stats.get(quake_content::stat_schema(product).weapons) & (1 << item.weapon) != 0 {
                    1
                } else {
                    0
                },
                capacity: 1,
                count_policy: None,
            });
            if let Some(ammo_item) = item.ammo {
                ammo.push(InventoryEntry {
                    item: ammo_item.to_string(),
                    count: state.ammo.get(item.weapon as usize),
                    capacity: 200,
                    count_policy: None,
                });
            }
        }
        Ok(ArsenalState {
            provider,
            active_weapon: quake_content::q3_weapon_items::q3_weapon_item(state.weapon)
                .map(|item| item.item.to_string()),
            state: WeaponState::Q3 {
                source_weapon: state.weapon,
                state: state.weapon_state,
                time_milliseconds: state.weapon_time,
            },
            ammo,
        })
    }

    pub fn animation(&self) -> Result<ActorAnimationState, String> {
        let state = player_state(&self.player)?;
        Ok(ActorAnimationState {
            provider: "q3".to_string(),
            state: AnimationState::Q3 {
                legs: state.legs_anim,
                torso: state.torso_anim,
                legs_timer_milliseconds: state.legs_timer,
                torso_timer_milliseconds: state.torso_timer,
            },
        })
    }

    pub fn arsenal_runtime(&self) -> Result<Q3ArsenalRuntimeState, String> {
        read_q3_arsenal_runtime(&self.player, self.previous_arsenal_runtime.clone())
    }

    pub fn flight(&self) -> Result<bool, String> {
        Ok(self.environment()?.flight)
    }

    pub fn world_gravity(&self) -> Result<f32, String> {
        Ok(self.state()?.gravity)
    }

    pub fn view_height(&self) -> Result<f32, String> {
        Ok(self.state()?.view_height)
    }

    pub fn actor(&self) -> Option<ActorId> {
        self.records
            .get(self.player.entity.number as i32)
            .map(|record| record.actor.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_content::game_state::{GameClient, GameEntity};
    use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::vec3;
    use quake_persistence::recipe::{
        CampaignSelection, CharacterSelection, EnvironmentSelection, EquipmentSelection,
        GrappleSelection, HandGrenadeSelection, PresentationSelection, ProviderReference,
        ResolvedMountPlan, ResolvedResourceReference,
    };

    fn recipe() -> ExecutableRecipe {
        let reference = |content: &str| ProviderReference {
            provider: "q3:base".to_string(),
            content: content.to_string(),
        };
        ExecutableRecipe {
            schema_version: 3,
            id: "q3".to_string(),
            preset: "q3".to_string(),
            map_geometry_content: "g".to_string(),
            map_geometry: ResolvedResourceReference {
                id: "g".to_string(),
                requested_path: String::new(),
                provenance: quake_contracts::content::ResourceProvenance::Loose {
                    mount: quake_contracts::content::MountIdentity {
                        content: String::new(),
                        id: String::new(),
                        generation: 0,
                    },
                    root_path: String::new(),
                    member_path: String::new(),
                },
                digest: String::new(),
                byte_length: 0,
                resolution: quake_contracts::content::ResourceResolution::DefaultOrder {
                    plan: String::new(),
                    rank: 0,
                },
            },
            map_entities: reference("q3:baseq3:1"),
            campaign: CampaignSelection::None,
            movement: reference("q3:baseq3:2"),
            character: CharacterSelection {
                definition: reference("q3:baseq3:3"),
                appearance: reference("a"),
            },
            weapons: Vec::new(),
            equipment: EquipmentSelection {
                grapple: GrappleSelection::Disabled,
                hand_grenades: HandGrenadeSelection::Disabled,
            },
            enemies: quake_persistence::recipe::EnemySelection::MapDefined,
            presentation: PresentationSelection {
                doppler: String::new(),
                environment: EnvironmentSelection::Disabled,
                assets: String::new(),
                hud: reference("h"),
                effects: reference("e"),
                audio: reference("a2"),
            },
            engine_behavior: reference("q3:baseq3:4"),
            combat: reference("q3:baseq3:5"),
            inventory: reference("q3:baseq3:6"),
            match_provider: reference("q3:baseq3:7"),
            transition: reference("q3:baseq3:8"),
            execution: Vec::new(),
            mounts: ResolvedMountPlan {
                id: "m".to_string(),
                mounts: Vec::new(),
                default_order: Vec::new(),
                prefix_orders: Vec::new(),
            },
            resources: Vec::new(),
            timing: Vec::new(),
            ordering: "q3".to_string(),
        }
    }

    fn registry(pmove_fixed: &str, pmove_msec: &str, dmflags: &str) -> CvarRegistry {
        let owner = create_identity_owner("q3-guest-movement");
        let mut registry = CvarRegistry::new(
            CommandDialect::Q3,
            CommandContext {
                session: owner.session().clone(),
                origin: CommandOrigin::ServerConsole,
                producer: None,
            },
        );
        registry.register("pmove_fixed", pmove_fixed, 0);
        registry.register("pmove_msec", pmove_msec, 0);
        registry.register("dmflags", dmflags, 0);
        registry
    }

    fn player() -> Q3PlayerEntity {
        let mut client = GameClient::new("baseq3");
        client.ps.viewheight = 26;
        client.ps.weapon = 5;
        client.ps.weapon_state = 2;
        client.ps.weapon_time = 16000;
        client.ps.stats.set(quake_content::stat_schema("baseq3").weapons, 1 << 5);
        client.ps.ammo.set(5, 37);
        client.ps.powerups.set(Powerup::Flight as usize, 1);
        Q3PlayerEntity::new(GameEntity::new(1), None, Some(client))
    }

    fn runtime() -> Q3ArsenalRuntimeState {
        Q3ArsenalRuntimeState {
            missionpack: false,
            max_health: 100,
            spectator: false,
            persistent_powerup_tag: 0,
            holdable_item: 0,
            holdable_tag: 0,
            respawned: false,
            use_item_held: false,
            event_sequence: 0,
            fractional_milliseconds: 0.0,
            external_slot: ExternalSlot::Idle,
            requested_weapon: None,
        }
    }

    #[test]
    fn source_movement_reads_public_records_and_cvars() {
        let registry = registry("1", "5", "32");
        let projection = guest_movement_projection(
            &recipe(),
            player(),
            Q3EntityRecords::new(),
            &registry,
            Bounds {
                min: vec3(-15.0, -15.0, -24.0),
                max: vec3(15.0, 15.0, 32.0),
            },
            None,
            runtime(),
        )
        .unwrap();
        assert_eq!(projection.source_movement.trace_mask, 0x10001);
        assert_eq!(projection.source_movement.fixed_msec, Some(8));
        assert!(projection.source_movement.no_footsteps);
        assert!(projection.flight().unwrap());
        assert_eq!(projection.view_height().unwrap(), 26.0);
    }

    #[test]
    fn arsenal_and_animation_project_source_records() {
        let registry = registry("0", "16", "0");
        let projection = guest_movement_projection(
            &recipe(),
            player(),
            Q3EntityRecords::new(),
            &registry,
            Bounds {
                min: vec3(-15.0, -15.0, -24.0),
                max: vec3(15.0, 15.0, 32.0),
            },
            None,
            runtime(),
        )
        .unwrap();
        let arsenal = projection.arsenal().unwrap();
        assert_eq!(arsenal.active_weapon.as_deref(), Some("q3:weapon/rocketlauncher"));
        assert!(arsenal.ammo.iter().any(|entry| entry.item == "q3:weapon/rocketlauncher" && entry.count == 1));
        assert!(arsenal.ammo.iter().any(|entry| entry.item == "q3:ammo/rocketlauncher" && entry.count == 37));
        let animation = projection.animation().unwrap();
        assert!(matches!(animation.state, AnimationState::Q3 { .. }));
    }

    #[test]
    fn non_q3_recipe_is_rejected() {
        let mut bad = recipe();
        bad.character.definition.provider = "q1:classic".to_string();
        let registry = registry("0", "16", "0");
        let error = guest_movement_projection(
            &bad,
            player(),
            Q3EntityRecords::new(),
            &registry,
            Bounds {
                min: vec3(-15.0, -15.0, -24.0),
                max: vec3(15.0, 15.0, 32.0),
            },
            None,
            runtime(),
        )
        .unwrap_err();
        assert_eq!(error, "QVM movement projection requires its selected movement adapter");
    }
}
