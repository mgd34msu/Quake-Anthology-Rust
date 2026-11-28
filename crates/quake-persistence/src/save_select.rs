// SPDX-License-Identifier: GPL-2.0-or-later
//! Save product selection.
//! Port of `selectQ1SaveProduct` in `src/persistence/q1-selection.ts`
//! and `selectQ2SaveProduct` plus `q2SavedSettings` in
//! `src/persistence/q2-selection.ts`. The catalog model here is the
//! minimal shape those functions touch (id, family, edition,
//! content directory, installed flag, map paths).

use std::collections::HashMap;

use crate::q1_save::{Q1SaveData, Q1SaveFormat};

/// The expectation one installed product was cataloged with.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogExpectation {
    pub id: String,
    pub family: String,
    pub edition: String,
    pub content_directory: String,
}

/// One installed catalog product.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogProduct {
    pub id: String,
    pub expectation: CatalogExpectation,
    pub installed: bool,
    pub map_paths: Vec<String>,
}

/// An installed-catalogs view.
#[derive(Clone, Debug, PartialEq)]
pub struct InstalledCatalog {
    pub products: Vec<CatalogProduct>,
}

/// The server settings a save recorded, as the launch options they stand
/// for. Deathmatch games cannot be saved or loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SavedSettings {
    pub skill: i64,
    pub mode: String,
    pub max_clients: i64,
}

fn basename(path: &str) -> String {
    match path.rfind('/') {
        Some(index) => path[index + 1..].to_string(),
        None => path.to_string(),
    }
}

fn dirname(path: &str) -> String {
    match path.rfind('/') {
        Some(0) => "/".to_string(),
        Some(index) => path[..index].to_string(),
        None => ".".to_string(),
    }
}

/// `Number(text)` semantics for cvar strings.
fn js_number(text: &str) -> f64 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0.0;
    }
    if trimmed == "Infinity" || trimmed == "+Infinity" {
        return f64::INFINITY;
    }
    if trimmed == "-Infinity" {
        return f64::NEG_INFINITY;
    }
    trimmed.parse::<f64>().unwrap_or(f64::NAN)
}

/// Original v5 does not identify progs.dat or the game directory. Never
/// guess between mods.
pub fn select_q1_save_product(
    catalog: &InstalledCatalog,
    save: &Q1SaveData,
    path: &str,
    selected: Option<&str>,
) -> Result<CatalogProduct, String> {
    let directory = basename(&dirname(path));
    let wanted = format!("maps/{}.bsp", save.map.to_lowercase());
    let mut candidates: Vec<&CatalogProduct> = catalog
        .products
        .iter()
        .filter(|product| {
            product.expectation.family == "q1"
                && product.installed
                && product
                    .map_paths
                    .iter()
                    .any(|map| map.to_lowercase() == wanted)
        })
        .collect();
    if let Q1SaveFormat::V6 { game_directories } = &save.format {
        let directories: Vec<&str> = game_directories
            .split(';')
            .filter(|name| !name.is_empty())
            .collect();
        let game = directories.last().map(|name| name.to_lowercase());
        let valid = directories.iter().all(|name| {
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        });
        let game = match game {
            Some(game) if valid && !game.is_empty() => game,
            _ => return Err("Invalid source save game directories.".to_string()),
        };
        candidates.retain(|product| {
            basename(&product.expectation.content_directory).to_lowercase() == game
        });
    }
    if let Some(selected) = selected {
        return match candidates
            .iter()
            .find(|product| product.expectation.id == selected || product.id == selected)
        {
            Some(found) => Ok((*found).clone()),
            None => Err("Selected source game does not match this save.".to_string()),
        };
    }
    let contextual: Vec<_> = candidates
        .iter()
        .filter(|product| product.expectation.id == directory)
        .collect();
    if contextual.len() == 1 {
        return Ok((*contextual[0]).clone());
    }
    if candidates.len() == 1 {
        return Ok(candidates[0].clone());
    }
    // Version 6 is the KEX-lineage header; when editions still tie, the
    // rerelease product is the save's native home.
    if let Q1SaveFormat::V6 { .. } = &save.format {
        let rerelease: Vec<_> = candidates
            .iter()
            .filter(|product| product.expectation.edition == "rerelease")
            .collect();
        if rerelease.len() == 1 {
            return Ok((*rerelease[0]).clone());
        }
    }
    Err(if candidates.is_empty() {
        "Required source save game content is not installed.".to_string()
    } else {
        "Select the source game for this save; its original format does not identify the program."
            .to_string()
    })
}

/// The product a Quake II save belongs to.
pub fn select_q2_save_product(
    catalog: &InstalledCatalog,
    edition: &str,
    game_directory: Option<&str>,
    selected: Option<&str>,
    running: Option<&str>,
) -> Result<CatalogProduct, String> {
    let candidates: Vec<&CatalogProduct> = catalog
        .products
        .iter()
        .filter(|product| {
            product.expectation.family == "q2"
                && product.expectation.edition == edition
                && product.installed
                && (game_directory.is_none()
                    || basename(&product.expectation.content_directory).to_lowercase()
                        == game_directory.unwrap().to_lowercase())
        })
        .collect();
    if let Some(selected) = selected {
        return match candidates
            .iter()
            .find(|product| product.expectation.id == selected || product.id == selected)
        {
            Some(found) => Ok((*found).clone()),
            None => Err("Selected source game does not match this save.".to_string()),
        };
    }
    if candidates.len() == 1 {
        return Ok(candidates[0].clone());
    }
    if let Some(running) = running {
        if let Some(current) = candidates
            .iter()
            .find(|product| product.expectation.id == running)
        {
            return Ok((*current).clone());
        }
    }
    if let Some(directory) = game_directory {
        let stock_id = format!("q2-{edition}-{}", directory.to_lowercase());
        let stock: Vec<_> = candidates
            .iter()
            .filter(|product| product.expectation.id == stock_id)
            .collect();
        if stock.len() == 1 {
            return Ok((*stock[0]).clone());
        }
    }
    Err(if candidates.is_empty() {
        format!(
            "Quake II game directory {} is not installed.",
            game_directory.unwrap_or("(unknown)")
        )
    } else {
        "Select the source game for this save; more than one installed game uses its directory."
            .to_string()
    })
}

/// The server settings a save recorded, as the launch options they stand
/// for. Deathmatch games cannot be saved or loaded.
pub fn q2_saved_settings(cvars: &HashMap<String, String>) -> Result<Q2SavedSettings, String> {
    // `?? fallback` defaults apply only when the key is absent.
    let number = |name: &str, fallback: &str| {
        cvars
            .get(name)
            .map(|v| js_number(v))
            .unwrap_or_else(|| js_number(fallback))
    };
    if number("deathmatch", "0") != 0.0 {
        return Err("A deathmatch game cannot be restored from a save.".to_string());
    }
    let skill_raw = number("skill", "1");
    let max_clients = number("maxclients", "1").trunc();
    let coop = number("coop", "0") != 0.0;
    let skill = match skill_raw {
        0.0 => 0,
        1.0 => 1,
        2.0 => 2,
        3.0 => 3,
        _ => 1,
    };
    let max_clients = if max_clients.fract() == 0.0 && (1.0..=64.0).contains(&max_clients) {
        max_clients as i64
    } else {
        1
    };
    Ok(Q2SavedSettings {
        skill,
        mode: if coop {
            "coop".to_string()
        } else {
            "singleplayer".to_string()
        },
        max_clients,
    })
}
