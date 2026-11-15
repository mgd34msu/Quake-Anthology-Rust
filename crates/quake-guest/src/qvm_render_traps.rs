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

// ---------------------------------------------------------------------
// Syscall dispatch (`client-render-syscalls.ts`).
// ---------------------------------------------------------------------

/// Guest role requesting a render trap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderRole {
    Game,
    Cgame,
    Ui,
}

/// Resource operation kinds (`resourceSyscall`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceOp {
    Model,
    Skin,
    Shader,
    ShaderNoMip,
    Color,
    Picture,
    Bounds,
    Tag,
    Remap,
    None,
}

/// Scene operation kinds (`qvmClientRenderSyscall` scene legs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneOp {
    LoadWorld,
    EntityToken,
    InPvs,
    ClearScene,
    AddRefEntity,
    AddPoly,
    AddLight,
    RenderScene,
    None,
}

/// Classify one resource trap for `role` (game role owns no resource
/// traps; UI shader leg is `None` by definition).
pub fn classify_resource_trap(role: RenderRole, trap: i32) -> ResourceOp {
    if role == RenderRole::Game {
        return ResourceOp::None;
    }
    let ids = if role == RenderRole::Ui {
        &UI_TRAPS
    } else {
        &CGAME_TRAPS
    };
    if trap == ids.model {
        ResourceOp::Model
    } else if trap == ids.skin {
        ResourceOp::Skin
    } else if ids.shader == Some(trap) {
        ResourceOp::Shader
    } else if trap == ids.shader_no_mip {
        ResourceOp::ShaderNoMip
    } else if trap == ids.color {
        ResourceOp::Color
    } else if trap == ids.picture {
        ResourceOp::Picture
    } else if trap == ids.bounds {
        ResourceOp::Bounds
    } else if trap == ids.tag {
        ResourceOp::Tag
    } else if trap == ids.remap {
        ResourceOp::Remap
    } else {
        ResourceOp::None
    }
}

/// Classify one scene trap for `role` (cgame-only legs included).
pub fn classify_scene_trap(role: RenderRole, trap: i32) -> SceneOp {
    let ui = role == RenderRole::Ui;
    if role == RenderRole::Game {
        return SceneOp::None;
    }
    if !ui && trap == CGAME_LOAD_WORLD {
        return SceneOp::LoadWorld;
    }
    if !ui && trap == CGAME_ENTITY_TOKEN {
        return SceneOp::EntityToken;
    }
    if !ui && trap == CGAME_IN_PVS {
        return SceneOp::InPvs;
    }
    let scene = if ui { &UI_SCENE } else { &CGAME_SCENE };
    if trap == scene.clear_scene {
        SceneOp::ClearScene
    } else if trap == scene.add_ref_entity {
        SceneOp::AddRefEntity
    } else if trap == scene.add_poly || (!ui && trap == CGAME_POLYS) {
        SceneOp::AddPoly
    } else if trap == scene.add_light || (!ui && trap == CGAME_ADDITIVE_LIGHT) {
        SceneOp::AddLight
    } else if trap == scene.render_scene {
        SceneOp::RenderScene
    } else {
        SceneOp::None
    }
}

/// Whether `trap` is the additive-light leg (85, cgame only).
pub fn is_additive_light(role: RenderRole, trap: i32) -> bool {
    role == RenderRole::Cgame && trap == CGAME_ADDITIVE_LIGHT
}

/// Whether `trap` is the multi-poly leg (87, cgame only).
pub fn is_polys_leg(role: RenderRole, trap: i32) -> bool {
    role == RenderRole::Cgame && trap == CGAME_POLYS
}

