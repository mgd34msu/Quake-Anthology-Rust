// SPDX-License-Identifier: GPL-2.0-or-later
//! Startup/admin kernel tables.
//! Port of `sourceAdministrationCommandNames` in
//! `app/bootstrap/server-administration.ts` and the
//! `readStartupCommand` shape in `startup-commands.ts`
//! (argv scanning only; the `+connect`/`set game` guards need
//! the command tokenizer and stay with it).

/// `sourceAdministrationCommandNames` in
/// `app/bootstrap/server-administration.ts`.
pub fn source_administration_command_names(dialect: &str) -> Vec<&'static str> {
    match dialect {
        "q1-netquake" => Vec::new(),
        "q1-quakeworld" => vec!["setmaster", "heartbeat", "addip", "removeip", "listip", "writeip"],
        "q2-classic" | "q2-rerelease" => vec![
            "setmaster",
            "heartbeat",
            "sv",
            "addlrconcmd",
            "dellrconcmd",
            "listlrconcmds",
        ],
        "q3" => vec!["heartbeat", "addip", "removeip", "listip"],
        _ => vec![],
    }
}

/// Rcon password cvar by dialect (`registerSourceAdministrationCvars`).
pub fn rcon_password_cvar(dialect: &str) -> &'static str {
    if dialect == "q3" {
        "rconPassword"
    } else {
        "rcon_password"
    }
}

/// One `+command` batch from `readStartupCommand`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupCommand {
    pub text: String,
    pub end: usize,
}

fn operand(value: &str) -> Result<String, String> {
    if value.contains(['"', '\r', '\n', '\0']) {
        return Err("Startup argument cannot contain quotes or line breaks; use a quoted +command batch or exec a cfg file.".to_owned());
    }
    Ok(format!("\"{value}\""))
}

/// `readStartupCommand` in `app/bootstrap/startup-commands.ts`:
/// collect a `+command` and its bare operands.
pub fn read_startup_command(argv: &[String], index: usize) -> Result<StartupCommand, String> {
    let Some(first) = argv.get(index) else {
        return Err("Expected +command".to_owned());
    };
    if !first.starts_with('+') || first.len() == 1 {
        return Err("Expected +command".to_owned());
    }
    let mut text = first[1..].to_owned();
    let mut end = index;
    while let Some(next) = argv.get(end + 1) {
        if next.starts_with('+') || next.starts_with("--") {
            break;
        }
        text.push(' ');
        text.push_str(&operand(next)?);
        end += 1;
    }
    Ok(StartupCommand { text, end })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_names() {
        assert_eq!(source_administration_command_names("q1-netquake").len(), 0);
        assert!(source_administration_command_names("q1-quakeworld").contains(&"heartbeat"));
        assert!(source_administration_command_names("q2-classic").contains(&"addlrconcmd"));
        assert_eq!(source_administration_command_names("q3").len(), 4);
        assert_eq!(rcon_password_cvar("q3"), "rconPassword");
        assert_eq!(rcon_password_cvar("q1-quakeworld"), "rcon_password");
    }

    #[test]
    fn startup_scan() {
        let argv = ["+quit", "arg1", "+impulse", "2"].iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let command = read_startup_command(&argv, 0).unwrap();
        assert_eq!(command.text, "quit \"arg1\"");
        assert_eq!(command.end, 1);
        let second = read_startup_command(&argv, 2).unwrap();
        assert_eq!(second.text, "impulse \"2\"");
        assert_eq!(second.end, 3);
        assert!(read_startup_command(&argv, 1).is_err());
    }
}
