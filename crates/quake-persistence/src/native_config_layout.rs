// SPDX-License-Identifier: GPL-2.0-or-later
//! Native config file layout + cvar/bind line parsers + file IO.
//! Port of `src/settings/native-config.ts`: `nativeConfigLayout`,
//! `screenshotNaming`, `cvarLine`, `bindLine`, plus the
//! `absorbSession` / `NativeConfig` live layer (snapshot, read
//! script, layered merge, archive filtering) and the synchronous
//! file IO (`readNative`/`readFrom`, `writeAtomic` via
//! `quake_core::settings_store::write_atomic_file`, and
//! `recordWritten` via `GameLayers::record_written`). The pure
//! kernels operate on already-read file texts; the IO section
//! below reads/writes them from disk.

use quake_core::setting_declarations::LayerFormat;
use quake_core::setting_layers::{same_value, EffectiveSet, LayerBind};
use quake_core::setting_spellings::{file_cvars, setting_for, spelling_in, to_canonical};
use quake_core::settings_store::{GameLayers, LayerSnapshot};
use std::collections::{HashMap, HashSet};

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

// ---------------------------------------------------------------------------
// `absorbSession` live layer (`settings/native-config.ts`).
// ---------------------------------------------------------------------------

/// `NativeBindings` in `settings/native-config.ts`.
pub type NativeBindings = Vec<(String, String)>;

/// Result of `absorbSession`: the full effective set to write.
/// `cvars` is `None` exactly when the input was `null`.
#[derive(Clone, Debug, PartialEq)]
pub struct AbsorbedSession {
    pub bindings: NativeBindings,
    pub cvars: Option<Vec<String>>,
}

/// String format to [`LayerFormat`] (layout `format` spelling).
pub fn layer_format(format: &str) -> Option<LayerFormat> {
    match format {
        "quake" => Some(LayerFormat::Quake),
        "quake2" => Some(LayerFormat::Quake2),
        "quake3" => Some(LayerFormat::Quake3),
        "kex-quake" => Some(LayerFormat::KexQuake),
        "kex-quake2" => Some(LayerFormat::KexQuake2),
        _ => None,
    }
}

/// `absorbSession` in `settings/native-config.ts`: canonicalizes
/// the session's archived cvar lines (reset-preferred dedup),
/// absorbs them plus the bindings into `layers`, and answers the
/// full effective set in native spelling (unchanged default binds
/// stay, cancelled binds leave, unspelled cvar lines pass through).
pub fn absorb_session(
    layers: &mut GameLayers,
    format: &str,
    bindings: &[(String, String)],
    cvars: Option<&[String]>,
    reset_value: &dyn Fn(&str) -> Option<String>,
) -> Result<AbsorbedSession, String> {
    if !layers.is_ready() {
        return Err("Settings layers were not read before they were written".to_string());
    }
    let layer_format = layer_format(format)
        .ok_or_else(|| format!("Unknown native config format {format}"))?;
    let mut current: HashMap<String, String> = HashMap::new();
    for command in cvars.unwrap_or(&[]) {
        let parsed = cvar_line(command);
        let Some(parsed) = parsed else { continue };
        let Some(found) = setting_for(&parsed.name) else { continue };
        if spelling_in(layer_format, found.setting.canonical).is_none() {
            continue;
        }
        let Some((canonical, value)) = to_canonical(&parsed.name, &parsed.value) else { continue };
        let reset = reset_value(&canonical);
        let kept = current.get(&canonical);
        if kept.is_none() || reset.as_ref().is_some_and(|reset| same_value(kept.unwrap(), reset)) {
            current.insert(canonical, value);
        }
    }
    let effective = layers.absorb(bindings, &current, reset_value)?;
    let cancelled: HashSet<String> = effective
        .unbound
        .iter()
        .map(|bind| bind.key.to_lowercase())
        .collect();
    let mut written: HashMap<String, (String, String)> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for (key, command) in bindings {
        if cancelled.contains(&key.to_lowercase()) {
            continue;
        }
        let lower = key.to_lowercase();
        if !written.contains_key(&lower) {
            order.push(lower.clone());
        }
        written.insert(lower, (key.clone(), command.clone()));
    }
    for bind in &effective.binds {
        if let Some(command) = &bind.command {
            let lower = bind.key.to_lowercase();
            if !written.contains_key(&lower) {
                order.push(lower.clone());
            }
            written.insert(lower, (bind.key.clone(), command.clone()));
        }
    }
    let written_bindings: NativeBindings = order
        .into_iter()
        .filter_map(|lower| written.remove(&lower))
        .collect();
    let Some(cvar_lines) = cvars else {
        return Ok(AbsorbedSession {
            bindings: written_bindings,
            cvars: None,
        });
    };
    let mut values: HashMap<String, String> = current.clone();
    for (name, value) in &effective.cvars {
        values.insert(name.clone(), value.clone());
    }
    let wanted = file_cvars(layer_format, &values);
    let mut lines: Vec<String> = cvar_lines
        .iter()
        .filter(|command| {
            let parsed = cvar_line(command);
            match parsed {
                None => true,
                Some(parsed) => match setting_for(&parsed.name) {
                    None => true,
                    Some(found) => spelling_in(layer_format, found.setting.canonical).is_none(),
                },
            }
        })
        .cloned()
        .collect();
    let present: HashSet<String> = lines
        .iter()
        .filter_map(|command| cvar_line(command))
        .map(|parsed| parsed.name.to_lowercase())
        .collect();
    for (lower, (name, value)) in &wanted {
        if !present.contains(lower) {
            lines.push(format!(
                "{}{} \"{}\"",
                quake_core::native_config_lines::default_keyword(format),
                name,
                value
            ));
        }
    }
    Ok(AbsorbedSession {
        bindings: written_bindings,
        cvars: Some(lines),
    })
}

