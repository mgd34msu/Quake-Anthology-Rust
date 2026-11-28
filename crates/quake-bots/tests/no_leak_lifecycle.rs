// SPDX-License-Identifier: GPL-2.0-or-later
//! Lifecycle and zero-leak regression tests for `quake-bots`:
//! verifies that `NavigationRuntime` / `load_navigation` (both synthetic and
//! real Q3 `maps/q3dm0.aas`), `BotLibrary`, `WeightConfigStore`,
//! `ScriptSourceReader`, `ScriptPreprocessor`, and `BotScriptSources` save /
//! restore can be loaded, exercised, and dropped repeatedly without leaking
//! `Arc`/`Rc` or arena memory.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use quake_bots::behavior::library::character::Characteristic;
use quake_bots::behavior::library::chat::ChatTextSource;
use quake_bots::behavior::library::weights::BotRandom;
use quake_bots::behavior::q3::library::{BotLibrary, SourceBotLibraryOptions};
use quake_bots::legacy_script::preprocessor::{
    NoResolver, PreprocessorOptions, ScriptPreprocessor, ScriptSource, ScriptSourceReader,
};
use quake_bots::navigation::aas::{
    AasArea, AasAsset, AasBbox, AasCluster, AasFace, AasNode, AasPlane, AasSetting,
};
use quake_bots::navigation::aas_write::write_aas;
use quake_bots::navigation::graph_build::{
    NavMapIdentity, NavWorld as GraphNavWorld, NavigationGraph, TraceOutcome,
};
use quake_bots::navigation::load::{
    load_navigation, NavigationConstructionProvider, NavigationResourceBytes,
    NavigationResourceStore,
};
use quake_bots::navigation::movement::{MovementKind, TraversalAdmission, TraversalRequest};
use quake_bots::navigation::runtime::{NavWorld, NavigationRoutePrediction};
use quake_bots::navigation::{
    MovementFamily, NavEntityState, NavigationEntityBinding, NavigationProfile, TravelMode,
};
use quake_contracts::math::{bounds, vec3, Bounds, Vec3};

struct LcgRandom(u64);

impl BotRandom for LcgRandom {
    fn next_int(&mut self) -> i64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((self.0 >> 33) & 0x7fff) as i64
    }
}

struct OpenWorld;

struct OpenPrediction;

impl NavigationRoutePrediction for OpenPrediction {
    fn admit(&mut self, request: &TraversalRequest) -> TraversalAdmission {
        TraversalAdmission::Admitted {
            seconds: 0.25,
            trajectory: vec![request.from, request.to],
        }
    }
}

impl GraphNavWorld for OpenWorld {
    fn trace_for(&self, _profile: &NavigationProfile, _start: Vec3, end: Vec3) -> TraceOutcome {
        TraceOutcome {
            start_solid: false,
            all_solid: false,
            fraction: 1.0,
            end,
            plane_normal_z: Some(1.0),
            hit_actor: None,
        }
    }

    fn contents_for(&self, _profile: &NavigationProfile, _point: Vec3) -> u32 {
        0
    }
}

impl NavWorld for OpenWorld {
    fn revision(&self) -> u32 {
        1
    }

    fn pass_actor(&self) -> Option<u32> {
        None
    }

    fn entity(&self, _binding: &NavigationEntityBinding) -> Option<NavEntityState> {
        None
    }

    fn hazard(&self, _bounds: Bounds) -> bool {
        false
    }

    fn admit(
        &mut self,
        request: &TraversalRequest,
        _profile: &NavigationProfile,
    ) -> TraversalAdmission {
        TraversalAdmission::Admitted {
            seconds: 0.25,
            trajectory: vec![request.from, request.to],
        }
    }

    fn begin_route(&mut self, _profile: &NavigationProfile) -> Box<dyn NavigationRoutePrediction> {
        Box::new(OpenPrediction)
    }
}

struct RejectConstructor;

impl NavigationConstructionProvider for RejectConstructor {
    fn construct(
        &self,
        _map: &NavMapIdentity,
        _profile: &NavigationProfile,
        _world: &dyn GraphNavWorld,
    ) -> Result<NavigationGraph, String> {
        Err("constructed fallback should not have been used".to_string())
    }
}

struct MemoryResourceStore {
    files: HashMap<String, Vec<u8>>,
}

impl NavigationResourceStore for MemoryResourceStore {
    fn open(&self, path: &str) -> Option<NavigationResourceBytes> {
        self.files.get(path).map(|bytes| NavigationResourceBytes {
            bytes: bytes.clone(),
            content: None,
        })
    }
}

