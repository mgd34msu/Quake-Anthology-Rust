// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic guest file protection.
//! Port of `src/app/bootstrap/simulation/classic-guest-files.ts`
//! (`classicGuestFiles`): protected write extensions and
//! creation dispositions.

/// Protected write extensions (`\.(cfg|rc|dll|so|dylib|exe|bat|sh|pak|pk3|qvm|bsp)$`).
pub const PROTECTED_WRITE_EXTENSIONS: &[&str] = &[
    ".cfg", ".rc", ".dll", ".so", ".dylib", ".exe", ".bat", ".sh", ".pak", ".pk3", ".qvm", ".bsp",
];

/// Is `name` a protected write path?
pub fn is_protected_write(name: &str) -> bool {
    let lower = name.to_lowercase();
    PROTECTED_WRITE_EXTENSIONS
        .iter()
        .any(|extension| lower.ends_with(extension))
}

/// Creation dispositions are 1..=5.
pub fn valid_creation(creation: i32) -> bool {
    (1..=5).contains(&creation)
}

/// Open eligibility: refused opens read as missing files.
pub fn open_refused(write: bool, creation: i32, name: &str) -> bool {
    if !valid_creation(creation) {
        return false;
    }
    if !write && creation != 3 {
        return true;
    }
    if write && is_protected_write(name) {
        return true;
    }
    false
}

/// Backslash path normalization (`path.replaceAll("\\", "/")`).
pub fn normalize_path(path: &str) -> String {
    path.replace('\\', "/")
        .trim_start_matches("./")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_files() {
        assert!(is_protected_write("autoexec.cfg"));
        assert!(is_protected_write("game.dll"));
        assert!(!is_protected_write("progs.dat"));
        assert!(!is_protected_write("readme.txt"));
        assert!(valid_creation(1));
        assert!(valid_creation(5));
        assert!(!valid_creation(0));
        assert!(open_refused(false, 1, "x.txt"));
        assert!(open_refused(true, 2, "game.dll"));
        assert!(!open_refused(false, 3, "x.txt"));
        assert_eq!(normalize_path("..\\maps\\x.bsp"), "../maps/x.bsp");
    }
}
