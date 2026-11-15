// SPDX-License-Identifier: GPL-2.0-or-later
//! Application monster sources and bot assets.
//! Port of `registerSelectedQ1Expansion` (`monster-sources.ts`),
//! `createSelectedQ2MonsterModules` (`q2-monster-sources.ts`), and
//! `loadApplicationBotAssets` (`bot-assets.ts`) from
//! `src/app/bootstrap/simulation/`.
//!
//! Q1 expansion selection mirrors the TS branch: hipnotic/rogue go
//! through the mission-pack path (no addon context), other programs
//! build an addon context. Q2 selection mirrors the edition/program
//! pack rule plus the rerelease expansion label. Bot assets mirror the
//! `loadBotAssets` decision tree (Q3 authority wins, rerelease
//! knowledge when `bots/weapons.txt` exists, Q3 fallback otherwise)
//! with the arsenal weapon replacement and provenance note.
//!
//! Mounted-content loading stays behind [`BotAssetCatalog`] so the
//! selection logic runs without the content layer.

use quake_bots::behavior::assets::{asset_hash_entry, asset_key, asset_list};
use quake_content::monster_catalog::MonsterSourceDefinition;
use quake_content::q1_expansion_monsters::q1_expansion_monster_sources;
use quake_content::q1_expansion_monsters::q1_addon_monster_sources;
use quake_content::q1_monster_sources::q1_monster_sources;
use quake_content::q2_monster_sources::q2_monster_sources;
use quake_content::q2_runtime::{MockQ2Host, Q2Edition, Q2Foundation, Q2GameMode, Q2GameOptions};

// ---------------------------------------------------------------------------
// Q1 expansion selection.
// ---------------------------------------------------------------------------

/// Q1 program for expansion selection (`monster-sources.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1ExpansionProgram {
    Hipnotic,
    Rogue,
    Dopa,
    Mg1,
    Mg3,
}

impl Q1ExpansionProgram {
    pub fn name(self) -> &'static str {
        match self {
            Q1ExpansionProgram::Hipnotic => "hipnotic",
            Q1ExpansionProgram::Rogue => "rogue",
            Q1ExpansionProgram::Dopa => "dopa",
            Q1ExpansionProgram::Mg1 => "mg1",
            Q1ExpansionProgram::Mg3 => "mg3",
        }
    }

    /// Mission-pack path (no addon context returned).
    pub fn mission_pack(self) -> bool {
        matches!(self, Q1ExpansionProgram::Hipnotic | Q1ExpansionProgram::Rogue)
    }
}

/// Result of `registerSelectedQ1Expansion`: the selected monster
/// sources plus whether an addon context was built.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ExpansionSelection {
    pub program: String,
    pub sources: Vec<MonsterSourceDefinition>,
    pub addon_context: bool,
}

/// `registerSelectedQ1Expansion` (`monster-sources.ts`): hipnotic and
/// rogue register mission-pack monsters directly; dopa/mg1/mg3 build a
/// `Q1AddonContext` wrapping the base.
pub fn register_selected_q1_expansion(program: Q1ExpansionProgram) -> Q1ExpansionSelection {
    if program.mission_pack() {
        let sources = q1_expansion_monster_sources();
        let selected = sources
            .into_iter()
            .filter(|source| source.program == program.name())
            .collect::<Vec<_>>();
        // Classic and rerelease variants share the program name; the
        // TS registration picks the edition internally. Keep both
        // variants so the composition can select by edition.
        Q1ExpansionSelection {
            program: program.name().to_string(),
            sources: if selected.is_empty() { q1_expansion_monster_sources() } else { selected },
            addon_context: false,
        }
    } else {
        // Addon path: `Q1Base` + `Q1AddonContext` + addon monsters.
        // The Rust addon sources carry the dopa/mg1/mg3 creatures.
        let sources: Vec<MonsterSourceDefinition> = q1_addon_monster_sources()
            .into_iter()
            .filter(|source| source.program == program.name())
            .collect();
        Q1ExpansionSelection { program: program.name().to_string(), sources, addon_context: true }
    }
}

// ---------------------------------------------------------------------------
// Q2 monster modules.
// ---------------------------------------------------------------------------

/// Q2 pack names (`q2-monster-sources.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2Pack {
    Xatrix,
    Rogue,
}

