// SPDX-License-Identifier: GPL-2.0-or-later
//! Navigation load/preload pipeline. Port of
//! `bots/navigation/load.ts` (`preloadNavigation`,
//! `loadPreparedNavigation`, `loadNavigation`).
//!
//! The TS `MountedContent::open` and `DecodedWorld` seams do
//! not exist in this crate; they are carried by the minimal
//! [`NavigationResourceStore`] and
//! [`NavigationConstructionProvider`] traits defined here.
//! A supplied asset that fails to parse or whose graph cannot
//! be built counts as absent (next candidate, then
//! constructed navigation), exactly like `botlib` refusing a
//! file. AAS assets are wrapped in [`std::sync::Arc`] so the
//! runtime owns them directly and drops them cleanly on map
//! unload with zero memory leaks.

use std::collections::HashSet;
use std::sync::Arc;

use super::aas::{parse_aas, AasAsset};
use super::estimates::GraphEstimateIndex;
use super::graph_build::{
    navigation_from_asset, NavAsset, NavMapIdentity, NavWorld as GraphNavWorld, NavigationGraph,
};
use super::nav::{parse_kex_navigation, KexNavigationAsset};
use super::runtime::{NavWorld, NavigationRuntime};
use super::NavigationProfile;

/// One opened resource (`MountedContent.open` result subset).
#[derive(Clone, Debug)]
pub struct NavigationResourceBytes {
    pub bytes: Vec<u8>,
    /// Mount content identity for the `.nav` provenance check.
    pub content: Option<String>,
}

/// Geometry-content resources (`Pick<MountedContent, "open">`).
pub trait NavigationResourceStore {
    fn open(&self, path: &str) -> Option<NavigationResourceBytes>;
}

/// Constructed-navigation fallback (`constructNavigation`
/// replacement). The BSP geometry constructor lives outside
/// this crate; callers supply the provider.
pub trait NavigationConstructionProvider {
    fn construct(
        &self,
        map: &NavMapIdentity,
        profile: &NavigationProfile,
        world: &dyn GraphNavWorld,
    ) -> Result<NavigationGraph, String>;
}

/// Parsed navigation asset (`AasAsset | KexNavigationAsset`).
#[derive(Clone, Debug)]
pub enum PreparedAsset {
    Aas(AasAsset),
    Kex(KexNavigationAsset),
}

/// Prepared navigation (`PreparedNavigation`).
#[derive(Clone, Debug)]
pub struct PreparedNavigation {
    pub map: NavMapIdentity,
    pub asset: Option<PreparedAsset>,
    pub resource_path: Option<String>,
    pub resource_content: Option<String>,
}

/// Loaded navigation (`LoadedNavigation`).
pub struct LoadedNavigation<'a> {
    pub runtime: NavigationRuntime<'a>,
    pub resource_path: Option<String>,
}

/// Strips `maps/` + `.bsp` and validates segments (TS
/// `preloadNavigation` path check).
pub fn navigation_map_relative(map_name: &str) -> Result<String, String> {
    let mut relative = map_name;
    if relative.len() >= 5 && relative[..5].eq_ignore_ascii_case("maps/") {
        relative = &relative[5..];
    }
    if relative.len() >= 4 && relative[relative.len() - 4..].eq_ignore_ascii_case(".bsp") {
        relative = &relative[..relative.len() - 4];
    }
    if relative.is_empty()
        || relative
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err("Invalid navigation map resource path".to_string());
    }
    Ok(relative.to_string())
}

/// Candidate resource paths in probe order (TS `preloadNavigation`).
pub fn navigation_candidate_paths(map: &NavMapIdentity) -> Result<Vec<String>, String> {
    let relative = navigation_map_relative(&map.name)?;
    let aas = format!("maps/{relative}.aas");
    let nav = format!("bots/navigation/{relative}.nav");
    if map.format == "q3-bsp" {
        Ok(vec![aas, nav])
    } else {
        Ok(vec![nav, aas])
    }
}

/// Probes candidates, parses the first usable asset
/// (TS `preloadNavigation`). A failed parse counts as absent.
pub fn preload_navigation(
    store: &dyn NavigationResourceStore,
    map: &NavMapIdentity,
    map_bytes: &[u8],
    navigation_content: Option<&str>,
) -> Result<PreparedNavigation, String> {
    let paths = navigation_candidate_paths(map)?;
    for path in &paths {
        let Some(opened) = store.open(path) else {
            continue;
        };
        if path.ends_with(".nav") {
            if let Some(want) = navigation_content {
                if opened.content.as_deref() != Some(want) {
                    continue;
                }
            }
        }
        let parsed = if path.ends_with(".aas") {
            let expected = quake_core::md4::block_checksum(map_bytes) as i32;
            parse_aas(&opened.bytes, path, Some(expected)).map(PreparedAsset::Aas)
        } else {
            parse_kex_navigation(&opened.bytes, path)
                .map(PreparedAsset::Kex)
                .map_err(|e| e.to_string())
        };
        if let Ok(asset) = parsed {
            return Ok(PreparedNavigation {
                map: map.clone(),
                asset: Some(asset),
                resource_path: Some(path.clone()),
                resource_content: opened.content.clone(),
            });
        }
    }
    Ok(PreparedNavigation {
        map: map.clone(),
        asset: None,
        resource_path: None,
        resource_content: None,
    })
}

