// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 checkpoint kernels. Pure core of
//! `src/content/q1/foundation/checkpoint.ts`.

/// Checkpoint format.
pub const CHECKPOINT_FORMAT: &str = "q1-foundation";
/// Legacy animation modes.
pub const LEGACY_MODES: [&str; 7] = ["stand", "walk", "run", "attack", "leap", "pain", "death"];
/// Callback fields.
pub const CALLBACK_FIELDS: [&str; 7] =
    ["think", "use", "touch", "pain", "die", "blocked", "pathEnd"];

/// Version valid: 5 or 6.
pub fn version_valid(version: i32) -> bool {
    version == 5 || version == 6
}
/// Legacy mode valid.
pub fn mode_valid(mode: &str) -> bool {
    LEGACY_MODES.contains(&mode)
}
/// Callback field valid.
pub fn field_valid(field: &str) -> bool {
    CALLBACK_FIELDS.contains(&field)
}
/// Format valid.
pub fn format_valid(format: &str) -> bool {
    format == CHECKPOINT_FORMAT
}
/// Frame seconds boundary: version 6 saves the animation in the controller.
pub fn animation_in_controller(version: i32) -> bool {
    version == 6
}

/// Checkpoint versions accepted on restore.
pub const CHECKPOINT_VERSIONS: [i32; 2] = [5, 6];
/// Version written by capture: `captureFoundation` always saves 6.
pub const CAPTURE_VERSION: i32 = 6;
/// Version whose saved monsters may carry a legacy animation.
pub const LEGACY_ANIMATION_VERSION: i32 = 5;
/// Checkpoint editions.
pub const EDITIONS: [&str; 2] = ["classic", "rerelease"];

/// Edition valid.
pub fn edition_valid(edition: &str) -> bool {
    EDITIONS.contains(&edition)
}

/// `Q1FoundationCheckpoint` fields, in interface (and capture) order.
pub const CHECKPOINT_FIELDS: [&str; 24] = [
    "format", "provider", "version", "precaches", "edition", "time", "frameSeconds",
    "forceRetouch", "basis", "sequence", "nextDynamicSlot", "totalSecrets", "foundSecrets",
    "totalMonsters", "killedMonsters", "worldType", "mapName", "world", "sightEntity",
    "sightTime", "intermission", "entities", "players", "extensions",
];

/// Index of a checkpoint field, or `None` when unknown.
pub fn checkpoint_field_index(field: &str) -> Option<usize> {
    CHECKPOINT_FIELDS.iter().position(|name| *name == field)
}

/// `Q1Basis` axes copied on capture and restore.
pub const BASIS_AXES: [&str; 3] = ["forward", "right", "up"];
/// Saved precache table fields.
pub const PRECACHE_FIELDS: [&str; 3] = ["phase", "models", "sounds"];
/// Saved intermission fields; `cause` is the actor reference.
pub const INTERMISSION_FIELDS: [&str; 3] = ["map", "cause", "exitAfter"];
/// Checkpoint counters copied verbatim, with no clamping on restore.
pub const COUNTER_FIELDS: [&str; 4] =
    ["totalSecrets", "foundSecrets", "totalMonsters", "killedMonsters"];

/// Source fields captured by `captureEntitySourceState`, in capture order.
pub const CAPTURED_FIELDS: [&str; 40] = [
    "model", "frame", "skin", "effects", "solid", "movement", "target", "targetname",
    "killtarget", "message", "delay", "spawnflags", "sounds", "wait", "speed", "damage",
    "maxHealth", "aimedDamage", "nextThink", "originalModel", "pos1", "pos2", "dest1", "dest2",
    "movedir", "mangle", "state", "triggerBounds", "attackFinished", "count", "activated",
    "projectile", "projectileWeapon", "angularVelocity", "waterLevel", "waterType",
    "movementFlags", "idealYaw", "yawSpeed", "attackState",
];

/// Captured fields copied component-wise on capture.
pub const CAPTURED_VEC3_FIELDS: [&str; 7] =
    ["pos1", "pos2", "dest1", "dest2", "movedir", "mangle", "angularVelocity"];
