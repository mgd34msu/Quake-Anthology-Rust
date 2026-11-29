// SPDX-License-Identifier: GPL-2.0-or-later
//! Session-owned image registry (port of `src/render/scene/resources.ts`).
//!
//! Render-contract and content types are staged in this module (only the
//! facets `resources.ts` reads) until `contracts/render` and
//! `contracts/content` land. Image identity is `Rc` identity, mirroring
//! the TS object identity in the allocation maps.

use quake_contracts::math::Vec4;
use std::cell::RefCell;
use std::rc::Rc;

/// `ImageLevel` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageLevel {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// `DepthImageLevel` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct DepthImageLevel {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<f32>,
}

/// `Palette` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub colors: Vec<u8>,
    pub source: ResolvedResourceReference,
}

/// `PaletteTransparency` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaletteTransparency {
    Opaque,
    Index { index: usize },
    Q1Fence { index: u8 },
}

/// `RenderImage` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum RenderImage {
    Indexed8 {
        levels: Vec<ImageLevel>,
        palette: Palette,
        transparency: PaletteTransparency,
        fullbright: Option<(usize, usize)>,
        translation: Option<Vec<u8>>,
    },
    Rgba8 {
        levels: Vec<ImageLevel>,
        border_color: Vec4,
    },
    Depth32f {
        levels: Vec<DepthImageLevel>,
    },
}

impl RenderImage {
    /// `levels[0]` in `render/scene/resources.ts`.
    pub fn first_level_size(&self) -> (usize, usize) {
        match self {
            RenderImage::Indexed8 { levels, .. } | RenderImage::Rgba8 { levels, .. } => {
                (levels[0].width, levels[0].height)
            }
            RenderImage::Depth32f { levels } => (levels[0].width, levels[0].height),
        }
    }
}

/// `TextureFilter` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextureFilter {
    Nearest,
    Linear,
    NearestMipmapNearest,
    LinearMipmapNearest,
    NearestMipmapLinear,
    LinearMipmapLinear,
}

/// `TextureSampling` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureSampling {
    pub wrap_repeat: bool,
    pub filter: TextureFilter,
}

/// `ResourceResolution` in `contracts/content.ts` (branded ids as strings).
#[derive(Clone, Debug, PartialEq)]
pub enum ResourceResolution {
    DefaultOrder {
        plan: String,
        rank: u64,
    },
    PrefixOrder {
        plan: String,
        prefix: String,
        rank: u64,
    },
    Link {
        plan: String,
        source_prefix: String,
        target_path: String,
    },
}

/// `ResourceProvenance` in `contracts/content.ts` (mount ids as strings).
#[derive(Clone, Debug, PartialEq)]
pub enum ResourceProvenance {
    Archive {
        mount: String,
        member_path: String,
        member_index: u64,
    },
    Loose {
        mount: String,
        member_path: String,
    },
}

/// `ResolvedResourceReference` in `contracts/content.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedResourceReference {
    pub id: String,
    pub requested_path: String,
    pub provenance: ResourceProvenance,
    pub digest: String,
    pub byte_length: u64,
    pub resolution: ResourceResolution,
}

/// `RendererResourceOwner` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct RendererResourceOwner {
    pub session: quake_contracts::identity::SessionId,
    pub generation: u64,
}

/// `RendererImage.source` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum RendererImageSource {
    Resource { resource: ResolvedResourceReference },
    Generated { name: String },
}

/// `RendererImage` in `contracts/render.ts`.
#[derive(Debug, PartialEq)]
pub struct RendererImage {
    pub owner: Rc<RendererResourceOwner>,
    pub ordinal: u64,
    pub source: RendererImageSource,
    pub width: usize,
    pub height: usize,
}

/// `ImageResourceOperation` in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum ImageResourceOperation {
    CreateImage {
        image: Rc<RendererImage>,
        content: RenderImage,
        sampling: TextureSampling,
    },
    UpdateImage {
        image: Rc<RendererImage>,
        level: usize,
        content: ImageContentLevel,
    },
    ReleaseImage {
        image: Rc<RendererImage>,
    },
    TextureMode {
        filter: TextureFilter,
    },
}

