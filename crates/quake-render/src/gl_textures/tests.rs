use crate::gl_textures::{filter_values, GlTextureDevice, GlTextures};
use crate::resources::{
    DepthImageLevel, ImageContentLevel, ImageLevel, ImageResourceOperation, RenderImage,
    RendererImage, RendererImageSource, TextureFilter, TextureSampling,
};
use crate::submissions::TextureBinding;
use quake_contracts::math::Vec4;
use std::cell::RefCell;
use std::rc::Rc;

struct MockDevice {
    next: u32,
    uploads: Rc<RefCell<Vec<(u32, usize, u32, usize, usize, u32, u32)>>>,
    filters: Rc<RefCell<Vec<TextureFilter>>>,
    binds: Rc<RefCell<Vec<u32>>>,
}

impl GlTextureDevice for MockDevice {
    fn gen_texture(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    fn delete_texture(&mut self, name: u32) {
        self.binds.borrow_mut().push(0u32.wrapping_sub(1));
        assert!(name != 0);
    }

    fn bind_texture(&mut self, name: u32) {
        self.binds.borrow_mut().push(name);
    }

    fn upload_level(
        &mut self,
        name: u32,
        level: usize,
        internal: u32,
        width: usize,
        height: usize,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) -> Result<(), String> {
        assert_eq!(pixels_u8.is_some(), pixels_f32.is_none());
        self.uploads
            .borrow_mut()
            .push((name, level, internal, width, height, format, data_type));
        Ok(())
    }

    fn update_level(
        &mut self,
        name: u32,
        level: usize,
        width: usize,
        height: usize,
        format: u32,
        data_type: u32,
        pixels_u8: Option<&[u8]>,
        pixels_f32: Option<&[f32]>,
    ) -> Result<(), String> {
        assert_eq!(pixels_u8.is_some(), pixels_f32.is_none());
        Ok(())
    }

    fn set_filter(&mut self, filter: TextureFilter) {
        self.filters.borrow_mut().push(filter);
    }

    fn set_base_level(&mut self, _name: u32, _levels: usize) {}

    fn set_wrap(&mut self, _repeat: bool, _depth: bool) {}

    fn set_border_color(&mut self, _name: u32, _color: Vec4) {}
}

fn owner() -> Rc<crate::resources::RendererResourceOwner> {
    let session = quake_contracts::create_identity_owner("gl-textures-test")
        .session()
        .clone();
    Rc::new(crate::resources::RendererResourceOwner {
        session,
        generation: 1,
    })
}

fn image(
    owner: &Rc<crate::resources::RendererResourceOwner>,
    ordinal: u64,
    width: usize,
    height: usize,
) -> Rc<RendererImage> {
    Rc::new(RendererImage {
        owner: owner.clone(),
        ordinal,
        source: RendererImageSource::Generated { name: "x".into() },
        width,
        height,
    })
}

fn rgba() -> RenderImage {
    RenderImage::Rgba8 {
        levels: vec![
            ImageLevel {
                width: 4,
                height: 4,
                pixels: vec![0u8; 64],
            },
            ImageLevel {
                width: 2,
                height: 2,
                pixels: vec![0u8; 16],
            },
            ImageLevel {
                width: 1,
                height: 1,
                pixels: vec![0u8; 4],
            },
        ],
        border_color: Vec4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
    }
}

fn device() -> (
    MockDevice,
    Rc<RefCell<Vec<(u32, usize, u32, usize, usize, u32, u32)>>>,
) {
    let uploads = Rc::new(RefCell::new(Vec::new()));
    (
        MockDevice {
            next: 0,
            uploads: uploads.clone(),
            filters: Rc::new(RefCell::new(Vec::new())),
            binds: Rc::new(RefCell::new(Vec::new())),
        },
        uploads,
    )
}

#[test]
fn filter_values_match_table() {
    assert_eq!(filter_values(TextureFilter::Nearest), (0x2600, 0x2600));
    assert_eq!(filter_values(TextureFilter::Linear), (0x2601, 0x2601));
    assert_eq!(
        filter_values(TextureFilter::NearestMipmapNearest),
        (0x2700, 0x2600)
    );
    assert_eq!(
        filter_values(TextureFilter::LinearMipmapNearest),
        (0x2701, 0x2601)
    );
    assert_eq!(
        filter_values(TextureFilter::NearestMipmapLinear),
        (0x2702, 0x2600)
    );
    assert_eq!(
        filter_values(TextureFilter::LinearMipmapLinear),
        (0x2703, 0x2601)
    );
}

#[test]
fn create_records_uploads_and_dimensions() {
    let owner = owner();
    let mut textures = GlTextures::new(owner.clone(), 4096);
    let (mut dev, uploads) = device();
    textures
        .apply(
            &mut dev,
            &ImageResourceOperation::CreateImage {
                image: image(&owner, 3, 4, 4),
                content: rgba(),
                sampling: TextureSampling {
                    wrap_repeat: true,
                    filter: TextureFilter::LinearMipmapLinear,
                },
            },
        )
        .expect("create");
    let record = textures
        .registered(&image(&owner, 3, 4, 4))
        .expect("registered");
    assert_eq!(record.name, 1);
    assert!(record.mipmap);
    assert_eq!(record.width, 4);
    assert_eq!(record.levels, vec![(4, 4), (2, 2), (1, 1)]);
    assert!(matches!(record.content, RenderImage::Rgba8 { .. }));
    let uploads = uploads.borrow();
    assert_eq!(uploads.len(), 3);
    assert_eq!(uploads[0], (1, 0, 0x8058, 4, 4, 0x1908, 0x1401));
    assert_eq!(uploads[2], (1, 2, 0x8058, 1, 1, 0x1908, 0x1401));
}

#[test]
fn mip_halving_gate_verbatim() {
    let owner = owner();
    let mut textures = GlTextures::new(owner.clone(), 4096);
    let (mut dev, _) = device();
    let err = textures
        .apply(
            &mut dev,
            &ImageResourceOperation::CreateImage {
                image: image(&owner, 4, 4, 4),
                content: RenderImage::Rgba8 {
                    levels: vec![
                        ImageLevel {
                            width: 4,
                            height: 4,
                            pixels: vec![0u8; 64],
                        },
                        ImageLevel {
                            width: 4,
                            height: 4,
                            pixels: vec![0u8; 64],
                        },
                    ],
                    border_color: Vec4 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                        w: 0.0,
                    },
                },
                sampling: TextureSampling {
                    wrap_repeat: false,
                    filter: TextureFilter::Linear,
                },
            },
        )
        .unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL mip levels must halve their preceding dimensions"
    );
}

