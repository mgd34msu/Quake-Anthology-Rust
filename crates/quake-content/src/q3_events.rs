// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 event kernels. Pure core of
//! `src/content/q3/presentation/events.ts` (cg_event.c): sound channels,
//! center-print rows, place strings, and pain debounces.

use crate::q3_animation_config::PlayerFootsteps;
use crate::q3_ref_entity::SceneShader;

pub const CHANNEL_AUTO: i32 = 0;
pub const CHANNEL_VOICE: i32 = 3;
pub const CHANNEL_ITEM: i32 = 4;
pub const CHANNEL_BODY: i32 = 5;
pub const CHANNEL_ANNOUNCER: i32 = 7;
pub const CENTER_Y_BASE: i32 = 143;
pub const CENTER_Y_MISSIONPACK: i32 = 144;
pub const PAIN_DEBOUNCE: i32 = 500;
pub const PLACE_CAP: usize = 64;
pub const HI_TELEPORTER: i32 = 1;
pub const HI_MEDKIT: i32 = 2;
pub const HI_KAMIKAZE: i32 = 3;
pub const HI_PORTAL: i32 = 4;
pub const HI_INVULNERABILITY: i32 = 5;
pub const HI_NUM_HOLDABLE: i32 = 6;
pub const RANK_TIE: i32 = 0x4000;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Center-print row by product.
pub fn center_y(missionpack: bool) -> i32 {
    if missionpack {
        CENTER_Y_MISSIONPACK
    } else {
        CENTER_Y_BASE
    }
}

/// Place string: 1st/2nd/3rd with color codes, teeny teen, tie prefix.
pub fn place_string(rank: i32) -> String {
    let tied = (rank & RANK_TIE) != 0;
    let rank = rank & !RANK_TIE;
    let place = match rank {
        1 => "^41st^7".to_string(),
        2 => "^12nd^7".to_string(),
        3 => "^33rd^7".to_string(),
        _ => {
            let suffix = if (11..=13).contains(&rank) {
                "th"
            } else {
                match rank % 10 {
                    1 => "st",
                    2 => "nd",
                    3 => "rd",
                    _ => "th",
                }
            };
            format!("{}{}", rank, suffix)
        }
    };
    let result = format!("{}{}", if tied { "Tied for " } else { "" }, place);
    result.chars().take(PLACE_CAP).collect()
}

/// Pain sound level by health.
pub fn pain_level(health: i32) -> i32 {
    if health < 25 {
        25
    } else if health < 50 {
        50
    } else if health < 75 {
        75
    } else {
        100
    }
}

/// Pain debounce: 500 ms gate.
pub fn pain_due(time: i32, last_pain: i32) -> bool {
    time.wrapping_sub(last_pain) >= PAIN_DEBOUNCE
}

/// Holdable item from an event word, clamped into range.
pub fn holdable_item(event: i32, event_bits: i32, use_item0: i32) -> i32 {
    let mut item = (event & !event_bits) - use_item0;
    if !(0..=HI_NUM_HOLDABLE).contains(&item) {
        item = 0;
    }
    item
}

// ---------------------------------------------------------------------------
// Obituary full message matrix (`CG_Obituary` in `events.ts`).
// ---------------------------------------------------------------------------

/// Truncates a player name to 29 chars and appends `^7` (`slice(0,29) + "^7"`).
pub fn truncate_target_name(name: &str) -> String {
    let truncated: String = name.chars().take(29).collect();
    format!("{}^7", truncated)
}

/// Environmental obituary message for a means of death (`CG_Obituary` first
/// switch). Returns `None` when the MOD needs the killer/self dispatch.
pub fn environment_message(mod_: i32) -> Option<&'static str> {
    match mod_ {
        20 => Some("suicides"),
        19 => Some("cratered"),
        17 => Some("was squished"),
        14 => Some("sank like a rock"),
        15 => Some("melted"),
        16 => Some("does a back flip into the lava"),
        21 => Some("saw the light"),
        22 => Some("was in the wrong place"),
        _ => None,
    }
}

/// Gender pronouns for the self-kill line (`info.gender`).
/// Returns `(self, possessive)`.
pub fn self_pronouns(gender: &str) -> (&'static str, &'static str) {
    match gender {
        "female" => ("herself", "her"),
        "neuter" => ("itself", "its"),
        _ => ("himself", "his"),
    }
}

