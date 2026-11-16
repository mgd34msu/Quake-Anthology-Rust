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

// --- loadQ3Character orchestration ---
// `loadQ3Character` from `src/content/q3/foundation/assets.ts`:
// CG_FindClientModelFile/HeadFile/Modelname search order over an
// injected resource opener (sync). MD3/skin/animation parsing reuses
// `quake_formats::{md3,md3_scene}` and `q3_animation_config`.

/// `Q3CharacterSelection`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3CharacterSelection {
    pub model: String,
    pub skin: String,
    pub head_model: String,
    pub head_skin: String,
    pub team: Option<String>,
    pub team_name: String,
}

/// One opened resource (bytes + requested path).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedResource {
    pub requested_path: String,
    pub bytes: Vec<u8>,
}

/// `Q3CharacterResources`: the selected content mount plan supplies
/// every byte, independently of map geometry.
pub trait Q3CharacterResources {
    fn open(&self, path: &str) -> Option<OpenedResource>;
}

/// `Q3CharacterPart`: mesh bytes decoded to scene MD3 plus parsed skin.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterPart {
    pub resource_path: String,
    pub model: quake_formats::md3_scene::DecodedSceneMd3,
    pub skin_resource_path: String,
    pub surfaces: Vec<quake_formats::md3::SkinSurface>,
}

/// `Q3CharacterAssets`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterAssets {
    pub selection: Q3CharacterSelection,
    pub lower: Q3CharacterPart,
    pub upper: Q3CharacterPart,
    pub head: Q3CharacterPart,
    pub animation_resource_path: String,
    pub animation: crate::q3_animation_config::PlayerAnimationConfig,
    pub icon: Option<String>,
}

fn byte_text(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| *byte as char).collect()
}

fn first_resource(resources: &dyn Q3CharacterResources, paths: &[String]) -> Option<OpenedResource> {
    for path in paths {
        if let Some(resource) = resources.open(path) {
            if !resource.bytes.is_empty() {
                return Some(resource);
            }
        }
    }
    None
}

fn required_resource(
    resources: &dyn Q3CharacterResources,
    paths: &[String],
) -> Result<OpenedResource, String> {
    first_resource(resources, paths)
        .ok_or_else(|| format!("Q3 character resource missing: {}", paths.join(", ")))
}

fn check_component(value: &str, star: bool, name: &str) -> Result<(), String> {
    if !valid_component(value, star) {
        return Err(format!("Invalid Q3 {name}: {value}"));
    }
    Ok(())
}

fn body_files(selection: &Q3CharacterSelection, base: &str, team_prefix: &str) -> Vec<String> {
    let team = selection.team.as_deref().unwrap_or("default");
    let model = &selection.model;
    let skin = &selection.skin;
    let mut paths = Vec::new();
    for folder in ["", "characters/"] {
        for prefix in if team_prefix.is_empty() { vec!["".to_string()] } else { vec![team_prefix.to_string(), String::new()] } {
            // Body files use the body layout, not the head layout.
            let plain = [
                format!("models/players/{folder}{model}/{prefix}{base}_{skin}_{team}.skin"),
                format!(
                    "models/players/{folder}{model}/{prefix}{base}_{fallback}.skin",
                    fallback = selection.team.as_deref().unwrap_or(skin)
                ),
            ];
            for path in plain {
                paths.push(path.chars().take(BODY_PATH_LIMIT).collect());
            }
        }
    }
    paths
}

fn head_files(selection: &Q3CharacterSelection, base: &str, extension: &str, team_prefix: &str) -> Vec<String> {
    let model = if selection.head_model.is_empty() { &selection.model } else { &selection.head_model };
    let name = model.strip_prefix('*').unwrap_or(model);
    let team = selection.team.as_deref().unwrap_or("default");
    let limit = if base == "head" { 63 } else { 127 };
    let mut paths = Vec::new();
    let folders: &[&str] = if model.starts_with('*') { &["heads/"] } else { &["", "heads/"] };
    for folder in folders {
        for prefix in if team_prefix.is_empty() { vec!["".to_string()] } else { vec![team_prefix.to_string(), String::new()] } {
            let request = HeadFileRequest {
                folder,
                name,
                head_skin: &selection.head_skin,
                prefix: &prefix,
                base,
                team,
                fallback_skin: selection.team.as_deref(),
                extension,
                limit,
            };
            paths.extend(head_file_paths(&request));
        }
    }
    paths
}