fn q3_profile() -> NavigationProfile {
    NavigationProfile {
        shape_bounds: bounds(vec3(-15.0, -15.0, -24.0), vec3(15.0, 15.0, 32.0)),
        crouched_shape_bounds: Some(bounds(vec3(-15.0, -15.0, -24.0), vec3(15.0, 15.0, 16.0))),
        has_crouch: true,
        capabilities: HashSet::from([
            TravelMode::Walk,
            TravelMode::Crouch,
            TravelMode::Jump,
            TravelMode::Drop,
            TravelMode::Swim,
            TravelMode::Ladder,
            TravelMode::Teleport,
            TravelMode::JumpPad,
            TravelMode::Mover,
        ]),
        team: None,
        monster: false,
        maximum_step: 18.0,
        maximum_drop: 400.0,
        minimum_floor_normal: 0.7,
        movement_family: MovementFamily::Q3,
        policy_family: MovementFamily::Q3,
        movement_kind: MovementKind::Q3,
        movement_id: 0,
    }
}

/// Builds a minimal valid Q3 AAS asset with one walkable box area.
fn build_synthetic_aas(map_bytes: &[u8]) -> AasAsset {
    let checksum = quake_core::md4::block_checksum(map_bytes) as i32;
    AasAsset {
        source: "maps/synthetic.aas".to_string(),
        version: 4,
        bsp_checksum: checksum,
        lumps: vec![(0, 0); 14],
        bboxes: vec![AasBbox {
            presence: 2,
            flags: 0,
            bounds: bounds(vec3(-15.0, -15.0, -24.0), vec3(15.0, 15.0, 32.0)),
        }],
        vertices: vec![
            vec3(-64.0, -64.0, 0.0),
            vec3(64.0, -64.0, 0.0),
            vec3(64.0, 64.0, 0.0),
            vec3(-64.0, 64.0, 0.0),
        ],
        planes: vec![
            AasPlane {
                normal: vec3(0.0, 0.0, 1.0),
                distance: 0.0,
                plane_type: 2,
            },
            AasPlane {
                normal: vec3(0.0, 0.0, -1.0),
                distance: 0.0,
                plane_type: 2,
            },
        ],
        edges: vec![[0, 0], [0, 1], [1, 2], [2, 3], [3, 0]],
        edge_indexes: vec![1, 2, 3, 4],
        faces: vec![
            AasFace {
                plane: 0,
                flags: 0,
                edge_count: 0,
                first_edge: 0,
                front_area: 0,
                back_area: 0,
            },
            AasFace {
                plane: 0,
                flags: 4, // FACE_GROUND
                edge_count: 4,
                first_edge: 0,
                front_area: 1,
                back_area: 0,
            },
        ],
        face_indexes: vec![1],
        areas: vec![
            AasArea {
                number: 0,
                face_count: 0,
                first_face: 0,
                bounds: bounds(vec3(0.0, 0.0, 0.0), vec3(0.0, 0.0, 0.0)),
                center: vec3(0.0, 0.0, 0.0),
            },
            AasArea {
                number: 1,
                face_count: 1,
                first_face: 0,
                bounds: bounds(vec3(-64.0, -64.0, 0.0), vec3(64.0, 64.0, 128.0)),
                center: vec3(0.0, 0.0, 24.0),
            },
        ],
        settings: vec![
            AasSetting {
                contents: 0,
                flags: 0,
                presence: 0,
                cluster: 0,
                cluster_area: 0,
                reach_count: 0,
                first_reach: 0,
            },
            AasSetting {
                contents: 0,
                flags: 1, // AREA_GROUNDED
                presence: 2,
                cluster: 1,
                cluster_area: 1,
                reach_count: 0,
                first_reach: 0,
            },
        ],
        reachability: Vec::new(),
        nodes: vec![
            AasNode {
                plane: 0,
                children: [0, 0],
            },
            AasNode {
                plane: 0,
                children: [-1, 0],
            },
        ],
        portals: Vec::new(),
        portal_indexes: Vec::new(),
        clusters: vec![
            AasCluster {
                area_count: 0,
                reachability_area_count: 0,
                portal_count: 0,
                first_portal: 0,
            },
            AasCluster {
                area_count: 1,
                reachability_area_count: 1,
                portal_count: 0,
                first_portal: 0,
            },
        ],
    }
}

