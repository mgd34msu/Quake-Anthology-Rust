// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest monster planning.
//! Port of `src/app/bootstrap/simulation/guest-monsters.ts`: replaced
//! authored monsters are removed from the entity text handed to the
//! guest and admitted as shared monsters instead. Obligations only
//! the guest can discharge stay guest-native and are reported visibly.

use std::collections::HashSet;

use quake_content::q2_entities::{parse_q2_entities, Q2SpawnFields};
use quake_core::impulse::js_number;
use quake_foundation::{IdIndex, StringTable};
use quake_persistence::recipe::{EnemySelection, MonsterSelectionTarget};

/// Q2 edition selecting spawn parsing and inhibition flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonsterEdition {
    Classic,
    Rerelease,
}

/// Authored map family for the ordinary monster sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthoredFamily {
    Q1,
    Q2,
    Q3,
}

/// Match mode for spawn inhibition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

/// Ordinary Q1 monsters from `monster-runtime.ts`.
pub const Q1_ORDINARY_MONSTERS: &[&str] = &[
    "monster_army_infected",
    "monster_knight_infected",
    "monster_enforcer_infected",
    "monster_hell_knight_infected",
    "monster_demodog",
    "monster_ranged_knight",
    "monster_ogre_rocket",
    "monster_army",
    "monster_dog",
    "monster_knight",
    "monster_enforcer",
    "monster_demon1",
    "monster_ogre",
    "monster_ogre_marksman",
    "monster_hell_knight",
    "monster_shambler",
    "monster_wizard",
    "monster_shalrath",
    "monster_tarbaby",
    "monster_fish",
    "monster_zombie",
    "monster_scourge",
    "monster_gremlin",
    "monster_eel",
    "monster_sword",
    "monster_wrath",
    "monster_mummy",
    "monster_lava_man",
];

/// Ordinary Q2 monsters from `monster-runtime.ts`.
pub const Q2_ORDINARY_MONSTERS: &[&str] = &[
    "monster_soldier",
    "monster_soldier_light",
    "monster_soldier_ss",
    "monster_infantry",
    "monster_berserk",
    "monster_gladiator",
    "monster_gunner",
    "monster_parasite",
    "monster_flyer",
    "monster_floater",
    "monster_hover",
    "monster_mutant",
    "monster_chick",
    "monster_tank",
    "monster_tank_commander",
    "monster_flipper",
    "monster_brain",
    "monster_gekk",
    "monster_chick_heat",
    "monster_soldier_ripper",
    "monster_soldier_hypergun",
    "monster_soldier_lasergun",
    "monster_stalker",
    "monster_daedalus",
];

/// One selected monster replacement.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestMonsterReplacement {
    pub ordinal: usize,
    pub classname: String,
    pub fields: Vec<(String, String)>,
    pub definition: MonsterSelectionTarget,
}

/// One guest-native monster obligation.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestMonsterKept {
    pub classname: String,
    pub reason: String,
}

/// Guest monster admission plan.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestMonsterPlan {
    pub entities: String,
    pub replacements: Vec<GuestMonsterReplacement>,
    pub kept: Vec<GuestMonsterKept>,
}

/// `Number(fields.values.get("spawnflags") ?? 0)` in `guest-monsters.ts`:
/// the JS number, formatted verbatim by the spawn-flags reason below and
/// narrowed through JS `ToInt32` wherever TS applies `&`.
fn spawn_flags(entity: &Q2SpawnFields) -> f64 {
    entity.get("spawnflags").map(js_number).unwrap_or(0.0)
}

/// ECMA-262 `ToInt32`: NaN and infinities become 0; other values truncate
/// toward zero and wrap modulo 2^32 into the signed range.
fn js_to_int32(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let mut reduced = value % 4294967296.0;
    if reduced < 0.0 {
        reduced += 4294967296.0;
    } else if reduced >= 2147483648.0 {
        reduced -= 4294967296.0;
    }
    reduced.trunc() as i32
}

