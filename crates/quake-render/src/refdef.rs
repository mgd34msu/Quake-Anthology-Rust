// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 refdef value.
//! Port of `src/content/q3/presentation/refdef.ts` (`Refdef`,
//! `createRefdef`, `copyRefdef`, `copyRenderText`,
//! `RDF_NOWORLDMODEL`): `refdef_t` from `code/cgame/tr_types.h`.
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.

use quake_contracts::math::{Axis, Vec3};

/// `RDF_NOWORLDMODEL`.
pub const RDF_NOWORLDMODEL: i32 = 1;
/// `RDF_HYPERSPACE`.
pub const RDF_HYPERSPACE: i32 = 4;

/// `refdef_t` with eight 32-byte render rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Refdef {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub fov_x: f32,
    pub fov_y: f32,
    pub view_origin: Vec3,
    pub view_axis: Axis,
    pub time: i32,
    pub render_flags: i32,
    pub area_mask: [u8; 32],
    pub text: [String; 8],
}

impl Refdef {
    pub fn create() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            fov_x: 0.0,
            fov_y: 0.0,
            view_origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            view_axis: Axis {
                forward: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                left: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                up: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            },
            time: 0,
            render_flags: 0,
            area_mask: [0u8; 32],
            text: ["".to_string(), "".to_string(), "".to_string(), "".to_string(), "".to_string(), "".to_string(), "".to_string(), "".to_string()],
        }
    }

    /// Scene publication owns arrays and preserves the caller's
    /// exact basis and FOV.
    pub fn copy(&self) -> Result<Self, String> {
        copy_refdef(self)
    }
}

/// Unbounded strlen on an unterminated row is outside the
/// supported source domain.
pub fn copy_render_text(source: [&str; 8]) -> Result<[String; 8], String> {
    for row in source {
        if row.len() > 32 || (row.len() == 32 && !row.contains('\0')) {
            return Err(
                "refdef render string requires a NUL within 32 bytes".to_string(),
            );
        }
        for byte in row.bytes() {
            if byte > 255 {
                return Err(
                    "refdef render strings require byte characters".to_string(),
                );
            }
        }
    }
    Ok(source.map(|row| row.to_string()))
}

/// `copyRefdef`.
pub fn copy_refdef(source: &Refdef) -> Result<Refdef, String> {
    let text: [&str; 8] = [
        source.text[0].as_str(),
        source.text[1].as_str(),
        source.text[2].as_str(),
        source.text[3].as_str(),
        source.text[4].as_str(),
        source.text[5].as_str(),
        source.text[6].as_str(),
        source.text[7].as_str(),
    ];
    Ok(Refdef {
        text: copy_render_text(text)?,
        ..source.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_zero_refdef() {
        let refdef = Refdef::create();
        assert_eq!(refdef.width, 0);
        assert_eq!(refdef.render_flags, 0);
    }

    #[test]
    fn copies_text_rows() {
        let mut refdef = Refdef::create();
        refdef.text[0] = "hi".to_string();
        let copied = refdef.copy().unwrap();
        assert_eq!(copied.text[0], "hi");
        assert_eq!(copied, refdef);
    }

    #[test]
    fn rejects_unterminated_rows() {
        let mut refdef = Refdef::create();
        refdef.text[0] = "x".repeat(32);
        assert!(refdef.copy().is_err());
    }
}