/// Captured bounds field: saved as copied `min`/`max`, or null.
pub const TRIGGER_BOUNDS_FIELD: &str = "triggerBounds";
/// Saved bounds fields.
pub const BOUNDS_FIELDS: [&str; 2] = ["min", "max"];

/// Index of a captured source field, or `None` when not captured.
pub fn captured_field_index(field: &str) -> Option<usize> {
    CAPTURED_FIELDS.iter().position(|name| *name == field)
}
/// Captured field is one of the component-wise copied vectors.
pub fn captured_is_vec3(field: &str) -> bool {
    CAPTURED_VEC3_FIELDS.contains(&field)
}
/// Captured field is the nullable trigger bounds.
pub fn captured_is_bounds(field: &str) -> bool {
    field == TRIGGER_BOUNDS_FIELD
}
/// Captured field is a plain scalar copy.
pub fn captured_is_scalar(field: &str) -> bool {
    captured_field_index(field).is_some() && !captured_is_vec3(field) && !captured_is_bounds(field)
}

/// `Q1SavedEntity` fields, in interface (and `saveEntity` return) order.
pub const SAVED_ENTITY_FIELDS: [&str; 14] = [
    "actor", "sourceSlot", "actorProvider", "classname", "sourceOrdinal", "state", "fields",
    "references", "owner", "activator", "doorGroup", "monster", "move", "callbacks",
];
/// `SavedActorId` fields.
pub const SAVED_ACTOR_FIELDS: [&str; 2] = ["slot", "generation"];
/// Saved `fields` entry fields.
pub const FIELD_ENTRY_FIELDS: [&str; 2] = ["key", "value"];
/// Saved `references` entry fields.
pub const REFERENCE_ENTRY_FIELDS: [&str; 2] = ["key", "actor"];
/// Saved entity actor-reference fields saved through `saveQ1Actor`.
pub const ENTITY_ACTOR_FIELDS: [&str; 2] = ["owner", "activator"];
/// Saved move fields; `done` is the completion callback name.
pub const MOVE_FIELDS: [&str; 2] = ["destination", "done"];
/// `Q1Monster` fields in a saved monster, in interface order.
pub const MONSTER_FIELDS: [&str; 10] = [
    "species", "mode", "enemy", "oldEnemy", "path", "pauseUntil", "attackFinished",
    "painFinished", "searchUntil", "refired",
];
/// Saved monster actor-reference fields.
pub const MONSTER_ACTOR_FIELDS: [&str; 2] = ["enemy", "oldEnemy"];
/// Monster modes: narrower than the legacy animation modes.
pub const MONSTER_MODES: [&str; 3] = ["stand", "walk", "run"];

/// Monster mode valid.
pub fn monster_mode_valid(mode: &str) -> bool {
    MONSTER_MODES.contains(&mode)
}

/// `Q1LegacyAnimation` fields.
pub const LEGACY_ANIMATION_FIELDS: [&str; 3] = ["mode", "firstFrame", "frameIndex"];
/// `Q1SavedPlayer` fields, in capture return order.
pub const SAVED_PLAYER_FIELDS: [&str; 4] = ["actor", "actorProvider", "state", "powerups"];
/// Player state fields dropped from the saved player state on capture.
pub const PLAYER_OMITTED_FIELDS: [&str; 3] = ["actor", "powerups", "cues"];
/// Player state fields optional in a save; restore defaults each to 0.
pub const PLAYER_OPTIONAL_FIELDS: [&str; 2] = ["alpha", "scale"];
/// Player vectors copied on capture.
pub const PLAYER_CAPTURE_COPIED_VECTORS: [&str; 2] = ["punchAngles", "viewAngles"];
/// Player vectors copied on restore; `punchAngles` is not recopied.
pub const PLAYER_RESTORE_COPIED_VECTORS: [&str; 1] = ["viewAngles"];
/// Saved powerup entry fields.
pub const POWERUP_ENTRY_FIELDS: [&str; 2] = ["kind", "expires"];
/// Saved extension fields.
pub const EXTENSION_FIELDS: [&str; 2] = ["id", "bytes"];
/// Resolver for a saved move completion.
pub const MOVE_DONE_RESOLVER: &str = "action";