fn inhibited(entity: &Q2SpawnFields, edition: MonsterEdition, skill: i32, mode: MatchMode) -> bool {
    let flags = js_to_int32(spawn_flags(entity));
    if mode == MatchMode::Deathmatch {
        return (flags & 2048) != 0;
    }
    if edition == MonsterEdition::Rerelease {
        if mode == MatchMode::Coop && (flags & 4096) != 0 {
            return true;
        }
        if mode != MatchMode::Coop && (flags & 16384) != 0 {
            return true;
        }
    }
    (flags
        & match skill {
            0 => 256,
            1 => 512,
            _ => 1024,
        })
        != 0
}

/// Top-level brace spans of each entity in authored order.
fn entity_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut depth = 0;
    let mut start: Option<usize> = None;
    let mut quoted = false;
    for (index, char) in text.char_indices() {
        if quoted {
            if char == '"' {
                quoted = false;
            }
            continue;
        }
        match char {
            '"' => quoted = true,
            '{' => {
                if depth == 0 {
                    start = Some(index);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(start) = start.take() {
                        spans.push((start, index + 1));
                    }
                }
            }
            _ => {}
        }
    }
    spans
}

/// `filterEntityText`: entity text restricted to the given authored
/// ordinals, preserving exact authored bytes. Ordinal 0 is always kept.
pub fn filter_entity_text(text: &str, keep: &HashSet<usize>) -> String {
    entity_spans(text)
        .into_iter()
        .enumerate()
        .filter(|(ordinal, _)| *ordinal == 0 || keep.contains(ordinal))
        .map(|(_, (start, end))| format!("{}\n", &text[start..end]))
        .collect()
}

/// `planGuestMonsters`.
pub fn plan_guest_monsters(
    entities: &str,
    edition: MonsterEdition,
    authored_family: AuthoredFamily,
    selection: &EnemySelection,
    skill: i32,
    mode: MatchMode,
    projection: bool,
) -> Result<GuestMonsterPlan, String> {
    let EnemySelection::Replace {
        default,
        by_classname,
    } = selection
    else {
        return Err("Guest monster planning requires a replace enemy selection".to_string());
    };
    let authored = parse_q2_entities(entities, edition == MonsterEdition::Rerelease)?;
    let ordinary: HashSet<&str> = match authored_family {
        AuthoredFamily::Q1 => Q1_ORDINARY_MONSTERS.iter().copied().collect(),
        AuthoredFamily::Q2 => Q2_ORDINARY_MONSTERS.iter().copied().collect(),
        AuthoredFamily::Q3 => Q1_ORDINARY_MONSTERS
            .iter()
            .chain(Q2_ORDINARY_MONSTERS.iter())
            .copied()
            .collect(),
    };
    let inhibition = match authored_family {
        AuthoredFamily::Q1 => 0xf00,
        AuthoredFamily::Q2 => match edition {
            MonsterEdition::Rerelease => 0xff00,
            MonsterEdition::Classic => 0x1f00,
        },
        AuthoredFamily::Q3 => match edition {
            MonsterEdition::Rerelease => 0xff00,
            MonsterEdition::Classic => 0x1f00,
        },
    };

    let mut replacements = Vec::new();
    let mut kept = Vec::new();
    let mut removed = HashSet::new();
    for entity in &authored {
        let classname = &entity.classname;
        if !classname.starts_with("monster_") {
            continue;
        }
        let target = by_classname
            .iter()
            .find(|(name, _)| name == classname)
            .map(|(_, target)| target)
            .unwrap_or(default);
        if matches!(target, MonsterSelectionTarget::Native { .. }) {
            continue;
        }
        let fields = &entity.values;
        let flags = spawn_flags(entity);
        let flag_bits = js_to_int32(flags);
        let keep = |reason: &str, kept: &mut Vec<GuestMonsterKept>| {
            kept.push(GuestMonsterKept {
                classname: classname.clone(),
                reason: reason.to_string(),
            })
        };

        if !projection {
            keep(
                "guest has no declared combat profile to project selected monsters",
                &mut kept,
            );
            continue;
        }
        if !ordinary.contains(classname.as_str()) {
            keep(
                "authored obligations are not preserved by selected admission",
                &mut kept,
            );
            continue;
        }
        if (flag_bits & !inhibition & !1) != 0 {
            keep(
                &format!("spawn flags {flags} need guest-native handling"),
                &mut kept,
            );
            continue;
        }
        if !entity.get("targetname").unwrap_or("").is_empty() {
            keep("triggered monsters stay guest-native", &mut kept);
            continue;
        }
        if !entity.get("deathtarget").unwrap_or("").is_empty()
            || !entity.get("killtarget").unwrap_or("").is_empty()
        {
            keep("death target chains stay guest-native", &mut kept);
            continue;
        }
        if !entity.get("combattarget").unwrap_or("").is_empty() {
            keep("combat targets stay guest-native", &mut kept);
            continue;
        }
        if !entity.get("item").unwrap_or("").is_empty() {
            keep("item drops stay guest-native", &mut kept);
            continue;
        }
        if inhibited(entity, edition, skill, mode) {
            continue;
        }
        replacements.push(GuestMonsterReplacement {
            ordinal: entity.ordinal,
            classname: classname.clone(),
            fields: fields.clone(),
            definition: target.clone(),
        });
        removed.insert(entity.ordinal);
    }

    if replacements.is_empty() {
        return Ok(GuestMonsterPlan {
            entities: entities.to_string(),
            replacements,
            kept,
        });
    }
    let spans = entity_spans(entities);
    if spans.len() != authored.len() {
        return Err("Native monster admission could not segment the authored entities".to_string());
    }
    let text = authored
        .iter()
        .filter(|entity| !removed.contains(&entity.ordinal))
        .map(|entity| {
            let (start, end) = spans[entity.ordinal];
            format!("{}\n", &entities[start..end])
        })
        .collect();
    Ok(GuestMonsterPlan {
        entities: text,
        replacements,
        kept,
    })
}

