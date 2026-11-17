// SPDX-License-Identifier: GPL-2.0-or-later
//! Application precache live layer.
//! Port of `src/app/bootstrap/precache.ts`: `characterResourceRequests`,
//! `nativeQ2MonsterResources`, `applicationResourceRequests`, and
//! `prepareApplicationResources`. Catalog lookups (`catalog.product`),
//! the catalog resource legs (`monsterResources`, `equipmentResources`,
//! `weaponResources`, `q2.items.resourcePaths`), the simulation source
//! accessors, and the audio/effects preloads stay host-bound and reach
//! this module as resolved inputs or closures; the request shapes, the
//! family dispatch, the assembly order and guards, the Q2 transient
//! pass, the final media dedup, and the preload loop live here.

use std::collections::HashSet;

use quake_content::catalog_products::ProductExpectation;
use quake_content::monster_catalog::MonsterSourceDefinition;
use quake_content::q1_precache::{WORLD_MODELS, WORLD_SOUNDS};
use quake_content::q2_entities::Q2SpawnFields;
use quake_content::q2_foundation::{Q2_ROGUE_TRANSIENT_SOUNDS, Q2_TRANSIENT_SOUNDS};
use quake_content::q2_rerelease_live_ai::rerelease_reinforcement_list;
use quake_content::q2_resources::{Q2_CHARACTER_MODELS, Q2_CHARACTER_SOUNDS};
use quake_content::q2_runtime::Q2Entity;
use quake_content::q3_players::CUSTOM_SOUND_NAMES;
use quake_content::q3_presentation_media::{
    GIB_SOUND, JUMPPAD_SOUND, LAND_SOUND, RESPAWN_SOUND, SELECT_SOUND, TELE_IN_SOUND,
    TELE_OUT_SOUND, WATR_IN_SOUND, WATR_OUT_SOUND, WATR_UN_SOUND,
};
use quake_content::weapon_paths::{q2_registered_weapon_resources, Q2RegisteredWeapon};

/// `ResourceRequest` in TS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceRequest {
    pub content: String,
    pub path: String,
}

impl ResourceRequest {
    pub fn new(content: &str, path: &str) -> Self {
        ResourceRequest {
            content: content.to_string(),
            path: path.to_string(),
        }
    }

    /// `${content}\0${path}` dedup key.
    pub fn key(&self) -> String {
        format!("{}\0{}", self.content, self.path)
    }
}

fn request(content: &str, path: &str) -> ResourceRequest {
    ResourceRequest::new(content, path)
}

/// Ordered-unique copy, mirroring JS `Set` insertion order.
fn ordered_unique(values: &[String]) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for value in values {
        if seen.insert(value.clone()) {
            out.push(value.clone());
        }
    }
    out
}

// ---------------------------------------------------------------------------
// `characterResourceRequests`.
// ---------------------------------------------------------------------------

/// `Object.values(Q3_CHARACTER_SOUNDS)` in declaration order.
pub const Q3_CHARACTER_SOUND_PATHS: [&str; 10] = [
    SELECT_SOUND,
    GIB_SOUND,
    TELE_IN_SOUND,
    TELE_OUT_SOUND,
    RESPAWN_SOUND,
    LAND_SOUND,
    WATR_IN_SOUND,
    WATR_OUT_SOUND,
    WATR_UN_SOUND,
    JUMPPAD_SOUND,
];

/// Q1 player-like prefixes kept from the precache world walk.
pub const Q1_PLAYER_PREFIX: &str = "player/";

/// Q1 misc sounds kept from the precache world walk.
pub const Q1_MISC_SOUNDS: [&str; 7] = [
    "misc/h2ohit1.wav",
    "misc/outwater.wav",
    "misc/r_tele1.wav",
    "misc/r_tele2.wav",
    "misc/r_tele3.wav",
    "misc/r_tele4.wav",
    "misc/r_tele5.wav",
];

/// Keep a Q1 precache sound path.
pub fn keep_q1_precache_sound(path: &str) -> bool {
    path.starts_with(Q1_PLAYER_PREFIX) || Q1_MISC_SOUNDS.contains(&path)
}

