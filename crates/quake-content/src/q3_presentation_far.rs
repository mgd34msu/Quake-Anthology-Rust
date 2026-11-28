// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 presentation far kernels. Pure core of
//! `src/content/q3/presentation/server-commands.ts`, `media.ts`.

/// Server-command cvars.
pub const SERVER_COMMAND_CVARS: [&str; 11] = [
    "cg_teamChatHeight",
    "cg_teamChatTime",
    "cg_teamChatsOnly",
    "cg_showmiss",
    "ui_singlePlayerActive",
    "ui_recordSPDemo",
    "ui_recordSPDemoName",
    "com_buildScript",
    "cg_noVoiceChats",
    "cg_noVoiceText",
    "cg_noTaunt",
];
/// Server-command sounds.
pub const SERVER_COMMAND_SOUNDS: [&str; 7] = [
    "countPrepareSound",
    "countPrepareTeamSound",
    "countFightSound",
    "talkSound",
    "voteNow",
    "votePassed",
    "voteFailed",
];
/// Footstep types.
pub const FOOTSTEPS: [&str; 7] = [
    "normal", "boot", "flesh", "mech", "energy", "splash", "metal",
];
/// Footstep sound slots per type.
pub const FOOTSTEP_SLOTS: usize = 4;
/// Is a server-command cvar.
pub fn is_command_cvar(name: &str) -> bool {
    SERVER_COMMAND_CVARS.contains(&name)
}
/// Is a server-command sound.
pub fn is_command_sound(name: &str) -> bool {
    SERVER_COMMAND_SOUNDS.contains(&name)
}
/// Is a footstep type.
pub fn is_footstep(name: &str) -> bool {
    FOOTSTEPS.contains(&name)
}
/// Item-sound registration count.
pub fn item_sound_count(item_count: usize) -> usize {
    item_count
}
/// Flag shaders: 3 teams.
pub const FLAG_SHADER_TEAMS: usize = 3;
