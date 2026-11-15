// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC compatibility declarations.
//! Port of `src/compat/qc/compatibility.ts`
//! (`readQuakeCCompatibility`): original source interfaces are
//! bound to the bytes of the selected program. The mount
//! loading path is host IO and is not ported.

use serde_json::Value;

use crate::mod_callbacks::read_qc_combat;
use crate::mod_match::read_source_team_aliases;
use crate::save_value::{SaveFormatError, SaveReader};
use crate::weapon_stage::read_primary_weapon_stage;
use crate::qc_pickup_callers::read_qc_pickup_caller;

/// QuakeC compatibility selection.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCCompatibility {
    pub teams: Option<Vec<quake_contracts::source_match::SourceTeamAlias>>,
    pub combat: Option<crate::mod_callbacks::QcCombat>,
    pub weapon_stage: Option<crate::weapon_stage::QcPrimaryWeaponStage>,
    pub message_dialect: String,
    pub pickup_callers: Vec<crate::qc_pickup_callers::QcPickupCaller>,
}

/// Earlier documents spelled the private dialect with an
/// internal project name; accept and canonicalize it.
fn read_message_dialect(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let value = reader.choice(&[
        "known-retail",
        "q1-rerelease-private",
        "quake-1-re-ts-private",
    ])?;
    Ok(if value == "quake-1-re-ts-private" {
        "q1-rerelease-private".to_string()
    } else {
        value
    })
}

/// Port of `readQuakeCCompatibility`.
pub fn read_quakec_compatibility(
    bytes: Option<&[u8]>,
    artifact_digest: &str,
) -> Result<QuakeCCompatibility, SaveFormatError> {
    let Some(bytes) = bytes else {
        return Ok(QuakeCCompatibility {
            teams: None,
            combat: None,
            weapon_stage: None,
            message_dialect: "known-retail".to_string(),
            pickup_callers: Vec::new(),
        });
    };
    let text = String::from_utf8(bytes.to_vec()).map_err(|_| SaveFormatError {
        path: "json".to_string(),
        message: "compatibility is not valid UTF-8".to_string(),
    })?;
    let value: Value = serde_json::from_str(&text).map_err(|_| SaveFormatError {
        path: "json".to_string(),
        message: "compatibility is not valid JSON".to_string(),
    })?;
    let reader = SaveReader::with_path(&value, "quakec-compatibility.json");
    reader.field("version")?.literal_i64(1)?;
    reader.field("artifactDigest")?.literal_string(artifact_digest)?;
    let teams = reader
        .field("teams")?
        .nullable(|value| read_source_team_aliases(&value))?;
    let combat = reader.field("combat")?.nullable(|value| read_qc_combat(&value))?;
    let weapon_stage = reader
        .field("weaponStage")?
        .nullable(|value| read_primary_weapon_stage(value))?;
    let message_dialect = {
        let field = reader.field("messageDialect")?;
        if field.raw().is_none() || matches!(field.raw(), Some(Value::Null)) {
            "known-retail".to_string()
        } else {
            read_message_dialect(&field)?
        }
    };
    let pickup_callers = reader
        .field("pickupCallers")?
        .nullable(|value| value.list(|entry| read_qc_pickup_caller(&entry)))?
        .unwrap_or_default();
    Ok(QuakeCCompatibility {
        teams,
        combat,
        weapon_stage,
        message_dialect,
        pickup_callers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_without_document() {
        let decoded = read_quakec_compatibility(None, "sha256:anything").unwrap();
        assert_eq!(decoded.message_dialect, "known-retail");
        assert!(decoded.pickup_callers.is_empty());
    }

    #[test]
    fn reads_minimal_document() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let value = json!({"version": 1, "artifactDigest": digest});
        let decoded =
            read_quakec_compatibility(Some(value.to_string().as_bytes()), &digest).unwrap();
        assert_eq!(decoded.message_dialect, "known-retail");
    }

    #[test]
    fn rejects_digest_mismatch() {
        let value = json!({"version": 1, "artifactDigest": format!("sha256:{}", "a".repeat(64))});
        assert!(
            read_quakec_compatibility(Some(value.to_string().as_bytes()), "sha256:other").is_err()
        );
    }

    #[test]
    fn canonicalizes_private_dialect() {
        let digest = format!("sha256:{}", "a".repeat(64));
        let value = json!({
            "version": 1,
            "artifactDigest": digest,
            "messageDialect": "quake-1-re-ts-private"
        });
        let decoded =
            read_quakec_compatibility(Some(value.to_string().as_bytes()), &digest).unwrap();
        assert_eq!(decoded.message_dialect, "q1-rerelease-private");
    }
}
