// SPDX-License-Identifier: GPL-2.0-or-later
//! View settings.
//! Port of `src/app/bootstrap/view-settings.ts` and the FOV
//! validator in `src/app/bootstrap/shared-setting-cvars.ts`.

/// `validateFieldOfView`: between 60 and 160 degrees.
pub fn validate_field_of_view(text: &str) -> Option<String> {
    let trimmed = text;
    let numeric = trimmed
        .chars()
        .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == '+' || ch == '-')
        && !trimmed.is_empty();
    if !numeric {
        return Some("Field of view must be between 60 and 160 degrees".to_string());
    }
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() && (60.0..=160.0).contains(&value) => None,
        Ok(_) => Some("Field of view must be between 60 and 160 degrees".to_string()),
        Err(_) => Some("Field of view must be between 60 and 160 degrees".to_string()),
    }
}

/// `cl_run` validator.
pub fn validate_run(value: &str) -> Option<String> {
    if value == "0" || value == "1" {
        None
    } else {
        Some("Always run must be 0 or 1".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_settings() {
        assert_eq!(validate_field_of_view("90"), None);
        assert_eq!(validate_field_of_view("60"), None);
        assert_eq!(validate_field_of_view("160"), None);
        assert!(validate_field_of_view("59").is_some());
        assert!(validate_field_of_view("161").is_some());
        assert!(validate_field_of_view("abc").is_some());
        assert_eq!(validate_run("1"), None);
        assert_eq!(validate_run("0"), None);
        assert!(validate_run("2").is_some());
    }
}
