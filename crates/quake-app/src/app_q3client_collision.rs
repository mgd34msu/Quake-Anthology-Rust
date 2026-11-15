// NEEDS-LIB-REGISTRATION: pub mod app_q3client_collision; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client collision live layer.
//! Port of `src/app/bootstrap/q3-client/collision.ts` and
//! `src/app/bootstrap/q3-client/guest-collision.ts`: the cgame
//! `CollisionWorld` trace/contents policy (numeric profile, curves,
//! player-curve clip, contents mask) and `SharedQvmClientClipModels`
//! handles (box/capsule temporaries, `CM_InlineModel` validation,
//! policy from `cm_noCurves`/`cm_playerCurveClip`). Geometry queries
//! stay with `quake-world`; this module owns policy facts and
//! handle validation.

use quake_world::collision::{Q1_CONTENTS_EMPTY, Q1_CONTENTS_SOLID};

/// Cgame numeric profile id.
pub const CGAME_NUMERIC_ID: &str = "q3:cgame";

/// Box-model handle (`SOURCE_BOX_MODEL_HANDLE`).
pub const SOURCE_BOX_MODEL_HANDLE: i32 = -1;

/// Capsule-model handle (`SOURCE_CAPSULE_MODEL_HANDLE`).
pub const SOURCE_CAPSULE_MODEL_HANDLE: i32 = -2;

/// Maximum VM cvar handles is 1024 (`MAX_CVARS`, cvars module).
pub const MAX_CVARS: usize = 1024;

/// Collision map settings (`CollisionMapSettings`).
#[derive(Clone, Debug, PartialEq)]
pub struct CollisionMapSettings {
    pub no_curves: bool,
    pub player_curve_clip: bool,
}

impl Default for CollisionMapSettings {
    fn default() -> Self {
        Self {
            no_curves: false,
            player_curve_clip: true,
        }
    }
}

/// Effective curve policy for a trace query.
pub fn curves_enabled(settings: &CollisionMapSettings, query_override: Option<bool>) -> bool {
    !settings.no_curves && query_override.unwrap_or(true)
}

/// Effective player-curve-clip policy for a trace query.
pub fn player_curve_clip_enabled(
    settings: &CollisionMapSettings,
    query_override: Option<bool>,
) -> bool {
    settings.player_curve_clip && query_override.unwrap_or(true)
}

/// Trace solidity classification (`TraceResult` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceSolidity {
    AllSolid,
    StartSolid,
    Clear,
}

impl TraceSolidity {
    pub fn classify(all_solid: bool, start_solid: bool) -> Self {
        if all_solid {
            TraceSolidity::AllSolid
        } else if start_solid {
            TraceSolidity::StartSolid
        } else {
            TraceSolidity::Clear
        }
    }
}

/// Trace query target (model + transform).
#[derive(Clone, Debug, PartialEq)]
pub struct QueryTarget {
    pub model: i32,
}

/// Build a model target (cgame clips snapshot entities).
pub fn query_target(model: Option<i32>) -> QueryTarget {
    QueryTarget {
        model: model.unwrap_or(0),
    }
}

/// `CM_InlineModel`: bad numbers are out of range.
pub fn inline_model(index: i32, model_count: usize) -> Result<i32, String> {
    if index < 0 || index as usize >= model_count {
        return Err("CM_InlineModel: bad number".to_string());
    }
    Ok(index)
}

/// `CM_ClipHandleToModel` handle kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipHandleKind {
    Model,
    TemporaryBox,
    TemporaryCapsule,
}

/// Classify a clip handle (negative handles are temporaries).
pub fn clip_handle_kind(handle: i32, model_count: usize) -> Result<ClipHandleKind, String> {
    if handle >= 0 && (handle as usize) < model_count {
        return Ok(ClipHandleKind::Model);
    }
    if handle == SOURCE_BOX_MODEL_HANDLE {
        return Ok(ClipHandleKind::TemporaryBox);
    }
    if handle == SOURCE_CAPSULE_MODEL_HANDLE {
        return Ok(ClipHandleKind::TemporaryCapsule);
    }
    Err(format!("CM_ClipHandleToModel: bad handle {handle}"))
}

