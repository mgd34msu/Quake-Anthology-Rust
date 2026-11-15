// SPDX-License-Identifier: GPL-2.0-or-later
//! Settings host kernels.
//! Port of the settings menu/binding kernels:
//! `src/ui/settings/input-routing.ts`, `local-lobby.ts`,
//! `ranking-account.ts`, `rotation.ts`, `server.ts`, `services.ts`,
//! and the settings model of `src/ui/settings/llm.ts`.
//!
//! The UI controller, input router, and service backends stay behind
//! the [`SettingsHost`] seam; validation, pagination, status text,
//! and choice tables are real and tested.

/// Lobby member.
#[derive(Clone, Debug, PartialEq)]
pub struct LobbyMember {
    pub name: String,
    pub ready: bool,
    pub seats: u32,
}

/// Lobby phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyPhase {
    Open,
    Starting,
    Playing,
}

/// Joinable lobby (`ApplicationLocalLobby::list` candidate).
#[derive(Clone, Debug, PartialEq)]
pub struct LobbyCandidate {
    pub id: String,
    pub name: String,
    pub members: Vec<LobbyMember>,
    pub capacity: u32,
    pub phase: LobbyPhase,
}

impl LobbyCandidate {
    pub fn seat_count(&self) -> u32 {
        self.members.iter().map(|member| member.seats).sum()
    }

    pub fn is_open(&self) -> bool {
        self.phase == LobbyPhase::Open
    }
}

/// Members per lobby page (`local-lobby.ts` slices by 4).
pub const LOBBY_PAGE_SIZE: usize = 4;

/// Server settings per list page (`server.ts` slices by 7).
pub const SERVER_PAGE_SIZE: usize = 7;

/// Validate a lobby capacity (slider 1..=64).
pub fn valid_lobby_capacity(capacity: u32) -> bool {
    (1..=64).contains(&capacity)
}

/// Host name cannot be blank (`ui:lobby:host` enabled).
pub fn lobby_host_enabled(name: &str, busy: bool) -> bool {
    !busy && !name.trim().is_empty()
}

/// `start` requires the host, an open lobby, and every member ready.
pub fn lobby_start_enabled(is_host: bool, phase: LobbyPhase, members: &[LobbyMember], busy: bool) -> bool {
    !busy && is_host && phase == LobbyPhase::Open && members.iter().all(|member| member.ready)
}

/// Page clamp (`local-lobby.ts`): `min(page, ceil(len/4)-1)`.
pub fn clamp_page(page: usize, total: usize, page_size: usize) -> usize {
    let pages = (total + page_size - 1) / page_size;
    page.min(pages.saturating_sub(1))
}

/// Controller selection key (`input-routing.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControllerSelection {
    Automatic,
    None,
    Serial { guid: String, serial: String },
    Device { guid: String, ordinal: u32 },
}

/// `selectionKey` in `input-routing.ts`.
pub fn selection_key(selection: &ControllerSelection) -> String {
    match selection {
        ControllerSelection::Automatic => "automatic".to_string(),
        ControllerSelection::None => "none".to_string(),
        ControllerSelection::Serial { guid, serial } => format!("serial:{guid}:{serial}"),
        ControllerSelection::Device { guid, ordinal } => format!("device:{guid}:{ordinal}"),
    }
}

/// Ranking account operations (`rankings.ts` `RankingAccountActions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RankingRequest {
    Create { username: String, password: String, email: String },
    Login { username: String, password: String },
}

/// Ranking account view state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RankingState {
    Out,
    Pending,
    Active,
    Denied,
    Spectator,
}

/// `ui:rankings:submit` enabled gate.
pub fn ranking_submit_enabled(state: RankingState, username: &str, password: &str, create: bool, email: &str) -> bool {
    let editable = !matches!(state, RankingState::Active | RankingState::Pending);
    editable && !username.trim().is_empty() && !password.is_empty() && (!create || !email.trim().is_empty())
}

/// Ranking status line for a state.
pub fn ranking_status(state: RankingState, rank: u32, reason: &str, service_missing: bool, match_disabled: bool) -> String {
    if service_missing {
        return "No ranking account service for this player.".to_string();
    }
    if match_disabled {
        return "Rankings are disabled for this match.".to_string();
    }
    match state {
        RankingState::Active => format!("Signed in. Rank: {rank}"),
        RankingState::Denied => reason.to_string(),
        RankingState::Spectator => "Spectating. Sign in to play ranked.".to_string(),
        RankingState::Pending => "Contacting ranking provider...".to_string(),
        RankingState::Out => "Sign in or create an account.".to_string(),
    }
}

