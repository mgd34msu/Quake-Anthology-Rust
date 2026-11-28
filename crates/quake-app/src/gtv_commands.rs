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
pub fn parse_gtv_connect(
    args: &[&str],
    default_username: &str,
    default_password: &str,
) -> Result<Option<GtvConnectRequest>, String> {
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
        return Err(
            "Usage: mvdconnect [-u user] [-p password] [-n name] <address[:port]>".to_string(),
        );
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
        None | Some("-a") | Some("--all") => Ok(true),
        Some(value) if value == id.to_string() || value == label => Ok(true),
        Some(value) => Err(format!("No such connection ID: {value}")),
    }
}
