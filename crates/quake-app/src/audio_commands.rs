// SPDX-License-Identifier: GPL-2.0-or-later
//! Application audio commands.
//! Port of `src/app/bootstrap/audio/commands.ts`:
//! the audio command table and CD command documentation.

/// `applicationAudioCommands` in
/// `src/app/bootstrap/audio/commands.ts`.
pub const APPLICATION_AUDIO_COMMANDS: &[&str] = &[
    "snd_restart",
    "cd",
    "music",
    "soundinfo",
    "soundlist",
    "play",
    "stopsound",
    "s_info",
    "s_list",
    "s_stop",
];

/// `cdCommandDocumentation` summary.
pub fn cd_summary() -> &'static str {
    "Control the selected soundtrack: play or loop a numbered track, stop, pause, resume, enable, reset, remap or inspect it."
}

/// Allowed CD subcommands.
pub const CD_SUBCOMMANDS: &[&str] = &[
    "play", "loop", "stop", "pause", "resume", "on", "off", "reset", "remap", "info",
];

/// `musicCommandDocumentation` usage.
pub fn music_usage() -> &'static str {
    "music <intro> [loop]"
}

/// CD subcommand allowed values.
pub fn is_cd_subcommand(value: &str) -> bool {
    CD_SUBCOMMANDS.contains(&value)
}