/// Self-kill obituary line (`CG_Obituary` when `attacker == target`).
pub fn self_message(missionpack: bool, mod_: i32, gender: &str) -> String {
    let (self_p, possessive) = self_pronouns(gender);
    if missionpack && mod_ == 26 {
        "goes out with a bang".to_string()
    } else if mod_ == 5 {
        format!("tripped on {} own grenade", possessive)
    } else if mod_ == 7 {
        format!("blew {} up", self_p)
    } else if mod_ == 9 {
        format!("melted {}", self_p)
    } else if mod_ == 13 {
        "should have used a smaller gun".to_string()
    } else if missionpack && mod_ == 25 {
        if gender == "neuter" {
            "found it's prox mine".to_string()
        } else {
            format!("found {} prox mine", possessive)
        }
    } else {
        format!("killed {}", self_p)
    }
}

/// Killer obituary `(message, suffix)` for `CG_Obituary` victim-killer leg
/// (`attacker != target && attacker != 1022`).
pub fn killer_message(missionpack: bool, mod_: i32) -> (&'static str, &'static str) {
    match mod_ {
        2 => ("was pummeled by", ""),
        3 => ("was machinegunned by", ""),
        1 => ("was gunned down by", ""),
        4 => ("ate", "'s grenade"),
        5 => ("was shredded by", "'s shrapnel"),
        6 => ("ate", "'s rocket"),
        7 => ("almost dodged", "'s rocket"),
        8 | 9 => ("was melted by", "'s plasmagun"),
        10 => ("was railed by", ""),
        11 => ("was electrocuted by", ""),
        12 | 13 => ("was blasted by", "'s BFG"),
        18 => ("tried to invade", "'s personal space"),
        _ => {
            let grapple = if missionpack { 28 } else { 23 };
            if mod_ == grapple {
                ("was caught by", "")
            } else if missionpack && mod_ == 23 {
                ("was nailed by", "")
            } else if missionpack && mod_ == 24 {
                ("got lead poisoning from", "'s Chaingun")
            } else if missionpack && mod_ == 25 {
                ("was too close to", "'s Prox Mine")
            } else if missionpack && mod_ == 26 {
                ("falls to", "'s Kamikaze blast")
            } else if missionpack && mod_ == 27 {
                ("was juiced by", "")
            } else {
                ("was killed by", "")
            }
        }
    }
}

/// Rendered outcome of `CG_Obituary`: at most one `print` line and one
/// `centerPrint` line (the fragged line when the local player is the killer).
#[derive(Clone, Debug, PartialEq)]
pub struct ObituaryResult {
    pub print: Option<String>,
    pub center: Option<String>,
    pub killer_name: Option<String>,
}

/// Full `CG_Obituary` pure gate (mirrors `ClientEventRuntime.obituary` in
/// `events.ts` exactly). `target`/`attacker` are client numbers (`-1..64`);
/// names are the raw `playerName` values (`None` = no configstring).
pub fn render_obituary(
    target: i32,
    mod_: i32,
    attacker: i32,
    target_name: Option<&str>,
    attacker_name: Option<&str>,
    gender: &str,
    missionpack: bool,
    local_client: i32,
    rank: i32,
    score: i32,
    game_type: i32,
    single_player_active: bool,
    camera_orbit: bool,
) -> Result<ObituaryResult, String> {
    if !(0..64).contains(&target) {
        return Err("CG_Obituary: target out of range".to_string());
    }
    let target_name = match target_name {
        Some(name) => name,
        None => {
            return Ok(ObituaryResult {
                print: None,
                center: None,
                killer_name: None,
            })
        }
    };
    let target_trunc = truncate_target_name(target_name);
    let mut attacker_val = attacker;
    let mut attacker_name_opt = attacker_name;
    if !(0..64).contains(&attacker) {
        attacker_val = 1022;
        attacker_name_opt = None;
    }
    // Environmental one-liners.
    if let Some(env) = environment_message(mod_) {
        // Suicide MOD also flows through self-kill below when attacker==target;
        // the env message wins, matching TS order.
        if attacker_val != target {
            return Ok(ObituaryResult {
                print: Some(format!("{} {}.\n", target_trunc, env)),
                center: None,
                killer_name: None,
            });
        }
    }
    if attacker_val == target {
        let msg = if environment_message(mod_).is_some() && mod_ == 20 {
            // `suicides` env message already covers the generic suicide; the
            // self-kill block also runs in TS but the env print returned first
            // for attacker != target. When attacker == target the self line
            // wins.
            self_message(missionpack, mod_, gender)
        } else if environment_message(mod_).is_some() {
            // Still use self semantics for 20/19/17/14/15/16/21/22 when
            // attacker==target the self branch overwrites. Keep env for
            // non-self cases only. Here attacker==target, so self wins.
            self_message(missionpack, mod_, gender)
        } else {
            self_message(missionpack, mod_, gender)
        };
        return Ok(ObituaryResult {
            print: Some(format!("{} {}.\n", target_trunc, msg)),
            center: None,
            killer_name: None,
        });
    }
    // Local-player frag center print.
    let mut center: Option<String> = None;
    if attacker_val == local_client {
        let mut text = format!("You fragged {}", target_trunc);
        if game_type < 3 {
            text.push_str(&format!(
                "\n{} place with {}",
                place_string(rank + 1),
                score
            ));
        }
        let show_center = !missionpack || !(single_player_active && camera_orbit);
        if show_center {
            center = Some(text);
        }
    }
    // Normalize attacker display name.
    let (attacker_display, killer_name) = match attacker_name_opt {
        None => ("noname".to_string(), None),
        Some(raw) => {
            let trunc = truncate_target_name(raw);
            let killer = if target == local_client {
                Some(trunc.clone())
            } else {
                None
            };
            (trunc, killer)
        }
    };
    if attacker_val != 1022 {
        let (msg, suffix) = killer_message(missionpack, mod_);
        return Ok(ObituaryResult {
            print: Some(format!(
                "{} {} {}{}\n",
                target_trunc, msg, attacker_display, suffix
            )),
            center,
            killer_name,
        });
    }
    Ok(ObituaryResult {
        print: Some(format!("{} died.\n", target_trunc)),
        center,
        killer_name,
    })
}

