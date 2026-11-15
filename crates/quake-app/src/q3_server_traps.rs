// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server trap disabled-bot answers.
//! Port of the disabled-bot fallback in
//! `src/app/bootstrap/simulation/q3/server-traps.ts` (`Q3ServerTraps`
//! with no attached bot library): self-contained botlib setup/test and
//! AAS-initialized queries answer false/empty, and game entry points
//! report id's "used before being setup" messages.
//!
//! The shared common/file/game trap dispatch stays host-bound on the
//! QVM guest crate.

/// Botlib trap code: setup.
pub const BOTLIB_SETUP: i32 = 200;
/// Botlib trap code: shutdown.
pub const BOTLIB_SHUTDOWN: i32 = 201;
/// Botlib trap code: start frame.
pub const BOTLIB_START_FRAME: i32 = 205;
/// Botlib trap code: load map.
pub const BOTLIB_LOAD_MAP: i32 = 206;
/// Botlib trap code: update entity.
pub const BOTLIB_UPDATENTITY: i32 = 207;
/// Botlib trap code: test.
pub const BOTLIB_TEST: i32 = 208;
/// AAS trap code: initialized.
pub const BOTLIB_AAS_INITIALIZED: i32 = 304;

/// Disabled-bot trap answer: return value plus the message id's engine
/// prints when the bot library is not initialized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisabledBotAnswer {
    pub value: i32,
    pub message: Option<&'static str>,
}

/// `Q3ServerTraps::disabledBot` for engine calls to the qagame role.
pub fn disabled_bot(kind: &str, role: &str, code: i32) -> Option<DisabledBotAnswer> {
    if kind != "engine" || role != "qagame" {
        return None;
    }

    let message = match code {
        BOTLIB_SHUTDOWN => Some("BotLibShutdown: bot library used before being setup\n"),
        BOTLIB_START_FRAME => Some("BotStartFrame: bot library used before being setup\n"),
        BOTLIB_LOAD_MAP => Some("BotLoadMap: bot library used before being setup\n"),
        BOTLIB_UPDATENTITY => Some("BotUpdateEntity: bot library used before being setup\n"),
        _ => None,
    };
    let value = match code {
        BOTLIB_SETUP | BOTLIB_AAS_INITIALIZED | BOTLIB_TEST => 0,
        BOTLIB_SHUTDOWN | BOTLIB_START_FRAME | BOTLIB_LOAD_MAP | BOTLIB_UPDATENTITY => 1,
        _ => return None,
    };

    Some(DisabledBotAnswer { value, message })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_and_test_answer_false() {
        assert_eq!(disabled_bot("engine", "qagame", BOTLIB_SETUP).unwrap().value, 0);
        assert_eq!(disabled_bot("engine", "qagame", BOTLIB_AAS_INITIALIZED).unwrap().value, 0);
        assert_eq!(disabled_bot("engine", "qagame", BOTLIB_TEST).unwrap().value, 0);
    }

    #[test]
    fn entry_points_report_uninitialized_library() {
        let shutdown = disabled_bot("engine", "qagame", BOTLIB_SHUTDOWN).unwrap();
        assert_eq!(shutdown.value, 1);
        assert_eq!(shutdown.message, Some("BotLibShutdown: bot library used before being setup\n"));

        let start_frame = disabled_bot("engine", "qagame", BOTLIB_START_FRAME).unwrap();
        assert_eq!(start_frame.value, 1);
        assert_eq!(start_frame.message, Some("BotStartFrame: bot library used before being setup\n"));

        let load_map = disabled_bot("engine", "qagame", BOTLIB_LOAD_MAP).unwrap();
        assert_eq!(load_map.value, 1);
        assert_eq!(load_map.message, Some("BotLoadMap: bot library used before being setup\n"));

        let update_entity = disabled_bot("engine", "qagame", BOTLIB_UPDATENTITY).unwrap();
        assert_eq!(update_entity.value, 1);
        assert_eq!(update_entity.message, Some("BotUpdateEntity: bot library used before being setup\n"));
    }

    #[test]
    fn rejects_other_calls_and_traps() {
        assert_eq!(disabled_bot("file", "qagame", BOTLIB_SETUP), None);
        assert_eq!(disabled_bot("engine", "cgame", BOTLIB_SETUP), None);
        assert_eq!(disabled_bot("engine", "qagame", 202), None);
        assert_eq!(disabled_bot("engine", "qagame", 199), None);
    }
}
