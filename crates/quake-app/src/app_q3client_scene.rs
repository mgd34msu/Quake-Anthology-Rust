// NEEDS-LIB-REGISTRATION: pub mod app_q3client_scene; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client scene live layer.
//! Port of `src/app/bootstrap/q3-client/scene.ts`
//! (`ApplicationQ3SceneRenderer`, `Q3SceneRenderOptions`):
//! model grouping by asset provider, render-flag filtering for
//! view weapons and mirror clips, default-model/fog selection,
//! and closed-renderer guards. Material/model rendering stays
//! host-bound; this module owns admission facts.

/// Render flag: view weapon (offset into weapon camera).
pub const RENDER_FIRST_PERSON: i32 = 4;

/// Render flag: skip in default clip (`clip.kind === "none"`).
pub const RENDER_SKIP_IN_CLIP: i32 = 2;

/// `Q3SceneRenderOptions` in TS (live subset).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SceneRenderOptions {
    pub no_world_model: bool,
    pub split_screen: bool,
    pub supplemental_view_weapon: bool,
    pub view_offset: Option<[f64; 3]>,
}

impl Default for Q3SceneRenderOptions {
    fn default() -> Self {
        Self {
            no_world_model: false,
            split_screen: false,
            supplemental_view_weapon: false,
            view_offset: None,
        }
    }
}

/// Should a view-weapon entity use the weapon camera?
pub fn uses_weapon_camera(render_flags: i32, options: &Q3SceneRenderOptions) -> bool {
    (render_flags & RENDER_FIRST_PERSON) != 0 && options.split_screen && !options.no_world_model
}

/// Should a supplemental view weapon be skipped?
pub fn skips_supplemental_weapon(render_flags: i32, options: &Q3SceneRenderOptions) -> bool {
    options.supplemental_view_weapon
        && !options.no_world_model
        && (render_flags & RENDER_FIRST_PERSON) != 0
}

/// Should an entity be skipped inside portal/mirror clips?
pub fn skips_in_portal_clip(render_flags: i32, portal_clip: bool) -> bool {
    portal_clip && (render_flags & RENDER_FIRST_PERSON) != 0
}

/// Should an entity be skipped in the default (none) clip?
pub fn skips_in_default_clip(render_flags: i32, none_clip: bool) -> bool {
    none_clip && (render_flags & RENDER_SKIP_IN_CLIP) != 0
}

/// Default-model skip (flag 2 in the none clip).
pub fn default_model_visible(render_flags: i32, none_clip: bool) -> bool {
    !(none_clip && (render_flags & RENDER_SKIP_IN_CLIP) != 0)
}

/// Fog index for a polygon/entity (fog volume + 1, else 0).
pub fn fog_index(fog_volume: Option<usize>) -> i32 {
    match fog_volume {
        Some(index) => index as i32 + 1,
        None => 0,
    }
}

/// Model grouping by provider id (brush models are skipped).
pub fn group_models_by_provider(models: &[(String, bool)]) -> Vec<(String, usize)> {
    let mut groups: Vec<(String, usize)> = Vec::new();
    for (provider, is_brush) in models {
        if *is_brush {
            continue;
        }
        if let Some(entry) = groups.iter_mut().find(|(id, _)| id == provider) {
            entry.1 += 1;
        } else {
            groups.push((provider.clone(), 1));
        }
    }
    groups
}

/// Closed-renderer guard message.
pub fn closed_error() -> String {
    "Q3 scene renderer is closed".to_string()
}

/// First-entity index offset for admission entities.
pub fn entity_order_index(first_entity: usize, index: usize) -> usize {
    first_entity + index
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_camera_and_supplemental() {
        let split = Q3SceneRenderOptions {
            split_screen: true,
            ..Q3SceneRenderOptions::default()
        };
        assert!(uses_weapon_camera(RENDER_FIRST_PERSON, &split));
        assert!(!uses_weapon_camera(RENDER_SKIP_IN_CLIP, &split));
        let single = Q3SceneRenderOptions::default();
        assert!(!uses_weapon_camera(RENDER_FIRST_PERSON, &single));
        let supplemental = Q3SceneRenderOptions {
            supplemental_view_weapon: true,
            ..Q3SceneRenderOptions::default()
        };
        assert!(skips_supplemental_weapon(
            RENDER_FIRST_PERSON,
            &supplemental
        ));
        assert!(!skips_supplemental_weapon(
            RENDER_SKIP_IN_CLIP,
            &supplemental
        ));
    }

    #[test]
    fn clip_skips() {
        assert!(skips_in_portal_clip(RENDER_FIRST_PERSON, true));
        assert!(!skips_in_portal_clip(RENDER_FIRST_PERSON, false));
        assert!(skips_in_default_clip(RENDER_SKIP_IN_CLIP, true));
        assert!(default_model_visible(RENDER_SKIP_IN_CLIP, false));
        assert!(!default_model_visible(RENDER_SKIP_IN_CLIP, true));
    }

    #[test]
    fn fog_and_grouping() {
        assert_eq!(fog_index(Some(0)), 1);
        assert_eq!(fog_index(Some(3)), 4);
        assert_eq!(fog_index(None), 0);
        let models = vec![
            ("p1".to_string(), false),
            ("p2".to_string(), false),
            ("p1".to_string(), false),
            ("p3".to_string(), true),
        ];
        assert_eq!(
            group_models_by_provider(&models),
            vec![("p1".to_string(), 2), ("p2".to_string(), 1)]
        );
        assert_eq!(entity_order_index(10, 2), 12);
        assert_eq!(closed_error(), "Q3 scene renderer is closed");
    }
}
