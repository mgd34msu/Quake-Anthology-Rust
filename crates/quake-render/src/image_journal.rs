// SPDX-License-Identifier: GPL-2.0-or-later
//! Image journal (`render/image-journal.ts`): retained image mutations for
//! resize and renderer replacement. Creations share content immutably;
//! updates are copied because buffers are rewritten by the owner later.
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.

use crate::resources::ImageResourceOperation;
use std::collections::HashMap;

/// `ResidentImage` in `render/image-journal.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ResidentImage {
    pub creation: ImageResourceOperation,
    pub updates: HashMap<usize, ImageResourceOperation>,
    pub before_texture_mode: bool,
}

/// `RenderImageJournal` in `render/image-journal.ts`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RenderImageJournal {
    resident: Vec<(u64, ResidentImage)>,
    texture_mode: Option<ImageResourceOperation>,
}

/// `describe` row in `render/image-journal.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Describe {
    pub ordinal: u64,
    pub name: String,
    pub width: u64,
    pub height: u64,
    pub encoding: String,
    pub mip_levels: usize,
}

impl RenderImageJournal {
    pub fn new() -> Self {
        Self::default()
    }

    /// `record` in `render/image-journal.ts`.
    pub fn record(&mut self, operation: ImageResourceOperation) -> Result<(), String> {
        match &operation {
            ImageResourceOperation::CreateImage { image, .. } => {
                let ordinal = image.ordinal;
                let existing = self.resident.iter().position(|(key, _)| *key == ordinal);
                match existing {
                    Some(position) => {
                        self.resident[position].1 = ResidentImage {
                            creation: operation,
                            updates: HashMap::new(),
                            before_texture_mode: false,
                        };
                    }
                    None => {
                        self.resident.push((
                            ordinal,
                            ResidentImage {
                                creation: operation,
                                updates: HashMap::new(),
                                before_texture_mode: false,
                            },
                        ));
                    }
                }
            }
            ImageResourceOperation::UpdateImage { image, level, .. } => {
                let ordinal = image.ordinal;
                let Some((_, record)) = self.resident.iter_mut().find(|(key, _)| key == &ordinal)
                else {
                    return Err("Renderer update has no resident image".to_string());
                };
                record.updates.insert(*level, operation);
            }
            ImageResourceOperation::ReleaseImage { image } => {
                self.resident.retain(|(key, _)| key != &image.ordinal);
            }
            ImageResourceOperation::TextureMode { .. } => {
                for (_, record) in self.resident.iter_mut() {
                    record.before_texture_mode = true;
                }
                self.texture_mode = Some(operation);
            }
        }
        Ok(())
    }

    /// `replay` in `render/image-journal.ts`.
    pub fn replay(&self) -> Vec<ImageResourceOperation> {
        let mut out = Vec::new();
        for (_, record) in self
            .resident
            .iter()
            .filter(|(_, record)| record.before_texture_mode)
        {
            out.push(record.creation.clone());
            for update in updates_in_level_order(record) {
                out.push(update.clone());
            }
        }
        if let Some(texture_mode) = &self.texture_mode {
            out.push(texture_mode.clone());
        }
        for (_, record) in self
            .resident
            .iter()
            .filter(|(_, record)| !record.before_texture_mode)
        {
            out.push(record.creation.clone());
            for update in updates_in_level_order(record) {
                out.push(update.clone());
            }
        }
        out
    }

    /// `describe` in `render/image-journal.ts`.
    pub fn describe(&self) -> Vec<Describe> {
        self.resident
            .iter()
            .map(|(_ordinal, record)| {
                let level0 = match record.updates.get(&0) {
                    Some(ImageResourceOperation::UpdateImage { content, .. }) => match content {
                        crate::resources::ImageContentLevel::Pixels(level) => {
                            (level.width, level.height)
                        }
                        crate::resources::ImageContentLevel::Depth(level) => {
                            (level.width, level.height)
                        }
                        crate::resources::ImageContentLevel::PixelsSubRect { .. } => {
                            let ImageResourceOperation::CreateImage { content, .. } =
                                &record.creation
                            else {
                                unreachable!()
                            };
                            content.first_level_size()
                        }
                    },
                    _ => {
                        let ImageResourceOperation::CreateImage { content, .. } = &record.creation
                        else {
                            unreachable!()
                        };
                        content.first_level_size()
                    }
                };
                let (name, encoding, mip_levels, ordinal) = match &record.creation {
                    ImageResourceOperation::CreateImage { image, content, .. } => {
                        let name = match &image.source {
                            crate::resources::RendererImageSource::Generated { name } => {
                                name.clone()
                            }
                            crate::resources::RendererImageSource::Resource { resource } => {
                                resource.requested_path.clone()
                            }
                        };
                        let (levels_len, kind) = match content {
                            crate::resources::RenderImage::Indexed8 { levels, .. }
                            | crate::resources::RenderImage::Rgba8 { levels, .. } => {
                                (levels.len(), level0.0 as u64)
                            }
                            crate::resources::RenderImage::Depth32f { levels } => {
                                (levels.len(), level0.0 as u64)
                            }
                        };
                        let _ = kind;
                        let kind_name = match content {
                            crate::resources::RenderImage::Indexed8 { .. } => "indexed8",
                            crate::resources::RenderImage::Rgba8 { .. } => "rgba8",
                            crate::resources::RenderImage::Depth32f { .. } => "depth32f",
                        };
                        (name, kind_name.to_string(), levels_len, image.ordinal)
                    }
                    _ => unreachable!(),
                };
                Describe {
                    ordinal,
                    name,
                    width: level0.0 as u64,
                    height: level0.1 as u64,
                    encoding,
                    mip_levels,
                }
            })
            .collect()
    }

    /// `clear` in `render/image-journal.ts`.
    pub fn clear(&mut self) {
        self.resident.clear();
        self.texture_mode = None;
    }
}

fn updates_in_level_order(record: &ResidentImage) -> Vec<&ImageResourceOperation> {
    let mut levels: Vec<&ImageResourceOperation> = record.updates.values().collect();
    levels.sort_by_key(|update| match update {
        ImageResourceOperation::UpdateImage { level, .. } => *level,
        _ => usize::MAX,
    });
    levels
}
