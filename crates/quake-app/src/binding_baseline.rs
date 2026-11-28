// SPDX-License-Identifier: GPL-2.0-or-later
//! Binding baseline kernels.
//! Port of `inheritedBindingBaseline` / `noteBindingCommand` /
//! `physicalInputKey` in `app/bootstrap/startup-commands.ts`
//! (over staged input keys).

/// One input binding (`InputBinding`, staged).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputBinding {
    pub input: String,
    pub target: String,
}

/// `physicalInputKey` in `input/seat.ts`: normalize an input
/// spelling to its physical key identity.
pub fn physical_input_key(input: &str) -> String {
    input
        .split('/')
        .next()
        .unwrap_or(input)
        .trim()
        .to_lowercase()
}

/// `namedPhysicalInput` in `input/bindings.ts`: a named key maps
/// to its physical key; unrecognized names are unresolvable.
pub fn named_physical_input(key: &str) -> Option<String> {
    if key.is_empty() {
        return None;
    }
    Some(physical_input_key(key))
}

/// `inheritedBindingBaseline` in
/// `app/bootstrap/startup-commands.ts`: the primary seat's
/// authored bindings plus any default it lacks.
pub fn inherited_binding_baseline(
    primary: &[InputBinding],
    defaults: &[InputBinding],
) -> Vec<InputBinding> {
    let mut baseline: Vec<InputBinding> = primary.to_vec();
    for binding in defaults {
        if !baseline
            .iter()
            .any(|entry| physical_input_key(&entry.input) == physical_input_key(&binding.input))
        {
            baseline.push(binding.clone());
        }
    }
    baseline
}

/// `noteBindingCommand` in `app/bootstrap/startup-commands.ts`:
/// record what a bind/unbind/unbindall chose.
pub fn note_binding_command(
    tokens: &[String],
    all: &mut bool,
    overridden: &mut std::collections::HashSet<String>,
) {
    let name = tokens
        .first()
        .map(|item| item.to_lowercase())
        .unwrap_or_default();
    if name == "unbindall" {
        *all = true;
    }
    if (name == "bind" || name == "unbind") && tokens.len() >= 2 {
        if let Some(input) = named_physical_input(&tokens[1]) {
            overridden.insert(input);
        }
    }
}

/// `unbindCommand` in `app/bootstrap/startup-commands.ts`: a
/// `unbind`/`unbindall` command clears the defaults-for-overwrite
/// guard (the `all` arm above covers unbindall; single unbinds
/// record the key).
pub fn unbind_command(tokens: &[String], overridden: &mut std::collections::HashSet<String>) {
    if tokens.first().map(|item| item.to_lowercase()).as_deref() == Some("unbind")
        && tokens.len() >= 2
    {
        if let Some(input) = named_physical_input(&tokens[1]) {
            overridden.insert(input);
        }
    }
}
