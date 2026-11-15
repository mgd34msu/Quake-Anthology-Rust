// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM server game syscall model.
//! Port of the dispatch model in
//! `src/compat/qvm/server-game-syscalls.ts`
//! (`qvmServerGameSyscall`): delegation sets and the brush-model
//! name check. Spatial/record operations stay host-bound.

/// Delegating dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerGameDispatch {
    ClientGame,
    ServerInfo,
    BrushModel,
    Trace,
    EntityTokens,
}

/// `SV_SetBrushModel` name check: NULL is a drop, and the name
/// must start with `*`.
pub fn check_brush_model(name: Option<&str>) -> Result<String, String> {
    let Some(name) = name else {
        return Err("SV_SetBrushModel: NULL".to_string());
    };
    if !name.starts_with('*') {
        return Err(format!("SV_SetBrushModel: {name} isn't a brush model"));
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brush_model_check() {
        assert!(check_brush_model(None).is_err());
        assert!(check_brush_model(Some("func_door")).is_err());
        assert_eq!(
            check_brush_model(Some("*0")).unwrap(),
            "*0"
        );
    }
}
