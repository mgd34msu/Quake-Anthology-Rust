// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use quake_contracts::{create_identity_owner, math::Vec4};
use std::cell::RefCell;
use std::rc::Rc;

mod resources_goldens;
use resources_goldens::OBS;

fn owner() -> Rc<RendererResourceOwner> {
    let session = create_identity_owner("resources-test").session().clone();
    Rc::new(RendererResourceOwner {
        session,
        generation: 0,
    })
}

fn sampling() -> TextureSampling {
    TextureSampling {
        wrap_repeat: true,
        filter: TextureFilter::Nearest,
    }
}

fn content() -> RenderImage {
    rgba_image(ImageLevel {
        width: 2,
        height: 3,
        pixels: vec![0u8; 24],
    })
}

fn clock() -> MediaClock {
    MediaClock {
        sample: Rc::new(|| 1000.0),
    }
}

fn registry() -> Rc<SceneImageRegistry> {
    SceneImageRegistry::new(owner(), clock())
}

fn op_kinds(operations: &[ImageResourceOperation]) -> Vec<String> {
    operations
        .iter()
        .map(|operation| match operation {
            ImageResourceOperation::CreateImage { .. } => "create-image".to_string(),
            ImageResourceOperation::UpdateImage { .. } => "update-image".to_string(),
            ImageResourceOperation::ReleaseImage { .. } => "release-image".to_string(),
            ImageResourceOperation::TextureMode { .. } => "texture-mode".to_string(),
        })
        .collect()
}

fn err_text(result: Result<(), String>) -> String {
    match result {
        Ok(()) => "ok:undefined".to_string(),
        Err(error) => format!("Error:{error}"),
    }
}

#[test]
fn register_drain_matches_oracle() {
    let reg = registry();
    let image = reg.register("a", content(), sampling(), None).unwrap();
    assert_eq!(
        (image.ordinal, image.width, image.height),
        (0, 2, 3),
        "register"
    );
    let operations = reg.drain_operations().unwrap();
    assert_eq!(op_kinds(&operations).join(","), "create-image", "drain");
    assert_eq!(operations.len(), 1, "drain");
    assert_eq!(reg.backend_epoch(), 0, "epoch");
    reg.invalidate_backend();
    assert_eq!(reg.backend_epoch(), 1, "epoch2");
    assert!(reg.is_resident(&image), "resident");
    assert_eq!(err_text(reg.require(&image)), "ok:undefined", "require-ok");
    let alloc = reg
        .allocate(
            4,
            5,
            RendererImageSource::Generated {
                name: "b".to_string(),
            },
        )
        .unwrap();
    assert_eq!(alloc.ordinal, 1, "alloc");
    assert_eq!((alloc.width, alloc.height), (4, 5), "alloc");
    assert_eq!(reg.drain_operations().unwrap().len(), 0, "alloc-nodrain");
    let commit_op = ImageResourceOperation::CreateImage {
        image: alloc.clone(),
        content: content(),
        sampling: sampling(),
    };
    assert_eq!(err_text(reg.commit(&commit_op)), "ok:undefined", "commit");
    assert!(reg.is_resident(&alloc), "commit");
    assert_eq!(
        err_text(reg.commit(&commit_op)),
        "Error:Image allocation is already resident or belongs to another owner",
        "commit-again"
    );
    assert_eq!(
        err_text(reg.update(
            &image,
            0,
            ImageContentLevel::Pixels(ImageLevel {
                width: 2,
                height: 3,
                pixels: vec![0u8; 24]
            })
        )),
        "ok:undefined",
        "update"
    );
    assert_eq!(err_text(reg.release(&image)), "ok:undefined", "release");
    assert!(!reg.is_resident(&image), "release");
    let operations = reg.drain_operations().unwrap();
    assert_eq!(
        op_kinds(&operations).join(","),
        "update-image,release-image",
        "drain3"
    );
    assert_eq!(
        err_text(reg.require(&image)),
        "Error:Scene image belongs to another resource owner or has been released",
        "require-gone"
    );
    reg.texture_mode(TextureFilter::Linear);
    let operations = reg.drain_operations().unwrap();
    assert_eq!(
        operations
            .iter()
            .map(|operation| match operation {
                ImageResourceOperation::TextureMode { filter } =>
                    format!("texture-mode:{:?}", filter),
                _ => "other".to_string(),
            })
            .collect::<Vec<_>>()
            .join(",")
            .replace("Linear", "linear"),
        "texture-mode:linear",
        "texmode"
    );
}