// ---------------------------------------------------------------------------
// Client event media/options types (`events.ts`).
// ---------------------------------------------------------------------------
// Type ports of `ClientEventSound`, `MissionEventSound`,
// `ClientEventMedia` and `ClientEventOptions` in
// `src/content/q3/presentation/events.ts`. Registration and host wiring
// stay behind the host seams; these tables are the host-owned values the
// `ClientEventHost` dispatch below reads (the trait splits them into
// individual methods such as `autoswitch` / `game_type`, matching the
// sibling `q3_weapons` / `q3_players` pattern).
//
// TS type mapping notes:
// * `PcmSound` (quake-audio, not a quake-content dependency) is carried
//   as an `Option<String>` asset path, as `q3_client_info` /
//   `q3_frame_audio` do. `None` is a TS `null` handle.
// * `PlayerFootsteps` is reused from `crate::q3_animation_config` (the
//   animation-config union `events.ts` imports), not the
//   `crate::q3_client_info` copy.
// * `GameType` is carried as an `i32` of
//   `crate::q3_definitions::GT_*` values, as `ClientInfoSettings` does.
// * `SceneShader` is reused from `crate::q3_ref_entity`.
//
// Host remainder (no seam carries them; never faked here):
// * media registration (`ClientMedia` filling `sounds` / `footsteps` /
//   `gameSounds` / `smokePuffShader`) and building `ClientEventOptions`
//   from cvars: driven by the host, which stores the tables below.
// * `startSound` / `addBufferedSound` payload playback stays behind
//   `ClientEventHost` / `ClientFrameAudioHost` seams.

/// Number of configstring-driven `gameSounds` entries
/// (`staticState.gameSounds`, configstrings 288..544).
pub const GAME_SOUNDS_LEN: usize = 256;

/// `ClientEventSound` in `events.ts`: the `media.sounds` keys, in TS
/// declaration order (`index` matches the `ClientEventMedia::sounds`
/// slot).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClientEventSound {
    UseNothingSound,
    MedkitSound,
    LandSound,
    JumpPadSound,
    WatrInSound,
    WatrOutSound,
    WatrUnSound,
    NHealthSound,
    SelectSound,
    TeleInSound,
    TeleOutSound,
    RespawnSound,
    Hgrenb1aSound,
    Hgrenb2aSound,
    CaptureYourTeamSound,
    CaptureOpponentSound,
    ReturnYourTeamSound,
    ReturnOpponentSound,
    BlueFlagReturnedSound,
    RedFlagReturnedSound,
    EnemyTookYourFlagSound,
    YourTeamTookEnemyFlagSound,
    YourBaseIsUnderAttackSound,
    RedScoredSound,
    BlueScoredSound,
    RedLeadsSound,
    BlueLeadsSound,
    TeamsTiedSound,
    QuadSound,
    ProtectSound,
    RegenSound,
    GibSound,
}

