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
//! file. AAS assets are leaked to `'static` so the runtime's
//! borrowed asset can outlive the owned prepared value
//! (one map load per session; mirrors the test-world leaks).

use std::collections::HashSet;

use super::aas::{parse_aas, AasAsset};
use super::graph_build::{
    navigation_from_asset, NavAsset, NavMapIdentity, NavigationGraph, NavWorld as GraphNavWorld,
};
use super::estimates::GraphEstimateIndex;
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
    let (graph_result, aas_static, heuristic) = match asset {
        PreparedAsset::Aas(aas) => {
            let aas_static: &'static AasAsset = Box::leak(Box::new(aas));
            let nav_asset = NavAsset::Aas(aas_static);
            let graph_result = {
                let gworld: &dyn GraphNavWorld = &*world;
                navigation_from_asset(&nav_asset, profile, gworld)
            };
            (graph_result, Some(aas_static), 1.0)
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
            match NavigationRuntime::new(graph, aas_static, heuristic, &mut *world) {
                Ok(runtime) => Ok(LoadedNavigation {
                    runtime,
                    resource_path,
                }),
                Err(e) => unreachable!(
                    "graph pre-validated for NavigationRuntime::new: {e}"
                ),
            }
        }
        Err(_) => Err(world),
    }
}

/// Builds a runtime from a prepared asset, falling back to
/// constructed navigation (TS `loadPreparedNavigation`).
/// `prepared` is consumed; an AAS asset is leaked so the
/// runtime's borrowed asset outlives the prepared value.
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
        return Err(
            "Navigation map identity and prepared geometry disagree".to_string(),
        );
    }
    let resource_path = prepared.resource_path.clone();
    let world: &'a mut W = if let Some(asset) = prepared.asset {
        match try_prepared_asset_navigation(
            map,
            profile,
            asset,
            resource_path.clone(),
            world,
        ) {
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
        return Err(
            "Navigation map identity and decoded geometry disagree".to_string(),
        );
    }
    let prepared = preload_navigation(store, map, map_bytes, navigation_content)?;
    load_prepared_navigation(map, geometry_kind, prepared, profile, world, constructor)
}