// ---------------------------------------------------------------------------
// `NativeConfig` live layer (`settings/native-config.ts`).
// File IO (`readNative`, `writeAtomic`) stays caller-provided;
// these operate on already-read `file_texts` aligned with
// `layout.files` (`None` = missing file).
// ---------------------------------------------------------------------------

/// `translateBind` in `settings/native-config.ts` (kex-quake only).
pub fn translate_bind(format: &str, bind: (String, String)) -> Option<(String, String)> {
    if format != "kex-quake" {
        return Some(bind);
    }
    crate::kex_spellings::kex_translate_bind(&bind.0, &bind.1)
}

/// `writtenBind` in `settings/native-config.ts`.
pub fn written_bind(format: &str, key: &str, command: &str) -> String {
    if format == "kex-quake" {
        crate::kex_spellings::kex_written_bind(key, command)
    } else {
        format!(
            "bind {} \"{}\"",
            crate::kex_spellings::written_key(format, key),
            command
        )
    }
}

/// `snapshot()` in `settings/native-config.ts`: binds translated
/// to this engine's keys, cvars canonicalized with the format's
/// spelling gate.
pub fn native_snapshot(layout: &NativeConfigLayout, file_texts: &[Option<String>]) -> LayerSnapshot {
    let layer_format = layer_format(&layout.format);
    let mut binds: HashMap<String, LayerBind> = HashMap::new();
    let mut cvars: HashMap<String, String> = HashMap::new();
    for (index, file) in layout.files.iter().enumerate() {
        let Some(Some(text)) = file_texts.get(index).map(Option::as_ref) else {
            continue;
        };
        for line in quake_core::native_config_lines::config_lines(text) {
            if let Some(bind) = bind_line(&line) {
                if let Some(translated) = translate_bind(&layout.format, bind) {
                    binds.insert(
                        translated.0.to_lowercase(),
                        LayerBind {
                            key: translated.0.clone(),
                            command: Some(translated.1.clone()),
                        },
                    );
                }
                continue;
            }
            if let Some(parsed) = cvar_line(&line) {
                if let Some((canonical, value)) = to_canonical(&parsed.name, &parsed.value) {
                    if layer_format.is_none_or(|format| spelling_in(format, &canonical).is_some()) {
                        cvars.insert(canonical.clone(), value);
                    }
                }
            }
        }
    }
    LayerSnapshot { binds, cvars }
}

/// `readScript()` outcome in `settings/native-config.ts`: the
/// execute text plus the `loaded` / `hasBindings` gates.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeReadScript {
    pub script: Option<String>,
    pub loaded_files: usize,
    pub bound: bool,
    pub names: HashSet<String>,
}