impl ClientEventSound {
    /// The engine key spelling (the TS union member).
    pub fn as_str(self) -> &'static str {
        match self {
            ClientEventSound::UseNothingSound => "useNothingSound",
            ClientEventSound::MedkitSound => "medkitSound",
            ClientEventSound::LandSound => "landSound",
            ClientEventSound::JumpPadSound => "jumpPadSound",
            ClientEventSound::WatrInSound => "watrInSound",
            ClientEventSound::WatrOutSound => "watrOutSound",
            ClientEventSound::WatrUnSound => "watrUnSound",
            ClientEventSound::NHealthSound => "n_healthSound",
            ClientEventSound::SelectSound => "selectSound",
            ClientEventSound::TeleInSound => "teleInSound",
            ClientEventSound::TeleOutSound => "teleOutSound",
            ClientEventSound::RespawnSound => "respawnSound",
            ClientEventSound::Hgrenb1aSound => "hgrenb1aSound",
            ClientEventSound::Hgrenb2aSound => "hgrenb2aSound",
            ClientEventSound::CaptureYourTeamSound => "captureYourTeamSound",
            ClientEventSound::CaptureOpponentSound => "captureOpponentSound",
            ClientEventSound::ReturnYourTeamSound => "returnYourTeamSound",
            ClientEventSound::ReturnOpponentSound => "returnOpponentSound",
            ClientEventSound::BlueFlagReturnedSound => "blueFlagReturnedSound",
            ClientEventSound::RedFlagReturnedSound => "redFlagReturnedSound",
            ClientEventSound::EnemyTookYourFlagSound => "enemyTookYourFlagSound",
            ClientEventSound::YourTeamTookEnemyFlagSound => "yourTeamTookEnemyFlagSound",
            ClientEventSound::YourBaseIsUnderAttackSound => "yourBaseIsUnderAttackSound",
            ClientEventSound::RedScoredSound => "redScoredSound",
            ClientEventSound::BlueScoredSound => "blueScoredSound",
            ClientEventSound::RedLeadsSound => "redLeadsSound",
            ClientEventSound::BlueLeadsSound => "blueLeadsSound",
            ClientEventSound::TeamsTiedSound => "teamsTiedSound",
            ClientEventSound::QuadSound => "quadSound",
            ClientEventSound::ProtectSound => "protectSound",
            ClientEventSound::RegenSound => "regenSound",
            ClientEventSound::GibSound => "gibSound",
        }
    }

    /// Alias for [`Self::as_str`].
    pub fn name(self) -> &'static str {
        self.as_str()
    }

    /// Reverse of [`Self::as_str`]: the sound named by an engine key.
    pub fn from_symbol(symbol: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|sound| sound.as_str() == symbol)
    }

    /// Slot in `ClientEventMedia::sounds` (TS declaration order).
    pub fn index(self) -> usize {
        self as usize
    }

    /// Sound for a `sounds` slot, if any.
    pub fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(ClientEventSound::UseNothingSound),
            1 => Some(ClientEventSound::MedkitSound),
            2 => Some(ClientEventSound::LandSound),
            3 => Some(ClientEventSound::JumpPadSound),
            4 => Some(ClientEventSound::WatrInSound),
            5 => Some(ClientEventSound::WatrOutSound),
            6 => Some(ClientEventSound::WatrUnSound),
            7 => Some(ClientEventSound::NHealthSound),
            8 => Some(ClientEventSound::SelectSound),
            9 => Some(ClientEventSound::TeleInSound),
            10 => Some(ClientEventSound::TeleOutSound),
            11 => Some(ClientEventSound::RespawnSound),
            12 => Some(ClientEventSound::Hgrenb1aSound),
            13 => Some(ClientEventSound::Hgrenb2aSound),
            14 => Some(ClientEventSound::CaptureYourTeamSound),
            15 => Some(ClientEventSound::CaptureOpponentSound),
            16 => Some(ClientEventSound::ReturnYourTeamSound),
            17 => Some(ClientEventSound::ReturnOpponentSound),
            18 => Some(ClientEventSound::BlueFlagReturnedSound),
            19 => Some(ClientEventSound::RedFlagReturnedSound),
            20 => Some(ClientEventSound::EnemyTookYourFlagSound),
            21 => Some(ClientEventSound::YourTeamTookEnemyFlagSound),
            22 => Some(ClientEventSound::YourBaseIsUnderAttackSound),
            23 => Some(ClientEventSound::RedScoredSound),
            24 => Some(ClientEventSound::BlueScoredSound),
            25 => Some(ClientEventSound::RedLeadsSound),
            26 => Some(ClientEventSound::BlueLeadsSound),
            27 => Some(ClientEventSound::TeamsTiedSound),
            28 => Some(ClientEventSound::QuadSound),
            29 => Some(ClientEventSound::ProtectSound),
            30 => Some(ClientEventSound::RegenSound),
            31 => Some(ClientEventSound::GibSound),
            _ => None,
        }
    }

    /// All members in `ClientEventSound` declaration order.
    pub const ALL: &[ClientEventSound] = &[
        ClientEventSound::UseNothingSound,
        ClientEventSound::MedkitSound,
        ClientEventSound::LandSound,
        ClientEventSound::JumpPadSound,
        ClientEventSound::WatrInSound,
        ClientEventSound::WatrOutSound,
        ClientEventSound::WatrUnSound,
        ClientEventSound::NHealthSound,
        ClientEventSound::SelectSound,
        ClientEventSound::TeleInSound,
        ClientEventSound::TeleOutSound,
        ClientEventSound::RespawnSound,
        ClientEventSound::Hgrenb1aSound,
        ClientEventSound::Hgrenb2aSound,
        ClientEventSound::CaptureYourTeamSound,
        ClientEventSound::CaptureOpponentSound,
        ClientEventSound::ReturnYourTeamSound,
        ClientEventSound::ReturnOpponentSound,
        ClientEventSound::BlueFlagReturnedSound,
        ClientEventSound::RedFlagReturnedSound,
        ClientEventSound::EnemyTookYourFlagSound,
        ClientEventSound::YourTeamTookEnemyFlagSound,
        ClientEventSound::YourBaseIsUnderAttackSound,
        ClientEventSound::RedScoredSound,
        ClientEventSound::BlueScoredSound,
        ClientEventSound::RedLeadsSound,
        ClientEventSound::BlueLeadsSound,
        ClientEventSound::TeamsTiedSound,
        ClientEventSound::QuadSound,
        ClientEventSound::ProtectSound,
        ClientEventSound::RegenSound,
        ClientEventSound::GibSound,
    ];
}

