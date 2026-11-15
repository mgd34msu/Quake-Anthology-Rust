// SPDX-License-Identifier: GPL-2.0-or-later
//! Native config file layout + cvar/bind line parsers.
//! Port of `src/settings/native-config.ts`: `nativeConfigLayout`,
//! `screenshotNaming`, `cvarLine`, `bindLine`.

/// Screenshot naming (`ScreenshotNaming` in `capture/index.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenshotNaming {
    pub directory: String,
    pub prefix: String,
    pub digits: usize,
}

/// `screenshotNaming` in `settings/native-config.ts`.
pub fn screenshot_naming(family: &str) -> ScreenshotNaming {
    match family {
        "q1" => ScreenshotNaming {
            directory: String::new(),
            prefix: "quake".to_owned(),
            digits: 2,
        },
        "q2" => ScreenshotNaming {
            directory: "scrnshot".to_owned(),
            prefix: "quake".to_owned(),
            digits: 2,
        },
        _ => ScreenshotNaming {
            directory: "screenshots".to_owned(),
            prefix: "shot".to_owned(),
            digits: 4,
        },
    }
}

/// Saved-Games roots for the rerelease (`nightdiveAddonDirectories`
/// in `content/roots.ts`, minus the host filesystem probes).
pub fn nightdive_saved_games_root(family: &str, home: &str) -> Option<String> {
    let name = match family {
        "q1" => "Quake",
        "q2" => "Quake II",
        _ => return None,
    };
    Some(format!("{home}/Saved Games/Nightdive Studios/{name}"))
}

/// One placed native config file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeConfigFile {
    pub name: String,
    pub path: String,
    pub redirected: Option<String>,
    pub reads_redirect: bool,
    pub binds: bool,
}

/// `placed` in `settings/native-config.ts` (path half only).
pub fn placed(
    name: &str,
    real: Option<String>,
    alt: Option<String>,
    binds: bool,
    reads_redirect: bool,
) -> Option<NativeConfigFile> {
    let path = real.clone().or_else(|| alt.clone())?;
    Some(NativeConfigFile {
        name: name.to_owned(),
        path,
        redirected: alt,
        reads_redirect,
        binds,
    })
}

/// Native config layout (`NativeConfigLayout`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeConfigLayout {
    pub format: String,
    pub script: String,
    pub files: Vec<NativeConfigFile>,
    pub directory: String,
    pub fallbacks: Vec<String>,
    pub screenshots: ScreenshotNaming,
}

/// Native config product (`NativeConfigProduct`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeConfigProduct {
    pub family: String,
    pub edition: String,
    pub content_directory: String,
    pub loose_root: Option<String>,
}

fn join(base: &str, part: &str) -> String {
    if part.is_empty() {
        base.to_owned()
    } else {
        format!("{base}/{part}")
    }
}

fn dirname(path: &str) -> String {
    match path.rfind('/') {
        Some(index) => path[..index].to_owned(),
        None => ".".to_owned(),
    }
}

fn basename(path: &str) -> String {
    match path.rfind('/') {
        Some(index) => path[index + 1..].to_owned(),
        None => path.to_owned(),
    }
}

/// `nativeConfigLayout` in `settings/native-config.ts`.
pub fn native_config_layout(
    product: &NativeConfigProduct,
    home: &str,
    redirect: Option<&str>,
    reads_redirect: bool,
) -> Option<NativeConfigLayout> {
    let rerelease = product.edition == "rerelease";
    let exclusive = redirect.is_some() && reads_redirect;
    let classic = |name: &str, format: &str| -> Option<NativeConfigLayout> {
        let alt = redirect.map(|base| join(&join(base, &product.content_directory), name));
        let real = if exclusive {
            None
        } else {
            product.loose_root.as_ref().map(|root| join(root, name))
        };
        let file = placed(name, real, alt.clone(), true, reads_redirect)?;
        let directory = dirname(file.redirected.as_deref().unwrap_or(&file.path));
        let fallbacks = if dirname(&file.path) == directory {
            Vec::new()
        } else {
            vec![dirname(&file.path)]
        };
        Some(NativeConfigLayout {
            format: format.to_owned(),
            script: name.to_owned(),
            files: vec![file],
            directory,
            fallbacks,
            screenshots: screenshot_naming(&product.family),
        })
    };
    if product.family == "q3" {
        return classic("q3config.cfg", "quake3");
    }
    if !rerelease {
        return classic("config.cfg", if product.family == "q1" { "quake" } else { "quake2" });
    }
    let real = if exclusive {
        None
    } else {
        nightdive_saved_games_root(&product.family, home)
    };
    let alt = redirect.map(|base| {
        join(
            &join(base, "Saved Games/Nightdive Studios"),
            if product.family == "q1" { "Quake" } else { "Quake II" },
        )
    });
    if real.is_none() && alt.is_none() {
        return None;
    }
    let mut files = Vec::new();
    let mut at = |name: &str, directory: Option<&str>, binds: bool| {
        let file = placed(
            name,
            real.as_ref().map(|base| join(&join(base, directory.unwrap_or("")), name)),
            alt.as_ref().map(|base| join(&join(base, directory.unwrap_or("")), name)),
            binds,
            reads_redirect,
        );
        if let Some(file) = file {
            files.push(file);
        }
    };
    if product.family == "q1" {
        at("kexengine.cfg", None, true);
    } else {
        at("kexengine.cfg", None, false);
        at("system.cfg", None, false);
        at("settings.cfg", Some(&basename(&product.content_directory)), false);
        at("keybinds.cfg", Some(&basename(&product.content_directory)), true);
    }
    let directory = alt.clone().or(real.clone())?;
    Some(NativeConfigLayout {
        format: (if product.family == "q1" { "kex-quake" } else { "kex-quake2" }).to_owned(),
        script: "config.cfg".to_owned(),
        files,
        fallbacks: if alt.is_some() && real.is_some() {
            vec![real.unwrap()]
        } else {
            Vec::new()
        },
        directory,
        screenshots: screenshot_naming(&product.family),
    })
}

