// SPDX-License-Identifier: GPL-2.0-or-later
//! Native library discovery.
//! Port of `src/platform/native-libraries.ts`
//! (`nativeLibraryCandidates`, `defaultOpenGlDriver`).

use std::path::Path;

/// Native library kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeLibrary {
    Sdl2,
    Sdl3,
    Gl,
    Vorbisfile,
    Theoradec,
    Freetype,
}

impl NativeLibrary {
    /// Environment variable for an override.
    pub fn variable(&self) -> &'static str {
        match self {
            NativeLibrary::Sdl2 => "QUAKE_SDL2_LIBRARY",
            NativeLibrary::Sdl3 => "QUAKE_SDL3_LIBRARY",
            NativeLibrary::Gl => "QUAKE_GL_LIBRARY",
            NativeLibrary::Vorbisfile => "QUAKE_VORBISFILE_LIBRARY",
            NativeLibrary::Theoradec => "QUAKE_THEORA_LIBRARY",
            NativeLibrary::Freetype => "QUAKE_FREETYPE_LIBRARY",
        }
    }

    fn linux_names(&self) -> &'static [&'static str] {
        match self {
            NativeLibrary::Sdl2 => &["libSDL2-2.0.so.0", "libSDL2.so"],
            NativeLibrary::Sdl3 => &["libSDL3.so.0", "libSDL3.so"],
            NativeLibrary::Gl => &["libGL.so.1", "libGL.so"],
            NativeLibrary::Vorbisfile => &["libvorbisfile.so.3", "libvorbisfile.so"],
            NativeLibrary::Theoradec => &["libtheoradec.so.2", "libtheoradec.so"],
            NativeLibrary::Freetype => &["libfreetype.so.6", "libfreetype.so"],
        }
    }

    fn win32_names(&self) -> &'static [&'static str] {
        match self {
            NativeLibrary::Sdl3 => &["SDL3.dll"],
            NativeLibrary::Sdl2 => &["SDL2.dll"],
            NativeLibrary::Gl => &["opengl32.dll"],
            NativeLibrary::Vorbisfile => &["libvorbisfile-3.dll", "vorbisfile.dll"],
            NativeLibrary::Theoradec => &["libtheoradec-1.dll", "theoradec.dll"],
            NativeLibrary::Freetype => &["freetype.dll", "libfreetype-6.dll", "freetype6.dll"],
        }
    }

    fn darwin_names(&self) -> Vec<String> {
        match self {
            NativeLibrary::Sdl3 => vec!["libSDL3.0.dylib".to_string(), "libSDL3.dylib".to_string()],
            NativeLibrary::Sdl2 => vec![
                "libSDL2-2.0.0.dylib".to_string(),
                "libSDL2.dylib".to_string(),
            ],
            NativeLibrary::Gl => vec![default_open_gl_driver("darwin").to_string()],
            NativeLibrary::Vorbisfile => vec![
                "libvorbisfile.3.dylib".to_string(),
                "libvorbisfile.dylib".to_string(),
            ],
            NativeLibrary::Theoradec => vec![
                "libtheoradec.2.dylib".to_string(),
                "libtheoradec.dylib".to_string(),
            ],
            NativeLibrary::Freetype => vec![
                "libfreetype.6.dylib".to_string(),
                "libfreetype.dylib".to_string(),
            ],
        }
    }
}

/// Discovery options (current process values by default).
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct NativeLibraryOptions {
    pub platform: Option<String>,
    pub exec_path: Option<String>,
    pub home_directory: Option<String>,
    pub environment: Vec<(String, String)>,
}

impl NativeLibraryOptions {
    fn env(&self, variable: &str) -> Option<String> {
        self.environment
            .iter()
            .find(|(name, _)| name == variable)
            .map(|(_, value)| value.clone())
    }
}

