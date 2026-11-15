// SPDX-License-Identifier: GPL-2.0-or-later
//! QC pusher host.
//! Port of `createQcPusherServices` field subset from
//! `src/compat/qc/pusher-host.ts`.

/// Solidity from QC float value.
pub fn solidity_name(value: f32) -> &'static str {
    match value as i32 {
        0 => "not",
        1 => "trigger",
        3 => "slidebox",
        4 => "bsp",
        _ => "box",
    }
}

/// Pusher unit mismatch gate.
pub fn machine_valid(same: bool) -> Result<(), String> {
    if same {
        Ok(())
    } else {
        Err("pusher belongs to another QC machine".to_string())
    }
}

/// Missing field error.
pub fn field_valid(defined: bool, name: &str) -> Result<(), String> {
    if defined {
        Ok(())
    } else {
        Err(format!("missing entity field {name}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solidity_and_machines() {
        assert_eq!(solidity_name(0.0), "not");
        assert_eq!(solidity_name(1.0), "trigger");
        assert_eq!(solidity_name(4.0), "bsp");
        assert_eq!(solidity_name(3.0), "slidebox");
        assert_eq!(solidity_name(99.0), "box");
        assert!(machine_valid(false).is_err());
        assert!(machine_valid(true).is_ok());
        assert!(field_valid(false, "flags").is_err());
    }
}
