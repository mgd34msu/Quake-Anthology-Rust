// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared world-state restore preflight.
//! Port of the persistence-side half of `src/persistence/world-state.ts`:
//! actor resolution against the restoring registry, body-link planning
//! (`restoreSharedBodyLinks`), and the source-binding coverage agreement
//! `restoreSharedWorldState` checks before any provider restore runs.
//!
//! The live body, combat and inventory tables live in `quake-world`;
//! this module takes their bound-actor keys as inputs, so it stays
//! free of that crate. Applying the planned link states to the live
//! tables is the host's step after provider restore binds collision
//! metadata, before scheduling resumes.

use std::collections::HashSet;

use crate::save_image::{ActorLifetime, BodyCheckpoint, SaveImage, SavedActorId};
use crate::save_value::SaveFormatError;

/// How one restored actor's shared state was recorded
/// (`SharedWorldRestoreHost.storage`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StorageKind {
    Copied,
    Prebound,
    SourceReconstructed,
}

impl StorageKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Copied => "copied",
            Self::Prebound => "prebound",
            Self::SourceReconstructed => "source-reconstructed",
        }
    }
}

/// One line of the link-state plan `restoreSharedBodyLinks` applies.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyLinkPlan {
    pub actor: SavedActorId,
    pub link_count: i64,
}

/// `slot/generation` identity key for registry lookups.
pub fn actor_key(actor: &SavedActorId) -> String {
    format!("{}/{}", actor.slot, actor.generation)
}

fn error(path: &str, message: String) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message,
    }
}

fn missing_actor_error(path: &str, actor: &SavedActorId) -> SaveFormatError {
    error(
        path,
        format!("missing saved actor {}/{}", actor.slot, actor.generation),
    )
}

/// `captureSharedBodies`: the body checkpoints for actors with a
/// recorded link count. The full saved body states (origin, bounds,
/// ground links) ride in `SaveImage.raw`; this subset keeps the
/// identity and link coverage the restore preflight validates.
pub fn capture_bodies(
    records: &[(SavedActorId, i64)],
) -> Result<Vec<BodyCheckpoint>, SaveFormatError> {
    let mut out = Vec::with_capacity(records.len());
    for (actor, link_count) in records {
        if *link_count < 0 {
            return Err(error("world.bodies", "negative link count".to_string()));
        }
        out.push(BodyCheckpoint {
            actor: actor.clone(),
            link_count: *link_count,
        });
    }
    Ok(out)
}

/// Every bodies, combat and inventories actor resolves against the
/// restoring registry (`actor()` in `world-state.ts`).
pub fn check_resolvable(image: &SaveImage, known: &HashSet<String>) -> Result<(), SaveFormatError> {
    for entry in &image.bodies {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world", &entry.actor));
        }
    }
    for entry in &image.combat {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world", &entry.actor));
        }
    }
    for entry in &image.inventories {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world", &entry.actor));
        }
    }
    Ok(())
}

/// The body-link lines to apply after provider restore
/// (`restoreSharedBodyLinks`), in save order. Fails on the first
/// actor the registry cannot resolve.
pub fn restore_link_plan(
    image: &SaveImage,
    known: &HashSet<String>,
) -> Result<Vec<BodyLinkPlan>, SaveFormatError> {
    let mut plan = Vec::with_capacity(image.bodies.len());
    for entry in &image.bodies {
        if !known.contains(&actor_key(&entry.actor)) {
            return Err(missing_actor_error("world.body-links", &entry.actor));
        }
        plan.push(BodyLinkPlan {
            actor: entry.actor.clone(),
            link_count: entry.link_count,
        });
    }
    Ok(plan)
}

