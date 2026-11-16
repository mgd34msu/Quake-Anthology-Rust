// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 save-values field tables. Pure core of
//! `src/content/q3/base/game/save-values.ts`: capture/restore field
//! inventories for entity, client, player, persistant, team, session,
//! network, and level records (extracted from the TS oracle).

/// Saved entity scalar/vector fields.
pub const ENTITY_VALUES: &[&str] = &[
    "spawnflags",
    "neverFree",
    "flags",
    "model",
    "model2",
    "freetime",
    "eventTime",
    "freeAfterEvent",
    "unlinkAfterEvent",
    "physicsObject",
    "physicsBounce",
    "clipmask",
    "moverState",
    "soundPos1",
    "sound1to2",
    "sound2to1",
    "soundPos2",
    "soundLoop",
    "pos1",
    "pos2",
    "message",
    "timestamp",
    "angle",
    "target",
    "targetname",
    "team",
    "targetShaderName",
    "targetShaderNewName",
    "speed",
    "movedir",
    "painDebounceTime",
    "flySoundDebounceTime",
    "lastMoveTime",
    "damage",
    "splashDamage",
    "splashRadius",
    "methodOfDeath",
    "splashMethodOfDeath",
    "count",
    "kamikazeTime",
    "kamikazeShockTime",
    "watertype",
    "waterlevel",
    "noiseIndex",
    "wait",
    "random",
];
/// Saved client fields.
pub const CLIENT_VALUES: &[&str] = &[
    "readyToExit",
    "noclip",
    "lastCmdTime",
    "buttons",
    "oldButtons",
    "latchedButtons",
    "oldOrigin",
    "damageArmor",
    "damageBlood",
    "damageKnockback",
    "damageFrom",
    "damageFromWorld",
    "accurateCount",
    "accuracyShots",
    "accuracyHits",
    "lastKilledClient",
    "lastHurtClient",
    "lastHurtMod",
    "respawnTime",
    "inactivityTime",
    "inactivityWarning",
    "rewardTime",
    "airOutTime",
    "lastKillTime",
    "fireHeld",
    "switchTeamTime",
    "timeResidual",
    "portalID",
    "invulnerabilityTime",
];
/// Saved player-state fields.
pub const PLAYER_VALUES: &[&str] = &[
    "commandTime",
    "pmType",
    "bobCycle",
    "pmFlags",
    "pmTime",
    "weaponTime",
    "gravity",
    "speed",
    "deltaAngles",
    "groundEntityNum",
    "legsTimer",
    "legsAnim",
    "torsoTimer",
    "torsoAnim",
    "movementDir",
    "grapplePoint",
    "eFlags",
    "eventSequence",
    "externalEvent",
    "externalEventParm",
    "externalEventTime",
    "clientNum",
    "weapon",
    "weaponState",
    "viewangles",
    "viewheight",
    "damageEvent",
    "damageYaw",
    "damagePitch",
    "damageCount",
    "generic1",
    "loopSound",
    "jumppadEnt",
    "ping",
    "pmoveFramecount",
    "jumppadFrame",
    "entityEventSequence",
];
/// Saved persistant fields.
pub const PERSISTANT_VALUES: &[&str] = &[
    "connected",
    "localClient",
    "initialSpawn",
    "predictItemPickup",
    "pmoveFixed",
    "netname",
    "maxHealth",
    "enterTime",
    "voteCount",
    "teamVoteCount",
    "teamInfo",
];
/// Saved team fields.
pub const TEAM_VALUES: &[&str] = &[
    "state",
    "location",
    "captures",
    "baseDefense",
    "carrierDefense",
    "flagRecovery",
    "fragCarrier",
    "assists",
    "lastHurtCarrier",
    "lastReturnedFlag",
    "flagSince",
    "lastFraggedCarrier",
];
/// Saved session fields.
pub const SESSION_VALUES: &[&str] = &[
    "sessionTeam",
    "spectatorTime",
    "spectatorState",
    "spectatorClient",
    "wins",
    "losses",
    "teamLeader",
];
/// Saved network entity-state fields.
pub const NETWORK_VALUES: &[&str] = &[
    "number",
    "eType",
    "eFlags",
    "time",
    "time2",
    "origin",
    "origin2",
    "angles",
    "angles2",
    "otherEntityNum",
    "otherEntityNum2",
    "groundEntityNum",
    "constantLight",
    "loopSound",
    "modelindex",
    "modelindex2",
    "clientNum",
    "frame",
    "solid",
    "event",
    "eventParm",
    "powerups",
    "weapon",
    "legsAnim",
    "torsoAnim",
    "generic1",
];
/// Saved level fields.
pub const LEVEL_VALUES: &[&str] = &[
    "time",
    "startTime",
    "warmupTime",
    "warmupModificationCount",
    "restarted",
    "numConnectedClients",
    "numNonSpectatorClients",
    "numPlayingClients",
    "numVotingClients",
    "follow1",
    "follow2",
    "intermissionTime",
    "intermissionQueued",
    "intermissionOrigin",
    "intermissionAngle",
    "changemap",
    "readyToExit",
    "exitTime",
    "frameNum",
    "previousTime",
    "newSession",
    "frySound",
];
/// Total saved scalar/vector records across all groups.
pub const TOTAL_SAVED_FIELDS: usize = 46 + 29 + 37 + 11 + 12 + 7 + 26 + 22;

