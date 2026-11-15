use crate::cpu_images::CpuImages;
use crate::resources::{
    DepthImageLevel, ImageContentLevel, ImageLevel, ImageResourceOperation, RenderImage,
    RendererImage, RendererImageSource, TextureFilter, TextureSampling,
};
use crate::submissions::TextureBinding;
use crate::triangle_kernel::{BoundTexture, Mipmapping};
use std::rc::Rc;

fn owner() -> std::rc::Rc<crate::resources::RendererResourceOwner> {
    let session = quake_contracts::create_identity_owner("images-test")
        .session()
        .clone();
    Rc::new(crate::resources::RendererResourceOwner {
        session,
        generation: 1,
    })
}

fn image(owner: &Rc<crate::resources::RendererResourceOwner>, ordinal: u64) -> Rc<RendererImage> {
    Rc::new(RendererImage {
        owner: owner.clone(),
        ordinal,
        source: RendererImageSource::Generated { name: "x".into() },
        width: 2,
        height: 2,
    })
}

fn rgba_image() -> RenderImage {
    RenderImage::Rgba8 {
        levels: vec![ImageLevel {
            width: 2,
            height: 2,
            pixels: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 1, 2, 3, 4],
        }],
        border_color: quake_contracts::math::Vec4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
    }
}

fn sampling() -> TextureSampling {
    TextureSampling {
        wrap_repeat: true,
        filter: TextureFilter::LinearMipmapLinear,
    }
}

#[test]
fn create_bind_bound_matches_oracle() {
    let owner = owner();
    let mut images = CpuImages::new(owner.clone());
    images
        .apply(&ImageResourceOperation::CreateImage {
            image: image(&owner, 7),
            content: rgba_image(),
            sampling: sampling(),
        })
        .expect("create");
    let err = images
        .apply(&ImageResourceOperation::CreateImage {
            image: image(&owner, 7),
            content: rgba_image(),
            sampling: sampling(),
        })
        .unwrap_err();
    assert_eq!(err, "CPU image is already uploaded");
    images
        .bind(
            0,
            &TextureBinding::BindImage {
                image: Rc::new(crate::submissions::RendererImage { ordinal: 7 }),
            },
        )
        .expect("bind");
    let BoundTexture::Uploaded(bound) = images.bound(0) else {
        panic!("uploaded");
    };
    assert_eq!(bound.mipmapping, Mipmapping::Linear);
    assert!(bound.minify_linear && bound.magnify_linear);
    assert!(bound.wrap_repeat);
    assert_eq!(bound.magnification_limit, 1.0);
    assert_eq!(bound.levels.len(), 1);
    assert_eq!(bound.levels[0].pixels.len(), 16);
    assert!(matches!(images.bound(1), BoundTexture::Incomplete));
}

#[test]
fn depth_atlas_roundtrip_and_update() {
    let owner = owner();
    let mut images = CpuImages::new(owner.clone());
    images
        .apply(&ImageResourceOperation::CreateImage {
            image: image(&owner, 3),
            content: RenderImage::Depth32f {
                levels: vec![DepthImageLevel {
                    width: 2,
                    height: 2,
                    pixels: vec![0.1, 0.2, 0.3, 0.4],
                }],
            },
            sampling: sampling(),
        })
        .expect("depth create");
    let level = images.depth_image(&image(&owner, 3)).expect("depth");
    assert_eq!(level.pixels, vec![0.1, 0.2, 0.3, 0.4]);
    images
        .apply(&ImageResourceOperation::UpdateImage {
            image: image(&owner, 3),
            level: 0,
            content: ImageContentLevel::Depth(DepthImageLevel {
                width: 2,
                height: 2,
                pixels: vec![0.5, 0.6, 0.7, 0.8],
            }),
        })
        .expect("depth update");
    let level = images.depth_image(&image(&owner, 3)).expect("depth");
    assert_eq!(level.pixels, vec![0.5, 0.6, 0.7, 0.8]);
    let err = images
        .apply(&ImageResourceOperation::UpdateImage {
            image: image(&owner, 3),
            level: 0,
            content: ImageContentLevel::Depth(DepthImageLevel {
                width: 1,
                height: 1,
                pixels: vec![0.0],
            }),
        })
        .unwrap_err();
    assert_eq!(err, "RangeError: CPU depth update dimensions disagree");
}

#[test]
fn release_unbinds_and_missing_errors_verbatim() {
    let owner = owner();
    let mut images = CpuImages::new(owner.clone());
    let err = images.validate(&image(&owner, 9)).unwrap_err();
    assert_eq!(err, "CPU image has not been uploaded");
    let err = images.depth_image(&image(&owner, 9)).unwrap_err();
    assert_eq!(err, "CPU image is not a registered depth atlas");
    images
        .apply(&ImageResourceOperation::CreateImage {
            image: image(&owner, 5),
            content: rgba_image(),
            sampling: sampling(),
        })
        .expect("create");
    images
        .bind(
            0,
            &TextureBinding::BindImage {
                image: Rc::new(crate::submissions::RendererImage { ordinal: 5 }),
            },
        )
        .expect("bind");
    images
        .apply(&ImageResourceOperation::ReleaseImage {
            image: image(&owner, 5),
        })
        .expect("release");
    assert!(matches!(images.bound(0), BoundTexture::Incomplete));
}

#[test]
fn bind_rejects_dynamic_and_owner_mismatch() {
    let owner = owner();
    let mut images = CpuImages::new(owner.clone());
    let err = images
        .bind(
            0,
            &TextureBinding::DynamicImage {
                source: Rc::new(crate::submissions::DynamicImageSource { id: 1 }),
            },
        )
        .unwrap_err();
    assert_eq!(err, "Dynamic texture must resolve before binding");
    let other = {
        let session = quake_contracts::create_identity_owner("other")
            .session()
            .clone();
        Rc::new(RendererImage {
            owner: Rc::new(crate::resources::RendererResourceOwner {
                session,
                generation: 1,
            }),
            ordinal: 5,
            source: RendererImageSource::Generated { name: "x".into() },
            width: 2,
            height: 2,
        })
    };
    let err = images.validate(&other).unwrap_err();
    assert_eq!(err, "CPU image belongs to another renderer owner");
}

#[test]
fn update_level_validates_and_replaces() {
    let owner = owner();
    let mut images = CpuImages::new(owner.clone());
    images
        .apply(&ImageResourceOperation::CreateImage {
            image: image(&owner, 6),
            content: rgba_image(),
            sampling: sampling(),
        })
        .expect("create");
    let err = images
        .apply(&ImageResourceOperation::UpdateImage {
            image: image(&owner, 6),
            level: 3,
            content: ImageContentLevel::Pixels(ImageLevel {
                width: 2,
                height: 2,
                pixels: vec![0; 16],
            }),
        })
        .unwrap_err();
    assert_eq!(err, "RangeError: CPU update level is outside its image");
    images
        .apply(&ImageResourceOperation::UpdateImage {
            image: image(&owner, 6),
            level: 0,
            content: ImageContentLevel::Pixels(ImageLevel {
                width: 2,
                height: 2,
                pixels: vec![9; 16],
            }),
        })
        .expect("update");
    images
        .bind(
            0,
            &TextureBinding::BindImage {
                image: Rc::new(crate::submissions::RendererImage { ordinal: 6 }),
            },
        )
        .expect("bind");
    let BoundTexture::Uploaded(bound) = images.bound(0) else {
        panic!("uploaded");
    };
    assert!(bound.levels[0].pixels.iter().all(|p| *p == 9));
}
