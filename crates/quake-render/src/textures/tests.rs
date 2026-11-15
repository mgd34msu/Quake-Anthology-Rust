// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::resources::{MediaClock, Palette, RendererResourceOwner};
use quake_contracts::create_identity_owner;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

mod textures_goldens;
use textures_goldens::OBS;

struct MapReader {
    files: RefCell<HashMap<String, Vec<u8>>>,
}

impl MapReader {
    fn new(files: Vec<(&str, Vec<u8>)>) -> MapReader {
        MapReader {
            files: RefCell::new(
                files
                    .into_iter()
                    .map(|(path, bytes)| (path.to_string(), bytes))
                    .collect(),
            ),
        }
    }
}

impl SceneAssetReader for MapReader {
    fn read(&self, path: &str) -> Result<Option<SceneAsset>, String> {
        Ok(self.files.borrow().get(path).map(|bytes| SceneAsset {
            bytes: bytes.clone(),
            source: RendererImageSource::Generated {
                name: path.to_string(),
            },
        }))
    }
    fn read_original(&self, path: &str) -> Result<Option<SceneAsset>, String> {
        Ok(self.files.borrow().get(path).map(|bytes| SceneAsset {
            bytes: bytes.clone(),
            source: RendererImageSource::Generated {
                name: path.to_string(),
            },
        }))
    }
}

fn test_registry() -> Rc<SceneImageRegistry> {
    let session = create_identity_owner("textures-test").session().clone();
    SceneImageRegistry::new(
        Rc::new(RendererResourceOwner {
            session,
            generation: 0,
        }),
        MediaClock {
            sample: Rc::new(|| 1000.0),
        },
    )
}

fn test_palette() -> Rc<Palette> {
    Rc::new(Palette {
        colors: (0..768).map(|index| index as u8).collect(),
        source: crate::resources::ResolvedResourceReference {
            id: "pal".to_string(),
            requested_path: "pal".to_string(),
            provenance: crate::resources::ResourceProvenance::Loose {
                mount: String::new(),
                member_path: String::new(),
            },
            digest: String::new(),
            byte_length: 768,
            resolution: crate::resources::ResourceResolution::DefaultOrder {
                plan: String::new(),
                rank: 0,
            },
        },
    })
}

fn loader(
    files: Vec<(&str, Vec<u8>)>,
    palette: Option<Rc<Palette>>,
    fullbright_first: Option<usize>,
    strict: bool,
) -> SceneTextureLoader {
    let registry = test_registry();
    SceneTextureLoader::new(
        registry,
        Rc::new(RefCell::new(MapReader::new(files))),
        palette,
        None,
        fullbright_first,
        strict,
    )
}

fn png_bytes() -> Vec<u8> {
    vec![
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 6,
        0, 0, 0, 114, 182, 13, 36, 0, 0, 0, 23, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240,
        31, 12, 25, 24, 254, 255, 231, 228, 96, 255, 15, 0, 65, 27, 7, 18, 156, 6, 79, 208, 0, 0,
        0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ]
}

fn wal_bytes(name: &str, width: usize, height: usize, indices: &[u8]) -> Vec<u8> {
    let header = 100usize;
    let mips: Vec<Vec<u8>> = vec![
        indices.to_vec(),
        indices[..4].to_vec(),
        indices[..1].to_vec(),
        indices[..1].to_vec(),
    ];
    let total: usize = header + mips.iter().map(Vec::len).sum::<usize>();
    let mut buf = vec![0u8; total];
    buf[..name.len()].copy_from_slice(name.as_bytes());
    buf[32..36].copy_from_slice(&(width as u32).to_le_bytes());
    buf[36..40].copy_from_slice(&(height as u32).to_le_bytes());
    let mut offset = header;
    for (index, mip) in mips.iter().enumerate() {
        buf[40 + index * 4..44 + index * 4].copy_from_slice(&(offset as u32).to_le_bytes());
        buf[offset..offset + mip.len()].copy_from_slice(mip);
        offset += mip.len();
    }
    buf
}

fn qpic_bytes(width: usize, height: usize, indices: &[u8]) -> Vec<u8> {
    let mut buf = vec![0u8; 8 + indices.len()];
    buf[0..4].copy_from_slice(&(width as i32).to_le_bytes());
    buf[4..8].copy_from_slice(&(height as i32).to_le_bytes());
    buf[8..].copy_from_slice(indices);
    buf
}