/// `layered()` in `settings/native-config.ts`: file lines with the
/// effective binds/variables spliced in at the first-bind position.
pub fn native_layered(
    format: &str,
    out: &[String],
    bind_at: Option<usize>,
    variables: &[(usize, CvarLine)],
    effective: &EffectiveSet,
) -> Vec<String> {
    let layer_format = layer_format(format);
    let wanted: HashMap<String, (String, String)> = match layer_format {
        Some(format) => file_cvars(format, &effective.cvars),
        None => HashMap::new(),
    };
    let mut replaced: HashMap<usize, String> = HashMap::new();
    let mut emitted: HashSet<String> = HashSet::new();
    for (index, cvar) in variables {
        if let Some((name, value)) = wanted.get(&cvar.name.to_lowercase()) {
            emitted.insert(cvar.name.to_lowercase());
            let keyword = if cvar.keyword.is_empty() {
                let keyword = quake_core::native_config_lines::default_keyword(format);
                // `layered` keeps the line's own keyword; the
                // default only applies to appended lines below.
                let _ = keyword;
                "".to_string()
            } else {
                format!("{} ", cvar.keyword)
            };
            replaced.insert(*index, format!("{}{} \"{}\"", keyword, name, value));
        }
    }
    let binds: Vec<String> = effective
        .unbound
        .iter()
        .map(|bind| format!("unbind \"{}\"", bind.key))
        .chain(
            effective
                .binds
                .iter()
                .map(|bind| format!("bind \"{}\" \"{}\"", bind.key, bind.command.as_deref().unwrap_or(""))),
        )
        .collect();
    let mut merged: Vec<String> = Vec::new();
    if bind_at.is_none() {
        merged.extend(binds.iter().cloned());
    }
    for (index, line) in out.iter().enumerate() {
        if Some(index) == bind_at {
            merged.extend(binds.iter().cloned());
        }
        if bind_line(line).is_some() {
            continue;
        }
        merged.push(replaced.get(&index).cloned().unwrap_or_else(|| line.clone()));
    }
    for (lower, (name, value)) in &wanted {
        if !emitted.contains(lower) {
            merged.push(format!(
                "{}{} \"{}\"",
                quake_core::native_config_lines::default_keyword(format),
                name,
                value
            ));
        }
    }
    merged
}

/// `readScript()` in `settings/native-config.ts` over already-read
/// texts; `effective` is the layers' resolution (`None` = no layers).
pub fn native_read_script(
    layout: &NativeConfigLayout,
    file_texts: &[Option<String>],
    effective: Option<&EffectiveSet>,
) -> NativeReadScript {
    let mut loaded_files = 0usize;
    let mut names: HashSet<String> = HashSet::new();
    let mut bound = false;
    let mut out: Vec<String> = Vec::new();
    let mut bind_at: Option<usize> = None;
    let mut variables: Vec<(usize, CvarLine)> = Vec::new();
    for (index, _file) in layout.files.iter().enumerate() {
        let Some(Some(text)) = file_texts.get(index).map(Option::as_ref) else {
            continue;
        };
        let mut useful = false;
        for line in quake_core::native_config_lines::config_lines(text) {
            if let Some(bind) = bind_line(&line) {
                if let Some(translated) = translate_bind(&layout.format, bind) {
                    useful = true;
                    bound = true;
                    if bind_at.is_none() {
                        bind_at = Some(out.len());
                    }
                    out.push(format!("bind \"{}\" \"{}\"", translated.0, translated.1));
                    continue;
                } else {
                    continue;
                }
            }
            if let Some(parsed) = cvar_line(&line) {
                useful = true;
                names.insert(parsed.name.to_lowercase());
                variables.push((out.len(), parsed));
                out.push(line.trim().to_string());
            }
        }
        if useful {
            loaded_files += 1;
        }
    }
    if let Some(effective) = effective {
        let merged = native_layered(&layout.format, &out, bind_at, &variables, effective);
        if !effective.binds.is_empty() {
            bound = true;
        }
        return NativeReadScript {
            script: if merged.is_empty() {
                None
            } else {
                Some(format!("{}\n", merged.join("\n")))
            },
            loaded_files,
            bound,
            names,
        };
    }
    NativeReadScript {
        script: if loaded_files == 0 {
            None
        } else {
            Some(format!("{}\n", out.join("\n")))
        },
        loaded_files,
        bound,
        names,
    }
}

/// `readBindings()` in `settings/native-config.ts`.
pub fn native_read_bindings(
    layout: &NativeConfigLayout,
    file_texts: &[Option<String>],
    effective: Option<&EffectiveSet>,
) -> Option<NativeBindings> {
    let read = native_read_script(layout, file_texts, effective);
    let script = read.script?;
    if !read.bound {
        return None;
    }
    let mut pairs: NativeBindings = Vec::new();
    for line in quake_core::native_config_lines::config_lines(&script) {
        if let Some(bind) = bind_line(&line) {
            pairs.push(bind);
        }
    }
    Some(pairs)
}

