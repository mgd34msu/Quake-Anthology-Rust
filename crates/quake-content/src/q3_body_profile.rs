// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 cgame body profile kernels. Pure core of
//! `src/content/q3/presentation/cgame-body-profile.ts`: the two verified
//! artifact body-submission tables keyed by digest.

pub const DIGEST_BASEQ3: &str =
    "sha256:a4744482c9b93852cc71f4d7ce03b3e4337e5d89844d27d272c2c16d74df07fa";
pub const DIGEST_MISSIONPACK: &str =
    "sha256:14858804fb98609ed8b3b3c3b825f0a7cb544063f7e43735c884cd5e4a51157c";
pub const PROFILE_VERSION: i32 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyPart {
    pub call: i32,
    pub part: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyProfile {
    pub entries: &'static [i32],
    pub player: i32,
    pub entry: i32,
    pub entity_argument: i32,
    pub state_argument: i32,
    pub shader_offset: i32,
    pub parts: &'static [BodyPart],
}

pub const BASEQ3_PROFILE: BodyProfile = BodyProfile {
    entries: &[
        45608, 81284, 46022, 47069, 47502, 47708, 47822, 48149, 47699, 45882, 45800,
    ],
    player: 81284,
    entry: 80824,
    entity_argument: 0,
    state_argument: 1,
    shader_offset: 112,
    parts: &[
        BodyPart {
            call: 82085,
            part: "lower",
        },
        BodyPart {
            call: 82484,
            part: "upper",
        },
        BodyPart {
            call: 82781,
            part: "head",
        },
    ],
};

pub const MISSIONPACK_PROFILE: BodyProfile = BodyProfile {
    entries: &[
        36612, 62937, 36804, 38561, 39712, 39826, 39870, 39534, 40520,
    ],
    player: 62937,
    entry: 61925,
    entity_argument: 0,
    state_argument: 1,
    shader_offset: 112,
    parts: &[
        BodyPart {
            call: 63314,
            part: "lower",
        },
        BodyPart {
            call: 63546,
            part: "upper",
        },
        BodyPart {
            call: 63772,
            part: "head",
        },
    ],
};

/// Body profile lookup by artifact digest.
pub fn body_profile(digest: &str) -> Option<BodyProfile> {
    if digest == DIGEST_BASEQ3 {
        Some(BASEQ3_PROFILE)
    } else if digest == DIGEST_MISSIONPACK {
        Some(MISSIONPACK_PROFILE)
    } else {
        None
    }
}

/// `QvmBodySubmission` (`compat/qvm/cgame-body.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmBodySubmission {
    pub entry: i64,
    pub actor_argument: i64,
    pub entity_number_offset: i64,
    pub reference_kind: String,
    pub reference_index: Option<i64>,
    pub when: Option<(i64, i64)>,
    pub mesh: Option<QvmBodyMesh>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QvmBodyMesh {
    pub entry: i64,
    pub entity_argument: i64,
    pub state_argument: i64,
    pub shader_offset: i64,
    pub parts: Vec<(i64, String)>,
}

/// `readCgameBodyProfile` (`cgame-presentation.json` reader):
/// validates the artifact binding and decodes the submission list.
/// An empty `json_bytes` means the mount had no
/// `cgame-presentation.json`, falling back to the verified digest
/// tables above.
pub fn read_cgame_body_profile(
    role: &str,
    artifact_path: &str,
    artifact_digest: &str,
    json_bytes: &[u8],
) -> Result<Option<Vec<QvmBodySubmission>>, String> {
    if role != "cgame" {
        return Ok(None);
    }
    if json_bytes.is_empty() {
        return Ok(body_profile(artifact_digest).map(|profile| {
            profile
                .entries
                .iter()
                .map(|&entry| {
                    let mesh = if entry == profile.player {
                        Some(QvmBodyMesh {
                            entry: profile.entry as i64,
                            entity_argument: profile.entity_argument as i64,
                            state_argument: profile.state_argument as i64,
                            shader_offset: profile.shader_offset as i64,
                            parts: profile
                                .parts
                                .iter()
                                .map(|part| (part.call as i64, part.part.to_string()))
                                .collect(),
                        })
                    } else {
                        None
                    };
                    QvmBodySubmission {
                        entry: entry as i64,
                        actor_argument: 0,
                        entity_number_offset: 0,
                        reference_kind: "locals".to_string(),
                        reference_index: None,
                        when: None,
                        mesh,
                    }
                })
                .collect()
        }));
    }
    let value: serde_json::Value = serde_json::from_slice(json_bytes)
        .map_err(|error| format!("cgame-presentation.json: {error}"))?;
    let version = value
        .get("version")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(|| "cgame-presentation.json: version must be 1".to_string())?;
    if version != PROFILE_VERSION as i64 {
        return Err("cgame-presentation.json: version must be 1".to_string());
    }
    let declared_path = value
        .get("artifactPath")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "cgame-presentation.json: artifactPath must be a string".to_string())?;
    let declared_digest = value
        .get("artifactDigest")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "cgame-presentation.json: artifactDigest must be a string".to_string())?;
    let normalized = crate::paths::normalize_resource_path(declared_path)
        .unwrap_or_else(|_| declared_path.to_string());
    if normalized != artifact_path || declared_digest != artifact_digest {
        return Err(
            "cgame-presentation.json: presentation declaration belongs to different cgame bytes"
                .to_string(),
        );
    }
    let rows = value
        .get("bodySubmissions")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "cgame-presentation.json: bodySubmissions must be a list".to_string())?;
    let mut result = Vec::new();
    for row in rows {
        let entry = row
            .get("entry")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let actor_argument = row
            .get("actorArgument")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let entity_number_offset = row
            .get("entityNumberOffset")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let storage = row
            .get("reference")
            .ok_or_else(|| "cgame-presentation.json: reference is required".to_string())?;
        let kind = storage
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if kind != "locals" && kind != "argument" {
            return Err(
                "cgame-presentation.json: reference kind must be locals or argument".to_string(),
            );
        }
        let index = if kind == "argument" {
            Some(
                storage
                    .get("index")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0),
            )
        } else {
            None
        };
        let when = match row.get("when") {
            None | Some(serde_json::Value::Null) => None,
            Some(condition) => Some((
                condition
                    .get("argument")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0),
                condition
                    .get("equals")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0),
            )),
        };
        let mesh = match row.get("mesh") {
            None | Some(serde_json::Value::Null) => None,
            Some(mesh) => {
                let parts = match mesh.get("parts") {
                    None | Some(serde_json::Value::Null) => Vec::new(),
                    Some(list) => {
                        let Some(list) = list.as_array() else {
                            return Err(
                                "cgame-presentation.json: mesh parts must be a list".to_string()
                            );
                        };
                        let mut parsed = Vec::new();
                        for part in list {
                            let call = part
                                .get("call")
                                .and_then(serde_json::Value::as_i64)
                                .unwrap_or(0);
                            let name = part
                                .get("part")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("");
                            if !matches!(name, "body" | "lower" | "upper" | "head") {
                                return Err("cgame-presentation.json: mesh part must be body/lower/upper/head".to_string());
                            }
                            parsed.push((call, name.to_string()));
                        }
                        parsed
                    }
                };
                Some(QvmBodyMesh {
                    entry: mesh
                        .get("entry")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0),
                    entity_argument: mesh
                        .get("entityArgument")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0),
                    state_argument: mesh
                        .get("stateArgument")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0),
                    shader_offset: mesh
                        .get("shaderOffset")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0),
                    parts,
                })
            }
        };
        result.push(QvmBodySubmission {
            entry,
            actor_argument,
            entity_number_offset,
            reference_kind: kind.to_string(),
            reference_index: index,
            when,
            mesh,
        });
    }
    Ok(Some(result))
}

/// Whether an entry is the player submission.
pub fn is_player_entry(profile: &BodyProfile, entry: i32) -> bool {
    entry == profile.player
}
