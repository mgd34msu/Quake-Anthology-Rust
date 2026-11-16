// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 shader remaps. Pure core of
//! `src/content/q3/base/game/shader-remaps.ts`,
//! `save-callbacks.ts`.

/// Max qpath.
pub const MAX_QPATH: usize = 64;
/// Max shader remaps.
pub const MAX_SHADER_REMAPS: usize = 128;
/// Entry buffer bytes.
pub const ENTRY_BUFFER_BYTES: usize = MAX_QPATH * 2 + 5;
/// State buffer bytes.
pub const STATE_BUFFER_BYTES: usize = 1024 * 4;
/// Callback families: think, reached, blocked, touch, use, pain, die.
pub const CALLBACK_FAMILIES: [&str; 7] =
    ["think", "reached", "blocked", "touch", "use", "pain", "die"];

/// Quake path: cut at NUL, byte range, truncate to 63.
pub fn quake_path(value: &str) -> String {
    let trimmed = value.split('\0').next().unwrap_or("");
    let trimmed = trimmed
        .chars()
        .take_while(|c| (*c as u32) <= 255)
        .collect::<String>();
    if trimmed.len() >= MAX_QPATH {
        trimmed.chars().take(MAX_QPATH - 1).collect()
    } else {
        trimmed
    }
}
/// Fold ASCII lowercase to uppercase.
pub fn fold_byte(value: u8) -> u8 {
    if value.is_ascii_lowercase() {
        value - 32
    } else {
        value
    }
}
/// Case-fold path equality.
pub fn quake_path_equal(left: &str, right: &str) -> bool {
    left.len() == right.len()
        && left
            .bytes()
            .zip(right.bytes())
            .all(|(a, b)| fold_byte(a) == fold_byte(b))
}
/// Stored time offset valid: finite within i32.
pub fn time_offset_valid(value: f64) -> bool {
    value.is_finite() && value.abs() <= 2_147_483_647.0
}
/// Remap table valid: <= 128 and no duplicate old names.
pub fn remap_table_valid(entries: &[String]) -> bool {
    entries.len() <= MAX_SHADER_REMAPS
        && entries.iter().enumerate().all(|(index, entry)| {
            !entries[..index]
                .iter()
                .any(|previous| quake_path_equal(previous, entry))
        })
}
/// Callback identity valid: non-empty.
pub fn callback_id_valid(id: &str) -> bool {
    !id.is_empty()
}

/// `storedTimeOffset` in `src/content/q3/base/game/shader-remaps.ts`:
/// round through `Math.fround` then reject non-finite or i32-out-of-range.
pub fn stored_time_offset(value: f64) -> Result<f64, String> {
    let stored = (value as f32) as f64;
    if !stored.is_finite() || stored.abs() > 2_147_483_647.0 {
        return Err("shader remap time is outside the source formatter's safe int-cast range".to_string());
    }
    Ok(stored)
}

/// One shader remap (`ShaderRemap` in `shader-remaps.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderRemap {
    pub old_name: String,
    pub new_name: String,
    pub time_offset: f64,
}

/// `ShaderRemapRegistry` in `src/content/q3/base/game/shader-remaps.ts`
/// (`AddRemap` / `BuildShaderStateConfig` from `g_utils.c`).
#[derive(Clone, Debug, Default)]
pub struct ShaderRemapRegistry {
    remaps: Vec<ShaderRemap>,
}

