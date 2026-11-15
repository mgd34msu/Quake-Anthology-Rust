// SPDX-License-Identifier: GPL-2.0-or-later
//! SDL signal-handler hint requirement.
//! Port of `src/platform/signal-hint.ts` (`requireNoSignalHandlers`).
//!
//! `SDL_SetHint` returns 0 when the environment already supplies the
//! hint at default priority; that value is acceptable when it is the
//! one required.

/// Require that the signal hint is set or the `SDL_NO_SIGNAL_HANDLERS`
/// environment carries the required value `"1"`.
pub fn require_no_signal_handlers(set_result: i64, handlers_env: Option<&str>) -> Result<(), String> {
    if set_result == 1 || handlers_env == Some("1") {
        return Ok(());
    }
    Err("SDL must leave signal handling to the Unix signal owner".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_hint() {
        assert!(require_no_signal_handlers(1, None).is_ok());
        assert!(require_no_signal_handlers(0, Some("1")).is_ok());
        assert!(require_no_signal_handlers(0, None).is_err());
        assert!(require_no_signal_handlers(0, Some("0")).is_err());
        assert!(require_no_signal_handlers(2, None).is_err());
    }
}