#[test]
fn fork_isolate_matches_oracle() {
    let reg = registry();
    let _ = reg.register("a", content(), sampling(), None).unwrap();
    let _ = reg
        .allocate(
            4,
            5,
            RendererImageSource::Generated {
                name: "b".to_string(),
            },
        )
        .unwrap();
    let _ = reg.drain_operations().unwrap();
    let child = reg.fork(None).unwrap();
    let child_image = child.register("c", content(), sampling(), None).unwrap();
    assert_eq!(child_image.ordinal, 2, "fork");
    assert!(!reg.is_resident(&child_image), "fork");
    assert!(child.is_resident(&child_image), "fork");
    let pending = reg.drain_pending_operations();
    assert_eq!(
        pending
            .iter()
            .map(|operation| match operation {
                ImageResourceOperation::CreateImage { image, .. } =>
                    format!("create-image:{}", image.ordinal),
                _ => "other".to_string(),
            })
            .collect::<Vec<_>>()
            .join(","),
        "create-image:2",
        "fork-drain"
    );
    let collected = RefCell::new(Vec::new());
    let inner = reg
        .isolate_pending_operations(
            |registry| {
                registry.texture_mode(TextureFilter::Nearest);
                Ok(42)
            },
            |reached| collected.borrow_mut().extend(reached),
        )
        .unwrap();
    assert_eq!(inner, 42, "isolate");
    assert_eq!(
        op_kinds(&collected.borrow()).join(","),
        "texture-mode",
        "isolate"
    );
    assert_eq!(reg.drain_pending_operations().len(), 0, "isolate");
}

#[test]
fn animation_close_matches_oracle() {
    let reg = registry();
    let child = reg.fork(None).unwrap();
    let child_image = child.register("c", content(), sampling(), None).unwrap();
    let _ = reg.register("a", content(), sampling(), None).unwrap();
    let samples = Rc::new(RefCell::new(Vec::new()));
    let stopped = Rc::new(RefCell::new(0i32));
    let samples_clock = samples.clone();
    let stopped_clock = stopped.clone();
    let stop = child
        .track_animation(
            &child_image,
            Box::new(move |milliseconds| samples_clock.borrow_mut().push(milliseconds)),
            Box::new(move || *stopped_clock.borrow_mut() += 1),
        )
        .unwrap();
    assert_eq!(samples.borrow().len(), 0, "track");
    child.drain_operations().unwrap();
    assert_eq!(
        samples
            .borrow()
            .iter()
            .map(|value| (value.trunc() == *value)
                .then(|| value.trunc() as i64)
                .map(|int| int.to_string())
                .unwrap_or_else(|| value.to_string()))
            .collect::<Vec<_>>()
            .join(","),
        "1000",
        "anim"
    );
    assert_eq!(*stopped.borrow(), 0, "anim");
    stop();
    assert_eq!(*stopped.borrow(), 1, "stop");
    assert_eq!(samples.borrow().len(), 1, "stop");
    stop();
    assert_eq!(*stopped.borrow(), 1, "stop2");
    assert!(
        child
            .track_animation(&child_image, Box::new(|_: f64| {}), Box::new(|| {}))
            .is_ok(),
        "track-dup"
    );
    reg.close();
    assert!(reg.is_closed(), "closed");
    assert!(child.is_closed(), "closed");
    assert_eq!(
        reg.register("x", content(), sampling(), None).unwrap_err(),
        "Scene image registry is closed",
        "register-closed"
    );
    let fork_error = match reg.fork(None) {
        Ok(_) => panic!("fork-closed"),
        Err(error) => error,
    };
    assert_eq!(fork_error, "Scene image registry is closed", "fork-closed");
    assert!(
        matches!(
            content(),
            RenderImage::Rgba8 {
                border_color: Vec4 { x: 0.0, .. },
                ..
            }
        ),
        "rgba"
    );
}

#[test]
fn golden_catalog_covers_oracle() {
    assert_eq!(OBS.len(), 27);
}