#[test]
fn synthetic_aas_navigation_loads_and_drops_cleanly() {
    let map_bytes = b"synthetic-q3-bsp-payload";
    let aas = build_synthetic_aas(map_bytes);
    let encoded = write_aas(&aas).expect("encode synthetic AAS");

    let mut files = HashMap::new();
    files.insert("maps/synthetic.aas".to_string(), encoded);
    let store = MemoryResourceStore { files };

    let identity = NavMapIdentity {
        name: "maps/synthetic.bsp".to_string(),
        format: "q3-bsp".to_string(),
        digest: "synthetic-digest".to_string(),
    };
    let profile = q3_profile();
    let constructor = RejectConstructor;

    for _ in 0..5 {
        let mut world = OpenWorld;
        let weak_aas = {
            let mut loaded = load_navigation(
                &store,
                &identity,
                "q3-bsp",
                map_bytes,
                None,
                &profile,
                &mut world,
                &constructor,
            )
            .expect("load synthetic AAS navigation");
            assert_eq!(loaded.resource_path.as_deref(), Some("maps/synthetic.aas"));
            assert!(loaded.runtime.graph_asset().is_some());
            assert!(loaded.runtime.graph_node_count() >= 1);
            let _ = loaded.runtime.area_at(vec3(0.0, 0.0, 24.0));
            let owned = loaded
                .runtime
                .owned_aas_asset()
                .expect("loaded AAS should be owned via Arc");
            Arc::downgrade(&owned)
        };
        assert!(
            weak_aas.upgrade().is_none(),
            "AasAsset Arc must drop cleanly when LoadedNavigation is dropped"
        );
    }
}

#[test]
fn preprocessor_and_synthetic_bot_library_drop_cleanly() {
    // Exercise ScriptSourceReader + ScriptPreprocessor without caller-supplied
    // memory (all previously leaked BotMemory).
    for _ in 0..5 {
        let mut reader = ScriptSourceReader::open(
            ScriptSource {
                path: "test.c".to_string(),
                text: "#define TEST_VAL 42\nweight \"rocket\" { return TEST_VAL; }\n".to_string(),
            },
            NoResolver,
            PreprocessorOptions::new(),
        )
        .expect("open ScriptSourceReader");
        let mut count = 0;
        while reader.next_token().expect("read token").is_some() {
            count += 1;
        }
        assert!(count >= 4);
        reader.dispose();

        let pre = ScriptPreprocessor::create(
            ScriptSource {
                path: "eager.c".to_string(),
                text: "#define FOO 7\nFOO\n".to_string(),
            },
            NoResolver,
            PreprocessorOptions::new(),
        )
        .expect("create ScriptPreprocessor");
        assert_eq!(pre.all().len(), 1);
    }

    // Exercise BotLibrary lifecycle (construct -> setup -> save/restore -> shutdown -> drop)
    // and assert every internal Rc drops to zero strong references.
    let files_map: HashMap<String, Vec<u8>> = [
        (
            "weapons.c",
            r#"
projectileinfo
{
    name "bullet"
    damage 7
    damagetype 1
}
weaponinfo
{
    name "Machinegun"
    number 2
    projectile "bullet"
    numprojectiles 1
    speed 0
}
"#,
        ),
        (
            "items.c",
            r#"
iteminfo "weapon_machinegun"
{
    name "Machinegun"
    model "models/weapons2/machinegun/machinegun.md3"
    modelindex 2
    type 2
    index 2
    respawntime 5
    mins {-15, -15, -15}
    maxs {15, 15, 15}
}
"#,
        ),
        (
            "syn.c",
            r#"
#define CONTEXT_NORMAL 1
CONTEXT_NORMAL
{
    [ ("hello", 1), ("hi", 1) ]
}
"#,
        ),
        (
            "rnd.c",
            r#"
greeting = { "hello"; }
"#,
        ),
        ("match.c", ""),
        ("rchat.c", ""),
        (
            "bots/default_c.c",
            r#"
skill 1
{
    0 "DefaultBot"
    1 "male"
    2 0.5
}
skill 5
{
    0 "DefaultBot"
    1 "male"
    2 1.0
}
"#,
        ),
        (
            "bots/testbot_c.c",
            r#"
skill 1
{
    0 "TestBot"
    1 "male"
    2 0.6
}
skill 5
{
    0 "TestBot"
    1 "male"
    2 0.95
}
"#,
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))
    .collect();
    let files_map = Rc::new(files_map);

    for _ in 0..4 {
        let files_ref = Rc::clone(&files_map);
        let mut library = BotLibrary::new(SourceBotLibraryOptions {
            files: Rc::new(move |path: &str| {
                let key = path.strip_prefix("botfiles/").unwrap_or(path);
                files_ref.get(key).cloned()
            }),
            random: Rc::new(RefCell::new(LcgRandom(12345))),
            debug: false,
            print: Rc::new(|_, _| {}),
            client_command: Rc::new(|_, _| {}),
            open_log: Rc::new(|_| Err("log disabled in test".to_string())),
            resume_log: None,
        });
        assert_eq!(library.setup(), 0, "synthetic BotLibrary::setup failed");
        let ch = library
            .characters
            .load("bots/testbot_c.c", 3.0)
            .expect("load synthetic character");
        assert_eq!(
            library.characters.string(ch, Characteristic::Name as usize),
            "TestBot"
        );
        let saved = library
            .sources
            .borrow()
            .capture_save_state()
            .expect("capture script sources");
        // Verify restore_save_state path (which previously leaked BotMemory).
        {
            let files_ref2 = Rc::clone(&files_map);
            let restored_lib = BotLibrary::new(SourceBotLibraryOptions {
                files: Rc::new(move |path: &str| {
                    let key = path.strip_prefix("botfiles/").unwrap_or(path);
                    files_ref2.get(key).cloned()
                }),
                random: Rc::new(RefCell::new(LcgRandom(99))),
                debug: false,
                print: Rc::new(|_, _| {}),
                client_command: Rc::new(|_, _| {}),
                open_log: Rc::new(|_| Err("log disabled".to_string())),
                resume_log: None,
            });
            restored_lib
                .sources
                .borrow_mut()
                .restore_save_state(&saved)
                .expect("restore script sources");
        }

        let weak_vars = Rc::downgrade(&library.variables);
        let weak_sources = Rc::downgrade(&library.sources);
        let weak_log = Rc::downgrade(&library.log);
        let weak_weights = Rc::downgrade(&library.weights);

        assert_eq!(library.shutdown(), 0);
        drop(library);

        assert!(weak_vars.upgrade().is_none(), "variables Rc leaked");
        assert!(weak_sources.upgrade().is_none(), "sources Rc leaked");
        assert!(weak_log.upgrade().is_none(), "log Rc leaked");
        assert!(weak_weights.upgrade().is_none(), "weights Rc leaked");
    }
}