impl Q2Pack {
    pub fn name(self) -> &'static str {
        match self {
            Q2Pack::Xatrix => "xatrix",
            Q2Pack::Rogue => "rogue",
        }
    }
}

/// Selected packs for `createSelectedQ2MonsterModules`: rerelease
/// always builds xatrix + rogue; classic builds only the named pack.
pub fn selected_q2_packs(edition: Q2Edition, program: &str) -> Vec<Q2Pack> {
    if edition == Q2Edition::Rerelease {
        vec![Q2Pack::Xatrix, Q2Pack::Rogue]
    } else {
        match program {
            "xatrix" => vec![Q2Pack::Xatrix],
            "rogue" => vec![Q2Pack::Rogue],
            _ => Vec::new(),
        }
    }
}

/// Rerelease expansion label (`registerQ2RereleaseMonsters`):
/// `base` for baseq2, `mg1` for mg2, else the program name.
pub fn rerelease_expansion(program: &str) -> String {
    match program {
        "baseq2" => "base".to_string(),
        "mg2" => "mg1".to_string(),
        other => other.to_string(),
    }
}

/// Module record from `createSelectedQ2MonsterModules` (subset): the
/// monster set is the foundation's registered table; `packs` records
/// the selected packs and `rerelease` whether the rerelease module
/// was appended.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonsterModuleSelection {
    pub packs: Vec<Q2Pack>,
    pub rerelease: bool,
    pub expansion: String,
}

/// Build the Q2 monster module selection for an edition/program by
/// constructing the foundation the TS `createGame` callback builds.
/// The base monster set is always present; packs and rerelease are
/// recorded for the spawn-module order.
pub fn create_selected_q2_monster_modules(
    edition: Q2Edition,
    program: &str,
    skill: i32,
    max_clients: i32,
    map_name: &str,
) -> (Q2Foundation<MockQ2Host>, Q2MonsterModuleSelection) {
    let options = Q2GameOptions {
        edition,
        mode: Q2GameMode::Singleplayer,
        skill,
        map_name: map_name.to_string(),
        max_clients,
        provider: "q2".to_string(),
        deathmatch_flags: 0,
    };
    let host = MockQ2Host::new(0.0, 7);
    let game = Q2Foundation::new(host, options);
    let packs = selected_q2_packs(edition, program);
    let rerelease = edition == Q2Edition::Rerelease;
    let expansion = rerelease_expansion(program);
    (game, Q2MonsterModuleSelection { packs, rerelease, expansion })
}

// ---------------------------------------------------------------------------
// Bot assets.
// ---------------------------------------------------------------------------

/// Bot asset authority (`bot-assets.ts` `loadBotAssets`): Q3 wins when
/// a Q3 source is present; otherwise rerelease knowledge when the
/// native `bots/weapons.txt` exists (with the sibling fallback);
/// otherwise the Q3 fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotAssetKind {
    Q3,
    Rerelease,
}

/// Which rerelease knowledge source the selection resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RereleaseSource {
    Q1,
    Q2,
}

impl RereleaseSource {
    pub fn name(self) -> &'static str {
        match self {
            RereleaseSource::Q1 => "q1-rerelease",
            RereleaseSource::Q2 => "q2-rerelease",
        }
    }
}

/// Simulation authority probe input to the decision tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimulationAuthority {
    Q3,
    Q1,
    Q2,
}

/// Resolved application bot assets (`ApplicationBotAssets` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationBotAssets {
    pub kind: BotAssetKind,
    pub rerelease_source: Option<RereleaseSource>,
    /// `bots/*.txt` file names the loader enumerated.
    pub robot_files: Vec<String>,
    /// Provenance digest bytes (empty when no legacy provenance).
    pub provenance: Vec<u8>,
}

/// Catalog seam: mounted content the loader would read. The real
/// loader enumerates `bots/*.txt` through the mounts; tests supply
/// the table directly.
pub trait BotAssetCatalog {
    /// Whether `bots/weapons.txt` exists in the mounted product.
    fn has_weapon_knowledge(&self, product: &str) -> bool;
    /// File names under `bots/` (already filtered by `asset_list`
    /// semantics at the call site).
    fn bot_files(&self, product: &str) -> Vec<String>;
    /// Sibling rerelease product id installed for a family, if any.
    fn sibling(&self, family: &str) -> Option<String>;
    /// Product id that carries the Q3 fallback assets.
    fn q3_product(&self) -> &str;
    /// Language for server localization.
    fn language(&self) -> String;
}

