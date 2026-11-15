// SPDX-License-Identifier: GPL-2.0-or-later
//! Server-setting validation and restart routing.
//! Pure core of `src/settings/server/profile.ts`
//! (`parseServerSetting`) and `src/settings/restart.ts`
//! (`RestartKind` routing).

/// Restart kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartKind {
    Video,
    Input,
    Audio,
}

/// `vid_restart` / `in_restart` / `snd_restart` command for a kind.
pub fn restart_command(kind: RestartKind) -> &'static str {
    match kind {
        RestartKind::Video => "vid_restart",
        RestartKind::Input => "in_restart",
        RestartKind::Audio => "snd_restart",
    }
}

/// Pending restart queue: dedup by kind, FIFO drain, cap 4.
#[derive(Clone, Debug, Default)]
pub struct RestartQueue {
    pending: Vec<RestartKind>,
}

impl RestartQueue {
    pub fn new() -> Self {
        RestartQueue { pending: Vec::new() }
    }

    /// Queue a restart unless already pending. Returns `true` if queued.
    pub fn request(&mut self, kind: RestartKind) -> bool {
        if self.pending.contains(&kind) {
            return false;
        }
        if self.pending.len() >= 4 {
            return false;
        }
        self.pending.push(kind);
        true
    }

    pub fn shift(&mut self) -> Option<RestartKind> {
        if self.pending.is_empty() {
            None
        } else {
            Some(self.pending.remove(0))
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }
}

/// Server setting definition kinds (`parseServerSetting` input).
#[derive(Clone, Debug)]
pub enum ServerSettingKind {
    Toggle,
    Slider {
        minimum: f64,
        maximum: f64,
        integer: bool,
    },
    Choice {
        choices: Vec<String>,
    },
    TextEntry {
        maximum_length: usize,
    },
}

/// `parseServerSetting`: validate and canonicalize a value.
pub fn parse_server_setting(
    kind: &ServerSettingKind,
    label: &str,
    input: &str,
) -> Result<String, String> {
    match kind {
        ServerSettingKind::Toggle => {
            if input == "1" || input == "true" {
                Ok("1".to_string())
            } else if input == "0" || input == "false" {
                Ok("0".to_string())
            } else {
                Err(format!("{label} requires a boolean"))
            }
        }
        ServerSettingKind::Slider {
            minimum,
            maximum,
            integer,
        } => {
            let value = input.trim().parse::<f64>().ok();
            let value = match value {
                Some(v) if input.trim() != "" && v.is_finite() => v,
                _ => return Err(format!("{label} is outside its allowed range")),
            };
            if *integer && value.fract() != 0.0 {
                return Err(format!("{label} is outside its allowed range"));
            }
            if value < *minimum || value > *maximum {
                return Err(format!("{label} is outside its allowed range"));
            }
            Ok(value.to_string())
        }
        ServerSettingKind::Choice { choices } => {
            if choices.iter().any(|c| c == input) {
                Ok(input.to_string())
            } else {
                Err(format!("Unknown {label} choice"))
            }
        }
        ServerSettingKind::TextEntry { maximum_length } => {
            if input.len() > *maximum_length || input.chars().any(|c| c == '\0' || c == '\r' || c == '\n') {
                Err(format!("{label} contains invalid text"))
            } else {
                Ok(input.to_string())
            }
        }
    }
}

#[cfg(test)]
mod server_setting_tests {
    use super::*;

    #[test]
    fn restart_routing() {
        assert_eq!(restart_command(RestartKind::Video), "vid_restart");
        assert_eq!(restart_command(RestartKind::Input), "in_restart");
        assert_eq!(restart_command(RestartKind::Audio), "snd_restart");
        let mut queue = RestartQueue::new();
        assert!(queue.request(RestartKind::Video));
        assert!(!queue.request(RestartKind::Video));
        assert!(queue.request(RestartKind::Audio));
        assert_eq!(queue.shift(), Some(RestartKind::Video));
        assert_eq!(queue.shift(), Some(RestartKind::Audio));
        assert_eq!(queue.shift(), None);
    }

    #[test]
    fn validation() {
        assert_eq!(parse_server_setting(&ServerSettingKind::Toggle, "X", "true"), Ok("1".to_string()));
        assert_eq!(parse_server_setting(&ServerSettingKind::Toggle, "X", "false"), Ok("0".to_string()));
        assert!(parse_server_setting(&ServerSettingKind::Toggle, "X", "yes").is_err());
        let slider = ServerSettingKind::Slider { minimum: 0.0, maximum: 10.0, integer: true };
        assert_eq!(parse_server_setting(&slider, "X", "5"), Ok("5".to_string()));
        assert!(parse_server_setting(&slider, "X", "5.5").is_err());
        assert!(parse_server_setting(&slider, "X", "11").is_err());
        assert!(parse_server_setting(&slider, "X", "").is_err());
        let choice = ServerSettingKind::Choice { choices: vec!["a".to_string(), "b".to_string()] };
        assert_eq!(parse_server_setting(&choice, "X", "a"), Ok("a".to_string()));
        assert!(parse_server_setting(&choice, "X", "c").is_err());
        let text = ServerSettingKind::TextEntry { maximum_length: 5 };
        assert_eq!(parse_server_setting(&text, "X", "hi"), Ok("hi".to_string()));
        assert!(parse_server_setting(&text, "X", "toolong!").is_err());
        assert!(parse_server_setting(&text, "X", "a\nb").is_err());
    }
}