/// Admitted-once replacement plans per (entity text, edition).
/// Port of `GuestMonsterPlans` in `guest-monsters.ts`: the entity text is
/// interned in a shared [`StringTable`], the (text id, edition) pair is the
/// [`IdIndex`] key, and the plan lives in a dense array the index points
/// into. A plan depends only on the recipe and options, so it is computed
/// on first demand (via the injected `compute` callback) and never
/// invalidated. A `None` plan is cached too, matching the TS
/// `GuestMonsterPlan | null` slots. Null plans carry no host effects.
pub struct GuestMonsterPlans {
    texts: StringTable,
    index: IdIndex,
    plans: Vec<Option<GuestMonsterPlan>>,
    compute: Box<dyn FnMut(&str, MonsterEdition) -> Option<GuestMonsterPlan>>,
}

impl GuestMonsterPlans {
    /// Creates an empty plan cache. `compute` is invoked once per unseen
    /// (text, edition) pair and must return the admission plan for it, or
    /// `None` when no replacement selection applies.
    pub fn new<F: FnMut(&str, MonsterEdition) -> Option<GuestMonsterPlan> + 'static>(
        compute: F,
    ) -> Self {
        Self {
            // TS passes `() => 0`: texts are identity keys only, no name
            // classification is stored on this table.
            texts: StringTable::with_classifier(|_| 0),
            index: IdIndex::new(),
            plans: Vec::new(),
            compute: Box::new(compute),
        }
    }

    /// The memoized plan for `text` under `edition`, computing it on first
    /// demand. Returns `None` when the `compute` callback returns `None`.
    pub fn plan(&mut self, text: &str, edition: MonsterEdition) -> Option<GuestMonsterPlan> {
        let key = self.texts.intern(text);
        let discriminator = match edition {
            MonsterEdition::Classic => 0,
            MonsterEdition::Rerelease => 1,
        };
        let found = self.index.find(key, discriminator);
        if found >= 0 {
            return self.plans[found as usize].clone();
        }
        let plan = (self.compute)(text, edition);
        self.index.reserve(1);
        self.index
            .insert(key, discriminator, self.plans.len() as i32);
        self.plans.push(plan.clone());
        plan
    }

    /// The guest entity string with replaced monsters stripped, or the text
    /// unchanged when no plan applies.
    pub fn entities(&mut self, text: &str, edition: MonsterEdition) -> String {
        match self.plan(text, edition) {
            Some(plan) => plan.entities,
            None => text.to_string(),
        }
    }
}
