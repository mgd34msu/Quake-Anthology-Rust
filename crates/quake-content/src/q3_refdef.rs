// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 refdef value type.
//! Port of `src/content/q3/presentation/refdef.ts`.

use quake_contracts::math::{Axis, Vec3};

/// `RDF_NOWORLDMODEL` in `src/content/q3/presentation/refdef.ts`.
pub const RDF_NOWORLDMODEL: u32 = 1;

/// `RDF_HYPERSPACE` in `src/content/q3/presentation/refdef.ts`.
pub const RDF_HYPERSPACE: u32 = 4;

/// `Refdef` in `src/content/q3/presentation/refdef.ts`
/// (`refdef_t` from `tr_types.h`).
#[derive(Clone, Debug, PartialEq)]
pub struct Refdef {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub fov_x: f32,
    pub fov_y: f32,
    pub view_origin: Vec3,
    pub view_axis: Axis,
    pub time: f32,
    pub render_flags: u32,
    pub area_mask: [u8; 32],
    pub text: [String; 8],
}

impl Refdef {
    pub fn new() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
            fov_x: 0.0,
            fov_y: 0.0,
            view_origin: Vec3::default(),
            view_axis: Axis::default(),
            time: 0.0,
            render_flags: 0,
            area_mask: [0; 32],
            text: Default::default(),
        }
    }
}

impl Default for Refdef {
    fn default() -> Self {
        Self::new()
    }
}

/// `copyRenderText` in `src/content/q3/presentation/refdef.ts`.
/// Eight rows, each at most 32 bytes with a NUL in the first 32 when
/// full, bytes only.
pub fn copy_render_text(rows: &[String; 8]) -> Result<[String; 8], String> {
    for row in rows {
        let bytes: Vec<u8> = row
            .chars()
            .map(|ch| {
                let code = ch as u32;
                if code > 255 {
                    return Err("refdef render strings require byte characters".to_string());
                }
                Ok(code as u8)
            })
            .collect::<Result<Vec<u8>, String>>()?;
        if bytes.len() > 32 || (bytes.len() == 32 && !bytes.contains(&0)) {
            return Err("refdef render string requires a NUL within 32 bytes".to_string());
        }
    }
    Ok(rows.clone())
}

/// `copyRefdef` in `src/content/q3/presentation/refdef.ts`.
/// Publication owns arrays and preserves the caller's exact basis
/// and FOV.
pub fn copy_refdef(source: &Refdef) -> Result<Refdef, String> {
    Ok(Refdef {
        x: source.x,
        y: source.y,
        width: source.width,
        height: source.height,
        fov_x: source.fov_x,
        fov_y: source.fov_y,
        view_origin: source.view_origin.clone(),
        view_axis: source.view_axis.clone(),
        time: source.time,
        render_flags: source.render_flags,
        area_mask: source.area_mask,
        text: copy_render_text(&source.text)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refdef_copy() {
        let mut def = Refdef::new();
        def.fov_x = 90.0;
        def.area_mask[3] = 7;
        def.text[2] = "hello".to_string();
        let copied = copy_refdef(&def).unwrap();
        assert_eq!(copied.fov_x, 90.0);
        assert_eq!(copied.area_mask[3], 7);
        assert_eq!(copied.text[2], "hello");
        let mut bad = Refdef::new();
        bad.text[0] = "\u{100}".to_string();
        assert!(copy_refdef(&bad).is_err());
    }
}
