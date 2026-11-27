// SPDX-License-Identifier: GPL-2.0-or-later
//! Save request parsing.
//! Port of `src/app/bootstrap/save-requests.ts` (`parseSaveRequest`,
//! `parseLoadRequest`, `saveCommandDocumentation`).

/// A parsed save request.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveRequest {
    pub name: String,
    pub format: String,
}

/// A parsed load request.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadRequest {
    pub name: String,
    pub source_product: Option<String>,
}

/// Documentation for a save command.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandDocumentation {
    pub summary: String,
    pub usage: String,
    pub examples: Vec<String>,
}

/// `parseSaveRequest`: `save <name or path> [shared|v5|v6]`.
pub fn parse_save_request(args: &[&str]) -> Result<SaveRequest, String> {
    let usage = "Usage: save <name or path> [shared|v5|v6]";
    let name = match args.first() {
        Some(n) if !n.is_empty() => *n,
        _ => return Err(usage.to_string()),
    };
    let format = args.get(1).copied().unwrap_or("shared");
    if args.len() > 2 || (format != "shared" && format != "v5" && format != "v6") {
        return Err(usage.to_string());
    }
    Ok(SaveRequest {
        name: name.to_string(),
        format: format.to_string(),
    })
}

/// `parseLoadRequest`: `load <name or path> [source-product]`.
pub fn parse_load_request(args: &[&str]) -> Result<LoadRequest, String> {
    let usage = "Usage: load <name or path> [source-product]";
    let name = match args.first() {
        Some(n) if !n.is_empty() => *n,
        _ => return Err(usage.to_string()),
    };
    let source_product = args.get(1).copied();
    if args.len() > 2 || source_product == Some("") {
        return Err(usage.to_string());
    }
    Ok(LoadRequest {
        name: name.to_string(),
        source_product: source_product.map(|s| s.to_string()),
    })
}

/// `saveCommandDocumentation` for "save" and "load".
pub fn save_command_documentation(name: &str) -> Option<CommandDocumentation> {
    match name {
        "save" => Some(CommandDocumentation {
            summary: "Save the world; v5/v6 export the active singleplayer NetQuake source in its original format."
                .to_string(),
            usage: "save <name or path> [shared|v5|v6]".to_string(),
            examples: vec!["save quicksave".to_string(), "save original v5".to_string()],
        }),
        "load" => Some(CommandDocumentation {
            summary: "Restore a save. Specify the source product when an original Quake save has ambiguous content."
                .to_string(),
            usage: "load <name or path> [source-product]".to_string(),
            examples: vec!["load quicksave".to_string(), "load original q1-classic-id1".to_string()],
        }),
        _ => None,
    }
}