/// `update-image` content in `contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageContentLevel {
    Pixels(ImageLevel),
    /// Partial RGBA8 sub-rectangle update (`glTexSubImage2D(x, y, width, height)`), used for
    /// lightmap atlas dirty-rect uploads without re-cloning/re-uploading the entire atlas page.
    PixelsSubRect {
        x: usize,
        y: usize,
        width: usize,
        height: usize,
        pixels: Vec<u8>,
    },
    Depth(DepthImageLevel),
}

/// `MediaClock` in `media/types.ts`.
#[derive(Clone)]
pub struct MediaClock {
    pub sample: Rc<dyn Fn() -> f64>,
}

impl MediaClock {
    /// The `performance.now()` default in `render/scene/resources.ts`.
    pub fn system() -> MediaClock {
        let origin = std::time::Instant::now();
        MediaClock {
            sample: Rc::new(move || origin.elapsed().as_secs_f64() * 1000.0),
        }
    }
}

struct Lifetime {
    ordinal: u64,
    operations: Vec<ImageResourceOperation>,
    epoch: u64,
}

struct Animation {
    image: Rc<RendererImage>,
    update: Rc<RefCell<dyn FnMut(f64)>>,
    on_stop: Rc<RefCell<dyn FnMut()>>,
}

/// `SceneImageRegistry` in `render/scene/resources.ts`.
pub struct SceneImageRegistry {
    pub owner: Rc<RendererResourceOwner>,
    clock: MediaClock,
    lifetime: Rc<RefCell<Lifetime>>,
    children: RefCell<Vec<Rc<SceneImageRegistry>>>,
    parent: RefCell<Option<std::rc::Weak<SceneImageRegistry>>>,
    allocations: RefCell<Vec<Rc<RendererImage>>>,
    images: RefCell<std::collections::HashMap<u64, Rc<RendererImage>>>,
    animations: RefCell<Vec<Animation>>,
    closed: RefCell<bool>,
}

impl SceneImageRegistry {
    /// `new SceneImageRegistry(owner, clock)` in
    /// `render/scene/resources.ts`.
    pub fn new(owner: Rc<RendererResourceOwner>, clock: MediaClock) -> Rc<SceneImageRegistry> {
        Rc::new(SceneImageRegistry {
            owner,
            clock,
            lifetime: Rc::new(RefCell::new(Lifetime {
                ordinal: 0,
                operations: Vec::new(),
                epoch: 0,
            })),
            children: RefCell::new(Vec::new()),
            parent: RefCell::new(None),
            allocations: RefCell::new(Vec::new()),
            images: RefCell::new(std::collections::HashMap::new()),
            animations: RefCell::new(Vec::new()),
            closed: RefCell::new(false),
        })
    }

    /// `isClosed` in `render/scene/resources.ts`.
    pub fn is_closed(&self) -> bool {
        *self.closed.borrow()
    }

    /// `backendEpoch` in `render/scene/resources.ts`.
    pub fn backend_epoch(&self) -> u64 {
        self.lifetime.borrow().epoch
    }

    /// `invalidateBackend` in `render/scene/resources.ts`.
    pub fn invalidate_backend(&self) {
        self.lifetime.borrow_mut().epoch += 1;
    }

    /// `fork` in `render/scene/resources.ts`.
    pub fn fork(
        self: &Rc<SceneImageRegistry>,
        clock: Option<MediaClock>,
    ) -> Result<Rc<SceneImageRegistry>, String> {
        if *self.closed.borrow() {
            return Err("Scene image registry is closed".to_string());
        }
        let clock = clock.unwrap_or_else(|| self.clock.clone());
        let child = Rc::new(SceneImageRegistry {
            owner: self.owner.clone(),
            clock,
            lifetime: self.lifetime.clone(),
            children: RefCell::new(Vec::new()),
            parent: RefCell::new(None),
            allocations: RefCell::new(Vec::new()),
            images: RefCell::new(std::collections::HashMap::new()),
            animations: RefCell::new(Vec::new()),
            closed: RefCell::new(false),
        });
        *child.parent.borrow_mut() = Some(Rc::downgrade(self));
        self.children.borrow_mut().push(child.clone());
        Ok(child)
    }

    /// `register` in `render/scene/resources.ts`.
    pub fn register(
        &self,
        name: &str,
        content: RenderImage,
        sampling: TextureSampling,
        source: Option<RendererImageSource>,
    ) -> Result<Rc<RendererImage>, String> {
        let (width, height) = content.first_level_size();
        let source = source.unwrap_or_else(|| RendererImageSource::Generated {
            name: name.to_string(),
        });
        let image = self.allocate(width, height, source)?;
        let operation = ImageResourceOperation::CreateImage {
            image: image.clone(),
            content,
            sampling,
        };
        self.commit(&operation)?;
        self.lifetime.borrow_mut().operations.push(operation);
        Ok(image)
    }