/// `saveQ1Actor`: null stays null, else slot/generation copied verbatim.
/// The same shape is saved for an owned actor.
pub fn save_q1_actor(actor: Option<(u32, u32)>) -> Option<(u32, u32)> {
    actor
}

/// Named resolver a saved callback is restored through, by field:
/// `think` and `pathEnd` restore as actions, like a move completion.
pub fn callback_resolver(field: &str) -> Option<&'static str> {
    match field {
        "think" | "pathEnd" => Some("action"),
        "use" => Some("use"),
        "touch" => Some("touch"),
        "pain" => Some("pain"),
        "die" => Some("die"),
        "blocked" => Some("blocked"),
        _ => None,
    }
}

/// `callbackName` on save: an absent callback saves null, a named
/// callback saves its name, an unnamed callback is an error.
pub fn saved_callback_name<'a>(
    present: bool,
    name: Option<&'a str>,
) -> Result<Option<&'a str>, &'static str> {
    if !present {
        return Ok(None);
    }
    match name {
        Some(name) => Ok(Some(name)),
        None => Err(ERR_UNNAMED_CALLBACK),
    }
}

/// Saved move completion: no move saves null; a move whose completion
/// has no name is an error (the check after `callbackName`).
pub fn saved_move_done<'a>(
    move_present: bool,
    done: Option<&'a str>,
) -> Result<Option<&'a str>, &'static str> {
    if !move_present {
        return Ok(None);
    }
    match done {
        Some(done) => Ok(Some(done)),
        None => Err(ERR_MOVE_NO_NAMED_COMPLETION),
    }
}

/// Restored player alpha: the saved value, or 0 when absent.
pub fn restored_player_alpha(saved: Option<f64>) -> f64 {
    saved.unwrap_or(0.0)
}
/// Restored player scale: the saved value, or 0 when absent.
pub fn restored_player_scale(saved: Option<f64>) -> f64 {
    saved.unwrap_or(0.0)
}

/// Restored powerup expiry: entries fold into a map in order, so the
/// last entry for a kind wins; `None` when the kind is absent.
pub fn restored_powerup_expires(entries: &[(&str, f64)], kind: &str) -> Option<f64> {
    let mut expires: Option<f64> = None;
    for &(name, value) in entries {
        if name == kind {
            expires = Some(value);
        }
    }
    expires
}

/// Restore error: checkpoint header does not match this provider.
pub const ERR_INCOMPATIBLE: &str = "Incompatible Q1 source checkpoint";
/// Restore error: provider already holds entities or players.
pub const ERR_FRESH_PROVIDER: &str = "Restore Q1 source state into a fresh provider";
/// Save error: a move completion callback has no name.
pub const ERR_MOVE_NO_NAMED_COMPLETION: &str = "Q1 move has no named completion";
/// Save error: a source callback has no name (`callbacks.ts`).
pub const ERR_UNNAMED_CALLBACK: &str = "Q1 save encountered an unnamed source callback";
/// Restore error: saved entity owner/source-slot does not line up.
pub const ERR_SOURCE_SLOT_MISMATCH: &str = "Q1 restored source-slot mismatch";
/// Restore error: shared body/combat stores not restored yet.
pub const ERR_BODY_COMBAT_FIRST: &str =
    "Restore shared Q1 body and combat stores before source state";
/// Restore error: a saved reference is not a restored source entity.
pub const ERR_SOURCE_REFERENCE_OUTSIDE: &str =
    "Saved Q1 source reference points outside source entities";
/// Restore error: saved player owner does not match.
pub const ERR_PLAYER_OWNER_MISMATCH: &str = "Q1 restored player owner mismatch";
/// Restore error: the same player actor appears twice.
pub const ERR_DUPLICATE_PLAYER: &str = "Duplicate saved Q1 player";