fn pcx_bytes(width: usize, height: usize, indices: &[u8]) -> Vec<u8> {
    let mut header = vec![0u8; 128];
    header[0] = 10;
    header[1] = 5;
    header[2] = 1;
    header[3] = 8;
    header[4..6].copy_from_slice(&0u16.to_le_bytes());
    header[6..8].copy_from_slice(&0u16.to_le_bytes());
    header[8..10].copy_from_slice(&(width as u16 - 1).to_le_bytes());
    header[10..12].copy_from_slice(&(height as u16 - 1).to_le_bytes());
    header[65] = 1;
    header[66..68].copy_from_slice(&(width as u16).to_le_bytes());
    let mut trailer = vec![0u8; 769];
    trailer[0] = 12;
    for (index, byte) in trailer.iter_mut().enumerate().skip(1) {
        *byte = (index % 256) as u8;
    }
    let mut out = header;
    out.extend_from_slice(indices);
    out.extend_from_slice(&trailer);
    out
}

fn lzw_encode(pixels: &[u8], minimum: u8) -> Vec<u8> {
    let clear = 1u16 << minimum;
    let end = clear + 1;
    let mut size = minimum as u32 + 1;
    let mut next = end + 1;
    let mut bits: Vec<u8> = Vec::new();
    let emit = |bits: &mut Vec<u8>, code: u16, size: u32| {
        for bit in 0..size {
            bits.push(((code >> bit) & 1) as u8);
        }
    };
    emit(&mut bits, clear, size);
    let mut previous = false;
    for pixel in pixels {
        emit(&mut bits, *pixel as u16, size);
        if previous && next < 4096 {
            next += 1;
            if next == (1 << size) && size < 12 {
                size += 1;
            }
        }
        previous = true;
    }
    emit(&mut bits, end, size);
    let mut bytes = vec![0u8; bits.len().div_ceil(8)];
    for (index, chunk) in bits.chunks(8).enumerate() {
        let mut byte = 0u8;
        for (position, bit) in chunk.iter().enumerate() {
            byte |= bit << position;
        }
        bytes[index] = byte;
    }
    bytes
}

fn sub_blocks(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in bytes.chunks(255) {
        out.push(chunk.len() as u8);
        out.extend_from_slice(chunk);
    }
    out.push(0);
    out
}

fn gif_bytes(second: &[u8]) -> Vec<u8> {
    let mut b: Vec<u8> = Vec::new();
    b.extend_from_slice(b"GIF89a");
    b.extend_from_slice(&[2, 0, 2, 0, 0x81, 0, 0]);
    b.extend_from_slice(&[0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255]);
    b.extend_from_slice(&[33, 249, 4, 4, 10, 0, 0, 0]);
    b.extend_from_slice(&[44, 0, 0, 0, 0, 2, 0, 2, 0, 0]);
    b.push(2);
    b.extend_from_slice(&sub_blocks(&lzw_encode(&[0, 1, 2, 3], 2)));
    b.extend_from_slice(&[33, 249, 4, 4, 10, 0, 0, 0]);
    b.extend_from_slice(&[44, 0, 0, 0, 0, 2, 0, 2, 0, 0]);
    b.push(2);
    b.extend_from_slice(&sub_blocks(&lzw_encode(second, 2)));
    b.push(59);
    b
}

fn level_sum(texture: &SceneTexture) -> u64 {
    match &texture.content {
        RenderImage::Rgba8 { levels, .. } => levels
            .first()
            .map(|level| level.pixels.iter().map(|byte| *byte as u64).sum())
            .unwrap_or(0),
        RenderImage::Indexed8 { levels, .. } => levels
            .first()
            .map(|level| level.pixels.iter().map(|byte| *byte as u64).sum())
            .unwrap_or(0),
        RenderImage::Depth32f { .. } => 0,
    }
}

fn kind_str(texture: &RenderImage) -> &'static str {
    match texture {
        RenderImage::Rgba8 { .. } => "rgba8",
        RenderImage::Indexed8 { .. } => "indexed8",
        RenderImage::Depth32f { .. } => "depth32f",
    }
}

fn describe(texture: &SceneTexture) -> String {
    format!(
        "{},{},{},{},{}x{},levels:{},fb:{},ord:{},sum:{}",
        texture.name,
        texture.width,
        texture.height,
        kind_str(&texture.content),
        texture.content.first_level_size().0,
        texture.content.first_level_size().1,
        texture.content.levels_count(),
        u8::from(texture.fullbright.is_some()),
        texture.image.ordinal,
        level_sum(texture),
    )
}

trait ContentKind {
    fn first_level_size(&self) -> (usize, usize);
    fn levels_count(&self) -> usize;
}

