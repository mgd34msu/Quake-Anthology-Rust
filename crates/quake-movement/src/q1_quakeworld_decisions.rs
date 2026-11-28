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