/// `MissionEventSound` in `events.ts`: the missionpack `missionSounds`
/// keys, in TS declaration order. Hosts store them in an
/// `[Option<String>; 12]` indexed by `index`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MissionEventSound {
    UseInvulnerabilitySound,
    ScoutSound,
    GuardSound,
    DoublerSound,
    AmmoregenSound,
    WstbimplSound,
    WstbimpmSound,
    WstbimpdSound,
    WstbactvSound,
    YourTeamTookTheFlagSound,
    EnemyTookTheFlagSound,
    KamikazeFarSound,
}

impl MissionEventSound {
    /// The engine key spelling (the TS union member).
    pub fn as_str(self) -> &'static str {
        match self {
            MissionEventSound::UseInvulnerabilitySound => "useInvulnerabilitySound",
            MissionEventSound::ScoutSound => "scoutSound",
            MissionEventSound::GuardSound => "guardSound",
            MissionEventSound::DoublerSound => "doublerSound",
            MissionEventSound::AmmoregenSound => "ammoregenSound",
            MissionEventSound::WstbimplSound => "wstbimplSound",
            MissionEventSound::WstbimpmSound => "wstbimpmSound",
            MissionEventSound::WstbimpdSound => "wstbimpdSound",
            MissionEventSound::WstbactvSound => "wstbactvSound",
            MissionEventSound::YourTeamTookTheFlagSound => "yourTeamTookTheFlagSound",
            MissionEventSound::EnemyTookTheFlagSound => "enemyTookTheFlagSound",
            MissionEventSound::KamikazeFarSound => "kamikazeFarSound",
        }
    }

    /// Alias for [`Self::as_str`].
    pub fn name(self) -> &'static str {
        self.as_str()
    }

    /// Reverse of [`Self::as_str`]: the sound named by an engine key.
    pub fn from_symbol(symbol: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|sound| sound.as_str() == symbol)
    }

    /// Slot in the mission-sounds table (TS declaration order).
    pub fn index(self) -> usize {
        self as usize
    }

    /// Sound for a mission-sounds slot, if any.
    pub fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(MissionEventSound::UseInvulnerabilitySound),
            1 => Some(MissionEventSound::ScoutSound),
            2 => Some(MissionEventSound::GuardSound),
            3 => Some(MissionEventSound::DoublerSound),
            4 => Some(MissionEventSound::AmmoregenSound),
            5 => Some(MissionEventSound::WstbimplSound),
            6 => Some(MissionEventSound::WstbimpmSound),
            7 => Some(MissionEventSound::WstbimpdSound),
            8 => Some(MissionEventSound::WstbactvSound),
            9 => Some(MissionEventSound::YourTeamTookTheFlagSound),
            10 => Some(MissionEventSound::EnemyTookTheFlagSound),
            11 => Some(MissionEventSound::KamikazeFarSound),
            _ => None,
        }
    }

    /// All members in `MissionEventSound` declaration order.
    pub const ALL: &[MissionEventSound] = &[
        MissionEventSound::UseInvulnerabilitySound,
        MissionEventSound::ScoutSound,
        MissionEventSound::GuardSound,
        MissionEventSound::DoublerSound,
        MissionEventSound::AmmoregenSound,
        MissionEventSound::WstbimplSound,
        MissionEventSound::WstbimpmSound,
        MissionEventSound::WstbimpdSound,
        MissionEventSound::WstbactvSound,
        MissionEventSound::YourTeamTookTheFlagSound,
        MissionEventSound::EnemyTookTheFlagSound,
        MissionEventSound::KamikazeFarSound,
    ];
}

