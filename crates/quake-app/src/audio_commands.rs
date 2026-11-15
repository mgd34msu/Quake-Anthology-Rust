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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_commands() {
        assert_eq!(APPLICATION_AUDIO_COMMANDS.len(), 10);
        assert!(APPLICATION_AUDIO_COMMANDS.contains(&"snd_restart"));
        assert!(is_cd_subcommand("pause"));
        assert!(!is_cd_subcommand("seek"));
        assert_eq!(music_usage(), "music <intro> [loop]");
        assert!(cd_summary().contains("soundtrack"));
    }
}