/// Keep a Q1 precache model path
/// (`/^progs\/(player|eyes|h_player|gib[123]|s_bubble)\.(mdl|spr)$/`).
pub fn keep_q1_precache_model(path: &str) -> bool {
    let stems = [
        "player", "eyes", "h_player", "gib1", "gib2", "gib3", "s_bubble",
    ];
    let Some(stripped) = path.strip_prefix("progs/") else {
        return false;
    };
    let Some((stem, ext)) = stripped.rsplit_once('.') else {
        return false;
    };
    (ext == "mdl" || ext == "spr") && stems.contains(&stem)
}

/// Q1 world-walk collection shared by the slice and world-table forms:
/// kept sounds (prefixed `sound/`) in walk order, then kept models,
/// matching `precacheQ1World`'s sound block before its model block.
fn q1_character_requests<'a>(
    sounds: impl Iterator<Item = &'a str>,
    models: impl Iterator<Item = &'a str>,
    character: &str,
) -> Vec<ResourceRequest> {
    let mut paths: Vec<String> = Vec::new();
    for sound in sounds {
        if keep_q1_precache_sound(sound) {
            paths.push(format!("sound/{sound}"));
        }
    }
    for model in models {
        if keep_q1_precache_model(model) {
            paths.push(model.to_string());
        }
    }
    paths.iter().map(|path| request(character, path)).collect()
}

/// `characterResourceRequests` Q1 branch over caller-supplied
/// precache name lists (sounds first, then models, as walked).
pub fn character_resource_requests_q1(
    sounds: &[String],
    models: &[String],
    character: &str,
) -> Vec<ResourceRequest> {
    q1_character_requests(
        sounds.iter().map(String::as_str),
        models.iter().map(String::as_str),
        character,
    )
}

/// `characterResourceRequests` Q1 branch over `precacheQ1World`
/// itself (the `WORLD_SOUNDS`/`WORLD_MODELS` tables in source order).
pub fn character_resource_requests_q1_world(character: &str) -> Vec<ResourceRequest> {
    q1_character_requests(
        WORLD_SOUNDS.iter().copied(),
        WORLD_MODELS.iter().copied(),
        character,
    )
}

/// `characterResourceRequests`: `family` is the caller-resolved
/// `catalog.product(character).expectation.family`. The Q3 branch is
/// the character sounds plus the custom sound names, the Q2 branch is
/// the character models plus the character sounds (`*` dynamic names
/// kept, the rest `sound/`-prefixed), and every other family falls
/// through to the Q1 world walk, as in TS.
pub fn character_resource_requests(family: &str, character: &str) -> Vec<ResourceRequest> {
    if family == "q3" {
        return Q3_CHARACTER_SOUND_PATHS
            .iter()
            .chain(CUSTOM_SOUND_NAMES.iter())
            .map(|path| request(character, path))
            .collect();
    }
    if family == "q2" {
        let sounds = Q2_CHARACTER_SOUNDS.iter().map(|path| {
            if path.starts_with('*') {
                path.to_string()
            } else {
                format!("sound/{path}")
            }
        });
        return Q2_CHARACTER_MODELS
            .iter()
            .map(|path| path.to_string())
            .chain(sounds)
            .map(|path| request(character, &path))
            .collect();
    }
    character_resource_requests_q1_world(character)
}

// ---------------------------------------------------------------------------
// `nativeQ2MonsterResources`.
// ---------------------------------------------------------------------------

/// `rereleaseMedicReinforcements(entity.spawn.values)`:
/// (classname, strength) pairs parsed from the `reinforcements`
/// spawn value (the medic.ts parse and its default live in
/// `quake-content`; its empty-classname drop is inert here because
/// the TS `""` classname resolves to no creature resources).
pub fn rerelease_medic_reinforcements(spawn: &Q2SpawnFields) -> Vec<(String, i32)> {
    rerelease_reinforcement_list(spawn.get("reinforcements"))
}

