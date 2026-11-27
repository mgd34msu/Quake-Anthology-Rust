// SPDX-License-Identifier: GPL-2.0-or-later
//! Crash-report redaction helpers.
//! Port of `src/main.ts` (`redactArguments`, `redactOutput`,
//! `describeFailure`, crash-log assembly).

/// Crash-log size cap (`CRASH_LOG_LIMIT_BYTES`).
#[allow(dead_code)]
pub const CRASH_LOG_LIMIT_BYTES: usize = 1024 * 1024;

/// Crash-log tail cap (32768 chars).
#[allow(dead_code)]
pub const CRASH_LOG_TAIL_CHARS: usize = 32768;