/// One parsed cvar line (`CvarLine`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CvarLine {
    pub keyword: String,
    pub name: String,
    pub value: String,
}

/// `cvarLine` in `settings/native-config.ts`: optional
/// `seta|setu|sets|set` keyword, name, then a quoted value.
pub fn cvar_line(line: &str) -> Option<CvarLine> {
    let line = line.trim();
    let (keyword, rest) = parse_keyword_keyword(line);
    let Some((name, value)) = split_cvar_name_value(rest) else {
        return None;
    };
    if keyword.is_empty()
        && ["bind", "unbind", "unbindall", "exec", "alias", "echo"]
            .iter()
            .any(|word| name.eq_ignore_ascii_case(word))
    {
        return None;
    }
    Some(CvarLine {
        keyword,
        name,
        value,
    })
}

fn parse_keyword_keyword(line: &str) -> (String, &str) {
    for word in ["seta", "setu", "sets", "set"] {
        if line.len() > word.len() && line[..word.len()].eq_ignore_ascii_case(word) {
            let after = &line[word.len()..];
            if after.starts_with([' ', '\t']) {
                return (word.to_lowercase(), after.trim_start());
            }
        }
    }
    (String::new(), line)
}

fn split_cvar_name_value(rest: &str) -> Option<(String, String)> {
    let open = rest.find('"')?;
    let close = rest.rfind('"')?;
    if close <= open {
        return None;
    }
    let name = rest[..open].trim();
    if name.is_empty() || name.contains(|c: char| c.is_whitespace()) {
        return None;
    }
    Some((name.to_owned(), rest[open + 1..close].to_owned()))
}

/// `bindLine` in `settings/native-config.ts`: `bind <key> <command>`,
/// each optionally quoted.
pub fn bind_line(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    if trimmed.len() <= 5
        || (!trimmed[..5].eq_ignore_ascii_case("bind ")
            && !trimmed[..5].eq_ignore_ascii_case("bind\t"))
    {
        return None;
    }
    let tokens = split_bind_tokens(trimmed[4..].trim_start())?;
    match tokens.as_slice() {
        [key, command] => Some((key.clone(), command.clone())),
        _ => None,
    }
}

fn split_bind_tokens(line: &str) -> Option<Vec<String>> {
    let mut tokens = Vec::new();
    let mut chars = line.chars().peekable();
    for _ in 0..2 {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        if chars.peek()? == &'"' {
            chars.next();
            let mut token = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                token.push(c);
            }
            tokens.push(token);
        } else {
            let mut token = String::new();
            for c in chars.by_ref() {
                if c.is_whitespace() {
                    break;
                }
                token.push(c);
            }
            if token.is_empty() {
                return None;
            }
            tokens.push(token);
        }
    }
    if chars.any(|c| !c.is_whitespace()) {
        return None;
    }
    Some(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_names() {
        assert_eq!(screenshot_naming("q1").digits, 2);
        assert_eq!(screenshot_naming("q3").directory, "screenshots");
        assert_eq!(screenshot_naming("q3").prefix, "shot");
    }

    #[test]
    fn shippable_layout() {
        let product = NativeConfigProduct {
            family: "q1".to_owned(),
            edition: "classic".to_owned(),
            content_directory: "id1".to_owned(),
            loose_root: Some("/games/quake".to_owned()),
        };
        let layout = native_config_layout(&product, "/home/u", None, true).unwrap();
        assert_eq!(layout.format, "quake");
        assert_eq!(layout.script, "config.cfg");
        assert_eq!(layout.files.len(), 1);
        assert_eq!(layout.directory, "/games/quake");
    }

    #[test]
    fn cvar_and_bind_lines() {
        assert_eq!(
            cvar_line("seta  vid_mode_x  \"640\""),
            Some(CvarLine {
                keyword: "seta".to_owned(),
                name: "vid_mode_x".to_owned(),
                value: "640".to_owned(),
            })
        );
        assert_eq!(cvar_line("bind mouse1 +attack"), None);
        assert_eq!(
            bind_line("bind \"mouse1\" \"+attack\""),
            Some(("mouse1".to_owned(), "+attack".to_owned()))
        );
        assert_eq!(bind_line("bind mouse1 +attack extra"), None);
    }
}