/// Extracts named entries from a PK3 (ZIP) file using `python3`'s stdlib
/// `zipfile` module when retail Q3 assets are installed locally.
fn extract_pk3_entries(pk3_path: &Path, prefixes: &[&str]) -> Option<HashMap<String, Vec<u8>>> {
    let script = r#"
import sys, zipfile, struct
pk3 = sys.argv[1]
prefixes = sys.argv[2:]
out = sys.stdout.buffer
with zipfile.ZipFile(pk3, 'r') as z:
    for name in z.namelist():
        if name.endswith('/'):
            continue
        if any(name == p or name.startswith(p) for p in prefixes):
            data = z.read(name)
            nb = name.encode('utf-8')
            out.write(struct.pack('<II', len(nb), len(data)))
            out.write(nb)
            out.write(data)
"#;
    let output = std::process::Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(pk3_path)
        .args(prefixes)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let buf = output.stdout;
    let mut cursor = 0usize;
    let mut map = HashMap::new();
    while cursor + 8 <= buf.len() {
        let name_len = u32::from_le_bytes(buf[cursor..cursor + 4].try_into().ok()?) as usize;
        let data_len = u32::from_le_bytes(buf[cursor + 4..cursor + 8].try_into().ok()?) as usize;
        cursor += 8;
        if cursor + name_len + data_len > buf.len() {
            return None;
        }
        let name = String::from_utf8(buf[cursor..cursor + name_len].to_vec()).ok()?;
        cursor += name_len;
        let data = buf[cursor..cursor + data_len].to_vec();
        cursor += data_len;
        map.insert(name, data);
    }
    Some(map)
}

