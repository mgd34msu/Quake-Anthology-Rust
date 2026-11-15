// SPDX-License-Identifier: GPL-2.0-or-later
//! Replacement conventions from Ironwail and q2repro.
//! Port of `src/formats/q3-model/replacements.ts`.

use crate::md5::{DecodedMd5Model, Md5Animation};

fn split_path(path: &str) -> (String, String, String) {
    let slash = path.rfind('/').map(|index| index as isize).unwrap_or(-1);
    let filename = &path[(slash + 1) as usize..];
    let dot = filename
        .rfind('.')
        .map(|index| index as isize)
        .unwrap_or(-1);
    let stem = if dot < 0 {
        filename.to_string()
    } else {
        filename[..dot as usize].to_string()
    };
    (
        path[..(slash + 1) as usize].to_string(),
        filename.to_string(),
        stem,
    )
}

/// `Md5Paths` in `formats/q3-model/replacements.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Md5Paths {
    pub mesh_path: String,
    pub anim_path: String,
    pub scale_path: String,
}

/// `md5PathsFor` in `formats/q3-model/replacements.ts`.
pub fn md5_paths_for(model_path: &str, family: &str) -> Md5Paths {
    let (directory, _filename, stem) = split_path(model_path);
    let prefix = format!(
        "{}{}{}",
        directory,
        if family == "q2" { "md5/" } else { "" },
        stem
    );
    Md5Paths {
        mesh_path: format!("{prefix}.md5mesh"),
        anim_path: format!("{prefix}.md5anim"),
        scale_path: format!("{prefix}.md5scale"),
    }
}

/// `md5SkinPathFor` in `formats/q3-model/replacements.ts`.
pub fn md5_skin_path_for(md2_skin_name: &str) -> String {
    let (directory, filename, _stem) = split_path(md2_skin_name);
    format!("{directory}md5/{filename}")
}

/// `md5ReplacementAllowed` in `formats/q3-model/replacements.ts`.
/// Search ranks increase toward lower priority; unknown ranks retain source
/// behavior.
pub fn md5_replacement_allowed(md2_rank: Option<i64>, mesh_rank: Option<i64>) -> bool {
    match (md2_rank, mesh_rank) {
        (None, _) | (_, None) => true,
        (Some(md2), Some(mesh)) => mesh <= md2,
    }
}

/// `q1Md5SkinPath` in `formats/q3-model/replacements.ts`. Quake rerelease
/// animated skin groups use the mesh shader as their basename.
pub fn q1_md5_skin_path(shader: &str, group: i64, frame: i64) -> Result<String, String> {
    if group < 0 || frame < 0 {
        return Err("Invalid Q1 MD5 skin group/frame".to_string());
    }
    Ok(format!("progs/{shader}_{group:02}_{frame:02}"))
}

/// `ReplacementAnimationTiming` in `formats/q3-model/replacements.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ReplacementAnimationTiming {
    EntityFrame,
    ElapsedTime { frame_rate: i64 },
}

/// `q1Md5AnimationTiming` in `formats/q3-model/replacements.ts`.
pub fn q1_md5_animation_timing(
    alias_frame_count: i64,
    model: &DecodedMd5Model,
) -> ReplacementAnimationTiming {
    if alias_frame_count == model.animation.frames.len() as i64 {
        ReplacementAnimationTiming::EntityFrame
    } else {
        ReplacementAnimationTiming::ElapsedTime { frame_rate: 2 }
    }
}

/// `q1ReplacementSkinSelection` group-side values only: this replacement
/// decision fragment and the skinning payload carrier belong to the Q1
/// replacements scene shape.
pub fn q1_mesh_skin_groups(shaders: &[String], skins: &[Q1SkinKind]) -> Vec<Vec<Q1TimedSkin>> {
    shaders
        .iter()
        .map(|shader| {
            skins
                .iter()
                .enumerate()
                .map(|(group, skin)| match skin {
                    Q1SkinKind::Single => Q1TimedSkin::Single {
                        frame: q1_md5_skin_path(shader, group as i64, 0)
                            .expect("single group skin"),
                    },
                    Q1SkinKind::Group { frames } => Q1TimedSkin::Group {
                        frames: frames
                            .iter()
                            .enumerate()
                            .map(|(index, interval)| Q1SkinFrame {
                                interval_seconds: *interval,
                                frame: q1_md5_skin_path(shader, group as i64, index as i64)
                                    .expect("group skin"),
                            })
                            .collect(),
                    },
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Q1 skin frame slot (`Q1SkinGroup`/`TimedFrames` in `contracts/scene.ts`
/// as read by the replacement code).
#[derive(Clone, Debug, PartialEq)]
pub enum Q1SkinKind {
    Single,
    Group { frames: Vec<f64> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Q1TimedSkin {
    Single { frame: String },
    Group { frames: Vec<Q1SkinFrame> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1SkinFrame {
    pub interval_seconds: f64,
    pub frame: String,
}

/// `md2ReplacementSkinSelection` for Q2 alias data (q2-md2-replacement
/// variant of `Md5Model["skinSelection"]`).
pub fn md2_replacement_skins(
    skins: &[String],
    source_frame_count: i64,
    scale_source: Option<&str>,
    diagnostics: Vec<String>,
) -> Md2ReplacementSkins {
    Md2ReplacementSkins {
        skins: skins.iter().map(|s| md5_skin_path_for(s)).collect(),
        source_frame_count,
        scale_source: scale_source.map(str::to_string),
        diagnostics,
    }
}

/// Q2 replacement skin selection payload (`Md5Model["skinSelection"]`).
#[derive(Clone, Debug, PartialEq)]
pub struct Md2ReplacementSkins {
    pub skins: Vec<String>,
    pub source_frame_count: i64,
    pub scale_source: Option<String>,
    pub diagnostics: Vec<String>,
}

#[cfg(test)]
mod tests;