/// Whether the native files suppress a seat profile's saved binds.
pub fn suppresses_profile_bindings(format: &str, loaded_files: usize, bound: bool) -> bool {
    if format == "kex-quake" || format == "kex-quake2" {
        bound
    } else {
        loaded_files > 0
    }
}

/// `NativeConfig` live layer (`settings/native-config.ts` class).
/// Stateful wrapper over the free kernels; file IO stays caller-provided
/// via `file_texts` aligned with `layout.files` (`None` = missing).
pub struct NativeConfig {
    pub layout: NativeConfigLayout,
    pub layers: Option<GameLayers>,
    pub loaded_files: usize,
    pub names: HashSet<String>,
    pub bound: bool,
}

impl NativeConfig {
    pub fn new(layout: NativeConfigLayout, layers: Option<GameLayers>) -> Self {
        Self { layout, layers, loaded_files: 0, names: HashSet::new(), bound: false }
    }
    /// `loaded` in `settings/native-config.ts`.
    pub fn loaded(&self) -> bool { self.loaded_files > 0 }
    /// `hasBindings` in `settings/native-config.ts`.
    pub fn has_bindings(&self) -> bool { self.bound }
    /// `snapshot()` in `settings/native-config.ts`.
    pub fn snapshot(&self, file_texts: &[Option<String>]) -> LayerSnapshot {
        native_snapshot(&self.layout, file_texts)
    }
    /// `readScript()` in `settings/native-config.ts` (stateful gate update).
    pub fn read_script(&mut self, file_texts: &[Option<String>], effective: Option<&EffectiveSet>) -> NativeReadScript {
        let read = native_read_script(&self.layout, file_texts, effective);
        self.loaded_files = read.loaded_files;
        self.names = read.names.clone();
        self.bound = read.bound;
        read
    }
    /// `readBindings()` in `settings/native-config.ts`.
    pub fn read_bindings(&mut self, file_texts: &[Option<String>], effective: Option<&EffectiveSet>) -> Option<NativeBindings> {
        let read = self.read_script(file_texts, effective);
        let script = read.script?;
        if !read.bound { return None; }
        let mut pairs: NativeBindings = Vec::new();
        for line in quake_core::native_config_lines::config_lines(&script) {
            if let Some(bind) = bind_line(&line) { pairs.push(bind); }
        }
        Some(pairs)
    }
    /// `filterArchive<T>` in `settings/native-config.ts`.
    pub fn filter_archive<'a, T>(&self, entries: &'a [T], name_of: impl Fn(&T) -> &str) -> Vec<&'a T> {
        filter_archive_names(entries, self.loaded_files, &self.layout.format.clone(), &self.names, name_of)
    }
    /// `suppressesProfileBindings()` in `settings/native-config.ts`.
    pub fn suppresses_profile_bindings(&self) -> bool {
        suppresses_profile_bindings(&self.layout.format, self.loaded_files, self.bound)
    }
    /// `translateBind` helper (kex-quake only).
    pub fn translate_bind(&self, bind: (String, String)) -> Option<(String, String)> {
        translate_bind(&self.layout.format, bind)
    }
    /// `writtenBind` helper.
    pub fn written_bind(&self, key: &str, command: &str) -> String {
        written_bind(&self.layout.format, key, command)
    }
    /// Reads every layout file from disk (`readNative` per file).
    pub fn read_texts(&self) -> Result<Vec<Option<String>>, std::io::Error> {
        read_native_texts(&self.layout)
    }
    /// Records the current file snapshot into the layers
    /// (`recordWritten` in `settings/layers.ts`).
    pub fn record_written_from(&mut self, file_texts: &[Option<String>]) -> Result<(), String> {
        match self.layers.as_mut() {
            Some(layers) => record_written(layers, &self.layout, file_texts),
            None => Ok(()),
        }
    }
    /// Records a fresh on-disk snapshot (`snapshot` + `recordWritten`).
    pub fn record_written(&mut self) -> Result<(), String> {
        let texts = self
            .read_texts()
            .map_err(|error| format!("Native config read failed: {error}"))?;
        self.record_written_from(&texts)
    }
}

// ---------------------------------------------------------------------------
// File IO (`readNative`, `writeAtomic`, `recordWritten`).
// ---------------------------------------------------------------------------