/// Server setting apply timing (`server.ts` `timing`).
pub fn setting_timing(apply_at: &str, pending: bool) -> String {
    let when = match apply_at {
        "live" => "next source update",
        "next-match" => "next match",
        "next-map" => "next map",
        _ => "server restart",
    };
    if pending {
        format!("Pending: applies on {when}")
    } else if apply_at == "live" {
        "Applies during play".to_string()
    } else {
        format!("Changes apply on {when}")
    }
}

/// Server profile name: 1-32 letters, digits, hyphens, underscores.
pub fn valid_profile_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !name.starts_with('-')
        && !name.starts_with('_')
}

/// Video resolution bounds (`services.ts` `validSize`).
pub fn valid_window_size(width: i64, height: i64) -> bool {
    width >= 320 && width <= 8192 && height >= 200 && height <= 8192
}

/// Built-in resolution choices (`bindNativeVideoSettings`).
pub const BUILTIN_RESOLUTIONS: &[(u32, u32)] = &[
    (640, 480),
    (800, 600),
    (960, 600),
    (1024, 768),
    (1280, 720),
    (1280, 800),
    (1600, 900),
    (1920, 1080),
    (2560, 1440),
    (3440, 1440),
    (3840, 2160),
];

/// Renderer choices.
pub const RENDERER_CHOICES: &[(&str, &str)] = &[("cpu", "CPU"), ("gl", "OpenGL")];

/// Renderer id validation.
pub fn valid_renderer(id: &str) -> bool {
    RENDERER_CHOICES.iter().any(|(choice, _)| *choice == id)
}

/// LLM providers (`llm.ts` provider choice).
pub const LLM_PROVIDERS: &[&str] = &["chatgpt-subscription", "chatgpt-api", "other-api"];

/// LLM provider validation.
pub fn valid_llm_provider(provider: &str) -> bool {
    LLM_PROVIDERS.contains(&provider)
}

/// `llm.ts` save gate: a model or effort draft is required to call
/// `setModel`, while other-api always saves.
pub fn llm_save_calls(provider: &str, model: &str) -> (bool, bool) {
    let set_model = provider != "other-api" && !model.is_empty();
    (set_model, provider == "other-api")
}

/// Settings host seam for the UI controller and backends.
pub trait SettingsHost {
    fn controller_seat(&self) -> u32;
    fn refresh_models(&mut self, provider: &str);
    fn cancel_sign_in(&mut self);
}

/// `NativeLanguageSettings` selection guard: last selection wins,
/// overlapping selections are dropped.
pub fn language_selection_dropped(loading: bool) -> bool {
    loading
}

/// Split a rotation setting value into entries (`rotation.ts`).
pub fn parse_rotation_maps(desired: &str) -> Vec<String> {
    desired
        .split(|c: char| c == ' ' || c == ',' || c == '\n' || c == '\t' || c == '\r')
        .filter(|entry| !entry.is_empty())
        .map(|entry| entry.to_string())
        .collect()
}

/// Join rotation entries into a setting value.
pub fn join_rotation_maps(maps: &[String]) -> String {
    maps.join(" ")
}