/// Entity classnames in first-occurrence order
/// (`new Set(entities.map(entity => entity.classname))`). Also the
/// set handed to `q2.items.resourcePaths` in the Q2 leg.
pub fn q2_entity_classnames(entities: &[Q2Entity]) -> Vec<String> {
    ordered_unique(
        &entities
            .iter()
            .map(|entity| entity.classname.clone())
            .collect::<Vec<_>>(),
    )
}

/// Classname set of `nativeQ2MonsterResources`: entity classnames,
/// plus — rerelease sources only — the medic reinforcement
/// classnames of every `monster_medic`/`monster_medic_commander`
/// entity, in entity then reinforcement order.
pub fn native_q2_monster_classnames(
    source: Option<&MonsterSourceDefinition>,
    entities: &[Q2Entity],
) -> Vec<String> {
    let mut classnames = q2_entity_classnames(entities);
    if source.is_some_and(|source| source.edition == "rerelease") {
        for entity in entities {
            if entity.classname == "monster_medic" || entity.classname == "monster_medic_commander"
            {
                for (classname, _) in rerelease_medic_reinforcements(&entity.spawn) {
                    if !classnames.contains(&classname) {
                        classnames.push(classname);
                    }
                }
            }
        }
    }
    classnames
}

/// `nativeQ2MonsterResources`: each classname's creature resources
/// from `source` (missing source or creature yields none), tagged
/// with `content`.
pub fn native_q2_monster_resources(
    content: &str,
    source: Option<&MonsterSourceDefinition>,
    entities: &[Q2Entity],
) -> Vec<ResourceRequest> {
    let mut out = Vec::new();
    for classname in native_q2_monster_classnames(source, entities) {
        let resources = source
            .and_then(|source| {
                source
                    .creatures
                    .iter()
                    .find(|(name, _)| name == &classname)
                    .map(|(_, creature)| creature.resources.as_slice())
            })
            .unwrap_or(&[]);
        for path in resources {
            out.push(request(content, path));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// `append` closure and the final media filter/dedup.
// ---------------------------------------------------------------------------

/// Append model/sound paths with the Q1/Q2 normalization used in TS:
/// models skip `""` and `*`-dynamic names; sounds skip `""` and are
/// `sound/`-prefixed unless already prefixed or `*`-dynamic.
fn append_normalized_strs(
    requests: &mut Vec<ResourceRequest>,
    content: &str,
    models: &[&str],
    sounds: &[&str],
) {
    for model in models
        .iter()
        .filter(|path| !path.is_empty() && !path.starts_with('*'))
    {
        requests.push(request(content, model));
    }
    for sound in sounds.iter().filter(|path| !path.is_empty()) {
        if sound.starts_with("sound/") || sound.starts_with('*') {
            requests.push(request(content, sound));
        } else {
            requests.push(request(content, &format!("sound/{sound}")));
        }
    }
}

/// Append model/sound paths with the Q1/Q2 normalization used in TS.
pub fn append_normalized(
    requests: &mut Vec<ResourceRequest>,
    content: &str,
    models: &[String],
    sounds: &[String],
) {
    let models: Vec<&str> = models.iter().map(String::as_str).collect();
    let sounds: Vec<&str> = sounds.iter().map(String::as_str).collect();
    append_normalized_strs(requests, content, &models, &sounds);
}

/// `/\.(mdl|md2|md3|spr|sp2|wav|ogg)$/i` media gate of the final dedup.
pub fn is_precache_media_path(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    [".mdl", ".md2", ".md3", ".spr", ".sp2", ".wav", ".ogg"]
        .iter()
        .any(|extension| path.ends_with(extension))
}

/// `/\.(wav|ogg)$/i` sound gate of the preload loop.
pub fn is_precache_sound_path(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.ends_with(".wav") || path.ends_with(".ogg")
}

/// `applicationResourceRequests` tail: media-extension filter plus
/// the `Map` dedup on `${content}\0${path}`, in first-insertion
/// order (a duplicate overwrites the same `{content, path}` value,
/// so only the order is observable).
pub fn dedupe_precache_requests(requests: Vec<ResourceRequest>) -> Vec<ResourceRequest> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for request in requests {
        if !is_precache_media_path(&request.path) {
            continue;
        }
        if seen.insert(request.key()) {
            out.push(request);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// `applicationResourceRequests`.
// ---------------------------------------------------------------------------

/// `monsterSources.find(source => family/edition match and
/// source.program === product.campaign)` for the native product.
pub fn find_monster_source<'a>(
    sources: &'a [MonsterSourceDefinition],
    product: &ProductExpectation,
) -> Option<&'a MonsterSourceDefinition> {
    sources.iter().find(|source| {
        source.family == product.family
            && source.edition == product.edition
            && source.program == product.campaign
    })
}

/// `recipe.weapons.find(weapon => product(weapon.content) is q1)`,
/// resolving each weapon's product in order until the first match.
pub fn first_q1_weapon_content<'a>(
    weapon_contents: &'a [String],
    product_of: &impl Fn(&str) -> ProductExpectation,
) -> Option<&'a str> {
    weapon_contents
        .iter()
        .find(|content| product_of(content).family == "q1")
        .map(String::as_str)
}

/// Q2 transient pass: for every content in
/// `new Set([native, ...requests.contents])` (snapshotted before
/// appending) whose product is Q2, append the transient sounds;
/// rerelease editions and the rogue campaign also get the rogue
/// transient sounds.
pub fn append_q2_transient_sounds(
    requests: &mut Vec<ResourceRequest>,
    native: &str,
    product_of: impl Fn(&str) -> ProductExpectation,
) {
    let mut contents: Vec<String> = vec![native.to_string()];
    for request in requests.iter() {
        if !contents.contains(&request.content) {
            contents.push(request.content.clone());
        }
    }
    for content in &contents {
        let product = product_of(content);
        if product.family == "q2" {
            append_normalized_strs(requests, content, &[], Q2_TRANSIENT_SOUNDS);
            if product.edition == "rerelease" || product.campaign == "rogue" {
                append_normalized_strs(requests, content, &[], Q2_ROGUE_TRANSIENT_SOUNDS);
            }
        }
    }
}

/// Model/sound name lists of one simulation source leg
/// (`game.precaches` or the QuakeC `precacheNames` pair).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrecacheNames {
    pub models: Vec<String>,
    pub sounds: Vec<String>,
}

