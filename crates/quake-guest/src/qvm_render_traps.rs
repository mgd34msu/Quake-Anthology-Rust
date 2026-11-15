// SPDX-License-Identifier: GPL-2.0-or-later
//! Cgame/client resource trap numbers.
//! Port of the `ResourceTraps` tables in
//! `src/compat/qvm/client-render-syscalls.ts`
//! (renderer resource/picture trap numbers per role).

/// Render resource trap IDs for cgame and UI roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceTraps {
    pub model: i32,
    pub skin: i32,
    pub shader: Option<i32>,
    pub shader_no_mip: i32,
    pub color: i32,
    pub picture: i32,
    pub bounds: i32,
    pub tag: i32,
    pub remap: i32,
}

/// UI trap table (`ui` in `src/compat/qvm/client-render-syscalls.ts`).
pub const UI_TRAPS: ResourceTraps = ResourceTraps {
    model: 18,
    skin: 19,
    shader: None,
    shader_no_mip: 20,
    color: 26,
    picture: 27,
    bounds: 56,
    tag: 29,
    remap: 80,
};

/// Cgame trap table (`cgame` in `src/compat/qvm/client-render-syscalls.ts`).
pub const CGAME_TRAPS: ResourceTraps = ResourceTraps {
    model: 37,
    skin: 38,
    shader: Some(39),
    shader_no_mip: 57,
    color: 45,
    picture: 46,
    bounds: 47,
    tag: 48,
    remap: 79,
};

/// Scene/screen trap helpers shared by both roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneTraps {
    pub clear_scene: i32,
    pub add_ref_entity: i32,
    pub add_poly: i32,
    pub add_light: i32,
    pub render_scene: i32,
}

pub const UI_SCENE: SceneTraps = SceneTraps {
    clear_scene: 21,
    add_ref_entity: 22,
    add_poly: 23,
    add_light: 24,
    render_scene: 25,
};

pub const CGAME_SCENE: SceneTraps = SceneTraps {
    clear_scene: 40,
    add_ref_entity: 41,
    add_poly: 42,
    add_light: 43,
    render_scene: 44,
};

/// Cgame-only scene trap numbers (load world, entity tokens,
/// point-in-PVS, polys, additive lights).
pub const CGAME_LOAD_WORLD: i32 = 36;
pub const CGAME_ENTITY_TOKEN: i32 = 86;
pub const CGAME_POLYS: i32 = 87;
pub const CGAME_IN_PVS: i32 = 88;
pub const CGAME_ADDITIVE_LIGHT: i32 = 85;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trap_tables() {
        assert_eq!(UI_TRAPS.model, 18);
        assert_eq!(UI_TRAPS.shader, None);
        assert_eq!(UI_TRAPS.shader_no_mip, 20);
        assert_eq!(CGAME_TRAPS.model, 37);
        assert_eq!(CGAME_TRAPS.shader, Some(39));
        assert_eq!(CGAME_TRAPS.remap, 79);
        assert_eq!(UI_SCENE.render_scene, 25);
        assert_eq!(CGAME_SCENE.add_poly, 42);
        assert_eq!(CGAME_ADDITIVE_LIGHT, 85);
    }
}
