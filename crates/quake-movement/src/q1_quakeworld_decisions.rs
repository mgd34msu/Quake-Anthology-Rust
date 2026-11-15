// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld command-slice pure decisions.
//! Pure core of `src/movement/q1/quakeworld.ts`
//! (`quakeWorldCommandSlices`).
//!
//! The per-slice physics (`QuakeWorldMove`) stays host-side.

/// One leaf slice of a split command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandSlice {
    pub milliseconds: i32,
    /// Whether the slice carries `impulse: 0` (second subtree leaves).
    pub impulse_cleared: bool,
}

/// Validate a command interval; returns the milliseconds or an error.
pub fn validate_command_interval(
    milliseconds: i32,
    maximum_milliseconds: i32,
) -> Result<i32, String> {
    if maximum_milliseconds < 1 {
        return Err("QuakeWorld command interval must be positive".to_string());
    }
    if !(0..=255).contains(&milliseconds) {
        return Err("QuakeWorld command milliseconds must fit its source byte".to_string());
    }
    Ok(milliseconds)
}

/// Leaf slices for one command. When over the maximum, halve (floor) and
/// split into two halves; second-half leaves clear the impulse.
pub fn command_slices(
    milliseconds: i32,
    maximum_milliseconds: i32,
) -> Result<Vec<CommandSlice>, String> {
    validate_command_interval(milliseconds, maximum_milliseconds)?;
    let mut out = Vec::new();
    collect_slices(milliseconds, maximum_milliseconds, false, &mut out);
    Ok(out)
}

fn collect_slices(
    milliseconds: i32,
    maximum_milliseconds: i32,
    impulse_cleared: bool,
    out: &mut Vec<CommandSlice>,
) {
    if milliseconds > maximum_milliseconds {
        let half = milliseconds / 2;
        collect_slices(half, maximum_milliseconds, impulse_cleared, out);
        collect_slices(half, maximum_milliseconds, true, out);
    } else {
        out.push(CommandSlice {
            milliseconds,
            impulse_cleared,
        });
    }
}

/// Number of leaves without allocating.
pub fn slice_count(milliseconds: i32, maximum_milliseconds: i32) -> Result<usize, String> {
    Ok(command_slices(milliseconds, maximum_milliseconds)?.len())
}

#[cfg(test)]
mod q1_quakeworld_decisions_tests {
    use super::*;

    #[test]
    fn small_commands_pass_through() {
        let slices = command_slices(50, 100).unwrap();
        assert_eq!(
            slices,
            vec![CommandSlice {
                milliseconds: 50,
                impulse_cleared: false
            }]
        );
        assert_eq!(slice_count(0, 1).unwrap(), 1);
    }

    #[test]
    fn over_max_halves() {
        // 255 over 100: 127,127 -> 63,64,63,64 pattern (floor halving).
        let slices = command_slices(255, 100).unwrap();
        assert!(slices.iter().all(|s| s.milliseconds <= 100));
        // Second half leaves clear the impulse.
        let cleared: Vec<_> = slices.iter().filter(|s| s.impulse_cleared).collect();
        assert!(!cleared.is_empty());
        assert!(slices.iter().take(1).all(|s| !s.impulse_cleared));
        // 200 over 100: exactly two 100s.
        let two = command_slices(200, 100).unwrap();
        assert_eq!(two.len(), 2);
        assert!(two.iter().all(|s| s.milliseconds == 100));
        assert!(!two[0].impulse_cleared);
        assert!(two[1].impulse_cleared);
    }

    #[test]
    fn validation() {
        assert!(command_slices(10, 0).is_err());
        assert!(command_slices(-1, 10).is_err());
        assert!(command_slices(256, 10).is_err());
        assert_eq!(validate_command_interval(255, 1).unwrap(), 255);
    }
}
