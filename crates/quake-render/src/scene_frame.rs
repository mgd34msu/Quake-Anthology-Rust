// SPDX-License-Identifier: GPL-2.0-or-later
//! Scene frame builder.
//! Port of `src/render/commands/frame.ts`
//! (`SceneFrameBuilder`, `clipPicture`).

/// Rect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Texture rect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureRect {
    pub s1: f64,
    pub t1: f64,
    pub s2: f64,
    pub t2: f64,
}

/// Clipped picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClippedPicture {
    pub rect: Rect,
    pub uv: TextureRect,
}

/// `clipPicture`.
pub fn clip_picture(rect: Rect, uv: TextureRect, clip: Rect) -> Option<ClippedPicture> {
    if rect.width == 0 || rect.height == 0 {
        return None;
    }
    let left = rect.x.min(rect.x + rect.width).max(clip.x);
    let right = rect.x.max(rect.x + rect.width).min(clip.x + clip.width);
    let top = rect.y.min(rect.y + rect.height).max(clip.y);
    let bottom = rect.y.max(rect.y + rect.height).min(clip.y + clip.height);
    if left >= right || top >= bottom {
        return None;
    }
    Some(ClippedPicture {
        rect: Rect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        },
        uv: TextureRect {
            s1: uv.s1 + (uv.s2 - uv.s1) * (left - rect.x) as f64 / rect.width as f64,
            s2: uv.s1 + (uv.s2 - uv.s1) * (right - rect.x) as f64 / rect.width as f64,
            t1: uv.t1 + (uv.t2 - uv.t1) * (top - rect.y) as f64 / rect.height as f64,
            t2: uv.t1 + (uv.t2 - uv.t1) * (bottom - rect.y) as f64 / rect.height as f64,
        },
    })
}

/// `SceneFrameBuilder` shell: begin/finish lifecycle.
#[derive(Clone, Debug)]
pub struct SceneFrameBuilder {
    active: bool,
    commands: Vec<String>,
    sequence: u64,
}

impl SceneFrameBuilder {
    pub fn new() -> Self {
        Self {
            active: false,
            commands: Vec::new(),
            sequence: 0,
        }
    }

    pub fn begin(&mut self) -> Result<(), String> {
        if self.active {
            return Err("A scene frame is already being prepared".to_string());
        }
        self.active = true;
        self.commands.clear();
        Ok(())
    }

    pub fn command(&mut self, kind: &str) -> Result<(), String> {
        if !self.active {
            return Err("Begin a scene frame before submitting commands".to_string());
        }
        self.commands.push(kind.to_string());
        Ok(())
    }

    pub fn finish(&mut self, present: bool) -> Result<u64, String> {
        if !self.active {
            return Err("Begin a scene frame before submitting commands".to_string());
        }
        if present {
            self.commands.push("swap-buffers".to_string());
        }
        let sequence = self.sequence;
        self.sequence += 1;
        self.commands.clear();
        self.active = false;
        Ok(sequence)
    }
}

impl Default for SceneFrameBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_and_builder() {
        let rect = Rect { x: 10, y: 10, width: 20, height: 20 };
        let uv = TextureRect { s1: 0.0, t1: 0.0, s2: 1.0, t2: 1.0 };
        let clip = Rect { x: 0, y: 0, width: 15, height: 15 };
        let clipped = clip_picture(rect, uv, clip).unwrap();
        assert_eq!(clipped.rect, Rect { x: 10, y: 10, width: 5, height: 5 });
        assert_eq!(clipped.uv.s2, 0.25);
        let outside = clip_picture(rect, uv, Rect { x: 100, y: 100, width: 5, height: 5 });
        assert!(outside.is_none());
        let mut builder = SceneFrameBuilder::new();
        assert!(builder.command("view").is_err());
        assert!(builder.begin().is_ok());
        assert!(builder.begin().is_err());
        assert!(builder.command("view").is_ok());
        assert_eq!(builder.finish(true).unwrap(), 0);
    }
}
