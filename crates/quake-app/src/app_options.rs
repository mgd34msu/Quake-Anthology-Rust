// SPDX-License-Identifier: GPL-2.0-or-later
//! Application option kernels.
//! Port of `validateFieldOfView` in
//! `app/bootstrap/shared-setting-cvars.ts` and the default
//! `ApplicationOptions` shape + `parseApplicationCommand` head in
//! `app/bootstrap/options.ts` (argv policy parsing stays with the
//! CLI host).

/// `validateFieldOfView` in
/// `app/bootstrap/shared-setting-cvars.ts`.
pub fn validate_field_of_view(text: &str) -> Option<String> {
    let numeric = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '+' || c == '-');
    let invalid = || Some("Field of view must be between 60 and 160 degrees".to_owned());
    if !numeric {
        return invalid();
    }
    let Ok(value) = text.parse::<f64>() else {
        return invalid();
    };
    if !value.is_finite() || !(60.0..=160.0).contains(&value) {
        invalid()
    } else {
        None
    }
}

/// Application render/request options (`ApplicationOptions`,
/// staged defaults from `app/bootstrap/options.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationOptions {
    pub corpus_root: String,
    pub product: String,
    pub map: String,
    pub movement: String,
    pub character: String,
    pub character_model: String,
    pub renderer: String,
    pub renderer_selection: String,
    pub gamma: f64,
    pub dedicated: bool,
    pub width: i64,
    pub height: i64,
    pub seats: i64,
    pub skill: i64,
    pub mode: String,
    pub seed: i64,
    pub frame_limit: Option<i64>,
}

impl Default for ApplicationOptions {
    fn default() -> Self {
        Self {
            corpus_root: String::new(),
            product: "q2-classic-baseq2".to_owned(),
            map: "maps/base1.bsp".to_owned(),
            movement: "q1".to_owned(),
            character: "q3".to_owned(),
            character_model: "sarge".to_owned(),
            renderer: "gl".to_owned(),
            renderer_selection: "default".to_owned(),
            gamma: 1.0,
            dedicated: false,
            width: 960,
            height: 600,
            seats: 1,
            skill: 1,
            mode: "singleplayer".to_owned(),
            seed: 1,
            frame_limit: None,
        }
    }
}

/// Application command kind (`ApplicationCommand`).
#[derive(Clone, Debug, PartialEq)]
pub enum ApplicationCommand {
    WeaponBehavior,
    Run(ApplicationOptions),
}

/// `parseApplicationCommand` head in `app/bootstrap/options.ts`:
/// the weapon-behavior tool detour + the run defaults.
pub fn parse_application_command(argv: &[String]) -> ApplicationCommand {
    if argv.first().map(|value| value.as_str()) == Some("weapon-behavior") {
        return ApplicationCommand::WeaponBehavior;
    }
    ApplicationCommand::Run(ApplicationOptions::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fov() {
        assert_eq!(validate_field_of_view("90"), None);
        assert_eq!(validate_field_of_view("59.9"), Some("Field of view must be between 60 and 160 degrees".to_owned()));
        assert!(validate_field_of_view("abc").is_some());
        // Regression: non-numeric input previously returned None
        // (no error) instead of the range message.
        assert_eq!(
            validate_field_of_view("x"),
            Some("Field of view must be between 60 and 160 degrees".to_owned())
        );
        assert_eq!(
            validate_field_of_view(""),
            Some("Field of view must be between 60 and 160 degrees".to_owned())
        );
    }

    #[test]
    fn command_defaults() {
        assert_eq!(
            parse_application_command(&["weapon-behavior".to_owned()]),
            ApplicationCommand::WeaponBehavior
        );
        match parse_application_command(&[]) {
            ApplicationCommand::Run(options) => {
                assert_eq!(options.product, "q2-classic-baseq2");
                assert_eq!(options.width, 960);
                assert_eq!(options.gamma, 1.0);
            }
            _ => panic!("expected run defaults"),
        }
    }
}