/// Restore error naming a saved actor that did not resolve.
pub fn missing_actor_error(slot: u32, generation: u32) -> String {
    format!("Missing restored Q1 actor {slot}/{generation}")
}
/// Restore error for an unregistered or repeated saved extension.
pub fn unknown_or_duplicate_extension_error(id: &str) -> String {
    format!("Unknown or duplicate Q1 saved extension: {id}")
}
/// Restore error for a registered extension with no saved entry and
/// no absent-entry hook.
pub fn missing_extension_error(id: &str) -> String {
    format!("Missing Q1 saved extension: {id}")
}

/// Header check on restore: true when the checkpoint is rejected as
/// incompatible (format, version, edition or provider mismatch).
pub fn checkpoint_incompatible(
    format: &str,
    version: i32,
    edition: &str,
    provider: &str,
    game_edition: &str,
    game_provider: &str,
) -> bool {
    !format_valid(format)
        || !version_valid(version)
        || edition != game_edition
        || provider != game_provider
}

/// Fresh-provider check on restore: true when entities or players
/// already exist.
pub fn fresh_provider_violated(entity_count: usize, player_count: usize) -> bool {
    entity_count != 0 || player_count != 0
}

/// Per-entity source-slot check on restore: true on owner mismatch,
/// source-slot mismatch, a source owned by another provider, or an
/// actor already restored. The source values are `None` when the
/// actor has no source-slot record.
pub fn source_slot_mismatch(
    actor_owner: &str,
    saved_actor_provider: &str,
    source_slot: Option<u32>,
    saved_source_slot: Option<u32>,
    source_provider: Option<&str>,
    already_restored: bool,
) -> bool {
    actor_owner != saved_actor_provider
        || source_slot != saved_source_slot
        || matches!(source_provider, Some(provider) if provider != actor_owner)
        || already_restored
}

/// Shared-store check on restore: true when the body or combat store
/// has no row for the actor yet.
pub fn shared_stores_missing(body_present: bool, combat_present: bool) -> bool {
    !body_present || !combat_present
}

/// Player owner check on restore.
pub fn player_owner_mismatch(actor_owner: &str, saved_actor_provider: &str) -> bool {
    actor_owner != saved_actor_provider
}

/// Saved-extension check on restore: true when unregistered or
/// already restored.
pub fn saved_extension_rejected(registered: bool, already_restored: bool) -> bool {
    !registered || already_restored
}

/// Absent-extension check on restore: true when a registered
/// extension was not restored and has no absent-entry hook.
pub fn absent_extension_is_error(restored: bool, has_restore_absent: bool) -> bool {
    !restored && !has_restore_absent
}

/// Game fields assigned from the checkpoint after the entity and
/// player passes, in assignment order. Precaches are restored
/// earlier, before the entity passes.
pub const RESTORED_GAME_FIELDS: [&str; 14] = [
    "time", "frameSeconds", "forceRetouch", "basis", "totalSecrets", "foundSecrets",
    "totalMonsters", "killedMonsters", "worldType", "mapName", "world", "sightEntity",
    "sightTime", "intermission",
];
/// Checkpoint counters `restoreFoundation` does not assign to the
/// game; the caller keeps the sequence and dynamic-slot counters.
pub const UNRESTORED_COUNTER_FIELDS: [&str; 2] = ["sequence", "nextDynamicSlot"];

#[cfg(test)]
mod q1_checkpoint_tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(CHECKPOINT_FORMAT, "q1-foundation");
        assert!(version_valid(5));
        assert!(version_valid(6));
        assert!(!version_valid(4));
        assert!(!version_valid(7));
        assert_eq!(LEGACY_MODES.len(), 7);
        assert!(mode_valid("attack"));
        assert!(!mode_valid("jump"));
        assert_eq!(CALLBACK_FIELDS.len(), 7);
        assert!(field_valid("pathEnd"));
        assert!(!field_valid("pathend"));
        assert!(format_valid("q1-foundation"));
        assert!(!format_valid("q2-foundation"));
        assert!(animation_in_controller(6));
        assert!(!animation_in_controller(5));
    }
}