/// Temporary box-model handle for capsule flag.
pub fn temp_box_handle(capsule: bool) -> i32 {
    if capsule {
        SOURCE_CAPSULE_MODEL_HANDLE
    } else {
        SOURCE_BOX_MODEL_HANDLE
    }
}

/// Guest policy from cvars (`cm_noCurves`/`cm_playerCurveClip`).
pub fn guest_policy(cm_no_curves: i32, cm_player_curve_clip: i32) -> (bool, bool) {
    (cm_no_curves == 0, cm_player_curve_clip != 0)
}

/// Trace policy contents mask defaults.
pub fn trace_contents_mask(query_mask: Option<i32>, guest: bool) -> i32 {
    match (query_mask, guest) {
        (Some(mask), _) => mask,
        (None, true) => -1,
        (None, false) => -1,
    }
}

/// Point contents when the world has no nodes.
pub fn contents_without_nodes() -> i32 {
    Q1_CONTENTS_EMPTY
}

/// Solidity constants are shared with the Q1 hull kernel.
pub fn solid_contents() -> i32 {
    Q1_CONTENTS_SOLID
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_policy() {
        let settings = CollisionMapSettings::default();
        assert!(curves_enabled(&settings, None));
        assert!(curves_enabled(&settings, Some(true)));
        assert!(!curves_enabled(&settings, Some(false)));
        let no_curves = CollisionMapSettings {
            no_curves: true,
            player_curve_clip: true,
        };
        assert!(!curves_enabled(&no_curves, None));
        assert!(player_curve_clip_enabled(&settings, None));
        assert!(!player_curve_clip_enabled(&settings, Some(false)));
    }

    #[test]
    fn solidity_classification() {
        assert_eq!(TraceSolidity::classify(true, true), TraceSolidity::AllSolid);
        assert_eq!(
            TraceSolidity::classify(false, true),
            TraceSolidity::StartSolid
        );
        assert_eq!(TraceSolidity::classify(false, false), TraceSolidity::Clear);
    }

    #[test]
    fn inline_model_validation() {
        assert_eq!(inline_model(0, 5).unwrap(), 0);
        assert_eq!(inline_model(4, 5).unwrap(), 4);
        assert_eq!(
            inline_model(5, 5).unwrap_err(),
            "CM_InlineModel: bad number"
        );
        assert_eq!(
            inline_model(-1, 5).unwrap_err(),
            "CM_InlineModel: bad number"
        );
    }

    #[test]
    fn clip_handle_matrix() {
        assert_eq!(clip_handle_kind(2, 5).unwrap(), ClipHandleKind::Model);
        assert_eq!(
            clip_handle_kind(-1, 5).unwrap(),
            ClipHandleKind::TemporaryBox
        );
        assert_eq!(
            clip_handle_kind(-2, 5).unwrap(),
            ClipHandleKind::TemporaryCapsule
        );
        assert!(clip_handle_kind(9, 5).is_err());
        assert!(clip_handle_kind(-3, 5).is_err());
        assert_eq!(temp_box_handle(true), SOURCE_CAPSULE_MODEL_HANDLE);
        assert_eq!(temp_box_handle(false), SOURCE_BOX_MODEL_HANDLE);
    }

    #[test]
    fn guest_policy_facts() {
        assert_eq!(guest_policy(0, 1), (true, true));
        assert_eq!(guest_policy(1, 0), (false, false));
        assert_eq!(trace_contents_mask(None, true), -1);
        assert_eq!(trace_contents_mask(Some(3), true), 3);
        assert_eq!(contents_without_nodes(), Q1_CONTENTS_EMPTY);
        assert_eq!(solid_contents(), Q1_CONTENTS_SOLID);
        assert_eq!(query_target(None).model, 0);
    }
}