/// Source bindings agree with saved shared state coverage for every
/// active actor (`restoreSharedWorldState` preflight). `live_*` are
/// the registry keys the source views are already bound for;
/// `storage` classifies each actor. Copied actors carry their own
/// state, so they are skipped.
pub fn validate_source_bindings(
    image: &SaveImage,
    known: &HashSet<String>,
    live_bodies: &HashSet<String>,
    live_combat: &HashSet<String>,
    live_inventories: &HashSet<String>,
    storage: &dyn Fn(&SavedActorId) -> StorageKind,
) -> Result<(), SaveFormatError> {
    check_resolvable(image, known)?;
    let bodies: HashSet<String> = image.bodies.iter().map(|entry| actor_key(&entry.actor)).collect();
    let combat: HashSet<String> =
        image.combat.iter().map(|entry| actor_key(&entry.actor)).collect();
    let inventories: HashSet<String> = image
        .inventories
        .iter()
        .map(|entry| actor_key(&entry.actor))
        .collect();
    for entry in &image.actors {
        if !matches!(&entry.lifetime, ActorLifetime::Active { .. }) {
            continue;
        }
        let actor = &entry.actor;
        if storage(actor) == StorageKind::Copied {
            continue;
        }
        let key = actor_key(actor);
        if live_bodies.contains(&key) != bodies.contains(&key)
            || live_combat.contains(&key) != combat.contains(&key)
            || live_inventories.contains(&key) != inventories.contains(&key)
        {
            return Err(error(
                "world",
                "source bindings disagree with saved shared state coverage".to_string(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor(slot: i64, generation: i64) -> SavedActorId {
        SavedActorId { slot, generation }
    }

    fn sample_image() -> SaveImage {
        let value = json!({
            "schemaVersion": 4,
            "nextEventSequence": 0,
            "actors": [
                {"slot": 1, "generation": 1, "lifetime": {"kind": "active", "owner": "q1:logic", "definition": "q1:monster_ogre"}},
                {"slot": 2, "generation": 1, "lifetime": {"kind": "active", "owner": "q1:logic", "definition": "q1:monster_ogre"}},
            ],
            "providers": [],
            "bodies": [{"actor": {"slot": 1, "generation": 1}, "linkCount": 3}],
            "combat": [{"actor": {"slot": 1, "generation": 1}, "state": {}}],
            "inventories": [{"actor": {"slot": 1, "generation": 1}, "entries": []}],
        });
        crate::save_image::parse_save_image(&value).unwrap()
    }

    #[test]
    fn keys_and_storage_names() {
        assert_eq!(actor_key(&actor(2, 3)), "2/3");
        assert_eq!(StorageKind::Copied.name(), "copied");
        assert_eq!(StorageKind::Prebound.name(), "prebound");
        assert_eq!(StorageKind::SourceReconstructed.name(), "source-reconstructed");
    }

    #[test]
    fn capture_rejects_negative_links() {
        let records = vec![(actor(1, 1), 2)];
        assert_eq!(capture_bodies(&records).unwrap().len(), 1);
        let records = vec![(actor(1, 1), -1)];
        assert_eq!(capture_bodies(&records).unwrap_err().path, "world.bodies");
    }

    #[test]
    fn link_plan_requires_registry() {
        let image = sample_image();
        let known: HashSet<String> = [actor_key(&actor(1, 1))].into();
        let plan = restore_link_plan(&image, &known).unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].actor, actor(1, 1));
        assert_eq!(plan[0].link_count, 3);
        let missing: HashSet<String> = HashSet::new();
        let failure = restore_link_plan(&image, &missing).unwrap_err();
        assert_eq!(failure.path, "world.body-links");
        assert_eq!(failure.message, "missing saved actor 1/1");
    }

    #[test]
    fn bindings_must_agree_with_coverage() {
        let image = sample_image();
        let known: HashSet<String> =
            [actor_key(&actor(1, 1)), actor_key(&actor(2, 1))].into();
        let live: HashSet<String> = [actor_key(&actor(1, 1))].into();
        let empty: HashSet<String> = HashSet::new();
        // Actor 1 is bound for all three categories; actor 2 has no
        // saved shared state and no binding either.
        assert!(
            validate_source_bindings(&image, &known, &live, &live, &live, &|_| StorageKind::Prebound)
                .is_ok()
        );
        // A missing body binding for actor 1 disagrees.
        assert!(
            validate_source_bindings(&image, &known, &empty, &live, &live, &|_| StorageKind::Prebound)
                .is_err()
        );
        // Copied actors carry their own state: no agreement required.
        assert!(
            validate_source_bindings(&image, &known, &empty, &empty, &empty, &|_| StorageKind::Copied)
                .is_ok()
        );
        // Unresolvable saved actors fail first.
        let partial: HashSet<String> = [actor_key(&actor(2, 1))].into();
        assert!(
            validate_source_bindings(&image, &partial, &empty, &empty, &empty, &|_| StorageKind::Copied)
                .is_err()
        );
    }
}