/// Ordered loader inputs, not evidence that a library exists or can be loaded.
pub fn native_library_candidates(
    kind: NativeLibrary,
    options: &NativeLibraryOptions,
) -> Result<Vec<String>, String> {
    let variable = kind.variable();
    if let Some(override_path) = options.env(variable) {
        if override_path.is_empty() || override_path.contains('\0') {
            return Err(format!("{variable} must be nonempty and contain no NUL"));
        }
        return Ok(vec![override_path]);
    }
    let platform = options
        .platform
        .clone()
        .unwrap_or_else(|| std::env::consts::OS.to_string());
    let exec_path = options
        .exec_path
        .clone()
        .unwrap_or_else(|| std::env::args().next().unwrap_or_default());
    let executable_directory = Path::new(&exec_path)
        .parent()
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_default();
    let join = |directory: &str, name: &str| {
        if directory.is_empty() {
            name.to_string()
        } else {
            format!("{directory}/{name}")
        }
    };
    let mut names: Vec<String> = Vec::new();
    let mut installed: Vec<String> = Vec::new();
    match platform.as_str() {
        "linux" => {
            names = kind
                .linux_names()
                .iter()
                .map(|name| name.to_string())
                .collect();
        }
        "win32" => {
            names = kind
                .win32_names()
                .iter()
                .map(|name| name.to_string())
                .collect();
        }
        "darwin" => {
            names = kind.darwin_names();
            for directory in ["/opt/homebrew/lib", "/usr/local/lib"] {
                for name in &names {
                    installed.push(join(directory, name));
                }
            }
            if matches!(kind, NativeLibrary::Sdl2 | NativeLibrary::Sdl3) {
                let framework = match kind {
                    NativeLibrary::Sdl3 => "SDL3.framework/SDL3",
                    _ => "SDL2.framework/SDL2",
                };
                let home = options
                    .home_directory
                    .clone()
                    .unwrap_or_else(|| std::env::var("HOME").unwrap_or_default());
                for directory in [
                    executable_directory.clone(),
                    join(&home, "Library/Frameworks"),
                    "/Library/Frameworks".to_string(),
                ] {
                    installed.push(join(&directory, framework));
                }
            }
        }
        _ => {
            return Err(format!(
                "Native {} libraries are unsupported on {platform}",
                kind.variable().to_lowercase().replace("quake_", "").replace("_library", "")
            ))
        }
    }
    let mut result: Vec<String> = names
        .iter()
        .map(|name| join(&executable_directory, name))
        .collect();
    result.extend(installed);
    result.extend(names);
    Ok(result)
}

/// Default OpenGL driver path per platform.
pub fn default_open_gl_driver(platform: &str) -> &'static str {
    match platform {
        "linux" => "libGL.so.1",
        "darwin" => "/System/Library/Frameworks/OpenGL.framework/Libraries/libGL.dylib",
        "win32" => "opengl32.dll",
        _ => "libGL.so.1",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(platform: &str) -> NativeLibraryOptions {
        NativeLibraryOptions {
            platform: Some(platform.to_string()),
            exec_path: Some("/usr/bin/quake".to_string()),
            home_directory: Some("/home/u".to_string()),
            environment: Vec::new(),
        }
    }

    #[test]
    fn env_override_wins() {
        let mut options = options("linux");
        options
            .environment
            .push(("QUAKE_SDL2_LIBRARY".to_string(), "/opt/sdl.so".to_string()));
        assert_eq!(
            native_library_candidates(NativeLibrary::Sdl2, &options).unwrap(),
            vec!["/opt/sdl.so".to_string()]
        );
    }

    #[test]
    fn env_override_validates() {
        let mut options = options("linux");
        options
            .environment
            .push(("QUAKE_GL_LIBRARY".to_string(), "".to_string()));
        assert!(native_library_candidates(NativeLibrary::Gl, &options).is_err());
    }

    #[test]
    fn linux_candidates() {
        let result = native_library_candidates(NativeLibrary::Sdl2, &options("linux")).unwrap();
        assert_eq!(result[0], "/usr/bin/libSDL2-2.0.so.0");
        assert_eq!(result[1], "/usr/bin/libSDL2.so");
        assert_eq!(result[2], "libSDL2-2.0.so.0");
        assert_eq!(result[3], "libSDL2.so");
    }

    #[test]
    fn darwin_sdl3_frameworks() {
        let result =
            native_library_candidates(NativeLibrary::Sdl3, &options("darwin")).unwrap();
        assert!(result.iter().any(|path| path == "/opt/homebrew/lib/libSDL3.0.dylib"));
        assert!(result
            .iter()
            .any(|path| path == "/Library/Frameworks/SDL3.framework/SDL3"));
        assert!(result.contains(&"/usr/bin/libSDL3.0.dylib".to_string()));
    }

    #[test]
    fn unsupported_platform_errors() {
        assert!(native_library_candidates(NativeLibrary::Gl, &options("freebsd")).is_err());
    }

    #[test]
    fn gl_drivers() {
        assert_eq!(default_open_gl_driver("linux"), "libGL.so.1");
        assert_eq!(default_open_gl_driver("win32"), "opengl32.dll");
        assert!(default_open_gl_driver("darwin").ends_with("libGL.dylib"));
    }
}