/// `EventFootstepKind`: the `media.footsteps` row type
/// (`PlayerFootsteps | "metal" | "splash"` in `events.ts`). The five
/// `PlayerFootsteps` rows reuse `crate::q3_animation_config`;
/// `splash` / `metal` are the two extra string members. Row order
/// matches `crate::q3_media::FOOTSTEP_KINDS` and TS `media.ts`
/// `Footsteps`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventFootstepKind {
    Normal,
    Boot,
    Flesh,
    Mech,
    Energy,
    Splash,
    Metal,
}

impl EventFootstepKind {
    /// The `FOOTSTEP_KINDS` spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            EventFootstepKind::Normal => "normal",
            EventFootstepKind::Boot => "boot",
            EventFootstepKind::Flesh => "flesh",
            EventFootstepKind::Mech => "mech",
            EventFootstepKind::Energy => "energy",
            EventFootstepKind::Splash => "splash",
            EventFootstepKind::Metal => "metal",
        }
    }

    /// Alias for [`Self::as_str`].
    pub fn name(self) -> &'static str {
        self.as_str()
    }

    /// Reverse of [`Self::as_str`]: the row named by a `FOOTSTEP_KINDS`
    /// spelling.
    pub fn from_symbol(symbol: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|kind| kind.as_str() == symbol)
    }

    /// The `PlayerFootsteps` row for a kind (`None` for `splash` /
    /// `metal`).
    pub fn from_player(kind: PlayerFootsteps) -> Self {
        match kind {
            PlayerFootsteps::Normal => EventFootstepKind::Normal,
            PlayerFootsteps::Boot => EventFootstepKind::Boot,
            PlayerFootsteps::Flesh => EventFootstepKind::Flesh,
            PlayerFootsteps::Mech => EventFootstepKind::Mech,
            PlayerFootsteps::Energy => EventFootstepKind::Energy,
        }
    }

    /// The `PlayerFootsteps` value for a row (`None` for `splash` /
    /// `metal`).
    pub fn to_player(self) -> Option<PlayerFootsteps> {
        match self {
            EventFootstepKind::Normal => Some(PlayerFootsteps::Normal),
            EventFootstepKind::Boot => Some(PlayerFootsteps::Boot),
            EventFootstepKind::Flesh => Some(PlayerFootsteps::Flesh),
            EventFootstepKind::Mech => Some(PlayerFootsteps::Mech),
            EventFootstepKind::Energy => Some(PlayerFootsteps::Energy),
            EventFootstepKind::Splash | EventFootstepKind::Metal => None,
        }
    }

    /// Row in `ClientEventMedia::footsteps` (`FOOTSTEP_KINDS` order).
    pub fn index(self) -> usize {
        self as usize
    }

    /// Row for a `footsteps` slot, if any.
    pub fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(EventFootstepKind::Normal),
            1 => Some(EventFootstepKind::Boot),
            2 => Some(EventFootstepKind::Flesh),
            3 => Some(EventFootstepKind::Mech),
            4 => Some(EventFootstepKind::Energy),
            5 => Some(EventFootstepKind::Splash),
            6 => Some(EventFootstepKind::Metal),
            _ => None,
        }
    }

    /// All members in `FOOTSTEP_KINDS` order.
    pub const ALL: &[EventFootstepKind] = &[
        EventFootstepKind::Normal,
        EventFootstepKind::Boot,
        EventFootstepKind::Flesh,
        EventFootstepKind::Mech,
        EventFootstepKind::Energy,
        EventFootstepKind::Splash,
        EventFootstepKind::Metal,
    ];
}

/// `ClientEventMedia` in `events.ts`: the `events` view of
/// `ClientMedia`. `sounds` slots follow `ClientEventSound::ALL`;
/// `footsteps` rows follow `FOOTSTEP_KINDS` order with four variants
/// each (TS `[rand & 3]`); `game_sounds` holds 256 configstring sounds
/// (TS `gameSounds`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientEventMedia {
    pub sounds: [Option<String>; 32],
    pub footsteps: [[Option<String>; 4]; 7],
    pub game_sounds: Vec<Option<String>>,
    pub smoke_puff_shader: Option<SceneShader>,
}