/// `readFrom` in `settings/native-config.ts`: bytes as latin1 text;
/// missing files (`ENOENT`/`ENOTDIR`) read as absent.
pub fn read_from(path: &str) -> Result<Option<String>, std::io::Error> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes.iter().map(|byte| *byte as char).collect())),
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                || error.raw_os_error() == Some(20) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// `readNative` in `settings/native-config.ts`: a redirected file
/// is read from its redirect first (when reads prefer it), so what
/// a run wrote is what it reads back.
pub fn read_native_file(file: &NativeConfigFile) -> Result<Option<String>, std::io::Error> {
    if let Some(redirected) = &file.redirected {
        if file.reads_redirect {
            if let Some(text) = read_from(redirected)? {
                return Ok(Some(text));
            }
        }
    }
    read_from(&file.path)
}

/// Reads every layout file from disk (`readNative` per file).
pub fn read_native_texts(
    layout: &NativeConfigLayout,
) -> Result<Vec<Option<String>>, std::io::Error> {
    layout.files.iter().map(read_native_file).collect()
}

/// `writeAtomic` in `core/files/atomic.ts` (via
/// `quake_core::settings_store::write_atomic_file`).
pub fn write_atomic_text(path: &str, contents: &str) -> std::io::Result<()> {
    quake_core::settings_store::write_atomic_file(
        std::path::Path::new(path),
        contents.as_bytes(),
    )
}

/// `recordWritten` in `settings/layers.ts`: snapshots the files
/// and persists the snapshot into the layers.
pub fn record_written(
    layers: &mut GameLayers,
    layout: &NativeConfigLayout,
    file_texts: &[Option<String>],
) -> Result<(), String> {
    let snapshot = native_snapshot(layout, file_texts);
    layers.record_written(&snapshot)
}

// ---------------------------------------------------------------------------
// Write-side kernels (`writeFiles`, `writeBindings`, `merge` in
// `settings/native-config.ts`). Pure text assembly over `file_texts`
// aligned with `layout.files` (`None` = missing file); disk IO stays
// in `write_texts_to_disk` below. Callers pass the already-absorbed
// bindings/cvars (`absorb_session` when layers are present).
// ---------------------------------------------------------------------------

/// Write target for a layout file (`redirected ?? path`).
pub fn write_target(file: &NativeConfigFile) -> &str {
    file.redirected.as_deref().unwrap_or(&file.path)
}

/// Header for a classic write (`writeFiles` / `writeBindings`).
fn write_header(format: &str) -> Vec<String> {
    if format == "quake" {
        Vec::new()
    } else {
        vec!["// generated by quake, do not modify".to_string()]
    }
}

/// `writeFiles` classic text arm (`settings/native-config.ts`):
/// header, then every binding in native spelling, then cvars.
pub fn classic_write_text(
    format: &str,
    bindings: &[(String, String)],
    cvars: &[String],
) -> String {
    let mut lines = write_header(format);
    lines.extend(bindings.iter().map(|(key, command)| written_bind(format, key, command)));
    lines.extend(cvars.iter().cloned());
    format!("{}\n", lines.join("\n"))
}

/// `unbindall` line test (`writeBindings` kept filter).
fn is_unbindall_line(line: &str) -> bool {
    let trimmed = line.trim();
    let lower = trimmed.to_lowercase();
    lower == "unbindall"
}

/// Generated-header test (`writeBindings` kept filter).
fn is_generated_header_line(line: &str) -> bool {
    line.trim().to_lowercase().starts_with("// generated by quake")
}

/// `writeBindings` classic text arm: header + binds + every existing
/// line that is not a bind/unbindall/generated header.
pub fn classic_write_bindings_text(
    format: &str,
    bindings: &[(String, String)],
    existing: &str,
) -> String {
    let kept: Vec<String> = quake_core::native_config_lines::config_lines(existing)
        .into_iter()
        .filter(|line| {
            bind_line(line).is_none()
                && !is_unbindall_line(line)
                && !is_generated_header_line(line)
        })
        .collect();
    let mut lines = write_header(format);
    lines.extend(bindings.iter().map(|(key, command)| written_bind(format, key, command)));
    lines.extend(kept);
    format!("{}\n", lines.join("\n"))
}

/// Engine-owned bind test for `merge`: kex-quake star commands with
/// no `KEX_COMMANDS` translation are kept in place.
fn is_engine_owned_kex_bind(format: &str, command: &str) -> bool {
    format == "kex-quake"
        && command.starts_with('*')
        && crate::kex_spellings::kex_command(command).is_none()
}