// ---------------------------------------------------------------------------
// Capture/restore pairs. Port of `capture*Values`/`restore*Values` in
// `src/content/q3/base/game/save-values.ts` (all 8 groups). The field
// inventories above are the authoritative order; the implementations
// delegate to the `game_state` live-struct halves where they exist and
// reuse the same `game_state` value types the
// `quake-persistence::q3_save_values` readers decode into (content
// cannot depend on persistence, so the `SaveReader` decoders live in
// `crate::q3_save_reader` over those same types).

/// `captureEntityValues` (`save-values.ts`).
pub fn capture_entity_values(source: &crate::game_state::GameEntity) -> crate::game_state::EntityValues {
    crate::game_state::capture_entity_values(source)
}

/// `restoreEntityValues`.
pub fn restore_entity_values(target: &mut crate::game_state::GameEntity, state: &crate::game_state::EntityValues) {
    crate::game_state::restore_entity_values(target, state)
}

/// `captureClientValues`.
pub fn capture_client_values(source: &crate::game_state::GameClient) -> crate::game_state::ClientValues {
    crate::game_state::capture_client_values(source)
}

/// `restoreClientValues`.
pub fn restore_client_values(target: &mut crate::game_state::GameClient, state: &crate::game_state::ClientValues) {
    crate::game_state::restore_client_values(target, state)
}

/// `capturePlayerValues` over the content player-state record.
pub fn capture_player_values(source: &crate::PlayerStateRecord) -> crate::game_state::PlayerValues {
    crate::game_state::capture_player_values(source)
}

/// `restorePlayerValues`.
pub fn restore_player_values(target: &mut crate::PlayerStateRecord, state: &crate::game_state::PlayerValues) {
    crate::game_state::restore_player_values(target, state)
}

/// `capturePersistantValues`.
pub fn capture_persistant_values(source: &crate::game_state::ClientPersistant) -> crate::game_state::PersistantValues {
    crate::game_state::capture_persistant_values(source)
}

/// `restorePersistantValues`.
pub fn restore_persistant_values(target: &mut crate::game_state::ClientPersistant, state: &crate::game_state::PersistantValues) {
    crate::game_state::restore_persistant_values(target, state)
}

/// `captureTeamValues`.
pub fn capture_team_values(source: &crate::game_state::PlayerTeamState) -> crate::game_state::TeamValues {
    crate::game_state::capture_team_values(source)
}

/// `restoreTeamValues`.
pub fn restore_team_values(target: &mut crate::game_state::PlayerTeamState, state: &crate::game_state::TeamValues) {
    crate::game_state::restore_team_values(target, state)
}