/// `loadApplicationBotAssets` decision tree (`bot-assets.ts`):
/// Q3 authority short-circuits; native weapons present means the
/// rerelease path with knowledge + localization; otherwise Q3
/// fallback. Sibling fallback covers classic products without their
/// own files.
pub fn load_application_bot_assets(
    catalog: &dyn BotAssetCatalog,
    authority: SimulationAuthority,
    legacy_provenance: bool,
) -> Result<ApplicationBotAssets, String> {
    if authority == SimulationAuthority::Q3 {
        let product = catalog.q3_product().to_string();
        let files = catalog.bot_files(&product);
        return Ok(ApplicationBotAssets {
            kind: BotAssetKind::Q3,
            rerelease_source: None,
            robot_files: files,
            provenance: provenance_digest(legacy_provenance, &product, "q3"),
        });
    }
    let family = if authority == SimulationAuthority::Q1 { "q1" } else { "q2" };
    // Native files for the primary product; the sibling rerelease
    // product stands in when the classic product ships none.
    let primary_has = catalog.has_weapon_knowledge("primary");
    let has_weapons = if primary_has {
        true
    } else if let Some(sibling) = catalog.sibling(family) {
        catalog.has_weapon_knowledge(&sibling)
    } else {
        false
    };
    if has_weapons {
        let source = if authority == SimulationAuthority::Q1 {
            RereleaseSource::Q1
        } else {
            RereleaseSource::Q2
        };
        let product = if primary_has { "primary".to_string() } else { catalog.sibling(family).unwrap_or_default() };
        let files = catalog.bot_files(&product);
        return Ok(ApplicationBotAssets {
            kind: BotAssetKind::Rerelease,
            rerelease_source: Some(source),
            robot_files: files,
            provenance: provenance_digest(legacy_provenance, &product, source.name()),
        });
    }
    let product = catalog.q3_product().to_string();
    let files = catalog.bot_files(&product);
    Ok(ApplicationBotAssets {
        kind: BotAssetKind::Q3,
        rerelease_source: None,
        robot_files: files,
        provenance: provenance_digest(legacy_provenance, &product, "q3"),
    })
}

/// Legacy provenance digest: content hash entry over the provenance
/// note (`prepareLegacyProvenance` input). Pure because the real
/// digest needs mounted bytes; here the note text is the entry.
pub fn provenance_digest(legacy: bool, product: &str, provider: &str) -> Vec<u8> {
    if !legacy {
        return Vec::new();
    }
    asset_hash_entry("arsenal/provenance", format!("{provider}\n{product}\n").as_bytes())
}

/// Weapon knowledge replacement gate (`bot-assets.ts`): the selected
/// arsenal must contribute authored weapons, else the load fails.
pub fn arsenal_weapons_ok(weapons: &[String]) -> Result<(), String> {
    if weapons.is_empty() {
        return Err("Selected arsenal lacks authored bot weapon knowledge".to_string());
    }
    Ok(())
}

/// Native bot definitions gate: missing knowledge or error lists fail
/// the load (`bot-assets.ts`).
pub fn knowledge_errors_ok(errors: &[String]) -> Result<(), String> {
    if !errors.is_empty() {
        return Err(format!("Invalid native bot definitions: {}", errors.join("; ")));
    }
    Ok(())
}

/// Monster source tables used by the expansion paths.
pub fn all_q1_monster_sources() -> Vec<MonsterSourceDefinition> {
    q1_monster_sources()
}