/// `merge` shared state: the wanted cvars and the still-missing set.
#[derive(Clone, Debug, Default)]
pub struct NativeMergeState {
    wanted: std::collections::HashMap<String, CvarLine>,
    missing: std::collections::HashMap<String, CvarLine>,
}

impl NativeMergeState {
    /// Builds the wanted set from archive commands (`cvarLine` each).
    pub fn new(cvars: Option<&[String]>) -> Self {
        let mut wanted: std::collections::HashMap<String, CvarLine> = std::collections::HashMap::new();
        for command in cvars.unwrap_or(&[]) {
            if let Some(parsed) = cvar_line(command) {
                wanted.insert(parsed.name.to_lowercase(), parsed);
            }
        }
        let missing = wanted.clone();
        Self { wanted, missing }
    }
}

/// One `merge` file step. Returns the new text, or `None` when the
/// file is skipped (nothing to write). `index` is the layout order
/// (`index == 0` is where missing variables land).
pub fn merge_file_text(
    state: &mut NativeMergeState,
    format: &str,
    file: &NativeConfigFile,
    existing: Option<&str>,
    bindings: &[(String, String)],
    cvars_is_none: bool,
    layers_present: bool,
    index: usize,
) -> Option<String> {
    if (existing.is_none() && !file.binds && index != 0) || (cvars_is_none && !file.binds) {
        return None;
    }
    let crlf = existing.is_some_and(|text| text.contains("\r\n"));
    let bind_lines: Vec<String> = if file.binds {
        bindings
            .iter()
            .map(|(key, command)| written_bind(format, key, command))
            .collect()
    } else {
        Vec::new()
    };
    let mut output: Vec<String> = Vec::new();
    let mut bound_here = false;
    if let Some(text) = existing {
        for line in quake_core::native_config_lines::config_lines(text) {
            if let Some((_, command)) = bind_line(&line) {
                if file.binds {
                    if is_engine_owned_kex_bind(format, &command) {
                        output.push(line);
                    } else if !bound_here {
                        bound_here = true;
                        output.extend(bind_lines.iter().cloned());
                    }
                    continue;
                }
            }
            if let Some(parsed) = cvar_line(&line) {
                if let Some(next) = state.wanted.get(&parsed.name.to_lowercase()) {
                    state.missing.remove(&parsed.name.to_lowercase());
                    let keyword = if parsed.keyword.is_empty() {
                        String::new()
                    } else {
                        format!("{} ", parsed.keyword)
                    };
                    output.push(format!("{}{} \"{}\"", keyword, parsed.name, next.value));
                    continue;
                }
            }
            output.push(line);
        }
    }
    if file.binds && !bound_here {
        output.splice(0..0, bind_lines.iter().cloned());
    }
    if index == 0 && layers_present {
        let keyword = quake_core::native_config_lines::default_keyword(format);
        for cvar in state.missing.values() {
            if setting_for(&cvar.name).is_some() {
                output.push(format!("{}{} \"{}\"", keyword, cvar.name, cvar.value));
            }
        }
    }
    if existing.is_none() && output.is_empty() {
        return None;
    }
    let separator = if crlf { "\r\n" } else { "\n" };
    Some(format!("{}{}", output.join(separator), separator))
}

/// `merge` over every layout file. Aligns with `layout.files`;
/// `None` entries are skipped files. `cvars: None` is the
/// `writeBindings` leg (binds-file-only merge).
pub fn merge_texts(
    layout: &NativeConfigLayout,
    file_texts: &[Option<String>],
    bindings: &[(String, String)],
    cvars: Option<&[String]>,
    layers_present: bool,
) -> Vec<Option<String>> {
    let mut state = NativeMergeState::new(cvars);
    layout
        .files
        .iter()
        .enumerate()
        .map(|(index, file)| {
            let existing = file_texts.get(index).and_then(Option::as_deref);
            merge_file_text(
                &mut state,
                &layout.format,
                file,
                existing,
                bindings,
                cvars.is_none(),
                layers_present,
                index,
            )
        })
        .collect()
}

/// `writeFiles` dispatch: kex formats merge, classic formats write
/// the first file only. Texts align with `layout.files`.
pub fn native_write_texts(
    layout: &NativeConfigLayout,
    file_texts: &[Option<String>],
    bindings: &[(String, String)],
    cvars: &[String],
    layers_present: bool,
) -> Vec<Option<String>> {
    if layout.format == "kex-quake" || layout.format == "kex-quake2" {
        return merge_texts(layout, file_texts, bindings, Some(cvars), layers_present);
    }
    layout
        .files
        .iter()
        .enumerate()
        .map(|(index, _)| {
            if index == 0 {
                Some(classic_write_text(&layout.format, bindings, cvars))
            } else {
                None
            }
        })
        .collect()
}