impl ShaderRemapRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.remaps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.remaps.is_empty()
    }

    pub fn remaps(&self) -> &[ShaderRemap] {
        &self.remaps
    }

    /// `add` in `shader-remaps.ts`.
    pub fn add(&mut self, old_name: &str, new_name: &str, time_offset: f64) -> Result<(), String> {
        let old_path = quake_path(old_name);
        let new_path = quake_path(new_name);
        let stored = stored_time_offset(time_offset)?;
        for remap in self.remaps.iter_mut() {
            if quake_path_equal(&old_path, &remap.old_name) {
                remap.new_name = new_path;
                remap.time_offset = stored;
                return Ok(());
            }
        }
        if self.remaps.len() < MAX_SHADER_REMAPS {
            self.remaps.push(ShaderRemap { old_name: old_path, new_name: new_path, time_offset: stored });
        }
        Ok(())
    }

    /// `buildShaderStateConfig` in `shader-remaps.ts`. `print` receives
    /// `Com_sprintf: overflow of %i in %i` on entry overflow.
    pub fn build_shader_state_config(&self, print: &dyn Fn(String)) -> String {
        let mut state = String::new();
        for remap in &self.remaps {
            let float_text = crate::q3_format::add_float(remap.time_offset, 5, 2).0;
            let formatted = format!("{}={}:{}@", remap.old_name, remap.new_name, float_text);
            if formatted.len() >= ENTRY_BUFFER_BYTES {
                print(format!("Com_sprintf: overflow of {} in {}\n", formatted.len(), ENTRY_BUFFER_BYTES));
            }
            let entry: String = formatted.chars().take(ENTRY_BUFFER_BYTES - 1).collect();
            let writable = if STATE_BUFFER_BYTES > state.len() + 1 {
                STATE_BUFFER_BYTES - state.len() - 1
            } else {
                0
            };
            if writable > 0 {
                let piece: String = entry.chars().take(writable).collect();
                state.push_str(&piece);
            }
        }
        state
    }

    /// `captureSaveState` in `shader-remaps.ts`.
    pub fn capture_save_state(&self) -> Vec<ShaderRemap> {
        self.remaps.clone()
    }

    /// `restoreSaveState` in `shader-remaps.ts` (Vec form).
    pub fn restore_save_state(&mut self, value: Vec<ShaderRemap>) -> Result<(), String> {
        let olds: Vec<String> = value.iter().map(|r| r.old_name.clone()).collect();
        if value.len() > MAX_SHADER_REMAPS || !remap_table_valid(&olds) {
            return Err("invalid shader remap table".to_string());
        }
        for remap in &value {
            stored_time_offset(remap.time_offset)?;
        }
        self.remaps = value;
        Ok(())
    }

    /// `restoreSaveState` JSON form (SaveReader halves live in persistence;
    /// this mirrors `captureSaveState` JSON with validated restore).
    pub fn capture_save_json(&self) -> serde_json::Value {
        let items: Vec<serde_json::Value> = self
            .remaps
            .iter()
            .map(|r| serde_json::json!({"oldName": r.old_name, "newName": r.new_name, "timeOffset": r.time_offset}))
            .collect();
        serde_json::Value::Array(items)
    }

    pub fn restore_save_json(&mut self, value: &serde_json::Value) -> Result<(), String> {
        let Some(items) = value.as_array() else {
            return Err("invalid shader remap table".to_string());
        };
        let mut parsed = Vec::with_capacity(items.len());
        for item in items {
            let old = item.get("oldName").and_then(|v| v.as_str()).ok_or("invalid shader remap table")?;
            let new = item.get("newName").and_then(|v| v.as_str()).ok_or("invalid shader remap table")?;
            let offset = item.get("timeOffset").and_then(|v| v.as_f64()).ok_or("invalid shader remap table")?;
            parsed.push(ShaderRemap { old_name: quake_path(old), new_name: quake_path(new), time_offset: stored_time_offset(offset)? });
        }
        self.restore_save_state(parsed)
    }
}

#[cfg(test)]
mod q3_shader_remaps_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_QPATH, 64);
        assert_eq!(MAX_SHADER_REMAPS, 128);
        assert_eq!(ENTRY_BUFFER_BYTES, 133);
        assert_eq!(STATE_BUFFER_BYTES, 4096);
        assert_eq!(CALLBACK_FAMILIES.len(), 7);
    }

    #[test]
    fn paths() {
        assert_eq!(quake_path("a/b"), "a/b");
        assert_eq!(quake_path("a\0b"), "a");
        assert_eq!(quake_path(&"x".repeat(100)).len(), 63);
        assert_eq!(fold_byte(b'a'), b'A');
        assert_eq!(fold_byte(b'A'), b'A');
        assert!(quake_path_equal("Abc", "aBC"));
        assert!(!quake_path_equal("abc", "abd"));
        assert!(!quake_path_equal("ab", "abc"));
        assert!(time_offset_valid(3.5));
        assert!(!time_offset_valid(f64::NAN));
        assert!(!time_offset_valid(3e10));
    }

    #[test]
    fn tables() {
        assert!(remap_table_valid(&["a".to_string(), "b".to_string()]));
        assert!(!remap_table_valid(&["a".to_string(), "A".to_string()]));
        assert!(callback_id_valid("think1"));
        assert!(!callback_id_valid(""));
    }
}