/// Host render seam (`Q3RendererResources` + `Draw2D`): resource
/// handles, scene publication, and picture draws.
pub trait RenderResources {
    /// Register/resolve a model name to a handle (18/37).
    fn model_handle(&mut self, name: &str) -> i32;
    /// Register/resolve a skin name to a handle (19/38).
    fn skin_handle(&mut self, name: &str) -> i32;
    /// Register/resolve a shader name to a handle (39/57/20).
    fn shader_handle(&mut self, name: &str, no_mip: bool) -> i32;
    /// Set the draw color (26/45).
    fn set_color(&mut self);
    /// Draw one picture (27/46).
    fn draw_picture(&mut self);
    /// Write model bounds for `model` (56/47).
    fn model_bounds(&mut self, model: i32);
    /// Write the lerped tag orientation (29/48); true when a tag hit.
    fn lerp_tag(&mut self, model: i32) -> bool;
    /// Remap a shader (80/79).
    fn remap_shader(&mut self);
    /// Clear the scene (21/40).
    fn clear_scene(&mut self);
    /// Publish a reference entity (22/41).
    fn add_ref_entity(&mut self, model: i32, skin: i32);
    /// Publish one poly (23/42/87).
    fn add_poly(&mut self, shader: i32, count: i32);
    /// Publish one light (24/43/85).
    fn add_light(&mut self, additive: bool);
    /// Render the scene (25/44).
    fn render_scene(&mut self);
    /// Load world data (36, cgame only).
    fn load_world(&mut self);
    /// Entity token length (86, cgame only).
    fn entity_token(&mut self) -> i32;
    /// Whether a point is in the PVS (88, cgame only).
    fn in_pvs(&mut self) -> bool;
}

/// Dispatch result: handled in the render leg or `null` in TS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RenderDispatch {
    Handled(i32),
    NotRender,
}

