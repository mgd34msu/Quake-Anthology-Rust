
// ---------------------------------------------------------------------------
// Mounts resource gate
// ---------------------------------------------------------------------------
//
// Port of `canDownloadResource` (`content/mounts/index.ts`): Q2 archive
// members under `maps/` cannot be downloaded.

/// Whether a resource may be downloaded.
pub fn can_download_resource(content_identity: &str, provenance_kind: &str, requested_path: &str) -> bool {
    !(content_identity.starts_with("q2:")
        && provenance_kind == "archive"
        && requested_path.to_ascii_lowercase().starts_with("maps/"))
}

#[cfg(test)]
mod tests_cdl {
    use super::*;

    #[test]
    fn gate() {
        assert!(!can_download_resource("q2:base", "archive", "maps/e1m1.bsp"));
        assert!(!can_download_resource("q2:base", "archive", "Maps/E1M1.bsp"));
        assert!(can_download_resource("q2:base", "archive", "models/x.md2"));
        assert!(can_download_resource("q2:base", "loose", "maps/e1m1.bsp"));
        assert!(can_download_resource("q1:base", "archive", "maps/e1m1.bsp"));
        assert!(can_download_resource("q3:base", "archive", "maps/e1m1.bsp"));
    }
}