/// `writeBindings` dispatch: kex formats merge with `null` cvars,
/// classic formats rewrite the first file keeping non-bind lines.
pub fn native_write_bindings_texts(
    layout: &NativeConfigLayout,
    file_texts: &[Option<String>],
    bindings: &[(String, String)],
    layers_present: bool,
) -> Vec<Option<String>> {
    if layout.format == "kex-quake" || layout.format == "kex-quake2" {
        return merge_texts(layout, file_texts, bindings, None, layers_present);
    }
    layout
        .files
        .iter()
        .enumerate()
        .map(|(index, _)| {
            if index == 0 {
                let existing = file_texts.get(0).and_then(Option::as_deref).unwrap_or("");
                Some(classic_write_bindings_text(&layout.format, bindings, existing))
            } else {
                None
            }
        })
        .collect()
}

/// Writes prepared texts to disk (`writeAtomic` per file).
/// `None` entries leave their file untouched.
pub fn write_texts_to_disk(
    layout: &NativeConfigLayout,
    texts: &[Option<String>],
) -> Result<(), std::io::Error> {
    for (index, file) in layout.files.iter().enumerate() {
        if let Some(Some(text)) = texts.get(index) {
            write_atomic_text(write_target(file), text)?;
        }
    }
    Ok(())
}

impl NativeConfig {
    /// `writeFiles` texts (`settings/native-config.ts`): kex merge
    /// or classic first-file write. Takes the absorbed set.
    pub fn write_texts(
        &self,
        file_texts: &[Option<String>],
        bindings: &[(String, String)],
        cvars: &[String],
    ) -> Vec<Option<String>> {
        native_write_texts(
            &self.layout,
            file_texts,
            bindings,
            cvars,
            self.layers.is_some(),
        )
    }

    /// `writeBindings` texts (binds only, keep the rest).
    pub fn write_bindings_texts(
        &self,
        file_texts: &[Option<String>],
        bindings: &[(String, String)],
    ) -> Vec<Option<String>> {
        native_write_bindings_texts(
            &self.layout,
            file_texts,
            bindings,
            self.layers.is_some(),
        )
    }

    /// Writes `writeFiles` texts to disk and records the fresh
    /// snapshot into the layers (`write` in TS).
    pub fn write_files(
        &mut self,
        file_texts: &[Option<String>],
        bindings: &[(String, String)],
        cvars: &[String],
    ) -> Result<(), String> {
        let texts = self.write_texts(file_texts, bindings, cvars);
        write_texts_to_disk(&self.layout, &texts)
            .map_err(|error| format!("Native config write failed: {error}"))?;
        self.record_written()
    }

    /// Writes `writeBindings` texts to disk and records the fresh
    /// snapshot into the layers (`writeBindings` in TS).
    pub fn write_bindings_files(
        &mut self,
        file_texts: &[Option<String>],
        bindings: &[(String, String)],
    ) -> Result<(), String> {
        let texts = self.write_bindings_texts(file_texts, bindings);
        write_texts_to_disk(&self.layout, &texts)
            .map_err(|error| format!("Native config write failed: {error}"))?;
        self.record_written()
    }
}

