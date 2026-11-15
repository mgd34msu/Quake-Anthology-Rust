// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake atof and cvar value formatting.
//! Port of `src/core/cvars/numbers.ts` (`quakeAtof`,
//! `cvarValueText`): Q_atof hex/char/decimal parsing and
//! C-locale `%f` formatting of binary32 values.

/// `Q_atof` in `src/core/cvars/numbers.ts`.
pub fn quake_atof(text: &str) -> i64 {
    let bytes: Vec<u8> = text.bytes().collect();
    let mut offset = 0usize;
    let mut sign = 1i64;
    if bytes.get(offset) == Some(&b'-') {
        sign = -1;
        offset += 1;
    }
    if bytes.get(offset) == Some(&b'0')
        && matches!(bytes.get(offset + 1), Some(b'x') | Some(b'X'))
    {
        offset += 2;
        let mut value = 0i64;
        while offset < bytes.len() {
            let byte = bytes[offset];
            offset += 1;
            let digit: i64 = if (48..=57).contains(&byte) {
                byte as i64 - 48
            } else if (97..=102).contains(&byte) {
                byte as i64 - 87
            } else if (65..=70).contains(&byte) {
                byte as i64 - 55
            } else {
                break;
            };
            value = value * 16 + digit;
        }
        return value * sign;
    }
    if bytes.get(offset) == Some(&b'\'') {
        return sign * bytes.get(offset + 1).copied().unwrap_or(0) as i64;
    }
    let mut decimal = -1i64;
    let mut total = 0i64;
    let mut value = 0i64;
    while offset < bytes.len() {
        let byte = bytes[offset];
        offset += 1;
        if byte == b'.' {
            decimal = total;
            continue;
        }
        if !(48..=57).contains(&byte) {
            break;
        }
        value = value * 10 + (byte as i64 - 48);
        total += 1;
    }
    if decimal != -1 {
        while total > decimal {
            value /= 10;
            total -= 1;
        }
    }
    value * sign
}

/// `cvarValueText` in `src/core/cvars/numbers.ts`:
/// C-locale `%f` rounding of binary32 to six decimals.
pub fn cvar_value_text(input: f32, integer_shortcut: bool) -> Result<String, String> {
    let value = input;
    if !value.is_finite() {
        return Err("Cvar_SetValue requires a finite float".to_string());
    }
    if integer_shortcut
        && value >= -2147483648.0
        && value < 2147483648.0
        && value == value.trunc()
    {
        return Ok((value as i32).to_string());
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    let absolute = value.abs() as f64;
    let scaled = (absolute * 1_000_000.0).round() as i64;
    Ok(format!(
        "{sign}{}.{:06}",
        scaled / 1_000_000,
        scaled % 1_000_000
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atof_and_formatting() {
        assert_eq!(quake_atof("-10"), -10);
        assert_eq!(quake_atof("0x1f"), 31);
        assert_eq!(quake_atof("-0x10"), -16);
        assert_eq!(quake_atof("'a"), 97);
        assert_eq!(quake_atof("1.5"), 1);
        assert_eq!(quake_atof("100"), 100);
        assert_eq!(cvar_value_text(1.5, false).unwrap(), "1.500000");
        assert_eq!(cvar_value_text(2.0, true).unwrap(), "2");
        assert!(cvar_value_text(f32::INFINITY, false).is_err());
    }
}