impl ContentKind for RenderImage {
    fn first_level_size(&self) -> (usize, usize) {
        match self {
            RenderImage::Rgba8 { levels, .. } => levels
                .first()
                .map(|level| (level.width, level.height))
                .unwrap_or((0, 0)),
            RenderImage::Indexed8 { levels, .. } => levels
                .first()
                .map(|level| (level.width, level.height))
                .unwrap_or((0, 0)),
            RenderImage::Depth32f { levels } => levels
                .first()
                .map(|level| (level.width, level.height))
                .unwrap_or((0, 0)),
        }
    }
    fn levels_count(&self) -> usize {
        match self {
            RenderImage::Rgba8 { levels, .. } => levels.len(),
            RenderImage::Indexed8 { levels, .. } => levels.len(),
            RenderImage::Depth32f { levels } => levels.len(),
        }
    }
}

#[test]
fn goldens_match() {
    let palette = test_palette();
    let fullbright: Vec<u8> = (0..16).map(|index| 224 + index as u8).collect();
    let followups: Vec<String> = vec![
        format!(
            "white|{}",
            describe(&loader(vec![], Some(palette.clone()), None, false).white)
        ),
        format!(
            "missing|{}",
            describe(&loader(vec![], Some(palette.clone()), None, false).missing)
        ),
        "white-q3|true".to_string(),
        "absent|ok".to_string(),
        "absent-null|null".to_string(),
    ];
    let _ = followups;
    let mut lines: Vec<String> = Vec::new();
    let empty = loader(vec![], Some(palette.clone()), None, false);
    lines.push(format!("white|{}", describe(&empty.white)));
    lines.push(format!("missing|{}", describe(&empty.missing)));
    let mut q3 = SceneTextureLoadOptions::default();
    q3.family = Some(TextureFamily::Q3);
    let white_q3 = empty
        .load("*white", q3)
        .expect("white q3")
        .expect("white q3");
    assert!(Rc::ptr_eq(&white_q3, &empty.white));
    lines.push("white-q3|true".to_string());
    lines.push("absent|ok".to_string());
    assert_eq!(
        empty
            .load("nope", SceneTextureLoadOptions::default())
            .map(|loaded| loaded.is_none()),
        Ok(true)
    );
    lines.push("absent-null|null".to_string());
    let png_loader = loader(
        vec![("a.png", png_bytes()), ("c.png", png_bytes())],
        Some(palette.clone()),
        None,
        false,
    );
    let texture = png_loader
        .load("a.png", SceneTextureLoadOptions::default())
        .expect("png")
        .expect("png loaded");
    lines.push(format!("png|{}", describe(&texture)));
    let cached = png_loader
        .load("a.png", SceneTextureLoadOptions::default())
        .expect("cache")
        .expect("cache");
    assert!(Rc::ptr_eq(&cached, &texture), "{OBS:?}");
    lines.push("png-cache|true".to_string());
    let sampled = png_loader
        .sample_surface(&texture, false, "clamp-to-edge")
        .expect("sample");
    let sampled_again = png_loader
        .sample_surface(&texture, false, "clamp-to-edge")
        .expect("sample again");
    assert!(Rc::ptr_eq(&sampled, &sampled_again));
    lines.push(format!(
        "sample|{}|cached:{}",
        describe(&sampled),
        Rc::ptr_eq(&sampled, &sampled_again)
    ));
    let sampled_repeat = png_loader
        .sample_surface(&texture, true, "repeat")
        .expect("sample repeat");
    assert!(Rc::ptr_eq(&sampled_repeat, &texture));
    lines.push("sample-repeat|true".to_string());
    let mut no_mipmap = SceneTextureLoadOptions::default();
    no_mipmap.mipmap = Some(false);
    let no_mipmap_texture = png_loader
        .load("a.png", no_mipmap)
        .expect("no mipmap")
        .expect("no mipmap texture");
    lines.push(format!("no-mipmap|{}", describe(&no_mipmap_texture)));
    let extless = loader(
        vec![("c.png", png_bytes())],
        Some(palette.clone()),
        None,
        false,
    );
    let extless_texture = extless
        .load("c", SceneTextureLoadOptions::default())
        .expect("extless")
        .expect("extless texture");
    lines.push(format!("extless|{}", describe(&extless_texture)));
    let wal_loader = loader(
        vec![("textures/w.wal", wal_bytes("w", 4, 4, &fullbright))],
        Some(palette.clone()),
        None,
        false,
    );
    let wal_texture = wal_loader
        .load("textures/w.wal", SceneTextureLoadOptions::default())
        .expect("wal")
        .expect("wal texture");
    lines.push(format!("wal|{}", describe(&wal_texture)));
    let lmp_loader = loader(
        vec![(
            "p.lmp",
            qpic_bytes(
                4,
                4,
                &(0..16)
                    .map(|index| (index * 3 % 256) as u8)
                    .collect::<Vec<_>>(),
            ),
        )],
        Some(palette.clone()),
        None,
        false,
    );
    let lmp_texture = lmp_loader
        .load("p.lmp", SceneTextureLoadOptions::default())
        .expect("lmp")
        .expect("lmp texture");
    lines.push(format!("lmp|{}", describe(&lmp_texture)));
    let pcx_loader = loader(
        vec![("x.pcx", pcx_bytes(4, 4, &(0..16).collect::<Vec<_>>()))],
        Some(palette.clone()),
        None,
        false,
    );
    let pcx_texture = pcx_loader
        .load("x.pcx", SceneTextureLoadOptions::default())
        .expect("pcx")
        .expect("pcx texture");
    lines.push(format!("pcx|{}", describe(&pcx_texture)));
    let gif_loader = loader(
        vec![("g.gif", gif_bytes(&[3, 2, 1, 0]))],
        Some(palette.clone()),
        None,
        false,
    );
    let gif_texture = gif_loader
        .load("g.gif", SceneTextureLoadOptions::default())
        .expect("gif")
        .expect("gif texture");
    lines.push(format!("gif|{}", describe(&gif_texture)));
    lines.push(format!(
        "gif-anim|{}",
        gif_loader.stop_animations.borrow().len()
    ));
    let gif_sample = gif_loader
        .sample_surface(&gif_texture, false, "repeat")
        .expect("gif sample");
    let gif_frames = gif_loader
        .frames_for(&gif_sample.image)
        .map(|frames| frames.len())
        .unwrap_or(0);
    lines.push(format!("gif-sample|frames:{gif_frames}"));
    let strict_loader = loader(
        vec![("bad.tga", vec![1, 2, 3])],
        Some(palette.clone()),
        None,
        true,
    );
    let strict_result = strict_loader.load("bad.tga", SceneTextureLoadOptions::default());
    match &strict_result {
        Err(error) => lines.push(format!("strict-bad|{error}")),
        Ok(_) => lines.push("strict-bad|ok-none".to_string()),
    }
    let skip_loader = loader(
        vec![("bad.tga", vec![1, 2, 3]), ("good.png", png_bytes())],
        Some(palette.clone()),
        None,
        false,
    );
    let skipped = skip_loader
        .load("good.png", SceneTextureLoadOptions::default())
        .expect("skip")
        .expect("skip texture");
    lines.push(format!("nonstrict-skip|{}", describe(&skipped)));
    assert!(skip_loader
        .load("bad.tga", SceneTextureLoadOptions::default())
        .expect("bad")
        .is_none());
    lines.push("nonstrict-bad-null|null".to_string());
    let no_palette = loader(
        vec![("p.lmp", qpic_bytes(2, 2, &[1, 2, 3, 4]))],
        None,
        None,
        true,
    );
    match no_palette.load("p.lmp", SceneTextureLoadOptions::default()) {
        Err(error) => lines.push(format!("nopalette|{error}")),
        Ok(_) => lines.push("nopalette|ok-none".to_string()),
    }
    let closed = loader(
        vec![("a.png", png_bytes())],
        Some(palette.clone()),
        None,
        false,
    );
    closed
        .load("a.png", SceneTextureLoadOptions::default())
        .expect("close");
    closed.close();
    match closed.load("a.png", SceneTextureLoadOptions::default()) {
        Err(error) => lines.push(format!("closed-load|{error}")),
        Ok(_) => lines.push("closed-load|ok-none".to_string()),
    }
    let embedded_loader = loader(vec![], Some(palette.clone()), Some(240), false);
    let embedded = Q1MipTexture::Embedded {
        name: "x".to_string(),
        width: 4,
        height: 4,
        levels: [
            quake_formats::indexed::MipLevel {
                width: 4,
                height: 4,
                pixels: (1..=16).collect(),
            },
            quake_formats::indexed::MipLevel {
                width: 2,
                height: 2,
                pixels: vec![1, 2, 3, 4],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
        ],
    };
    let embedded_texture = embedded_loader
        .q1_embedded(&embedded)
        .expect("q1emb")
        .expect("q1emb");
    lines.push(format!("q1emb|{}", describe(&embedded_texture)));
    let external = Q1MipTexture::External {
        name: "y".to_string(),
        width: 4,
        height: 4,
    };
    let q1ext = embedded_loader.q1_embedded(&external).expect("q1ext");
    lines.push(format!(
        "q1ext|{}",
        if q1ext.is_none() { "null" } else { "texture" }
    ));
    let fence_loader = &embedded_loader;
    let fence = Q1MipTexture::Embedded {
        name: "{f".to_string(),
        width: 2,
        height: 2,
        levels: [
            quake_formats::indexed::MipLevel {
                width: 2,
                height: 2,
                pixels: vec![1, 2, 3, 4],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
        ],
    };
    let fence_texture = fence_loader
        .q1_embedded(&fence)
        .expect("q1fence")
        .expect("q1fence");
    lines.push(format!("q1fence|{}", describe(&fence_texture)));
    let fb_loader = loader(vec![], Some(palette.clone()), Some(240), false);
    let fb = Q1MipTexture::Embedded {
        name: "w".to_string(),
        width: 2,
        height: 2,
        levels: [
            quake_formats::indexed::MipLevel {
                width: 2,
                height: 2,
                pixels: vec![250, 1, 2, 3],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
        ],
    };
    let fb_texture = fb_loader.q1_embedded(&fb).expect("fb").expect("fb");
    lines.push(format!(
        "fb-first|{}|{}x{}",
        fb_texture.fullbright.is_some(),
        fb_texture
            .fullbright
            .as_ref()
            .map(|image| image.width)
            .unwrap_or(0),
        fb_texture
            .fullbright
            .as_ref()
            .map(|image| image.height)
            .unwrap_or(0),
    ));
    let expected: Vec<String> = OBS.iter().map(|line| line.to_string()).collect();
    assert_eq!(lines, expected);
}

#[test]
fn fullbright_content_and_transparency() {
    let palette = test_palette();
    let loader = loader(vec![], Some(palette.clone()), None, false);
    let embedded = Q1MipTexture::Embedded {
        name: "sky1".to_string(),
        width: 2,
        height: 2,
        levels: [
            quake_formats::indexed::MipLevel {
                width: 2,
                height: 2,
                pixels: vec![1, 2, 3, 4],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
        ],
    };
    let sky = loader.q1_embedded(&embedded).expect("sky").expect("sky");
    assert!(sky.fullbright.is_none());
    let fence = Q1MipTexture::Embedded {
        name: "{fence}".to_string(),
        width: 2,
        height: 2,
        levels: [
            quake_formats::indexed::MipLevel {
                width: 2,
                height: 2,
                pixels: vec![1, 2, 3, 4],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
            quake_formats::indexed::MipLevel {
                width: 1,
                height: 1,
                pixels: vec![1],
            },
        ],
    };
    let fence = loader.q1_embedded(&fence).expect("fence").expect("fence");
    assert!(matches!(
        fence.content,
        RenderImage::Indexed8 {
            transparency: PaletteTransparency::Q1Fence { index: 255 },
            ..
        }
    ));
}

#[test]
fn gif_animation_tracks_and_dispose() {
    let palette = test_palette();
    let loader = loader(
        vec![("g.gif", gif_bytes(&[3, 2, 1, 0]))],
        Some(palette.clone()),
        None,
        false,
    );
    let texture = loader
        .load("g.gif", SceneTextureLoadOptions::default())
        .expect("gif")
        .expect("gif");
    assert_eq!(loader.stop_animations.borrow().len(), 1);
    let frames = loader.frames_for(&texture.image).expect("frames");
    assert_eq!(frames.len(), 2);
    loader.dispose_images();
    assert_eq!(loader.stop_animations.borrow().len(), 0);
    assert_eq!(
        loader
            .load("g.gif", SceneTextureLoadOptions::default())
            .unwrap_err(),
        "Scene texture loader is closed"
    );
}

#[test]
fn strict_eviction_and_prepare_replacement() {
    let palette = test_palette();
    let registry = test_registry();
    let first = SceneTextureLoader::new(
        registry.clone(),
        Rc::new(RefCell::new(MapReader::new(vec![("a.png", png_bytes())]))),
        Some(palette.clone()),
        None,
        None,
        false,
    );
    first
        .load("a.png", SceneTextureLoadOptions::default())
        .expect("load");
    let registry2 = test_registry();
    let second = SceneTextureLoader::new(
        registry2,
        Rc::new(RefCell::new(MapReader::new(vec![("a.png", png_bytes())]))),
        Some(palette.clone()),
        None,
        None,
        false,
    );
    first.prepare_replacement(&second).expect("prepare");
    assert_eq!(first.requests.borrow().len(), 1);
    assert_eq!(second.loaded.borrow().len(), 1);
    let _ = registry;
}
