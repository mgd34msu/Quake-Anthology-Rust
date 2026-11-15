// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM script token record writing.
//! Port of `src/compat/qvm/script-record.ts`
//! (`writeQvmScriptToken`, `QVM_SCRIPT_TOKEN_BYTES`):
//! `pc_token_t`, `PC_ReadTokenHandle` and `StripDoubleQuotes`.
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.

/// Physical bytes of one QVM `pc_token_t` record.
pub const QVM_SCRIPT_TOKEN_BYTES: usize = 1040;

/// Script token value to publish.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmScriptToken {
    /// Token type code: primitive 0, string 1, literal 2, number 3,
    /// name 4, punctuation 5.
    pub type_code: i32,
    pub subtype: i32,
    pub integer_value: i64,
    pub float_value: f32,
    pub text: String,
}

fn string_length(text: &str) -> Result<usize, String> {
    for (index, byte) in text.bytes().enumerate() {
        if byte == 0 {
            return Ok(index);
        }
        if index >= 1023 {
            return Err("QVM pc_token_t string exceeds 1023 source bytes".to_string());
        }
        if byte > 255 {
            return Err("QVM pc_token_t requires source byte characters".to_string());
        }
    }
    Ok(text.len())
}

/// Writes `PC_ReadToken`'s output, including its defined partial
/// false result.
pub fn write_qvm_script_token(destination: &mut [u8], value: &QvmScriptToken) -> Result<(), String> {
    if destination.len() < QVM_SCRIPT_TOKEN_BYTES {
        return Err(format!(
            "QVM pc_token_t: record requires {QVM_SCRIPT_TOKEN_BYTES} bytes, received {}",
            destination.len()
        ));
    }
    let text = &value.text;
    let length = string_length(text)?;
    let type_code = value.type_code;
    if !(i32::MIN as i64..=i32::MAX as i64).contains(&(value.subtype as i64)) {
        return Err("QVM pc_token_t requires an int32 source subtype".to_string());
    }
    if !(i32::MIN as i64..=i32::MAX as i64).contains(&value.integer_value) {
        return Err("QVM pc_token_t integer value exceeds int32 range".to_string());
    }
    let leading_quote = type_code == 1 && text.as_bytes().first() == Some(&34);
    let stripped_length = length - leading_quote as usize;
    if type_code == 1 && stripped_length == 0 {
        return Err(
            "QVM pc_token_t cannot encode undefined empty StripDoubleQuotes input".to_string(),
        );
    }
    // strcpy touches only the source C string and its NUL.
    for index in 0..length {
        destination[16 + index] = text.as_bytes()[index];
    }
    destination[16 + length] = 0;
    destination[0..4].copy_from_slice(&type_code.to_le_bytes());
    destination[4..8].copy_from_slice(&value.subtype.to_le_bytes());
    destination[8..12].copy_from_slice(&(value.integer_value as i32).to_le_bytes());
    destination[12..16].copy_from_slice(&value.float_value.to_le_bytes());
    if leading_quote {
        for index in 0..length {
            destination[16 + index] = destination[17 + index];
        }
    }
    if type_code == 1 && destination[16 + stripped_length - 1] == 34 {
        destination[16 + stripped_length - 1] = 0;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(text: &str) -> QvmScriptToken {
        QvmScriptToken {
            type_code: 1,
            subtype: 0,
            integer_value: 0,
            float_value: 0.0,
            text: text.to_string(),
        }
    }

    #[test]
    fn strips_double_quotes() {
        let mut out = [0u8; QVM_SCRIPT_TOKEN_BYTES];
        write_qvm_script_token(&mut out, &token("\"hi\"")).unwrap();
        assert_eq!(i32::from_le_bytes(out[0..4].try_into().unwrap()), 1);
        assert_eq!(&out[16..19], b"hi\0");
    }

    #[test]
    fn rejects_short_and_empty() {
        let mut short = [0u8; 100];
        assert!(write_qvm_script_token(&mut short, &token("hi")).is_err());
        let mut out = [0u8; QVM_SCRIPT_TOKEN_BYTES];
        assert!(write_qvm_script_token(&mut out, &token("\"\"")).is_ok());
        let empty = QvmScriptToken { type_code: 1, subtype: 0, integer_value: 0, float_value: 0.0, text: String::new() };
        assert!(write_qvm_script_token(&mut out, &empty).is_err());
        assert!(write_qvm_script_token(&mut out, &token("")).is_err());
    }
}
