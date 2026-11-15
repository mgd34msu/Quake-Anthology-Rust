// SPDX-License-Identifier: GPL-2.0-or-later
//! Catalog index kernels. Pure core of
//! `src/content/catalog/index.ts`.

/// Native Q3 module library names `Sys_LoadDll` searches for: Windows x86 first, then Linux i386.
pub const Q3_NATIVE_MODULES: [&str; 2] = ["qagamex86.dll", "qagamei386.so"];

/// `q3NativeModules`.
pub fn q3_native_modules(program_names: &[&str]) -> Vec<&'static str> {
    Q3_NATIVE_MODULES.iter().copied().filter(|name| program_names.contains(name)).collect()
}

/// Lexical absolute resolution, mirroring Node `path.resolve` (POSIX).
pub fn resolve_path(path: &str) -> String {
    let absolute = if path.starts_with('/') {
        path.to_string()
    } else {
        let cwd = std::env::current_dir().map(|cwd| cwd.to_string_lossy().into_owned()).unwrap_or_else(|_| "/".to_string());
        format!("{cwd}/{path}")
    };
    let mut segments: Vec<&str> = Vec::new();
    for segment in absolute.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    let mut result = String::from("/");
    result.push_str(&segments.join("/"));
    result
}

/// `gameWriteRedirect`: explicit redirect wins; otherwise the test root is
/// shared beneath `QTS_TEST_GAME_WRITE_ROOT` with a per-install hash folder.
pub fn game_write_redirect(explicit: Option<&str>, corpus_root: &str) -> Option<String> {
    if let Some(explicit) = explicit {
        if !explicit.is_empty() {
            return Some(resolve_path(explicit));
        }
    }
    let shared = std::env::var("QTS_TEST_GAME_WRITE_ROOT").ok().filter(|value| !value.is_empty())?;
    let folder = quake_foundation::sha256_hex(resolve_path(corpus_root).as_bytes())[..16].to_string();
    Some(format!("{}/{}", resolve_path(&shared), folder))
}

#[cfg(test)]
mod catalog_index_tests {
    use super::*;

    #[test]
    fn native_modules() {
        assert_eq!(q3_native_modules(&["qagamex86.dll", "qagamei386.so"]), Q3_NATIVE_MODULES);
        assert_eq!(q3_native_modules(&["qagamei386.so"]), vec!["qagamei386.so"]);
        assert!(q3_native_modules(&["progs.dat"]).is_empty());
        assert!(q3_native_modules(&[]).is_empty());
        assert!(q3_native_modules(&["QAGAMEX86.DLL"]).is_empty());
    }

    #[test]
    fn resolves_paths() {
        assert_eq!(resolve_path("/a/b/../c/./d"), "/a/c/d");
        assert_eq!(resolve_path("/a//b///"), "/a/b");
        assert_eq!(resolve_path("/"), "/");
        assert_eq!(resolve_path("/a/../../b"), "/b");
        assert_eq!(resolve_path("/a/b/.."), "/a");
    }

    #[test]
    fn redirects_writes() {
        // An explicit redirect wins over the environment.
        assert_eq!(game_write_redirect(Some("/tmp/writes/../out"), "/corpus"), Some("/tmp/out".to_string()));
        assert_eq!(game_write_redirect(Some(""), "/corpus"), None);
        // Without an explicit value the shared root comes from the environment.
        let key = "QTS_TEST_GAME_WRITE_ROOT";
        let previous = std::env::var(key).ok();
        std::env::set_var(key, "/tmp/shared");
        let redirected = game_write_redirect(None, "/corpus/root");
        let folder = quake_foundation::sha256_hex(b"/corpus/root")[..16].to_string();
        assert_eq!(redirected, Some(format!("/tmp/shared/{folder}")));
        assert_eq!(folder.len(), 16);
        match previous {
            Some(value) => std::env::set_var(key, value),
            None => std::env::remove_var(key),
        }
        assert_eq!(game_write_redirect(None, "/corpus/root").is_none(), std::env::var(key).is_err());
    }
}
