// SPDX-License-Identifier: GPL-2.0-or-later
//! End-to-end binary tests for `quake-anthology`.

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_quake-anthology"))
}

#[test]
fn cli_version_and_help_succeed() {
    let ver = bin().arg("--version").output().expect("run --version");
    assert!(ver.status.success());
    let stdout = String::from_utf8_lossy(&ver.stdout);
    assert!(stdout.starts_with("Quake Anthology "));

    let help = bin().arg("--help").output().expect("run --help");
    assert!(help.status.success());
    let help_out = String::from_utf8_lossy(&help.stdout);
    assert!(help_out.contains("--renderer cpu|gl"));
    assert!(help_out.contains("--menu"));

    let wb = bin()
        .args(["weapon-behavior", "--help"])
        .output()
        .expect("run weapon-behavior --help");
    assert!(wb.status.success());
    assert!(String::from_utf8_lossy(&wb.stdout).contains("weapon-behavior inspect"));
}

#[test]
fn cli_rejects_invalid_flags_and_ranges() {
    for args in [
        &["--does-not-exist"][..],
        &["--gamma", "9.9"][..],
        &["--listen", "27015", "--connect-q2", "127.0.0.1:27910"][..],
        &["--map", "../etc/passwd"][..],
    ] {
        let out = bin().args(args).output().expect("run invalid args");
        assert!(
            !out.status.success(),
            "expected failure for args {args:?}, got exit 0"
        );
    }
}

#[test]
fn cli_end_to_end_when_game_corpus_present() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../qfiles");
    if !corpus.is_dir() {
        return;
    }
    let corpus_str = corpus.to_string_lossy().into_owned();

    // --list-content
    let list = bin()
        .args(["--content-root", &corpus_str, "--list-content"])
        .output()
        .expect("list-content");
    assert!(list.status.success());
    let list_out = String::from_utf8_lossy(&list.stdout);
    assert!(list_out.contains("q1-classic-id1\tinstalled"));
    assert!(list_out.contains("q2-classic-baseq2\tinstalled"));
    assert!(list_out.contains("q3-baseq3\tinstalled"));

    // Dedicated UDP server on ephemeral port 0
    let ded = bin()
        .args([
            "--content-root",
            &corpus_str,
            "--game",
            "q2-classic-baseq2",
            "--map",
            "base1",
            "--dedicated",
            "--listen-q2",
            "0",
            "--frames",
            "3",
        ])
        .output()
        .expect("dedicated");
    assert!(
        ded.status.success(),
        "dedicated failed: {}",
        String::from_utf8_lossy(&ded.stderr)
    );
    assert!(String::from_utf8_lossy(&ded.stdout).contains("dedicated server frame 3"));

    // CPU hidden render + non-black PPM frame dump verification
    let dump = std::env::temp_dir().join("quake_anthology_cli_test_cpu.ppm");
    let _ = std::fs::remove_file(&dump);
    let cpu = bin()
        .env("QUAKE_DUMP_FRAME", &dump)
        .env("QUAKE_HEADLESS", "1")
        .args([
            "--content-root",
            &corpus_str,
            "--game",
            "q1-classic-id1",
            "--map",
            "e1m1",
            "--renderer",
            "cpu",
            "--hidden",
            "--width",
            "160",
            "--height",
            "100",
            "--frames",
            "1",
        ])
        .output()
        .expect("cpu render");
    assert!(
        cpu.status.success(),
        "cpu render failed: {}",
        String::from_utf8_lossy(&cpu.stderr)
    );
    let bytes = std::fs::read(&dump).expect("read dumped ppm");
    let _ = std::fs::remove_file(&dump);
    assert!(bytes.starts_with(b"P6\n160 100\n255\n"));
    let header_end = b"P6\n160 100\n255\n".len();
    assert_eq!(bytes.len(), header_end + 160 * 100 * 3);
    assert!(
        bytes[header_end..].iter().any(|&b| b > 40),
        "rendered frame should contain visible lit scene pixels"
    );
}