/// A Q1/Q1-weapons source leg: `game` is an identity token for the
/// source's `game` object, used by the `q1Weapons.game !== q1?.game`
/// guard; `names` are its precache models/sounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrecacheGameLeg {
    pub game: usize,
    pub names: PrecacheNames,
}

/// The Q2 source leg: live entities, the caller-resolved
/// `items.resourcePaths(q2_entity_classnames(entities))` paths, the
/// registered weapons, and `game.options.edition === "rerelease"`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PrecacheLeg {
    pub entities: Vec<Q2Entity>,
    pub item_paths: Vec<String>,
    pub weapons: Vec<Q2RegisteredWeapon>,
    pub rerelease: bool,
}

/// Resolved inputs of `applicationResourceRequests`: the native map
/// content, the character content, the catalog resource legs, the
/// weapon provider contents (for the first-Q1-weapon find), the
/// monster sources, and one leg per simulation source accessor
/// (`None` mirrors a `null` source).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationResourceInput {
    pub native: String,
    pub character_content: String,
    pub monster_requests: Vec<ResourceRequest>,
    pub equipment_requests: Vec<ResourceRequest>,
    pub weapon_requests: Vec<ResourceRequest>,
    pub weapon_contents: Vec<String>,
    pub monster_sources: Vec<MonsterSourceDefinition>,
    pub q1: Option<PrecacheGameLeg>,
    pub quakec: Option<PrecacheNames>,
    pub q1_weapons: Option<PrecacheGameLeg>,
    pub q2: Option<Q2PrecacheLeg>,
}