    /// `allocate` in `render/scene/resources.ts`.
    pub fn allocate(
        &self,
        width: usize,
        height: usize,
        source: RendererImageSource,
    ) -> Result<Rc<RendererImage>, String> {
        if *self.closed.borrow() {
            return Err("Scene image registry is closed".to_string());
        }
        let ordinal = {
            let mut lifetime = self.lifetime.borrow_mut();
            let ordinal = lifetime.ordinal;
            lifetime.ordinal += 1;
            ordinal
        };
        let image = Rc::new(RendererImage {
            owner: self.owner.clone(),
            ordinal,
            source,
            width,
            height,
        });
        self.allocations.borrow_mut().push(image.clone());
        Ok(image)
    }

    /// `commit` in `render/scene/resources.ts`.
    pub fn commit(&self, operation: &ImageResourceOperation) -> Result<(), String> {
        match operation {
            ImageResourceOperation::CreateImage { image, .. } => {
                if *self.closed.borrow() {
                    return Err("Scene image registry is closed".to_string());
                }
                let allocated = self
                    .allocations
                    .borrow()
                    .iter()
                    .any(|alloc| Rc::ptr_eq(alloc, image));
                if !allocated
                    || !Rc::ptr_eq(&image.owner, &self.owner)
                    || self.image_at(image.ordinal).is_some()
                {
                    return Err(
                        "Image allocation is already resident or belongs to another owner"
                            .to_string(),
                    );
                }
                self.set_image(image.ordinal, Some(image.clone()));
            }
            ImageResourceOperation::ReleaseImage { image } => {
                self.require(image)?;
                self.set_image(image.ordinal, None);
                self.allocations
                    .borrow_mut()
                    .retain(|alloc| !Rc::ptr_eq(alloc, image));
                self.stop_animation(image);
            }
            ImageResourceOperation::UpdateImage { image, .. } => {
                self.require(image)?;
            }
            ImageResourceOperation::TextureMode { .. } => {}
        }
        Ok(())
    }

    /// `update` in `render/scene/resources.ts`.
    pub fn update(
        &self,
        image: &Rc<RendererImage>,
        level: usize,
        content: ImageContentLevel,
    ) -> Result<(), String> {
        self.require(image)?;
        self.lifetime
            .borrow_mut()
            .operations
            .push(ImageResourceOperation::UpdateImage {
                image: image.clone(),
                level,
                content,
            });
        Ok(())
    }

    /// `release` in `render/scene/resources.ts`.
    pub fn release(&self, image: &Rc<RendererImage>) -> Result<(), String> {
        self.require(image)?;
        self.set_image(image.ordinal, None);
        self.allocations
            .borrow_mut()
            .retain(|alloc| !Rc::ptr_eq(alloc, image));
        self.stop_animation(image);
        self.lifetime
            .borrow_mut()
            .operations
            .push(ImageResourceOperation::ReleaseImage {
                image: image.clone(),
            });
        Ok(())
    }

    /// `textureMode` in `render/scene/resources.ts`.
    pub fn texture_mode(&self, filter: TextureFilter) {
        self.lifetime
            .borrow_mut()
            .operations
            .push(ImageResourceOperation::TextureMode { filter });
    }

    /// `require` in `render/scene/resources.ts`.
    pub fn require(&self, image: &Rc<RendererImage>) -> Result<(), String> {
        if !Rc::ptr_eq(&image.owner, &self.owner)
            || !self
                .image_at(image.ordinal)
                .is_some_and(|resident| Rc::ptr_eq(&resident, image))
        {
            return Err(
                "Scene image belongs to another resource owner or has been released".to_string(),
            );
        }
        Ok(())
    }

    /// `isResident` in `render/scene/resources.ts`.
    pub fn is_resident(&self, image: &Rc<RendererImage>) -> bool {
        Rc::ptr_eq(&image.owner, &self.owner)
            && self
                .image_at(image.ordinal)
                .is_some_and(|resident| Rc::ptr_eq(&resident, image))
    }

