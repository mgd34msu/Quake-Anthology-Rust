// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 character asset path kernels. Pure core of
//! `src/content/q3/foundation/assets.ts`: path generation, length caps,
//! and component validation.

/// Max path length for body skins.
pub const BODY_PATH_LIMIT: usize = 63;
/// Max path length for head files.
pub const HEAD_PATH_LIMIT: usize = 63;
/// Max path length for icon files.
pub const ICON_PATH_LIMIT: usize = 127;

/// Valid component: non-empty, not `.`/`..`, no NUL/slash/backslash.
pub fn valid_component(value: &str, star: bool) -> bool {
    let plain = if star && value.starts_with('*') {
        &value[1..]
    } else {
        value
    };
    !plain.is_empty()
        && plain != "."
        && plain != ".."
        && !plain.chars().any(|c| c == '\0' || c == '/' || c == '\\')
}

/// Body skin paths for one team folder prefix pass.
pub fn body_skin_paths(
    folder: &str,
    model: &str,
    prefix: &str,
    base: &str,
    skin: &str,
    team: &str,
    fallback_skin: Option<&str>,
) -> Vec<String> {
    let mut paths = vec![
        format!("models/players/{folder}{model}/{prefix}{base}_{skin}_{team}.skin"),
        format!(
            "models/players/{folder}{model}/{prefix}{base}_{}.skin",
            fallback_skin.unwrap_or(skin)
        ),
    ];
    for path in paths.iter_mut() {
        *path = path.chars().take(BODY_PATH_LIMIT).collect();
    }
    paths
}

/// Head-file request: folder/name/skin/prefix/base/team/extension.
pub struct HeadFileRequest<'a> {
    pub folder: &'a str,
    pub name: &'a str,
    pub head_skin: &'a str,
    pub prefix: &'a str,
    pub base: &'a str,
    pub team: &'a str,
    pub fallback_skin: Option<&'a str>,
    pub extension: &'a str,
    pub limit: usize,
}

/// Head file paths: skin/tga variants with folder and prefix passes.
pub fn head_file_paths(request: &HeadFileRequest) -> Vec<String> {
    let mut paths = vec![
        format!(
            "models/players/{}{}/{}/{}{base}_{team}.{ext}",
            request.folder,
            request.name,
            request.head_skin,
            request.prefix,
            base = request.base,
            team = request.team,
            ext = request.extension
        ),
        format!(
            "models/players/{}{}/{}{base}_{}.{ext}",
            request.folder,
            request.name,
            request.prefix,
            request.fallback_skin.unwrap_or(request.head_skin),
            base = request.base,
            ext = request.extension
        ),
    ];
    for path in paths.iter_mut() {
        *path = path.chars().take(request.limit).collect();
    }
    paths
}

/// Head model name: headModel or model, star-stripped.
pub fn head_name(head_model: &str, model: &str) -> String {
    let source = if head_model.is_empty() {
        model
    } else {
        head_model
    };
    source.strip_prefix('*').unwrap_or(source).to_string()
}

/// Default team backup: Pagans for blue, Stroggs otherwise.
pub fn default_team_name(blue: bool) -> &'static str {
    if blue {
        "Pagans/"
    } else {
        "Stroggs/"
    }
}

#[cfg(test)]
mod q3_assets_tests {
    use super::*;

    #[test]
    fn components() {
        assert!(valid_component("sarge", false));
        assert!(!valid_component("", false));
        assert!(!valid_component(".", false));
        assert!(!valid_component("..", false));
        assert!(!valid_component("a/b", false));
        assert!(!valid_component("a\\b", false));
        assert!(valid_component("*head", true));
        assert_eq!(head_name("", "sarge"), "sarge");
        assert_eq!(head_name("*male", "sarge"), "male");
        assert_eq!(default_team_name(true), "Pagans/");
        assert_eq!(default_team_name(false), "Stroggs/");
    }

    #[test]
    fn paths() {
        let body = body_skin_paths("", "sarge", "", "lower", "default", "default", None);
        assert_eq!(body[0], "models/players/sarge/lower_default_default.skin");
        assert_eq!(body[1], "models/players/sarge/lower_default.skin");
        let head_request = HeadFileRequest {
            folder: "",
            name: "sarge",
            head_skin: "default",
            prefix: "",
            base: "head",
            team: "default",
            fallback_skin: None,
            extension: "skin",
            limit: HEAD_PATH_LIMIT,
        };
        let head = head_file_paths(&head_request);
        assert_eq!(head[0], "models/players/sarge/default/head_default.skin");
        let icon_request = HeadFileRequest {
            folder: "heads/",
            name: "sarge",
            head_skin: "default",
            prefix: "",
            base: "icon",
            team: "default",
            fallback_skin: None,
            extension: "tga",
            limit: ICON_PATH_LIMIT,
        };
        let icon = head_file_paths(&icon_request);
        assert_eq!(
            icon[0],
            "models/players/heads/sarge/default/icon_default.tga"
        );
        assert!(body.iter().all(|path| path.len() <= BODY_PATH_LIMIT));
    }
}