/// Q2 monster source tables (base + packs + rerelease variants).
pub fn all_q2_monster_sources() -> Vec<MonsterSourceDefinition> {
    q2_monster_sources()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn paths() -> Vec<String> {
        vec![
            "bots/weapons.txt".to_string(),
            "bots/rogue.txt".to_string(),
            "other/file.txt".to_string(),
        ]
    }

    struct MockCatalog {
        weapons: HashSet<String>,
        q3_product: String,
        sibling_q1: Option<String>,
        sibling_q2: Option<String>,
    }

    impl BotAssetCatalog for MockCatalog {
        fn has_weapon_knowledge(&self, product: &str) -> bool {
            self.weapons.contains(product)
        }
        fn bot_files(&self, product: &str) -> Vec<String> {
            let _ = product;
            asset_list(&paths(), &HashSet::new(), "bots", ".txt")
        }
        fn sibling(&self, family: &str) -> Option<String> {
            match family {
                "q1" => self.sibling_q1.clone(),
                _ => self.sibling_q2.clone(),
            }
        }
        fn q3_product(&self) -> &str {
            &self.q3_product
        }
        fn language(&self) -> String {
            "english".to_string()
        }
    }

    #[test]
    fn q1_expansion_paths() {
        let hipnotic = register_selected_q1_expansion(Q1ExpansionProgram::Hipnotic);
        assert!(!hipnotic.addon_context);
        assert!(!hipnotic.sources.is_empty());
        assert!(hipnotic.sources.iter().all(|s| s.program == "hipnotic"));
        let dopa = register_selected_q1_expansion(Q1ExpansionProgram::Dopa);
        assert!(dopa.addon_context);
        assert_eq!(dopa.program, "dopa");
        assert!(Q1ExpansionProgram::Rogue.mission_pack());
    }

    #[test]
    fn q2_selection() {
        assert_eq!(
            selected_q2_packs(Q2Edition::Rerelease, "baseq2"),
            vec![Q2Pack::Xatrix, Q2Pack::Rogue]
        );
        assert_eq!(selected_q2_packs(Q2Edition::Classic, "xatrix"), vec![Q2Pack::Xatrix]);
        assert!(selected_q2_packs(Q2Edition::Classic, "baseq2").is_empty());
        assert_eq!(rerelease_expansion("baseq2"), "base");
        let (game, selection) = create_selected_q2_monster_modules(Q2Edition::Classic, "rogue", 2, 8, "q2dm1");
        assert_eq!(selection.packs, vec![Q2Pack::Rogue]);
        assert!(!selection.rerelease);
        assert!(game.is_registered("worldspawn"));
        let (_, rerelease) = create_selected_q2_monster_modules(Q2Edition::Rerelease, "mg2", 2, 8, "q2dm1");
        assert!(rerelease.rerelease);
        assert_eq!(rerelease.expansion, "mg1");
    }

    #[test]
    fn bot_assets_decisions() {
        let catalog = MockCatalog {
            weapons: HashSet::new(),
            q3_product: "q3-baseq3".to_string(),
            sibling_q1: None,
            sibling_q2: None,
        };
        // Q3 authority wins even without native files.
        let assets = load_application_bot_assets(&catalog, SimulationAuthority::Q3, false).unwrap();
        assert_eq!(assets.kind, BotAssetKind::Q3);
        // Classic Q1 without native weapons falls back to Q3.
        let assets = load_application_bot_assets(&catalog, SimulationAuthority::Q1, false).unwrap();
        assert_eq!(assets.kind, BotAssetKind::Q3);
        // With native weapons the rerelease path is selected.
        let mut weapons = HashSet::new();
        weapons.insert("primary".to_string());
        let catalog = MockCatalog {
            weapons,
            q3_product: "q3-baseq3".to_string(),
            sibling_q1: None,
            sibling_q2: None,
        };
        let assets = load_application_bot_assets(&catalog, SimulationAuthority::Q1, false).unwrap();
        assert_eq!(assets.kind, BotAssetKind::Rerelease);
        assert_eq!(assets.rerelease_source, Some(RereleaseSource::Q1));
        let assets = load_application_bot_assets(&catalog, SimulationAuthority::Q2, true).unwrap();
        assert_eq!(assets.rerelease_source, Some(RereleaseSource::Q2));
        assert!(!assets.provenance.is_empty());
        assert_eq!(asset_key("BOTS/Weapons.TXT"), "bots/weapons.txt");
    }

    #[test]
    fn bot_assets_gates() {
        assert!(arsenal_weapons_ok(&["q1:weapon_axe".to_string()]).is_ok());
        assert_eq!(
            arsenal_weapons_ok(&[]).err().unwrap(),
            "Selected arsenal lacks authored bot weapon knowledge"
        );
        assert!(knowledge_errors_ok(&[]).is_ok());
        assert!(knowledge_errors_ok(&["bad".to_string()]).is_err());
    }

    #[test]
    fn source_tables_cover_expansions() {
        let q1 = all_q1_monster_sources();
        assert!(!q1.is_empty());
        let q2 = all_q2_monster_sources();
        assert!(!q2.is_empty());
    }
}
