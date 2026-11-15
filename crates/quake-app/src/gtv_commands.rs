// SPDX-License-Identifier: GPL-2.0-or-later
//! GTV (MVD) connect commands.
//! Port of `src/app/bootstrap/gtv-commands.ts` (`registerGtvCvars`,
//! `parseGtvConnect`, `matchesGtvDisconnect`).

/// GTV connect request.
#[derive(Clone, Debug, PartialEq)]
pub struct GtvConnectRequest {
    pub address: String,
    pub username: String,
    pub password: String,
    pub label: Option<String>,
}

/// GTV cvar defaults (Q2 dialects only): `mvd_username` is "unnamed",
/// `mvd_password` is private and empty.
pub fn gtv_cvar_defaults(dialect: &str) -> Option<(&'static str, &'static str)> {
    if dialect != "q2-classic" && dialect != "q2-rerelease" {
        return None;
    }
    Some(("unnamed", ""))
}

fn valid_single_byte(value: &str) -> bool {
    !value.contains('\0') && value.chars().all(|c| (c as u32) <= 255)
}

/// `parseGtvConnect`: `mvdconnect [-u user] [-p password] [-n name] <address[:port]>`.
pub fn parse_gtv_connect(args: &[&str], default_username: &str, default_password: &str) -> Result<Option<GtvConnectRequest>, String> {
    let mut username = default_username.to_string();
    let mut password = default_password.to_string();
    let mut label: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let option = args[index];
        if option == "--" {
            index += 1;
            break;
        }
        if option.is_empty() || !option.starts_with('-') {
            break;
        }
        if option == "-h" || option == "--help" {
            return Ok(None);
        }
        if !matches!(option, "-u" | "--user" | "-p" | "--pass" | "-n" | "--name") {
            return Err(format!("Unknown mvdconnect option: {option}"));
        }
        index += 1;
        let value = match args.get(index) {
            Some(value) => *value,
            None => return Err(format!("Missing value for {option}")),
        };
        if !valid_single_byte(value) {
            return Err("GTV options require non-NUL single-byte text".to_string());
        }
        match option {
            "-u" | "--user" => username = value.to_string(),
            "-p" | "--pass" => password = value.to_string(),
            _ => label = Some(value.to_string()),
        }
        index += 1;
    }
    let address = args.get(index);
    if address.is_none_or(|address| address.is_empty()) || index + 1 != args.len() {
        return Err("Usage: mvdconnect [-u user] [-p password] [-n name] <address[:port]>".to_string());
    }
    Ok(Some(GtvConnectRequest {
        address: address.unwrap().to_string(),
        username,
        password,
        label,
    }))
}

/// `matchesGtvDisconnect`: `mvdisconnect [-a|--all] [conn_id]`.
pub fn matches_gtv_disconnect(args: &[&str], current: Option<(i64, &str)>) -> Result<bool, String> {
    if args.len() > 1 {
        return Err("Usage: mvdisconnect [-a|--all] [conn_id]".to_string());
    }
    let selected = args.first().copied();
    if selected == Some("-h") || selected == Some("--help") {
        return Ok(false);
    }
    let Some((id, label)) = current else {
        return Err("No GTV connections.".to_string());
    };
    match selected {
        None | Some("-a") | Some("--all") => return Ok(true),
        Some(value) if value == id.to_string() || value == label => return Ok(true),
        Some(value) => return Err(format!("No such connection ID: {value}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cvars_only_for_q2() {
        assert_eq!(gtv_cvar_defaults("q2-classic"), Some(("unnamed", "")));
        assert_eq!(gtv_cvar_defaults("q2-rerelease"), Some(("unnamed", "")));
        assert_eq!(gtv_cvar_defaults("q3"), None);
    }

    #[test]
    fn parses_all_options() {
        let request = parse_gtv_connect(
            &["-u", "bob", "-p", "secret", "-n", "arena", "1.2.3.4:27960"],
            "unnamed",
            "",
        )
        .unwrap()
        .unwrap();
        assert_eq!(request.address, "1.2.3.4:27960");
        assert_eq!(request.username, "bob");
        assert_eq!(request.password, "secret");
        assert_eq!(request.label, Some("arena".to_string()));
    }

    #[test]
    fn defaults_fill_in() {
        let request = parse_gtv_connect(&["1.2.3.4"], "unnamed", "").unwrap().unwrap();
        assert_eq!(request.username, "unnamed");
        assert_eq!(request.label, None);
    }

    #[test]
    fn help_returns_none() {
        assert!(parse_gtv_connect(&["-h"], "u", "p").unwrap().is_none());
        assert!(parse_gtv_connect(&["--help"], "u", "p").unwrap().is_none());
    }

    #[test]
    fn rejects_bad_args() {
        assert!(parse_gtv_connect(&["-x", "v", "addr"], "u", "p").is_err());
        assert!(parse_gtv_connect(&["-u"], "u", "p").is_err());
        assert!(parse_gtv_connect(&[], "u", "p").is_err());
        assert!(parse_gtv_connect(&["a", "b"], "u", "p").is_err());
        let nul = "-u\0x";
        assert!(parse_gtv_connect(&["-u", nul, "addr"], "u", "p").is_err());
    }

    #[test]
    fn disconnect_matching() {
        assert!(matches_gtv_disconnect(&["-h"], Some((3, "lbl"))).unwrap() == false);
        assert!(matches_gtv_disconnect(&["-a"], Some((3, "lbl"))).unwrap());
        assert!(matches_gtv_disconnect(&["3"], Some((3, "lbl"))).unwrap());
        assert!(matches_gtv_disconnect(&["lbl"], Some((3, "lbl"))).unwrap());
        assert!(matches_gtv_disconnect(&[], Some((3, "lbl"))).unwrap());
        assert!(matches_gtv_disconnect(&["9"], Some((3, "lbl"))).is_err());
        assert!(matches_gtv_disconnect(&["-a", "x"], Some((3, "lbl"))).is_err());
        assert!(matches_gtv_disconnect(&["-a"], None).is_err());
    }
}