/// `applicationResourceRequests`: character, monster, equipment, and
/// weapon requests first, then the Q1, QuakeC, distinct-Q1-weapons,
/// and Q2 source legs, the Q2 transient pass, and the final media
/// dedup. `product_of` is the caller-bound
/// `catalog.product(content).expectation` lookup.
pub fn application_resource_requests(
    input: ApplicationResourceInput,
    product_of: impl Fn(&str) -> ProductExpectation,
) -> Vec<ResourceRequest> {
    let native = input.native.as_str();
    let character_family = product_of(&input.character_content).family;
    let mut requests: Vec<ResourceRequest> =
        character_resource_requests(character_family, &input.character_content);
    requests.extend(input.monster_requests.iter().cloned());
    requests.extend(input.equipment_requests.iter().cloned());
    requests.extend(input.weapon_requests.iter().cloned());
    if let Some(q1) = &input.q1 {
        append_normalized(&mut requests, native, &q1.names.models, &q1.names.sounds);
    }
    if let Some(quakec) = &input.quakec {
        append_normalized(&mut requests, native, &quakec.models, &quakec.sounds);
    }
    if let Some(q1_weapons) = &input.q1_weapons {
        // `q1Weapons.game !== q1?.game`: a missing Q1 source differs.
        let distinct = input
            .q1
            .as_ref()
            .is_none_or(|q1| q1.game != q1_weapons.game);
        if distinct {
            if let Some(weapon) = first_q1_weapon_content(&input.weapon_contents, &product_of) {
                append_normalized(
                    &mut requests,
                    weapon,
                    &q1_weapons.names.models,
                    &q1_weapons.names.sounds,
                );
            }
        }
    }
    if let Some(q2) = &input.q2 {
        let product = product_of(native);
        let source = find_monster_source(&input.monster_sources, &product);
        requests.extend(native_q2_monster_resources(native, source, &q2.entities));
        for path in &q2.item_paths {
            requests.push(request(native, path));
        }
        for path in q2_registered_weapon_resources(&q2.weapons, q2.rerelease) {
            requests.push(request(native, &path));
        }
        let mut models: Vec<&str> = Vec::new();
        let mut sounds: Vec<&str> = Vec::new();
        for entity in &q2.entities {
            models.extend([
                entity.model.as_str(),
                entity.model2.as_str(),
                entity.model3.as_str(),
                entity.model4.as_str(),
            ]);
            sounds.extend([entity.noise.as_str(), entity.sound.as_str()]);
        }
        append_normalized_strs(&mut requests, native, &models, &sounds);
    }
    append_q2_transient_sounds(&mut requests, native, &product_of);
    dedupe_precache_requests(requests)
}

// ---------------------------------------------------------------------------
// `prepareApplicationResources`.
// ---------------------------------------------------------------------------

/// Q2 skin-split prefix for dynamic player sounds
/// (`skin.split("/")[0] || "male"`).
pub fn q2_player_skin_prefix(skin: &str) -> String {
    skin.split('/')
        .next()
        .filter(|part| !part.is_empty())
        .unwrap_or("male")
        .to_string()
}

/// Skins a Q2 `*`-dynamic sound preloads under:
/// `new Set(q2Skins.length === 0 ? ["male"] : q2Skins)` — full skin
/// strings deduplicated in order, before any prefix split.
pub fn q2_dynamic_sound_skins(skins: &[String]) -> Vec<String> {
    if skins.is_empty() {
        return vec!["male".to_string()];
    }
    ordered_unique(skins)
}

/// Progress message for request index.
pub fn precache_progress(index: usize, total: usize) -> String {
    format!("Preparing resources {}/{}...", index + 1, total)
}

/// Per-request preload failure line (the `catch` print).
pub fn skipped_resource_message(content: &str, path: &str, error: &str) -> String {
    format!("Optional resource preload skipped: {content}/{path}: {error}\n")
}

/// Character-footsteps preload failure line (the final `catch` print).
pub fn skipped_footsteps_message(error: &str) -> String {
    format!("Optional character footsteps preload skipped: {error}\n")
}

