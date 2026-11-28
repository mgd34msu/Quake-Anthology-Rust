// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server trap dispatch plus the disabled-bot fallback.
//! Port of `src/app/bootstrap/simulation/q3/server-traps.ts`
//! (`Q3ServerTraps`, `Q3BotTraps`): the dispatch order is common,
//! file, server-game (all reused from the QVM guest crate), then the
//! attached bot library traps, then the disabled-bot answers when no
//! bot library is attached, then reject. Self-contained botlib
//! setup/test and AAS-initialized queries answer false/empty, and
//! game entry points report id's "used before being setup" messages.
//!
//! The bot library is the optional [`Q3BotTraps`] seam and the engine
//! `print` is the [`Q3TrapPrint`] seam; both stay host remainder and
//! are never faked here.

use quake_guest::qvm_file_syscalls::{qvm_file_syscall, QvmFileServices, QvmFiles};
use quake_guest::qvm_import::{AbiProfile, QvmRole};
use quake_guest::qvm_memory::QvmMemory;
use quake_guest::qvm_server_game::{qvm_server_game_syscall, QvmServerGameServices};
use quake_guest::qvm_syscall_host::{
    qvm_common_syscall, reject_syscall, role_name, QvmCommonServices, QvmSyscallHost,
};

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

/// Botlib traps a game module reaches once the bot library is
/// attached (`Q3BotTraps` in TS).
pub trait Q3BotTraps {
    /// `syscall`: `None` means unhandled (the disabled-bot leg
    /// runs next). `classified` is the admitted engine import;
    /// `None` means an unclassified extension word.
    fn bot_syscall(
        &mut self,
        classified: Option<i32>,
        words: &[u8],
        memory: &mut QvmMemory,
    ) -> Result<Option<i32>, String>;
}

/// Engine `print` seam for the disabled-bot "used before being
/// setup" messages (TS `services.print`).
pub trait Q3TrapPrint {
    fn print(&mut self, text: &str);
}

/// Closed print sink for hosts that drop console output.
impl Q3TrapPrint for () {
    fn print(&mut self, _text: &str) {}
}

/// Live host for `Q3ServerTraps`: owns the qagame common/file/game
/// services, the optional bot traps, and the engine print sink, and
/// walks the TS dispatch order.
pub struct Q3ServerTrapHost<C, F: QvmFileServices, G, B, P> {
    pub common: C,
    pub files: QvmFiles<F>,
    pub game: G,
    pub bots: Option<B>,
    pub print: P,
}

impl<C, F, G, B, P> Q3ServerTrapHost<C, F, G, B, P>
where
    C: QvmCommonServices,
    F: QvmFileServices,
    G: QvmServerGameServices,
    B: Q3BotTraps,
    P: Q3TrapPrint,
{
    pub fn new(common: C, files: QvmFiles<F>, game: G, bots: Option<B>, print: P) -> Self {
        Self {
            common,
            files,
            game,
            bots,
            print,
        }
    }

    /// `Q3ServerTraps.dispatch`: common, file, server-game, bots,
    /// disabled-bot, then reject. Callers register this host for
    /// the qagame role; other roles follow the same chain except
    /// the disabled-bot leg, which answers only for qagame.
    pub fn dispatch(
        &mut self,
        role: QvmRole,
        classified: Option<i32>,
        raw_trap: i32,
        words: &[u8],
        memory: &mut QvmMemory,
        command_arguments: &[String],
    ) -> Result<i32, String> {
        if let Some(result) = qvm_common_syscall(
            role,
            classified,
            words,
            memory,
            Some(command_arguments),
            &mut self.common,
        )? {
            return Ok(result);
        }
        if let Some(result) = qvm_file_syscall(role, classified, words, memory, &mut self.files)? {
            return Ok(result);
        }
        if let Some(code) = classified {
            if let Some(result) = qvm_server_game_syscall(memory, code, words, &mut self.game)? {
                return Ok(result);
            }
        }
        if let Some(bots) = self.bots.as_mut() {
            if let Some(result) = bots.bot_syscall(classified, words, memory)? {
                return Ok(result);
            }
        }
        if let Some(code) = classified {
            // `Some(classified)` is the engine-import leg, matching
            // `call.kind === "engine"` in TS.
            if let Some(answer) = disabled_bot("engine", role_name(role), code) {
                if let Some(message) = answer.message {
                    self.print.print(message);
                }
                return Ok(answer.value);
            }
        }
        reject_syscall(role, raw_trap)
    }
}

impl<C, F, G, B, P> QvmSyscallHost for Q3ServerTrapHost<C, F, G, B, P>
where
    C: QvmCommonServices,
    F: QvmFileServices,
    G: QvmServerGameServices,
    B: Q3BotTraps,
    P: Q3TrapPrint,
{
    fn handle_syscall(
        &mut self,
        role: QvmRole,
        _abi_profile: AbiProfile,
        classified: Option<i32>,
        raw_trap: i32,
        words: &[u8],
        memory: &mut QvmMemory,
        command_arguments: &[String],
    ) -> Result<Option<i32>, String> {
        self.dispatch(role, classified, raw_trap, words, memory, command_arguments)
            .map(Some)
    }
}