/// `loadQ3Character`: validates the selection, resolves lower/upper/
/// head MD3s plus `animation.cfg`, finds the first complete
/// legs+torso+head skin triple, and decodes each part.
pub fn load_q3_character(
    resources: &dyn Q3CharacterResources,
    selection: Q3CharacterSelection,
) -> Result<Q3CharacterAssets, String> {
    check_component(&selection.model, false, "model")?;
    check_component(&selection.skin, false, "skin")?;
    if !selection.head_model.is_empty() {
        check_component(&selection.head_model, true, "head model")?;
    }
    check_component(&selection.head_skin, false, "head skin")?;
    if !selection.team_name.is_empty() {
        check_component(&selection.team_name, false, "team name")?;
    }
    let model = selection.model.clone();
    let head = if selection.head_model.is_empty() { model.clone() } else { selection.head_model.clone() };
    let head_name_value = head.strip_prefix('*').unwrap_or(&head).to_string();
    let lower = required_resource(
        resources,
        &[
            format!("models/players/{model}/lower.md3"),
            format!("models/players/characters/{model}/lower.md3"),
        ],
    )?;
    let upper = required_resource(
        resources,
        &[
            format!("models/players/{model}/upper.md3"),
            format!("models/players/characters/{model}/upper.md3"),
        ],
    )?;
    let face_paths: Vec<String> = if head.starts_with('*') {
        vec![format!("models/players/heads/{head_name_value}/{head_name_value}.md3")]
    } else {
        vec![
            format!("models/players/{head}/head.md3"),
            format!("models/players/heads/{head_name_value}/{head_name_value}.md3"),
        ]
    };
    let face = required_resource(resources, &face_paths)?;
    let animation = required_resource(
        resources,
        &[
            format!("models/players/{model}/animation.cfg"),
            format!("models/players/characters/{model}/animation.cfg"),
        ],
    )?;
    let team_names: Vec<String> = if selection.team_name.is_empty() {
        vec![String::new()]
    } else if selection.team.as_deref() == Some("blue") {
        vec![format!("{}/", selection.team_name), "Pagans/".to_string()]
    } else {
        vec![format!("{}/", selection.team_name), "Stroggs/".to_string()]
    };
    let mut skins: Option<(OpenedResource, OpenedResource, OpenedResource)> = None;
    for team in &team_names {
        let legs = first_resource(resources, &body_files(&selection, "lower", team));
        let torso = first_resource(resources, &body_files(&selection, "upper", team));
        let head_skin = first_resource(resources, &head_files(&selection, "head", "skin", team));
        if let (Some(legs), Some(torso), Some(head_skin)) = (legs, torso, head_skin) {
            skins = Some((legs, torso, head_skin));
            break;
        }
    }
    let Some((legs_skin, torso_skin, head_skin)) = skins else {
        return Err(format!(
            "Q3 character skin missing: {model}/{}, {head}/{}",
            selection.skin, selection.head_skin
        ));
    };
    let make_part = |mesh: OpenedResource, skin: OpenedResource| -> Result<Q3CharacterPart, String> {
        let decoded = quake_formats::md3::parse_md3(&mesh.bytes, &mesh.requested_path)
            .map_err(|error| error.to_string())?;
        let source_model = quake_formats::md3::Md3Model {
            name: decoded.name.clone(),
            flags: decoded.flags,
            skin_count: decoded.skin_count,
            frames: decoded.frames.clone(),
            tags: decoded.tags.clone(),
            surfaces: decoded.surfaces.clone(),
        };
        let scene = quake_formats::md3_scene::to_scene_md3(&source_model);
        let surfaces = quake_formats::md3::parse_skin(&byte_text(&skin.bytes))?;
        Ok(Q3CharacterPart {
            resource_path: mesh.requested_path.clone(),
            model: scene,
            skin_resource_path: skin.requested_path.clone(),
            surfaces,
        })
    };
    let icon_team = if selection.team_name.is_empty() { String::new() } else { format!("{}/", selection.team_name) };
    let mut icon_paths = head_files(&selection, "icon", "skin", &icon_team);
    icon_paths.extend(head_files(&selection, "icon", "tga", &icon_team));
    let icon = first_resource(resources, &icon_paths).map(|resource| resource.requested_path);
    let animation_config = crate::q3_animation_config::parse_player_animation_config(
        &byte_text(&animation.bytes),
        &animation.requested_path,
    )
    .map_err(|error| error.to_string())?;
    Ok(Q3CharacterAssets {
        selection,
        lower: make_part(lower, legs_skin)?,
        upper: make_part(upper, torso_skin)?,
        head: make_part(face, head_skin)?,
        animation_resource_path: animation.requested_path.clone(),
        animation: animation_config,
        icon,
    })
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