impl ClientEventMedia {
    pub fn new() -> Self {
        Self::default()
    }

    /// `media.sounds[key]`: `None` for a TS `null` slot.
    pub fn sound(&self, key: ClientEventSound) -> Option<&str> {
        self.sounds[key.index()].as_deref()
    }

    pub fn set_sound(&mut self, key: ClientEventSound, value: Option<String>) {
        self.sounds[key.index()] = value;
    }

    /// `media.footsteps[kind][variant]`: `None` for a TS `null` slot
    /// or when `variant >= 4`.
    pub fn footstep(&self, kind: EventFootstepKind, variant: usize) -> Option<&str> {
        if variant >= 4 {
            return None;
        }
        self.footsteps[kind.index()][variant].as_deref()
    }

    /// Writes one footstep slot; `false` when `variant >= 4`.
    pub fn set_footstep(
        &mut self,
        kind: EventFootstepKind,
        variant: usize,
        value: Option<String>,
    ) -> bool {
        if variant >= 4 {
            return false;
        }
        self.footsteps[kind.index()][variant] = value;
        true
    }

    /// The four-variant row for `kind` (`rand & 3` selects within it).
    pub fn footstep_row(&self, kind: EventFootstepKind) -> &[Option<String>; 4] {
        &self.footsteps[kind.index()]
    }
}

impl Default for ClientEventMedia {
    fn default() -> Self {
        Self {
            sounds: std::array::from_fn(|_| None),
            footsteps: std::array::from_fn(|_| std::array::from_fn(|_| None)),
            game_sounds: vec![None; GAME_SOUNDS_LEN],
            smoke_puff_shader: None,
        }
    }
}

/// `ClientEventOptions` in `events.ts`: the presentation gates the
/// `ClientEventRuntime` reads (`debugEvents`, `footsteps`, `autoswitch`,
/// the step gate `demoPlayback` / `noPredict` / `synchronousClients`,
/// and the placement line `gameType` + `singlePlayerActive` /
/// `cameraOrbit`). `game_type` carries a
/// `crate::q3_definitions::GT_*` value. `footsteps` is the playback
/// enable flag, unrelated to `PlayerFootsteps`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClientEventOptions {
    pub game_type: i32,
    pub debug_events: bool,
    pub footsteps: bool,
    pub autoswitch: bool,
    pub demo_playback: bool,
    pub no_predict: bool,
    pub synchronous_clients: bool,
    pub single_player_active: bool,
    pub camera_orbit: bool,
}

impl ClientEventOptions {
    /// Options with all gates disabled except `game_type`.
    pub fn new(game_type: i32) -> Self {
        Self {
            game_type,
            ..Self::default()
        }
    }
}

// --- Live layer: ClientEventRuntime ---
// Port of `ClientEventRuntime` in `src/content/q3/presentation/events.ts`:
// pain debouncing, item-pickup autoswitch, holdable dispatch, and the
// obituary placement strings.

/// `ClientEventHost` seam.
pub trait ClientEventHost {
    fn start_sound(&mut self, number: i32, channel: i32, sound: &str);
    fn center_print(&mut self, text: &str, y: i32);
    fn print(&mut self, text: &str);
    fn autoswitch(&self) -> bool;
    fn client_info_name(&self, client: i32) -> String;
    fn medkit_time(&mut self, client: i32, time: i32);
    fn holdable_pickup_name(&self, item: i32) -> String;
    /// Gender for the self-kill line (`info.gender`); defaults to male.
    fn client_gender(&self, _client: i32) -> String {
        "male".to_string()
    }
    /// Raw `playerName` value (`None` = no configstring); defaults to name.
    fn player_name_opt(&self, client: i32) -> Option<String> {
        Some(self.client_info_name(client))
    }
    /// Local client number; defaults to `-1`.
    fn local_client_num(&self) -> i32 {
        -1
    }
    /// Rank and score for the placement center print.
    fn persist(&self) -> (i32, i32) {
        (0, 0)
    }
    /// GameType gate for the placement line.
    fn game_type(&self) -> i32 {
        0
    }
    /// Single-player camera-orbit gate for the missionpack center print.
    fn single_player_active(&self) -> bool {
        false
    }
    fn camera_orbit(&self) -> bool {
        false
    }
}

/// Holdable-use outcome (`useItem`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UseItemOutcome {
    Teleporter,
    Medkit,
    MissionpackNoOp,
    Nothing,
}