#[test]
fn q3_sky_and_authored_lightmaps_render_when_corpus_present() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../qfiles");
    if !corpus.is_dir() {
        return;
    }
    let corpus_str = corpus.to_string_lossy().into_owned();
    let reader =
        quake_cli::catalog_reader::CatalogSceneAssetReader::new(&corpus_str, None, "q3-baseq3")
            .expect("q3 reader");
    let asset = quake_render::textures::SceneAssetReader::read(&reader, "maps/q3dm1.bsp")
        .expect("read bsp")
        .expect("q3dm1 present");
    let parsed =
        quake_formats::q3_bsp::parse_q3_bsp(&asset.bytes, "maps/q3dm1.bsp").expect("parse");
    let world =
        quake_contracts::scene::DecodedWorld::Q3(quake_formats::q3_bsp::adapt_q3_bsp_full(&parsed));

    let owner = std::rc::Rc::new(quake_render::resources::RendererResourceOwner {
        session: quake_contracts::identity::create_identity_owner("q3-sky-test")
            .session()
            .clone(),
        generation: 0,
    });
    let images = quake_render::resources::SceneImageRegistry::new(
        owner,
        quake_render::resources::MediaClock::system(),
    );
    let loader = std::rc::Rc::new(quake_render::textures::SceneTextureLoader::new(
        images,
        std::rc::Rc::new(std::cell::RefCell::new(reader)),
        None,
        None,
        None,
        false,
    ));
    let mut shaders = quake_render::shader_registry::SceneShaderRegistry::new(loader.clone());
    let mut scene = quake_render::scene_world::WorldScene::from_decoded(&world);
    let bound = scene
        .bind_world_textures(&world, &loader, &mut shaders)
        .expect("bind");
    assert!(bound > 100);
    assert!(
        shaders.has_authored("textures/skies/tim_hell"),
        "scripts/sky.shader should register textures/skies/tim_hell"
    );
    eprintln!("sky_cloud_height = {:?}", shaders.sky_cloud_height());

    let camera = quake_render::view::SceneCamera {
        origin: quake_contracts::math::Vec3 {
            x: 216.0,
            y: 1328.0,
            z: 50.0,
        },
        axis: quake_core::math::angles_to_axis(quake_contracts::math::Vec3 {
            x: 0.0,
            y: 360.0,
            z: 0.0,
        }),
        projection: quake_render::view::perspective_projection(90.0, 73.74, 8192.0, Some(4.0))
            .expect("proj"),
        clip: quake_render::view::ClipKind::None,
    };
    let visible = quake_render::visibility::visible_world_decoded(
        &world,
        &camera,
        &quake_render::visibility::VisibilityOptions {
            pvs_origin: None,
            no_vis: false,
            no_cull: false,
            visible_areas: None,
            secondary_cluster: None,
            q3_lights: Vec::new(),
        },
    )
    .expect("vis");
    let mut sky_visible = 0usize;
    for &idx in &visible.surfaces {
        if let Some(s) = scene.surfaces().iter().find(|s| s.index == idx) {
            if s.shader_name.contains("tim_hell") {
                sky_visible += 1;
                if let quake_render::scene_world::WorldSurfaceKind::Q3 { compiled, .. } = &s.kind {
                    eprintln!(
                        "visible sky surface {idx}: iter={:?} sort={} passes={} sky={:?} cull={:?}",
                        compiled.finished.iterator.kind,
                        compiled.finished.sort,
                        compiled.finished.iterator.passes.len(),
                        compiled.registered.sky,
                        compiled.material.cull,
                    );
                }
            }
        }
    }
    eprintln!("sky_visible = {sky_visible}");
    let mut view_input = quake_render::scene_world::WorldViewInput::new(camera, visible.surfaces);
    view_input.surface_masks = visible.surface_dlight_masks;
    let prepared = scene.prepare_view(&view_input, None).expect("prepare_view");
    let mut depth_range_1 = 0usize;
    let mut in_sky = false;
    for op in &prepared.operations {
        match op {
            quake_render::submissions::RenderOperation::DepthRange { range } => {
                in_sky = (range[0] - 1.0).abs() < 1e-6;
                if in_sky {
                    depth_range_1 += 1;
                }
            }
            quake_render::submissions::RenderOperation::Draw { batches } if in_sky => {
                for (bi, b) in batches.iter().enumerate() {
                    let v0 = match &b.texturing {
                        quake_render::submissions::BatchTexturing::Single { vertices } => {
                            vertices.first().map(|v| (v.position, v.tex_coord, v.color))
                        }
                        _ => None,
                    };
                    eprintln!(
                        "sky batch {bi}: idx={} state={:?} tex={:?} v0={:?}",
                        b.indices.len(),
                        b.state,
                        b.texture,
                        v0
                    );
                }
            }
            _ => {}
        }
    }
    eprintln!(
        "prepared ops = {}, depth_range_[1,1] count = {}",
        prepared.operations.len(),
        depth_range_1
    );
    assert!(depth_range_1 > 0, "expected sky depth_range [1,1] op");
    let tessellated_patches = scene
        .surfaces()
        .iter()
        .filter(|s| {
            matches!(
                s.kind,
                quake_render::scene_world::WorldSurfaceKind::Q3 {
                    kind: quake_contracts::scene::Q3BspSurfaceKind::Patch,
                    ..
                }
            ) && !s.geometry.indices.is_empty()
        })
        .count();
    assert!(
        tessellated_patches > 50,
        "expected Q3 Bezier patches to be tessellated, found {tessellated_patches}"
    );
}

