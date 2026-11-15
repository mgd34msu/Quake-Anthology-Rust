// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy QVM presentation mapping.
//! Pure core of `src/compat/qvm/legacy-presentation.ts`: event ids
//! shift from legacy 47 on, persistent counters remap to 16 slots,
//! configstrings 12..15 shift by 8, and private powerups are
//! trimmed. The modern profile is the identity.

/// Legacy event id at each modern index (missing ids unrepresentable).
pub const EVENTS: &[i64] = &[
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31,
    32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 48, 49, 50, 51, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 66, 68,
];

fn is_modern(profile: &str) -> bool {
    profile == "q3-modern"
}

/// `qvmEvent`.
pub fn qvm_event(value: i64, profile: &str, reverse: bool, lenient: bool) -> Result<i64, String> {
    if is_modern(profile) {
        return Ok(value);
    }
    let event = value & 0xff;
    let flags = value & !0xffi64;
    let mapped = if reverse {
        EVENTS.iter().position(|id| *id == event).map(|index| index as i64)
    } else {
        EVENTS.get(event as usize).copied()
    };
    match mapped {
        Some(mapped) if mapped >= 0 => Ok(mapped | flags),
        _ => {
            if lenient {
                Ok(0)
            } else {
                Err(format!("QVM event {event} is not represented by the selected legacy ABI"))
            }
        }
    }
}

/// `qvmEntityType`.
pub fn qvm_entity_type(value: i64, profile: &str, reverse: bool, lenient: bool) -> Result<i64, String> {
    if is_modern(profile) {
        return Ok(value);
    }
    let (source_events, target_events) = if reverse { (13, 12) } else { (12, 13) };
    if value >= source_events {
        let event = qvm_event(value - source_events, profile, reverse, lenient)?;
        return Ok(if event == 0 && lenient { 0 } else { target_events + event });
    }
    if reverse && value == 12 {
        if lenient {
            return Ok(0);
        }
        return Err("Legacy QVM has no team entity type".to_string());
    }
    Ok(value)
}

/// `qvmPersistent`: 16 slots, source-only counters dropped.
pub fn qvm_persistent(values: &[i64], profile: &str) -> Vec<i64> {
    if is_modern(profile) {
        return values.to_vec();
    }
    let mut result = vec![0i64; 16];
    result[0] = values.get(0).copied().unwrap_or(0);
    result[1] = values.get(1).copied().unwrap_or(0);
    result[2] = values.get(2).copied().unwrap_or(0);
    result[3] = values.get(3).copied().unwrap_or(0);
    result[4] = values.get(4).copied().unwrap_or(0);
    result[6] = values.get(7).copied().unwrap_or(0);
    result[8] = values.get(8).copied().unwrap_or(0);
    result[9] = values.get(9).copied().unwrap_or(0);
    result[10] = values.get(10).copied().unwrap_or(0);
    result[13] = values.get(11).copied().unwrap_or(0);
    result
}

/// `qvmConfigstring`.
pub fn qvm_configstring(index: i64, profile: &str) -> Result<i64, String> {
    if is_modern(profile) {
        return Ok(index);
    }
    if (12..=15).contains(&index) {
        return Ok(index + 8);
    }
    if (16..=26).contains(&index) {
        return Err(format!("Legacy private configstring {index} has no declared modern presentation mapping"));
    }
    Ok(index)
}

/// `qvmPowerupBits`.
pub fn qvm_powerup_bits(bits: i64, profile: &str, lenient: bool) -> Result<i64, String> {
    if !is_modern(profile) && lenient {
        return Ok(bits & 0x1ff);
    }
    if !is_modern(profile) && (bits & !0x1ffi64) != 0 {
        return Err("Legacy ball or private powerup has no modern presentation mapping".to_string());
    }
    Ok(bits)
}

/// `qvmPowerups`.
pub fn qvm_powerups(values: &[i64], profile: &str, lenient: bool) -> Result<Vec<i64>, String> {
    if !is_modern(profile) && lenient {
        return Ok(values.iter().enumerate().map(|(i, v)| if i < 9 { *v } else { 0 }).collect());
    }
    if !is_modern(profile) && values.iter().skip(9).any(|v| *v != 0) {
        return Err("Legacy ball or private powerup has no modern presentation mapping".to_string());
    }
    Ok(values.to_vec())
}

#[cfg(test)]
mod legacy_presentation_tests {
    use super::*;

    #[test]
    fn events() {
        assert_eq!(qvm_event(10, "q3-modern", false, false), Ok(10));
        assert_eq!(qvm_event(47, "legacy", false, false), Ok(48));
        assert_eq!(qvm_event(48, "legacy", true, false), Ok(47));
        assert_eq!(qvm_event(47, "legacy", true, true), Ok(0));
        assert!(qvm_event(47, "legacy", true, false).is_err());
    }

    #[test]
    fn persistent() {
        let values: Vec<i64> = (0..12).collect();
        let mapped = qvm_persistent(&values, "legacy");
        assert_eq!(mapped.len(), 16);
        assert_eq!(mapped[6], 7);
        assert_eq!(mapped[13], 11);
        assert_eq!(qvm_persistent(&values, "q3-modern"), values);
    }

    #[test]
    fn config_and_power() {
        assert_eq!(qvm_configstring(12, "legacy"), Ok(20));
        assert!(qvm_configstring(16, "legacy").is_err());
        assert_eq!(qvm_powerup_bits(0x1ff, "legacy", false), Ok(0x1ff));
        assert!(qvm_powerup_bits(0x200, "legacy", false).is_err());
        assert_eq!(qvm_powerup_bits(0x200, "legacy", true), Ok(0));
        let powers: Vec<i64> = (0..10).collect();
        assert_eq!(qvm_powerups(&powers, "legacy", true).unwrap()[9], 0);
    }
}