/// `ClientEventRuntime` live state.
#[derive(Debug, Clone)]
pub struct ClientEventRuntime {
    pub missionpack: bool,
    pub time: i32,
    pub pain_time: i32,
    pub pain_direction: bool,
    pub item_pickup: i32,
    pub item_pickup_time: i32,
    pub item_pickup_blend_time: i32,
    pub weapon_select: i32,
    pub weapon_select_time: i32,
}

impl ClientEventRuntime {
    pub fn new(missionpack: bool, time: i32) -> Self {
        Self {
            missionpack,
            time,
            pain_time: i32::MIN,
            pain_direction: false,
            item_pickup: 0,
            item_pickup_time: 0,
            item_pickup_blend_time: 0,
            weapon_select: 0,
            weapon_select_time: 0,
        }
    }

    /// `painEvent` — 500 ms debounce, health-band sound, direction toggle.
    pub fn pain_event<H: ClientEventHost>(&mut self, host: &mut H, number: i32, health: i32) {
        if !pain_due(self.time, self.pain_time) {
            return;
        }
        let sound = format!("*pain{}_1.wav", pain_level(health));
        host.start_sound(number, CHANNEL_VOICE, &sound);
        self.pain_time = self.time;
        self.pain_direction = !self.pain_direction;
    }

    /// `itemPickup` — autoswitch bookkeeping for weapons.
    pub fn item_pickup<H: ClientEventHost>(
        &mut self,
        host: &H,
        index: i32,
        is_weapon: bool,
        tag_is_machinegun: bool,
        weapon_tag: i32,
    ) {
        self.item_pickup = index;
        self.item_pickup_time = self.time;
        self.item_pickup_blend_time = self.time;
        if is_weapon && host.autoswitch() && !tag_is_machinegun {
            self.weapon_select_time = self.time;
            self.weapon_select = weapon_tag;
        }
    }

    /// `useItem` — holdable word → outcome + local text.
    pub fn use_item<H: ClientEventHost>(
        &mut self,
        host: &mut H,
        event: i32,
        is_local_player: bool,
        use_item0: i32,
    ) -> UseItemOutcome {
        let item = holdable_item(event, crate::q3_definitions::EV_EVENT_BITS, use_item0);
        if is_local_player {
            let text = if item == 0 {
                "No item to use".to_string()
            } else {
                format!("Use {}", host.holdable_pickup_name(item))
            };
            let y = center_y(self.missionpack);
            host.center_print(&text, y);
        }
        match item {
            HI_TELEPORTER => UseItemOutcome::Teleporter,
            HI_MEDKIT => UseItemOutcome::Medkit,
            HI_KAMIKAZE | HI_PORTAL | HI_INVULNERABILITY if self.missionpack => {
                UseItemOutcome::MissionpackNoOp
            }
            _ => UseItemOutcome::Nothing,
        }
    }

    /// Placement print for a frag (`CG_Obituary` rank line).
    pub fn placement_print(
        &self,
        rank: i32,
        score: i32,
        game_type: i32,
        target_name: &str,
    ) -> String {
        let mut text = format!("You fragged {}", target_name);
        if game_type < 3 {
            text.push_str(&format!(
                "\n{} place with {}",
                place_string(rank + 1),
                score
            ));
        }
        text
    }

    /// `CG_Obituary` live dispatch over `render_obituary` (environment,
    /// self-kill, frag center print, and killer lines).
    pub fn obituary<H: ClientEventHost>(
        &self,
        host: &mut H,
        target: i32,
        mod_: i32,
        attacker: i32,
    ) -> Result<ObituaryResult, String> {
        let gender = host.client_gender(target);
        // `playerName` returns `null` when no configstring; the host seam
        // exposes it as `Option<String>` via `player_name_opt`.
        let target_name = host.player_name_opt(target);
        let attacker_name = if !(0..64).contains(&attacker) {
            None
        } else {
            host.player_name_opt(attacker)
        };
        let (rank, score) = host.persist();
        let out = render_obituary(
            target,
            mod_,
            attacker,
            target_name.as_deref(),
            attacker_name.as_deref(),
            &gender,
            self.missionpack,
            host.local_client_num(),
            rank,
            score,
            host.game_type(),
            host.single_player_active(),
            host.camera_orbit(),
        )?;
        if let Some(center) = &out.center {
            host.center_print(center, center_y(self.missionpack));
        }
        if let Some(print) = &out.print {
            host.print(print);
        }
        Ok(out)
    }
}

// Event-words mask for `useItem` (`EV_EVENT_BITS = 0x300`) is shared via
// `crate::q3_definitions::EV_EVENT_BITS`.
