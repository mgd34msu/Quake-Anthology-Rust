
// ---------------------------------------------------------------------------
// Application capture root
// ---------------------------------------------------------------------------
//
// Port of `applicationCaptureRoot` (`app/bootstrap/capture.ts`): the capture
// root is the console config root for the user content root.

/// The capture root is the console config root.
pub fn application_capture_root(user_content_root: Option<&str>) -> String {
    match user_content_root {
        Some(root) => crate::scores::console_config_root(root),
        None => "console".to_string(),
    }
}

#[cfg(test)]
mod tests_care {
    use super::*;
    use crate::scores::console_config_root;

    #[test]
    fn capture_root_tracks_config_root() {
        let base = "C:\\Users\\id\\Documents\\Quake Anthology";
        let root = application_capture_root(Some(base));
        assert_eq!(root, console_config_root(base));
        assert_eq!(application_capture_root(None), "console");
    }
}