    /// `trackAnimation` in `render/scene/resources.ts`.
    pub fn track_animation(
        self: &Rc<SceneImageRegistry>,
        image: &Rc<RendererImage>,
        update: Box<dyn FnMut(f64)>,
        on_stop: Box<dyn FnMut()>,
    ) -> Result<Rc<dyn Fn()>, String> {
        self.require(image)?;
        if self
            .animations
            .borrow()
            .iter()
            .any(|animation| Rc::ptr_eq(&animation.image, image))
        {
            return Err("Scene image already has an animation".to_string());
        }
        self.animations.borrow_mut().push(Animation {
            image: image.clone(),
            update: Rc::new(RefCell::new(update)),
            on_stop: Rc::new(RefCell::new(on_stop)),
        });
        let registry = self.clone();
        let image = image.clone();
        Ok(Rc::new(move || {
            registry.stop_animation(&image);
        }))
    }

    /// `drainOperations` in `render/scene/resources.ts`.
    pub fn drain_operations(&self) -> Result<Vec<ImageResourceOperation>, String> {
        if !self.animations.borrow().is_empty() {
            let milliseconds = (self.clock.sample)();
            if !milliseconds.is_finite() {
                return Err("Scene image animation clock must be finite".to_string());
            }
            type UpdateFn = Rc<RefCell<dyn FnMut(f64)>>;
            let updates: Vec<UpdateFn> = self
                .animations
                .borrow()
                .iter()
                .map(|animation| animation.update.clone())
                .collect();
            for update in updates {
                update.borrow_mut()(milliseconds);
            }
        }
        Ok(self.drain_pending_operations())
    }

    /// `drainPendingOperations` in `render/scene/resources.ts`.
    pub fn drain_pending_operations(&self) -> Vec<ImageResourceOperation> {
        std::mem::take(&mut self.lifetime.borrow_mut().operations)
    }

    /// `isolatePendingOperations` in `render/scene/resources.ts`.
    pub fn isolate_pending_operations<T>(
        &self,
        operation: impl FnOnce(&Self) -> Result<T, String>,
        collect: impl FnOnce(Vec<ImageResourceOperation>),
    ) -> Result<T, String> {
        let previous = std::mem::take(&mut self.lifetime.borrow_mut().operations);
        let result = operation(self);
        let reached = std::mem::take(&mut self.lifetime.borrow_mut().operations);
        self.lifetime.borrow_mut().operations = previous;
        collect(reached);
        result
    }

    /// `close` in `render/scene/resources.ts`.
    pub fn close(self: &Rc<SceneImageRegistry>) {
        {
            let mut closed = self.closed.borrow_mut();
            if *closed {
                return;
            }
            *closed = true;
        }
        let children: Vec<Rc<SceneImageRegistry>> =
            std::mem::take(&mut *self.children.borrow_mut());
        for child in &children {
            child.close();
        }
        let images: Vec<Rc<RendererImage>> = self.images.borrow().values().cloned().collect();
        for image in &images {
            let _ = self.release(image);
        }
        self.allocations.borrow_mut().clear();
        if let Some(parent_weak) = self.parent.borrow_mut().take() {
            if let Some(parent) = parent_weak.upgrade() {
                parent
                    .children
                    .borrow_mut()
                    .retain(|child| !Rc::ptr_eq(child, self));
            }
        }
    }

    pub fn image_at(&self, ordinal: u64) -> Option<Rc<RendererImage>> {
        self.images.borrow().get(&ordinal).cloned()
    }

    fn set_image(&self, ordinal: u64, image: Option<Rc<RendererImage>>) {
        let mut images = self.images.borrow_mut();
        match image {
            Some(img) => {
                images.insert(ordinal, img);
            }
            None => {
                images.remove(&ordinal);
            }
        }
    }

    fn stop_animation(&self, image: &Rc<RendererImage>) {
        let mut animations = self.animations.borrow_mut();
        if let Some(position) = animations
            .iter()
            .position(|animation| Rc::ptr_eq(&animation.image, image))
        {
            let animation = animations.remove(position);
            drop(animations);
            (animation.on_stop.borrow_mut())();
        }
    }
}

/// `rgbaImage` in `render/scene/resources.ts`.
pub fn rgba_image(level: ImageLevel) -> RenderImage {
    RenderImage::Rgba8 {
        levels: vec![level],
        border_color: Vec4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 0.0,
        },
    }
}