#[test]
fn fast_archive_digest_detects_modifications_without_full_sha256_on_large_files() {
    let dir = std::env::temp_dir().join("quake_anthology_fast_digest_test");
    let _ = std::fs::create_dir_all(&dir);
    let small = dir.join("small.bin");
    let large = dir.join("large.pak");

    // Small files (<= 1 MiB) match exact SHA-256 `digest_bytes`.
    let small_bytes = b"quake-anthology-small-fixture".to_vec();
    std::fs::write(&small, &small_bytes).expect("write small");
    let small_file_digest =
        quake_content::mount_gate::digest_file(&small.to_string_lossy()).expect("digest small");
    assert_eq!(
        small_file_digest,
        quake_content::mount_gate::digest_bytes(&small_bytes)
    );

    // Large files (> 1 MiB) compute an instant 256-bit fingerprint in canonical format.
    let mut large_bytes = vec![0x5Au8; 1024 * 1024 + 4096];
    std::fs::write(&large, &large_bytes).expect("write large");
    let d1 = quake_content::mount_gate::digest_file(&large.to_string_lossy()).expect("digest d1");
    assert!(d1.starts_with("sha256:") && d1.len() == 71);
    let d1_repeat =
        quake_content::mount_gate::digest_file(&large.to_string_lossy()).expect("digest repeat");
    assert_eq!(d1, d1_repeat);

    // Modifying the tail flips the fingerprint immediately.
    *large_bytes.last_mut().unwrap() ^= 0xFF;
    std::fs::write(&large, &large_bytes).expect("rewrite large");
    let d2 = quake_content::mount_gate::digest_file(&large.to_string_lossy()).expect("digest d2");
    assert_ne!(d1, d2);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cross_game_mix_and_rerelease_expansions_render_when_corpus_present() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../qfiles");
    if !corpus.is_dir() {
        return;
    }
    let corpus_str = corpus.to_string_lossy().into_owned();
    let cases: &[(&str, &[&str])] = &[
        (
            "mix_q2_on_q3",
            &[
                "--game",
                "q2-classic-baseq2",
                "--map-game",
                "q3-baseq3",
                "--map",
                "q3dm1",
                "--movement",
                "q1",
            ],
        ),
        (
            "mix_q3_on_q1",
            &[
                "--game",
                "q3-baseq3",
                "--map-game",
                "q1-classic-id1",
                "--map",
                "e1m1",
                "--movement",
                "q3",
            ],
        ),
        ("q3_missionpack", &["--game", "q3-missionpack"]),
        (
            "mix_q1hip_on_q3ta",
            &[
                "--game",
                "q1-classic-hipnotic",
                "--map-game",
                "q3-missionpack",
                "--movement",
                "q3",
            ],
        ),
        ("q2_mg2", &["--game", "q2-rerelease-mg2"]),
        (
            "mix_q1rr_on_q2mg2",
            &[
                "--game",
                "q1-rerelease-id1",
                "--map-game",
                "q2-rerelease-mg2",
                "--movement",
                "q1",
            ],
        ),
        (
            "mix_qw_on_dopa",
            &[
                "--game",
                "q1-quakeworld",
                "--map-game",
                "q1-rerelease-dopa",
                "--movement",
                "qw",
            ],
        ),
    ];

    for (name, extra) in cases {
        let dump = std::env::temp_dir().join(format!("quake_anthology_mix_test_{name}.ppm"));
        let _ = std::fs::remove_file(&dump);
        let mut cmd = bin();
        cmd.env("QUAKE_DUMP_FRAME", &dump)
            .env("QUAKE_HEADLESS", "1")
            .args([
                "--content-root",
                &corpus_str,
                "--renderer",
                "cpu",
                "--hidden",
                "--width",
                "160",
                "--height",
                "100",
                "--frames",
                "1",
            ])
            .args(*extra);
        let out = cmd.output().expect("run mix case");
        assert!(
            out.status.success(),
            "{name} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let bytes = std::fs::read(&dump).expect("read dumped ppm");
        let _ = std::fs::remove_file(&dump);
        let header = b"P6\n160 100\n255\n";
        assert!(bytes.starts_with(header), "{name}: invalid PPM header");
        let pixels = &bytes[header.len()..];
        assert!(
            pixels.iter().any(|&b| b > 40),
            "{name}: expected visible lit pixels, got dark frame"
        );
    }
}