/// `filterArchive()` in `settings/native-config.ts`: classic games
/// answer everything from their own files; rerelease games leave
/// unknown names to the user store.
pub fn filter_archive_names<'a, T>(
    entries: &'a [T],
    loaded_files: usize,
    format: &str,
    names: &HashSet<String>,
    name_of: impl Fn(&T) -> &str,
) -> Vec<&'a T> {
    if loaded_files == 0 {
        return entries.iter().collect();
    }
    if format == "kex-quake" || format == "kex-quake2" {
        entries
            .iter()
            .filter(|entry| !names.contains(&name_of(entry).to_lowercase()))
            .collect()
    } else {
        Vec::new()
    }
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

    fn layout_fixture(format: &str) -> NativeConfigLayout {
        NativeConfigLayout {
            format: format.to_string(),
            script: "config.cfg".to_string(),
            files: vec![NativeConfigFile {
                name: "config.cfg".to_string(),
                path: "/game/config.cfg".to_string(),
                redirected: None,
                reads_redirect: false,
                binds: true,
            }],
            directory: "/game".to_string(),
            fallbacks: Vec::new(),
            screenshots: screenshot_naming("q1"),
        }
    }

    #[test]
    fn snapshot_and_read_script() {
        let layout = layout_fixture("quake3");
        let texts = vec![Some(
            "seta volume \"0.7\"\nbind mouse1 \"+attack\"\n".to_string(),
        )];
        let snapshot = native_snapshot(&layout, &texts);
        assert!(snapshot.binds.contains_key("mouse1"));
        assert!(snapshot.cvars.contains_key("volume"));
        let read = native_read_script(&layout, &texts, None);
        assert_eq!(read.loaded_files, 1);
        assert!(read.bound);
        assert!(read.names.contains("volume"));
        assert!(read.script.unwrap().contains("bind \"mouse1\""));
        let bindings = native_read_bindings(&layout, &texts, None).unwrap();
        assert_eq!(bindings, vec![("mouse1".to_string(), "+attack".to_string())]);
        // Missing files read as nothing.
        let empty = native_read_script(&layout, &[None], None);
        assert_eq!(empty.loaded_files, 0);
        assert!(empty.script.is_none());
        assert!(native_read_bindings(&layout, &[None], None).is_none());
        // KEX translation: star commands and key names land in ours.
        let kex = layout_fixture("kex-quake");
        let translated = translate_bind("kex-quake", ("mouse_left".to_string(), "*in_attack".to_string())).unwrap();
        assert_eq!(translated, ("mouse1".to_string(), "+attack".to_string()));
        assert_eq!(written_bind("kex-quake", "mouse1", "+attack"), "bind mouse_left \"*in_attack\"");
        assert_eq!(written_bind("quake3", "mouse1", "+attack"), "bind mouse1 \"+attack\"");
    }

    #[test]
    fn layered_merges_effective() {
        let layout = layout_fixture("quake3");
        let texts = vec![Some("seta volume \"0.5\"\n".to_string())];
        let mut effective = EffectiveSet::default();
        effective.cvars.insert("volume".to_string(), "0.9".to_string());
        effective.binds.push(LayerBind {
            key: "mouse1".to_string(),
            command: Some("+attack".to_string()),
        });
        let read = native_read_script(&layout, &texts, Some(&effective));
        let script = read.script.unwrap();
        assert!(script.contains("volume \"0.9\""), "script={script}");
        assert!(script.contains("bind \"mouse1\" \"+attack\""), "script={script}");
        assert!(suppresses_profile_bindings("quake3", 0, false) == false);
        assert!(suppresses_profile_bindings("quake3", 1, false));
        assert!(suppresses_profile_bindings("kex-quake", 1, true));
        assert!(!suppresses_profile_bindings("kex-quake", 1, false));
    }

    #[test]
    fn archive_filter_gates() {
        let entries = ["a", "b", "c"];
        let mut names = HashSet::new();
        names.insert("a".to_string());
        let filtered = filter_archive_names(&entries, 1, "kex-quake", &names, |entry| entry);
        assert_eq!(filtered, vec![&"b", &"c"]);
        // Classic games answer everything locally.
        assert!(filter_archive_names(&entries, 1, "quake3", &names, |entry| entry).is_empty());
        // Unloaded files filter nothing.
        assert_eq!(filter_archive_names(&entries, 0, "kex-quake", &names, |entry| entry).len(), 3);
    }

    #[test]
    fn absorb_session_answers_effective() {
        use std::path::PathBuf;
        let dir = std::env::temp_dir().join(format!("quake-native-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut layers = GameLayers::new(
            dir.clone(),
            quake_core::setting_declarations::LayerFormat::Quake3,
            "game-1",
        );
        // Reject absorb before the layers were read.
        let bindings = vec![("mouse1".to_string(), "+attack".to_string())];
        assert!(absorb_session(&mut layers, "quake3", &bindings, None, &|_| None).is_err());
        let snapshot = LayerSnapshot::default();
        layers.resolve(&snapshot).unwrap();
        let cvars = vec!["seta volume \"0.7\"".to_string()];
        let absorbed = absorb_session(&mut layers, "quake3", &bindings, Some(&cvars), &|_| None).unwrap();
        assert!(absorbed.bindings.iter().any(|(key, _)| key == "mouse1"));
        assert!(absorbed.cvars.unwrap().iter().any(|line| line.contains("volume")));
        // `null` cvars stay `null` (bindings still absorbed).
        let absorbed = absorb_session(&mut layers, "quake3", &bindings, None, &|_| None).unwrap();
        assert!(absorbed.cvars.is_none());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = PathBuf::from(dir);
    }
}
