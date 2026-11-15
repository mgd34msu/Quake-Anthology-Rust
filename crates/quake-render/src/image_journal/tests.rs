// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;
use crate::resources::{
    ImageLevel, RenderImage, RendererImage, RendererImageSource, TextureFilter, TextureSampling,
};
use std::rc::Rc;

fn image(ordinal: u64) -> Rc<RendererImage> {
    Rc::new(RendererImage {
        owner: Rc::new(crate::resources::RendererResourceOwner {
            session: quake_contracts::create_identity_owner("journal-test")
                .session()
                .clone(),
            generation: 1,
        }),
        ordinal,
        source: RendererImageSource::Generated {
            name: format!("img{ordinal}"),
        },
        width: 16,
        height: 16,
    })
}

fn content() -> RenderImage {
    RenderImage::Rgba8 {
        levels: vec![ImageLevel {
            width: 16,
            height: 16,
            pixels: vec![0; 16 * 16 * 4],
        }],
        border_color: quake_contracts::math::Vec4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
    }
}

#[test]
fn journal_replay_order() {
    let mut journal = RenderImageJournal::new();
    let first = image(1);
    let second = image(2);
    journal
        .record(ImageResourceOperation::CreateImage {
            image: first.clone(),
            content: content(),
            sampling: TextureSampling {
                wrap_repeat: true,
                filter: TextureFilter::Nearest,
            },
        })
        .unwrap();
    journal
        .record(ImageResourceOperation::TextureMode {
            filter: TextureFilter::Linear,
        })
        .unwrap();
    journal
        .record(ImageResourceOperation::CreateImage {
            image: second.clone(),
            content: content(),
            sampling: TextureSampling {
                wrap_repeat: true,
                filter: TextureFilter::Nearest,
            },
        })
        .unwrap();
    journal
        .record(ImageResourceOperation::UpdateImage {
            image: first.clone(),
            level: 0,
            content: crate::resources::ImageContentLevel::Pixels(ImageLevel {
                width: 16,
                height: 16,
                pixels: vec![1; 16 * 16 * 4],
            }),
        })
        .unwrap();
    let replayed = journal.replay();
    assert_eq!(replayed.len(), 4);
    assert!(matches!(
        &replayed[0],
        ImageResourceOperation::CreateImage { .. }
    ));
    assert!(matches!(
        &replayed[1],
        ImageResourceOperation::UpdateImage { .. }
    ));
    assert!(matches!(
        &replayed[2],
        ImageResourceOperation::TextureMode { .. }
    ));
    assert!(matches!(
        &replayed[3],
        ImageResourceOperation::CreateImage { .. }
    ));
    assert_eq!(journal.describe().len(), 2);
    journal
        .record(ImageResourceOperation::ReleaseImage {
            image: first.clone(),
        })
        .unwrap();
    assert_eq!(journal.describe().len(), 1);
    assert_eq!(journal.replay().len(), 2);
    journal.clear();
    assert!(journal.describe().is_empty() && journal.replay().is_empty());
}