/// `qvmClientRenderSyscall` dispatch over one trap.
///
/// `words` carries the guest word frame (`words[0]` is the trap
/// number, matching `words.getInt32(0, true)`). Resource legs route
/// through `classify_resource_trap`; scene legs through
/// `classify_scene_trap`. Handles and scene effects are live
/// through `resources`.
pub fn dispatch_render_trap(
    role: RenderRole,
    words: &[i32],
    resources: &mut dyn RenderResources,
    guest_name: &str,
) -> RenderDispatch {
    if role == RenderRole::Game {
        return RenderDispatch::NotRender;
    }
    let trap = words.first().copied().unwrap_or(0);
    match classify_resource_trap(role, trap) {
        ResourceOp::Model => return RenderDispatch::Handled(resources.model_handle(guest_name)),
        ResourceOp::Skin => return RenderDispatch::Handled(resources.skin_handle(guest_name)),
        ResourceOp::Shader => {
            return RenderDispatch::Handled(resources.shader_handle(guest_name, false))
        }
        ResourceOp::ShaderNoMip => {
            return RenderDispatch::Handled(resources.shader_handle(guest_name, true))
        }
        ResourceOp::Color => {
            resources.set_color();
            return RenderDispatch::Handled(0);
        }
        ResourceOp::Picture => {
            resources.draw_picture();
            return RenderDispatch::Handled(0);
        }
        ResourceOp::Bounds => {
            resources.model_bounds(words.get(1).copied().unwrap_or(0));
            return RenderDispatch::Handled(0);
        }
        ResourceOp::Tag => {
            let hit = resources.lerp_tag(words.get(2).copied().unwrap_or(0));
            // UI's switch discards LerpTag's result; cgame returns it.
            return RenderDispatch::Handled(if role == RenderRole::Cgame && hit {
                1
            } else {
                0
            });
        }
        ResourceOp::Remap => {
            resources.remap_shader();
            return RenderDispatch::Handled(0);
        }
        ResourceOp::None => {}
    }
    match classify_scene_trap(role, trap) {
        SceneOp::ClearScene => {
            resources.clear_scene();
            RenderDispatch::Handled(0)
        }
        SceneOp::AddRefEntity => {
            let model = words.get(1).copied().unwrap_or(0);
            let skin = words.get(2).copied().unwrap_or(0);
            resources.add_ref_entity(model, skin);
            RenderDispatch::Handled(0)
        }
        SceneOp::AddPoly => {
            let shader = words.get(1).copied().unwrap_or(0);
            let count = words.get(2).copied().unwrap_or(0);
            if shader == 0 || count <= 0 {
                return RenderDispatch::Handled(0);
            }
            resources.add_poly(shader, count);
            RenderDispatch::Handled(0)
        }
        SceneOp::AddLight => {
            // Nonpositive radius is a silent no-op (TS `radius <= 0` guard).
            let radius = words.get(2).copied().unwrap_or(0);
            if radius <= 0 {
                return RenderDispatch::Handled(0);
            }
            resources.add_light(is_additive_light(role, trap));
            RenderDispatch::Handled(0)
        }
        SceneOp::RenderScene => {
            resources.render_scene();
            RenderDispatch::Handled(0)
        }
        SceneOp::LoadWorld => {
            resources.load_world();
            RenderDispatch::Handled(0)
        }
        SceneOp::EntityToken => RenderDispatch::Handled(resources.entity_token()),
        SceneOp::InPvs => RenderDispatch::Handled(i32::from(resources.in_pvs())),
        SceneOp::None => RenderDispatch::NotRender,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubResources {
        models: Vec<i32>,
        cleared: i32,
        lights: i32,
        token: i32,
    }

    impl RenderResources for StubResources {
        fn model_handle(&mut self, name: &str) -> i32 {
            assert_eq!(name, "models/player.md3");
            self.models.push(11);
            11
        }
        fn skin_handle(&mut self, _name: &str) -> i32 {
            12
        }
        fn shader_handle(&mut self, _name: &str, _no_mip: bool) -> i32 {
            13
        }
        fn set_color(&mut self) {}
        fn draw_picture(&mut self) {}
        fn model_bounds(&mut self, _model: i32) {}
        fn lerp_tag(&mut self, _model: i32) -> bool {
            true
        }
        fn remap_shader(&mut self) {}
        fn clear_scene(&mut self) {
            self.cleared += 1;
        }
        fn add_ref_entity(&mut self, _model: i32, _skin: i32) {}
        fn add_poly(&mut self, _shader: i32, _count: i32) {}
        fn add_light(&mut self, _additive: bool) {
            self.lights += 1;
        }
        fn render_scene(&mut self) {}
        fn load_world(&mut self) {}
        fn entity_token(&mut self) -> i32 {
            self.token
        }
        fn in_pvs(&mut self) -> bool {
            true
        }
    }

    #[test]
    fn dispatch_classifies_roles() {
        assert_eq!(
            classify_resource_trap(RenderRole::Ui, 18),
            ResourceOp::Model
        );
        assert_eq!(classify_resource_trap(RenderRole::Ui, 39), ResourceOp::None);
        assert_eq!(
            classify_resource_trap(RenderRole::Cgame, 39),
            ResourceOp::Shader
        );
        assert_eq!(
            classify_resource_trap(RenderRole::Game, 37),
            ResourceOp::None
        );
        assert_eq!(
            classify_scene_trap(RenderRole::Ui, 22),
            SceneOp::AddRefEntity
        );
        assert_eq!(
            classify_scene_trap(RenderRole::Cgame, 41),
            SceneOp::AddRefEntity
        );
        assert_eq!(classify_scene_trap(RenderRole::Cgame, 87), SceneOp::AddPoly);
        assert_eq!(classify_scene_trap(RenderRole::Ui, 87), SceneOp::None);
        assert!(is_additive_light(RenderRole::Cgame, 85));
        assert!(!is_additive_light(RenderRole::Ui, 85));
        assert!(is_polys_leg(RenderRole::Cgame, 87));
        let mut resources = StubResources {
            models: Vec::new(),
            cleared: 0,
            lights: 0,
            token: 5,
        };
        assert_eq!(
            dispatch_render_trap(
                RenderRole::Cgame,
                &[37, 0],
                &mut resources,
                "models/player.md3"
            ),
            RenderDispatch::Handled(11)
        );
        // UI tag leg discards the hit; cgame returns it.
        assert_eq!(
            dispatch_render_trap(RenderRole::Ui, &[29, 0, 0], &mut resources, ""),
            RenderDispatch::Handled(0)
        );
        assert_eq!(
            dispatch_render_trap(RenderRole::Cgame, &[48, 0, 0], &mut resources, ""),
            RenderDispatch::Handled(1)
        );
        // Nonpositive light radius is a silent no-op.
        assert_eq!(
            dispatch_render_trap(RenderRole::Cgame, &[43, 0, 0], &mut resources, ""),
            RenderDispatch::Handled(0)
        );
        assert_eq!(resources.lights, 0);
        assert_eq!(
            dispatch_render_trap(RenderRole::Cgame, &[86, 0, 0], &mut resources, ""),
            RenderDispatch::Handled(5)
        );
        assert_eq!(
            dispatch_render_trap(RenderRole::Game, &[37, 0], &mut resources, ""),
            RenderDispatch::NotRender
        );
    }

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