/// Wrap text to `width` columns (`wrapWords` in `common/controls.ts`).
pub fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current = word.to_string();
        } else if current.chars().count() + 1 + word.chars().count() <= width {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lobby_capacity_and_host_gates() {
        assert!(valid_lobby_capacity(1));
        assert!(valid_lobby_capacity(64));
        assert!(!valid_lobby_capacity(0));
        assert!(!valid_lobby_capacity(65));
        assert!(lobby_host_enabled("Arena", false));
        assert!(!lobby_host_enabled("  ", false));
        assert!(!lobby_host_enabled("Arena", true));
    }

    #[test]
    fn lobby_start_requires_all_ready() {
        let members = vec![
            LobbyMember {
                name: "a".to_string(),
                ready: true,
                seats: 1,
            },
            LobbyMember {
                name: "b".to_string(),
                ready: true,
                seats: 2,
            },
        ];
        assert!(lobby_start_enabled(true, LobbyPhase::Open, &members, false));
        assert!(!lobby_start_enabled(false, LobbyPhase::Open, &members, false));
        assert!(!lobby_start_enabled(true, LobbyPhase::Starting, &members, false));
        let not_ready = vec![LobbyMember {
            name: "b".to_string(),
            ready: false,
            seats: 1,
        }];
        assert!(!lobby_start_enabled(true, LobbyPhase::Open, &not_ready, false));
    }

    #[test]
    fn lobby_candidate_seats_and_pages() {
        let candidate = LobbyCandidate {
            id: "1".to_string(),
            name: "Arena".to_string(),
            members: vec![
                LobbyMember {
                    name: "a".to_string(),
                    ready: true,
                    seats: 1,
                },
                LobbyMember {
                    name: "b".to_string(),
                    ready: false,
                    seats: 3,
                },
            ],
            capacity: 4,
            phase: LobbyPhase::Open,
        };
        assert_eq!(candidate.seat_count(), 4);
        assert!(candidate.is_open());
        assert_eq!(clamp_page(9, 9, LOBBY_PAGE_SIZE), 2);
        assert_eq!(clamp_page(0, 0, LOBBY_PAGE_SIZE), 0);
        assert_eq!(clamp_page(1, 7, SERVER_PAGE_SIZE), 0);
    }

    #[test]
    fn controller_selection_keys() {
        assert_eq!(selection_key(&ControllerSelection::Automatic), "automatic");
        assert_eq!(selection_key(&ControllerSelection::None), "none");
        assert_eq!(
            selection_key(&ControllerSelection::Serial {
                guid: "g".to_string(),
                serial: "s".to_string(),
            }),
            "serial:g:s"
        );
        assert_eq!(
            selection_key(&ControllerSelection::Device {
                guid: "g".to_string(),
                ordinal: 2,
            }),
            "device:g:2"
        );
    }

    #[test]
    fn ranking_submit_gate_and_status() {
        assert!(ranking_submit_enabled(RankingState::Out, "u", "p", false, ""));
        assert!(ranking_submit_enabled(RankingState::Out, "u", "p", true, "e"));
        assert!(!ranking_submit_enabled(RankingState::Out, "u", "p", true, ""));
        assert!(!ranking_submit_enabled(RankingState::Active, "u", "p", false, ""));
        assert!(!ranking_submit_enabled(RankingState::Pending, "u", "p", false, ""));
        assert_eq!(
            ranking_status(RankingState::Active, 12, "", false, false),
            "Signed in. Rank: 12"
        );
        assert_eq!(
            ranking_status(RankingState::Out, 0, "", true, false),
            "No ranking account service for this player."
        );
        assert_eq!(
            ranking_status(RankingState::Out, 0, "", false, true),
            "Rankings are disabled for this match."
        );
    }

    #[test]
    fn server_timing_and_profile_names() {
        assert_eq!(setting_timing("live", true), "Pending: applies on next source update");
        assert_eq!(setting_timing("live", false), "Applies during play");
        assert_eq!(setting_timing("next-map", false), "Changes apply on next map");
        assert_eq!(setting_timing("other", true), "Pending: applies on server restart");
        assert!(valid_profile_name("league-night"));
        assert!(valid_profile_name("A1_-x"));
        assert!(!valid_profile_name(""));
        assert!(!valid_profile_name("a/b"));
        assert!(!valid_profile_name("-lead"));
        assert!(!valid_profile_name(&"x".repeat(33)));
    }

    #[test]
    fn video_bounds_and_choices() {
        assert!(valid_window_size(320, 200));
        assert!(valid_window_size(8192, 8192));
        assert!(!valid_window_size(319, 200));
        assert!(!valid_window_size(320, 199));
        assert!(!valid_window_size(8200, 200));
        assert_eq!(BUILTIN_RESOLUTIONS.len(), 11);
        assert_eq!(BUILTIN_RESOLUTIONS[7], (1920, 1080));
        assert!(valid_renderer("cpu"));
        assert!(valid_renderer("gl"));
        assert!(!valid_renderer("vulkan"));
    }

    #[test]
    fn llm_providers_and_save_gate() {
        assert!(valid_llm_provider("other-api"));
        assert!(!valid_llm_provider("anthropic"));
        assert_eq!(llm_save_calls("chatgpt-api", "gpt-5"), (true, false));
        assert_eq!(llm_save_calls("chatgpt-api", ""), (false, false));
        assert_eq!(llm_save_calls("other-api", "m"), (false, true));
        assert!(language_selection_dropped(true));
        assert!(!language_selection_dropped(false));
    }

    #[test]
    fn rotation_parsing() {
        assert_eq!(parse_rotation_maps("q2dm1 q2dm2,q3dm1"), vec!["q2dm1", "q2dm2", "q3dm1"]);
        assert!(parse_rotation_maps("").is_empty());
        assert_eq!(join_rotation_maps(&["a".to_string(), "b".to_string()]), "a b");
    }

    #[test]
    fn wrap_words_cases() {
        assert_eq!(wrap_words("hello world foo", 5), vec!["hello", "world", "foo"]);
        assert_eq!(wrap_words("a b c", 11), vec!["a b c"]);
        assert!(wrap_words("", 10).is_empty());
    }
}