/// Returns true exactly when [`NavigationRuntime::new`] is
/// guaranteed to succeed for `graph`: it repeats every check the
/// runtime constructor makes (duplicate node ids, edge
/// identity/reference, edge cost) and re-runs the estimate-index
/// validation it performs, all without borrowing the world.
/// The caller borrows the world mutably only after this passes,
/// so the runtime-construction `Err` arm below is unreachable
/// and never has to return the world (the conditional-return
/// limitation that otherwise blocks that arm).
fn prepared_graph_runtime_valid(graph: &NavigationGraph) -> bool {
    let mut node_ids: HashSet<u32> = HashSet::new();
    for node in &graph.nodes {
        if !node_ids.insert(node.id) {
            return false;
        }
    }
    let mut edge_ids: HashSet<u32> = HashSet::new();
    for edge in &graph.edges {
        if !node_ids.contains(&edge.from)
            || !node_ids.contains(&edge.to)
            || !edge_ids.insert(edge.id)
        {
            return false;
        }
        if !edge.travel_seconds.is_finite() || edge.travel_seconds < 0.0 {
            return false;
        }
    }
    let node_list: Vec<u32> = graph.nodes.iter().map(|node| node.id).collect();
    GraphEstimateIndex::new(&node_list, &graph.edges).is_ok()
}

/// Attempts to build a runtime from a prepared asset; on failure
/// the world is returned so the caller can fall back to
/// constructed navigation (TS `loadPreparedNavigation` try/catch).
/// The immutable world borrow for graph building is scoped
/// before the mutable borrow for the runtime.
fn try_prepared_asset_navigation<'a, W>(
    map: &NavMapIdentity,
    profile: &NavigationProfile,
    asset: PreparedAsset,
    resource_path: Option<String>,
    world: &'a mut W,
) -> Result<LoadedNavigation<'a>, &'a mut W>
where
    W: NavWorld,
{
    let (graph_result, aas_owned, heuristic) = match asset {
        PreparedAsset::Aas(aas) => {
            let aas_owned = Arc::new(aas);
            let nav_asset = NavAsset::Aas(aas_owned.as_ref());
            let graph_result = {
                let gworld: &dyn GraphNavWorld = &*world;
                navigation_from_asset(&nav_asset, profile, gworld)
            };
            (graph_result, Some(aas_owned), 1.0)
        }
        PreparedAsset::Kex(kex) => {
            let heuristic = kex.heuristic as f64;
            let nav_asset = NavAsset::Kex(&kex);
            let graph_result = {
                let gworld: &dyn GraphNavWorld = &*world;
                navigation_from_asset(&nav_asset, profile, gworld)
            };
            (graph_result, None, heuristic)
        }
    };
    match graph_result {
        Ok(mut graph) => {
            graph.map = map.clone();
            if !prepared_graph_runtime_valid(&graph) {
                return Err(world);
            }
            match NavigationRuntime::new_with_owned_aas(graph, aas_owned, heuristic, &mut *world) {
                Ok(runtime) => Ok(LoadedNavigation {
                    runtime,
                    resource_path,
                }),
                Err(e) => unreachable!("graph pre-validated for NavigationRuntime::new: {e}"),
            }
        }
        Err(_) => Err(world),
    }
}

/// Builds a runtime from a prepared asset, falling back to
/// constructed navigation (TS `loadPreparedNavigation`).
/// `prepared` is consumed; any AAS asset is owned by the returned
/// [`NavigationRuntime`] via [`Arc`] and freed when dropped.
pub fn load_prepared_navigation<'a, W>(
    map: &NavMapIdentity,
    geometry_kind: &str,
    prepared: PreparedNavigation,
    profile: &NavigationProfile,
    world: &'a mut W,
    constructor: &dyn NavigationConstructionProvider,
) -> Result<LoadedNavigation<'a>, String>
where
    W: NavWorld,
{
    if map.format != geometry_kind
        || map.digest != prepared.map.digest
        || map.name != prepared.map.name
        || map.format != prepared.map.format
    {
        return Err("Navigation map identity and prepared geometry disagree".to_string());
    }
    let resource_path = prepared.resource_path.clone();
    let world: &'a mut W = if let Some(asset) = prepared.asset {
        match try_prepared_asset_navigation(map, profile, asset, resource_path.clone(), world) {
            Ok(loaded) => return Ok(loaded),
            Err(world_back) => world_back,
        }
    } else {
        world
    };
    let mut graph = {
        let gworld: &dyn GraphNavWorld = &*world;
        constructor.construct(map, profile, gworld)?
    };
    graph.map = map.clone();
    let runtime = NavigationRuntime::new(graph, None, 1.0, &mut *world)?;
    Ok(LoadedNavigation {
        runtime,
        resource_path: None,
    })
}

/// Supplied navigation wins; absent assets construct
/// (TS `loadNavigation`).
pub fn load_navigation<'a, W>(
    store: &dyn NavigationResourceStore,
    map: &NavMapIdentity,
    geometry_kind: &str,
    map_bytes: &[u8],
    navigation_content: Option<&str>,
    profile: &NavigationProfile,
    world: &'a mut W,
    constructor: &dyn NavigationConstructionProvider,
) -> Result<LoadedNavigation<'a>, String>
where
    W: NavWorld,
{
    if map.format != geometry_kind {
        return Err("Navigation map identity and decoded geometry disagree".to_string());
    }
    let prepared = preload_navigation(store, map, map_bytes, navigation_content)?;
    load_prepared_navigation(map, geometry_kind, prepared, profile, world, constructor)
}
