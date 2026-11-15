// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod shell.
//! Port of `src/app/bootstrap/simulation/native-mod.ts`
//! (`prepareNativeMod` validation subset).

/// Prepared native mod.
#[derive(Clone, Debug)]
pub struct PreparedMod {
    pub name: String,
    pub library: String,
}

/// `prepareNativeMod` validation.
pub fn prepare_native_mod(name: String, library: String) -> Result<PreparedMod, String> {
    if name.is_empty() {
        return Err("Native mod name is required".to_string());
    }
    if library.is_empty() {
        return Err("Native mod library is required".to_string());
    }
    Ok(PreparedMod { name, library })
}

/// Native mod tick; fails closed until the host is wired.
pub fn native_mod_tick() -> Result<(), String> {
    Err("Native mod execution is not wired".to_string())
}

/// QVM mod preparation input.
#[derive(Clone, Debug)]
pub struct QvmModPreparation {
    pub path: String,
    pub digest: String,
    pub revision: String,
    pub abi_profile: String,
    pub bytecode: bool,
    pub presentation_abi: Option<String>,
    pub presentation_bytes_present: bool,
    pub presentation_bytecode: bool,
}

/// `prepareQvmMod` gates.
pub fn prepare_qvm_mod(preparation: &QvmModPreparation) -> Result<(), String> {
    if preparation.path.is_empty() {
        return Err("QVM mod artifact path is required".to_string());
    }
    if !preparation.bytecode {
        return Err("Gameplay mod callbacks require their authored QVM executable".to_string());
    }
    if let Some(presentation_abi) = &preparation.presentation_abi {
        if !preparation.presentation_bytes_present {
            return Err("Declared QVM mod presentation requires its authored cgame bytes".to_string());
        }
        if presentation_abi != &preparation.abi_profile {
            return Err("QVM mod presentation differs from its gameplay ABI".to_string());
        }
        if !preparation.presentation_bytecode {
            return Err("Mod presentation requires its authored QVM executable".to_string());
        }
    } else if preparation.presentation_bytes_present {
        return Err("QVM mod presentation bytes require a declaration".to_string());
    }
    Ok(())
}

/// Mounted program digest gate.
pub fn mounted_digest_matches(present: bool, digest: &str, expected: &str) -> Result<(), String> {
    if present && digest == expected {
        Ok(())
    } else {
        Err("Selected QVM mod differs from its resolved artifact".to_string())
    }
}

/// Mounted presentation digest gate.
pub fn mounted_presentation_matches(present: bool, digest: &str, expected: &str) -> Result<(), String> {
    if present && digest == expected {
        Ok(())
    } else {
        Err("Selected QVM mod presentation differs from its resolved artifact".to_string())
    }
}

/// QVM mod client presentation mode.
pub fn qvm_mod_client_mode(hud_mode: Option<&str>) -> Option<&'static str> {
    match hud_mode {
        Some("overlay") => Some("overlay"),
        Some(_) => Some("replace"),
        None => None,
    }
}

/// Actor execution kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorExecutionKind {
    Q1,
    Q2,
    Q3,
    Q3Source,
    QuakeC,
}

impl ActorExecutionKind {
    pub fn name(self) -> &'static str {
        match self {
            ActorExecutionKind::Q1 => "q1",
            ActorExecutionKind::Q2 => "q2",
            ActorExecutionKind::Q3 => "q3",
            ActorExecutionKind::Q3Source => "q3-source",
            ActorExecutionKind::QuakeC => "quakec",
        }
    }
}

/// `actorMotion` gate: motion requires a body.
pub fn actor_motion_valid(has_body: bool) -> Result<(), String> {
    if has_body {
        Ok(())
    } else {
        Err("Actor motion requires a body".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_and_gates() {
        assert!(prepare_native_mod(String::new(), "lib.dll".to_string()).is_err());
        assert!(prepare_native_mod("mod".to_string(), String::new()).is_err());
        let prepared = prepare_native_mod("mod".to_string(), "lib.dll".to_string()).unwrap();
        assert_eq!(prepared.name, "mod");
        assert!(native_mod_tick().is_err());
        assert_eq!(ActorExecutionKind::Q2.name(), "q2");
        assert_eq!(ActorExecutionKind::Q3Source.name(), "q3-source");
        assert!(actor_motion_valid(false).is_err());
        assert!(actor_motion_valid(true).is_ok());
        let preparation = QvmModPreparation {
            path: "vm/qagame.qvm".to_string(),
            digest: "d".to_string(),
            revision: "r".to_string(),
            abi_profile: "p".to_string(),
            bytecode: true,
            presentation_abi: None,
            presentation_bytes_present: false,
            presentation_bytecode: false,
        };
        assert!(prepare_qvm_mod(&preparation).is_ok());
        assert!(prepare_qvm_mod(&QvmModPreparation { bytecode: false, ..preparation.clone() }).is_err());
        assert!(mounted_digest_matches(true, "d", "d").is_ok());
        assert!(mounted_digest_matches(false, "d", "d").is_err());
        assert!(mounted_digest_matches(true, "x", "d").is_err());
        assert!(mounted_presentation_matches(true, "d", "d").is_ok());
        assert!(mounted_presentation_matches(true, "x", "d").is_err());
        assert_eq!(qvm_mod_client_mode(Some("overlay")), Some("overlay"));
        assert_eq!(qvm_mod_client_mode(Some("replace")), Some("replace"));
        assert_eq!(qvm_mod_client_mode(None), None);
    }
}