/// `captureSessionValues` from the live `ClientSession` (`state.ts`).
/// `game_state::capture_session_values` takes the value record itself
/// (identity); the live half converts the spectator enum to `i32`.
pub fn capture_session_values(source: &crate::game_state::ClientSession) -> crate::game_state::SessionValues {
    crate::game_state::SessionValues {
        session_team: source.session_team,
        spectator_time: source.spectator_time,
        spectator_state: source.spectator_state as i32,
        spectator_client: source.spectator_client,
        wins: source.wins,
        losses: source.losses,
        team_leader: source.team_leader,
    }
}

/// `restoreSessionValues` onto the live `ClientSession`.
pub fn restore_session_values(target: &mut crate::game_state::ClientSession, state: &crate::game_state::SessionValues) {
    target.session_team = state.session_team;
    target.spectator_time = state.spectator_time;
    target.spectator_state = match state.spectator_state {
        1 => crate::game_state::SpectatorState::Free,
        2 => crate::game_state::SpectatorState::Follow,
        3 => crate::game_state::SpectatorState::Scoreboard,
        _ => crate::game_state::SpectatorState::Not,
    };
    target.spectator_client = state.spectator_client;
    target.wins = state.wins;
    target.losses = state.losses;
    target.team_leader = state.team_leader;
}

/// `captureNetworkValues` over the value record (`EntityStateFields`
/// has no separate live struct in Rust; the record is both).
pub fn capture_network_values(source: &crate::game_state::NetworkValues) -> crate::game_state::NetworkValues {
    crate::game_state::capture_network_values(source)
}

/// `restoreNetworkValues`.
pub fn restore_network_values(target: &mut crate::game_state::NetworkValues, state: &crate::game_state::NetworkValues) {
    crate::game_state::restore_network_values(target, state)
}

/// `captureLevelValues` from the live `GameLevel` (`level.ts`).
pub fn capture_level_values(source: &crate::game_state::GameLevel) -> crate::game_state::LevelValues {
    crate::game_state::capture_level_values(&source.values)
}

/// `restoreLevelValues` onto the live `GameLevel`.
pub fn restore_level_values(target: &mut crate::game_state::GameLevel, state: &crate::game_state::LevelValues) {
    crate::game_state::restore_level_values(&mut target.values, state)
}

#[cfg(test)]
mod q3_save_values_tests {
    use super::*;

    #[test]
    fn field_counts() {
        assert_eq!(ENTITY_VALUES.len(), 46);
        assert_eq!(CLIENT_VALUES.len(), 29);
        assert_eq!(PLAYER_VALUES.len(), 37);
        assert_eq!(PERSISTANT_VALUES.len(), 11);
        assert_eq!(TEAM_VALUES.len(), 12);
        assert_eq!(SESSION_VALUES.len(), 7);
        assert_eq!(NETWORK_VALUES.len(), 26);
        assert_eq!(LEVEL_VALUES.len(), 22);
        assert_eq!(TOTAL_SAVED_FIELDS, 190);
    }

    #[test]
    fn field_names() {
        assert_eq!(ENTITY_VALUES[0], "spawnflags");
        assert_eq!(ENTITY_VALUES[45], "random");
        assert_eq!(CLIENT_VALUES[0], "readyToExit");
        assert_eq!(CLIENT_VALUES[28], "invulnerabilityTime");
        assert_eq!(PLAYER_VALUES[0], "commandTime");
        assert_eq!(PLAYER_VALUES[36], "entityEventSequence");
        assert_eq!(PERSISTANT_VALUES[5], "netname");
        assert_eq!(PERSISTANT_VALUES[10], "teamInfo");
        assert_eq!(TEAM_VALUES[2], "captures");
        assert_eq!(TEAM_VALUES[11], "lastFraggedCarrier");
        assert_eq!(SESSION_VALUES[0], "sessionTeam");
        assert_eq!(SESSION_VALUES[6], "teamLeader");
        assert_eq!(NETWORK_VALUES[0], "number");
        assert_eq!(NETWORK_VALUES[25], "generic1");
        assert_eq!(LEVEL_VALUES[0], "time");
        assert_eq!(LEVEL_VALUES[21], "frySound");
    }
}
