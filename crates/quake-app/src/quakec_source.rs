// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC source shell.
//! Port of `src/app/bootstrap/simulation/quakec-source.ts`
//! (`PreparedQuakeCSource`, `QuakeCSource` subset).
//! Execution fails closed until the QC interpreter host is wired.

/// Prepared QuakeC source.
#[derive(Clone, Debug)]
pub struct PreparedQuakeCSource {
    pub program: String,
    pub entity_text: String,
    pub weapon_stage: Option<String>,
    pub weapon_declaration: String,
}

/// `preparedQuakeCWeaponStage`: the prepared stage, or the stage derived
/// from the weapon declaration when none was prepared.
pub fn prepared_quakec_weapon_stage(prepared: &PreparedQuakeCSource) -> &str {
    prepared.weapon_stage.as_deref().unwrap_or(&prepared.weapon_declaration)
}

/// QuakeC source shell.
pub struct QuakeCSource {
    pub prepared: PreparedQuakeCSource,
    running: bool,
}

impl QuakeCSource {
    pub fn prepare(program: String, entity_text: String) -> Result<Self, String> {
        if program.is_empty() {
            return Err("QuakeC program is required".to_string());
        }
        Ok(Self {
            prepared: PreparedQuakeCSource {
                program,
                entity_text,
                weapon_stage: None,
                weapon_declaration: String::new(),
            },
            running: false,
        })
    }

    pub fn start(&mut self) -> Result<(), String> {
        if self.running {
            return Err("QuakeC source is already running".to_string());
        }
        self.running = true;
        Ok(())
    }

    pub fn tick(&mut self) -> Result<(), String> {
        Err("QuakeC execution is not wired".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_and_gate() {
        assert!(QuakeCSource::prepare(String::new(), "entities".to_string()).is_err());
        let mut source = QuakeCSource::prepare("prog.qc".to_string(), "entities".to_string()).unwrap();
        assert!(source.start().is_ok());
        assert!(source.start().is_err());
        assert!(source.tick().is_err());
    }

    #[test]
    fn weapon_stage_falls_back_to_declaration() {
        let prepared = PreparedQuakeCSource {
            program: "prologue".to_string(),
            entity_text: String::new(),
            weapon_stage: None,
            weapon_declaration: "declared".to_string(),
        };
        assert_eq!(prepared_quakec_weapon_stage(&prepared), "declared");
        let prepared = PreparedQuakeCSource {
            weapon_stage: Some("staged".to_string()),
            ..prepared
        };
        assert_eq!(prepared_quakec_weapon_stage(&prepared), "staged");
    }
}