#[cfg(test)]
mod load_tests {
    use super::*;
    use crate::navigation::graph_build::{NavMapIdentity, NavigationGraph, TraceOutcome};
    use crate::navigation::movement::{MovementKind, TraversalAdmission, TraversalRequest};
    use crate::navigation::runtime::NavigationRoutePrediction;
    use crate::navigation::{
        MovementFamily, NavEntityState, NavigationEntityBinding, NavigationNode, NavigationSource,
        TravelMode,
    };
    use quake_contracts::math::{bounds, vec3, Bounds, Vec3};

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        vec3(x, y, z)
    }

    fn prof() -> NavigationProfile {
        NavigationProfile {
            shape_bounds: bounds(v(-16.0, -16.0, -24.0), v(16.0, 16.0, 0.0)),
            crouched_shape_bounds: None,
            has_crouch: false,
            capabilities: [
                TravelMode::Walk,
                TravelMode::Jump,
                TravelMode::Drop,
                TravelMode::Swim,
            ]
            .into_iter()
            .collect(),
            team: None,
            monster: false,
            maximum_step: 18.0,
            maximum_drop: 128.0,
            minimum_floor_normal: 0.7,
            movement_family: MovementFamily::Q2,
            policy_family: MovementFamily::Q2,
            movement_kind: MovementKind::Q2Classic,
            movement_id: 7,
        }
    }

    fn map(format: &str) -> NavMapIdentity {
        NavMapIdentity {
            name: "maps/my.bsp".to_string(),
            format: format.to_string(),
            digest: "d1".to_string(),
        }
    }

    struct World {
        revision: u32,
    }

    impl GraphNavWorld for World {
        fn trace_for(&self, _p: &NavigationProfile, _s: Vec3, end: Vec3) -> TraceOutcome {
            TraceOutcome {
                start_solid: false,
                all_solid: false,
                fraction: 1.0,
                end,
                plane_normal_z: Some(1.0),
                hit_actor: None,
            }
        }
        fn contents_for(&self, _p: &NavigationProfile, _point: Vec3) -> u32 {
            0
        }
    }

    impl NavWorld for World {
        fn revision(&self) -> u32 {
            self.revision
        }
        fn pass_actor(&self) -> Option<u32> {
            None
        }
        fn entity(&self, _b: &NavigationEntityBinding) -> Option<NavEntityState> {
            None
        }
        fn hazard(&self, _b: Bounds) -> bool {
            false
        }
        fn admit(
            &mut self,
            _req: &TraversalRequest,
            _p: &NavigationProfile,
        ) -> TraversalAdmission {
            TraversalAdmission::Admitted {
                seconds: 0.25,
                trajectory: vec![v(0.0, 0.0, 0.0), v(1.0, 1.0, 1.0)],
            }
        }
        fn begin_route(
            &mut self,
            _p: &NavigationProfile,
        ) -> Box<dyn NavigationRoutePrediction> {
            struct RP;
            impl NavigationRoutePrediction for RP {
                fn admit(
                    &mut self,
                    req: &TraversalRequest,
                ) -> TraversalAdmission {
                    TraversalAdmission::Admitted {
                        seconds: 0.25,
                        trajectory: vec![req.from, req.to],
                    }
                }
            }
            Box::new(RP)
        }
    }

    struct Store(std::collections::HashMap<String, NavigationResourceBytes>);

    impl NavigationResourceStore for Store {
        fn open(&self, path: &str) -> Option<NavigationResourceBytes> {
            self.0.get(path).cloned()
        }
    }

    struct Constructed;

    impl NavigationConstructionProvider for Constructed {
        fn construct(
            &self,
            _map: &NavMapIdentity,
            profile: &NavigationProfile,
            _world: &dyn GraphNavWorld,
        ) -> Result<NavigationGraph, String> {
            let node = NavigationNode {
                id: 1,
                origin: v(0.0, 0.0, 0.0),
                bounds: bounds(v(-1.0, -1.0, -1.0), v(1.0, 1.0, 1.0)),
                radius: 0.0,
                contents: 0,
                flags: 0,
                presence: 0,
                source_cluster: None,
                source: NavigationSource::Constructed {
                    surface: None,
                    leaf: None,
                },
            };
            Ok(NavigationGraph {
                map: NavMapIdentity::default(),
                profile: profile.clone(),
                nodes: vec![node],
                edges: vec![],
                clusters: vec![vec![1]],
                rejected: vec![],
            })
        }
    }

    fn kex_bytes() -> Vec<u8> {
        let hex = "4e4156320c0000000200000002000000010000000700010000002a0000000000010000000000c03f000020c000005040000000000000000000000000010004ff00000000053cffff00000000000000000000803f0000803f0000803f0000803f000000400000004000000040010000000000000080bf000080bf000080bf0000803f0000803f0000803f";
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn candidate_paths_order() {
        let q3 = navigation_candidate_paths(&map("q3-bsp")).expect("paths");
        assert_eq!(q3[0], "maps/my.aas");
        assert_eq!(q3[1], "bots/navigation/my.nav");
        let q2 = navigation_candidate_paths(&map("q2")).expect("paths");
        assert_eq!(q2[0], "bots/navigation/my.nav");
        assert_eq!(q2[1], "maps/my.aas");
    }

    #[test]
    fn invalid_map_paths() {
        for bad in ["", "maps/.bsp", "maps/../x.bsp", "maps/a//b.bsp", "maps/a/./b.bsp"] {
            let mut m = map("q3-bsp");
            m.name = bad.to_string();
            assert!(navigation_candidate_paths(&m).is_err(), "bad={bad}");
        }
        // Case-insensitive maps/ + .bsp stripping.
        let mut m = map("q3-bsp");
        m.name = "MAPS/Level.BSP".to_string();
        assert_eq!(
            navigation_candidate_paths(&m).expect("ok")[0],
            "maps/Level.aas"
        );
    }

    #[test]
    fn preload_missing_then_constructed() {
        let store = Store(std::collections::HashMap::new());
        let prepared = preload_navigation(&store, &map("q3-bsp"), b"bsp", None)
            .expect("preload");
        assert!(prepared.asset.is_none());
        assert!(prepared.resource_path.is_none());
        let mut world = World { revision: 1 };
        let loaded = load_prepared_navigation(
            &map("q3-bsp"),
            "q3-bsp",
            prepared,
            &prof(),
            &mut world,
            &Constructed,
        )
        .expect("constructed fallback");
        assert_eq!(loaded.runtime.graph_node_count(), 1);
        assert!(loaded.resource_path.is_none());
    }

    #[test]
    fn preload_parses_kex_nav2() {
        let mut files = std::collections::HashMap::new();
        files.insert(
            "bots/navigation/my.nav".to_string(),
            NavigationResourceBytes {
                bytes: kex_bytes(),
                content: None,
            },
        );
        let store = Store(files);
        let prepared = preload_navigation(&store, &map("q2"), b"bsp", None)
            .expect("preload");
        match prepared.asset.clone().expect("asset") {
            PreparedAsset::Kex(a) => assert_eq!(a.nodes.len(), 2),
            PreparedAsset::Aas(_) => panic!("expected kex"),
        }
        assert_eq!(
            prepared.resource_path.as_deref(),
            Some("bots/navigation/my.nav")
        );
        let mut world = World { revision: 1 };
        let loaded = load_prepared_navigation(
            &map("q2"),
            "q2",
            prepared,
            &prof(),
            &mut world,
            &Constructed,
        )
        .expect("kex load");
        assert_eq!(loaded.runtime.graph_node_count(), 2);
        assert_eq!(
            loaded.resource_path.as_deref(),
            Some("bots/navigation/my.nav")
        );
    }

    #[test]
    fn preload_skips_foreign_and_corrupt() {
        // Foreign NAV provenance is skipped.
        let mut files = std::collections::HashMap::new();
        files.insert(
            "bots/navigation/my.nav".to_string(),
            NavigationResourceBytes {
                bytes: kex_bytes(),
                content: Some("other".to_string()),
            },
        );
        let store = Store(files);
        let prepared =
            preload_navigation(&store, &map("q2"), b"bsp", Some("want"))
                .expect("preload");
        assert!(prepared.asset.is_none());
        // Corrupt bytes count as absent.
        let mut files = std::collections::HashMap::new();
        files.insert(
            "bots/navigation/my.nav".to_string(),
            NavigationResourceBytes {
                bytes: b"xxxx".to_vec(),
                content: None,
            },
        );
        let store = Store(files);
        let prepared = preload_navigation(&store, &map("q2"), b"bsp", None)
            .expect("preload");
        assert!(prepared.asset.is_none());
    }

    #[test]
    fn load_rejects_identity_and_format_mismatch() {
        let store = Store(std::collections::HashMap::new());
        let mut world = World { revision: 1 };
        assert!(load_navigation(
            &store,
            &map("q2"),
            "q3-bsp",
            b"bsp",
            None,
            &prof(),
            &mut world,
            &Constructed,
        )
        .is_err());
        let prepared = preload_navigation(&store, &map("q2"), b"bsp", None)
            .expect("preload");
        let mut other = map("q2");
        other.digest = "other".to_string();
        assert!(load_prepared_navigation(
            &other,
            "q2",
            prepared,
            &prof(),
            &mut world,
            &Constructed,
        )
        .is_err());
    }
}