#[test]
fn duplicate_and_owner_gates_verbatim() {
    let owner = owner();
    let mut textures = GlTextures::new(owner.clone(), 4096);
    let (mut dev, _) = device();
    let op = || ImageResourceOperation::CreateImage {
        image: image(&owner, 5, 4, 4),
        content: rgba(),
        sampling: TextureSampling {
            wrap_repeat: true,
            filter: TextureFilter::Linear,
        },
    };
    textures.apply(&mut dev, &op()).expect("create");
    let err = textures.apply(&mut dev, &op()).unwrap_err();
    assert_eq!(err, "OpenGL image is already registered");
    let other_session = quake_contracts::create_identity_owner("other")
        .session()
        .clone();
    let other = Rc::new(RendererImage {
        owner: Rc::new(crate::resources::RendererResourceOwner {
            session: other_session,
            generation: 1,
        }),
        ordinal: 5,
        source: RendererImageSource::Generated { name: "x".into() },
        width: 4,
        height: 4,
    });
    assert_eq!(
        textures.registered(&other).unwrap_err(),
        "OpenGL image belongs to another renderer owner"
    );
}

#[test]
fn depth_atlas_uploads_and_updates() {
    let owner = owner();
    let mut textures = GlTextures::new(owner.clone(), 4096);
    let (mut dev, _) = device();
    textures
        .apply(
            &mut dev,
            &ImageResourceOperation::CreateImage {
                image: image(&owner, 6, 2, 2),
                content: RenderImage::Depth32f {
                    levels: vec![DepthImageLevel {
                        width: 2,
                        height: 2,
                        pixels: vec![0.1, 0.2, 0.3, 0.4],
                    }],
                },
                sampling: TextureSampling {
                    wrap_repeat: true,
                    filter: TextureFilter::Linear,
                },
            },
        )
        .expect("create");
    textures
        .apply(
            &mut dev,
            &ImageResourceOperation::UpdateImage {
                image: image(&owner, 6, 2, 2),
                level: 0,
                content: ImageContentLevel::Depth(DepthImageLevel {
                    width: 2,
                    height: 2,
                    pixels: vec![0.5, 0.6, 0.7, 0.8],
                }),
            },
        )
        .expect("update");
    let err = textures
        .apply(
            &mut dev,
            &ImageResourceOperation::UpdateImage {
                image: image(&owner, 6, 2, 2),
                level: 5,
                content: ImageContentLevel::Depth(DepthImageLevel {
                    width: 2,
                    height: 2,
                    pixels: vec![0.0; 4],
                }),
            },
        )
        .unwrap_err();
    assert_eq!(
        err,
        "RangeError: OpenGL update dimensions differ from the registered mip level"
    );
}

#[test]
fn bind_rejects_dynamic() {
    let owner = owner();
    let mut textures = GlTextures::new(owner.clone(), 4096);
    let (mut dev, _) = device();
    let err = textures
        .bind(
            &mut dev,
            &TextureBinding::DynamicImage {
                source: Rc::new(crate::submissions::DynamicImageSource { id: 1 }),
            },
        )
        .unwrap_err();
    assert_eq!(err, "Dynamic texture must resolve before binding");
}

#[test]
fn ordinal_lookups_match_registry() {
    let owner = owner();
    let mut textures = GlTextures::new(owner.clone(), 4096);
    let (mut dev, _uploads) = device();
    textures
        .apply(
            &mut dev,
            &ImageResourceOperation::CreateImage {
                image: image(&owner, 11, 4, 4),
                content: rgba(),
                sampling: TextureSampling {
                    wrap_repeat: false,
                    filter: TextureFilter::Nearest,
                },
            },
        )
        .expect("create");
    let record = textures.record_for_ordinal(11).expect("record");
    assert_eq!(record.name, 1);
    assert_eq!(record.width, 4);
    assert_eq!(textures.name_for_ordinal(11).expect("name"), 1);
    assert_eq!(
        textures.record_for_ordinal(99).unwrap_err(),
        "OpenGL image is not registered"
    );
}