/// `prepareApplicationResources`: preload every request in order,
/// reporting progress before each, then preload character footsteps.
/// `requests` is the `applicationResourceRequests` result and
/// `q2_skins` the caller-resolved Q2 player skins (collected before
/// the loop, as in TS). Sounds route to `preload_sound` — Q2
/// `*`-dynamic sounds once per unique skin with the skin prefix,
/// other sounds without one — and everything else to
/// `preload_model`. A failure prints the skipped line and the loop
/// continues; `yield_now` runs after every request (`Bun.sleep(0)`).
#[allow(clippy::too_many_arguments)]
pub fn prepare_application_resources(
    requests: &[ResourceRequest],
    q2_skins: &[String],
    product_of: impl Fn(&str) -> ProductExpectation,
    mut preload_sound: impl FnMut(&str, &str, Option<&str>) -> Result<(), String>,
    mut preload_model: impl FnMut(&str, &str) -> Result<(), String>,
    mut preload_character_footsteps: impl FnMut() -> Result<(), String>,
    mut progress: impl FnMut(&str),
    mut print: impl FnMut(&str),
    mut yield_now: impl FnMut(),
) {
    for (index, request) in requests.iter().enumerate() {
        progress(&precache_progress(index, requests.len()));
        let mut result: Result<(), String> = Ok(());
        if is_precache_sound_path(&request.path) {
            if request.path.starts_with('*') && product_of(&request.content).family == "q2" {
                for skin in q2_dynamic_sound_skins(q2_skins) {
                    result = preload_sound(
                        &request.content,
                        &request.path,
                        Some(&q2_player_skin_prefix(&skin)),
                    );
                    if result.is_err() {
                        break;
                    }
                }
            } else {
                result = preload_sound(&request.content, &request.path, None);
            }
        } else {
            result = preload_model(&request.content, &request.path);
        }
        if let Err(error) = result {
            print(&skipped_resource_message(
                &request.content,
                &request.path,
                &error,
            ));
        }
        yield_now();
    }
    if let Err(error) = preload_character_footsteps() {
        print(&skipped_footsteps_message(&error));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q1_sound_keep_list() {
        assert!(keep_q1_precache_sound("player/plyrjmp.wav"));
        assert!(keep_q1_precache_sound("misc/r_tele2.wav"));
        assert!(!keep_q1_precache_sound("misc/other.wav"));
    }

    #[test]
    fn q1_model_keep_list() {
        assert!(keep_q1_precache_model("progs/player.mdl"));
        assert!(keep_q1_precache_model("progs/s_bubble.spr"));
        assert!(!keep_q1_precache_model("progs/monster.mdl"));
        assert!(!keep_q1_precache_model("progs/player.txt"));
    }

    #[test]
    fn dedupe_keeps_only_media_and_dedups() {
        let requests = vec![
            ResourceRequest {
                content: "c1".to_string(),
                path: "progs/a.mdl".to_string(),
            },
            ResourceRequest {
                content: "c1".to_string(),
                path: "progs/a.mdl".to_string(),
            },
            ResourceRequest {
                content: "c1".to_string(),
                path: "scripts/a.txt".to_string(),
            },
        ];
        let out = dedupe_precache_requests(requests);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].path, "progs/a.mdl");
    }

    #[test]
    fn progress_and_skin_prefix() {
        assert_eq!(precache_progress(0, 10), "Preparing resources 1/10...");
        assert_eq!(q2_player_skin_prefix("female/skin.q2.png"), "female");
        assert_eq!(q2_player_skin_prefix(""), "male");
        assert_eq!(q2_player_skin_prefix("/skin"), "male");
    }

    #[test]
    fn append_normalizes_sound_prefix() {
        let mut requests = Vec::new();
        append_normalized(
            &mut requests,
            "c1",
            &[
                "".to_string(),
                "progs/a.mdl".to_string(),
                "*dyn".to_string(),
            ],
            &[
                "".to_string(),
                "foo.wav".to_string(),
                "sound/bar.wav".to_string(),
                "*dyn".to_string(),
            ],
        );
        assert_eq!(requests.len(), 4);
        assert!(requests.iter().any(|r| r.path == "sound/foo.wav"));
        assert!(requests.iter().any(|r| r.path == "sound/bar.wav"));
        assert!(requests.iter().any(|r| r.path == "*dyn"));
    }
}