#[test]
fn real_q3dm0_aas_and_sarge_botfiles_load_and_drop_cleanly() {
    let pk3 = Path::new("/home/buzzkill/Projects/qfiles/q3a/baseq3/pak0.pk3");
    if !pk3.exists() {
        return;
    }
    let Some(entries) =
        extract_pk3_entries(pk3, &["maps/q3dm0.aas", "maps/q3dm0.bsp", "botfiles/"])
    else {
        return;
    };

    let bsp_bytes = entries
        .get("maps/q3dm0.bsp")
        .expect("maps/q3dm0.bsp in pak0.pk3");
    assert!(
        entries.contains_key("maps/q3dm0.aas"),
        "maps/q3dm0.aas in pak0.pk3"
    );

    let store = MemoryResourceStore {
        files: entries.clone(),
    };
    let identity = NavMapIdentity {
        name: "maps/q3dm0.bsp".to_string(),
        format: "q3-bsp".to_string(),
        digest: "q3dm0-retail".to_string(),
    };
    let profile = q3_profile();
    let constructor = RejectConstructor;

    // Repeatedly load and drop real Q3 maps/q3dm0.aas and verify Arc drops cleanly.
    for _ in 0..2 {
        let mut world = OpenWorld;
        let weak_aas = {
            let loaded = load_navigation(
                &store,
                &identity,
                "q3-bsp",
                bsp_bytes,
                None,
                &profile,
                &mut world,
                &constructor,
            )
            .expect("load real maps/q3dm0.aas");
            assert_eq!(loaded.resource_path.as_deref(), Some("maps/q3dm0.aas"));
            let asset = loaded.runtime.graph_asset().expect("real AAS asset");
            assert!(
                asset.areas.len() > 100,
                "expected q3dm0.aas to have >100 areas, got {}",
                asset.areas.len()
            );
            assert!(
                loaded.runtime.graph_node_count() > 100,
                "expected q3dm0 navigation graph to have >100 nodes"
            );
            let owned = loaded
                .runtime
                .owned_aas_asset()
                .expect("owned Arc<AasAsset>");
            Arc::downgrade(&owned)
        };
        assert!(
            weak_aas.upgrade().is_none(),
            "real q3dm0.aas AasAsset Arc must drop cleanly"
        );
    }

    // Load real Q3 botfiles (weapons.c, items.c, syn.c, rnd.c, match.c, rchat.c,
    // bots/sarge_c.c, bots/sarge_t.c) and verify zero Rc/arena leaks on drop.
    let entries_rc = Rc::new(entries);
    {
        let files_ref = Rc::clone(&entries_rc);
        let mut library = BotLibrary::new(SourceBotLibraryOptions {
            files: Rc::new(move |path: &str| {
                let normalized = path.trim_start_matches('/');
                files_ref
                    .get(normalized)
                    .or_else(|| files_ref.get(&format!("botfiles/{normalized}")))
                    .cloned()
            }),
            random: Rc::new(RefCell::new(LcgRandom(42))),
            debug: false,
            print: Rc::new(|_, _| {}),
            client_command: Rc::new(|_, _| {}),
            open_log: Rc::new(|_| Err("log disabled".to_string())),
            resume_log: None,
        });
        library.sources.borrow_mut().set_base_folder("botfiles");
        assert_eq!(library.setup(), 0, "real Q3 BotLibrary::setup failed");

        let sarge = library
            .characters
            .load("bots/sarge_c.c", 3.0)
            .expect("load real bots/sarge_c.c");
        let name = library
            .characters
            .string(sarge, Characteristic::Name as usize);
        assert!(
            name.eq_ignore_ascii_case("Sarge"),
            "expected Sarge character name, got {name:?}"
        );
        let chat_file = library
            .characters
            .string(sarge, Characteristic::ChatFile as usize);
        let chat_name = library
            .characters
            .string(sarge, Characteristic::ChatName as usize);
        let chat_handle = library.chat.allocate();
        assert!(
            library.chat.load_chat_file(
                chat_handle,
                &ChatTextSource::Text(&chat_file),
                &ChatTextSource::Text(&chat_name),
            ),
            "load real Sarge chat file {chat_file} ({chat_name})"
        );
        library.chat.free(chat_handle);

        let weak_vars = Rc::downgrade(&library.variables);
        let weak_sources = Rc::downgrade(&library.sources);
        let weak_log = Rc::downgrade(&library.log);
        let weak_weights = Rc::downgrade(&library.weights);

        assert_eq!(library.shutdown(), 0);
        drop(library);

        assert!(weak_vars.upgrade().is_none(), "real Q3 variables Rc leaked");
        assert!(
            weak_sources.upgrade().is_none(),
            "real Q3 sources Rc leaked"
        );
        assert!(weak_log.upgrade().is_none(), "real Q3 log Rc leaked");
        assert!(
            weak_weights.upgrade().is_none(),
            "real Q3 weights Rc leaked"
        );
    }
}
