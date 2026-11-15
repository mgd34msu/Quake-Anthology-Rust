// SPDX-License-Identifier: GPL-2.0-or-later
//! Renderer diagnostics.
//! Port of `src/app/bootstrap/renderer-diagnostics.ts`
//! (`registerRendererDiagnostics`).
//!
//! Source commands query the active owners at dispatch; snapshots
//! never execute resource queues. Command dispatch stays behind the
//! [`DiagnosticsHost`] seam; the tables and output formats are real
//! and tested.

/// Diagnostic command names in registration order.
pub const DIAGNOSTIC_COMMANDS: &[&str] = &["imagelist", "shaderlist", "modellist", "skinlist", "modelist", "gfxinfo"];

/// One resident image row (`imagelist`).
#[derive(Clone, Debug, PartialEq)]
pub struct ImageRow {
    pub ordinal: u32,
    pub width: u32,
    pub height: u32,
    pub encoding: String,
    pub mip_levels: u32,
    pub name: String,
}

/// One shader row (`shaderlist`).
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderRow {
    pub unfogged_passes: u32,
    pub lightmap_index: i32,
    pub iterator: String,
    pub sort: String,
    pub name: String,
}

/// One model row (`modellist`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelRow {
    pub handle: u32,
    pub kind: String,
    pub path: String,
}

/// One skin row (`skinlist`).
#[derive(Clone, Debug, PartialEq)]
pub struct SkinRow {
    pub handle: u32,
    pub path: String,
    pub surfaces: Vec<(String, String)>,
}

/// One display-mode row (`modelist`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModeRow {
    pub width: u32,
    pub height: u32,
    pub color_bits: u32,
    pub refresh_hz: u32,
}

/// `gfxinfo` report.
#[derive(Clone, Debug, PartialEq)]
pub struct GfxInfo {
    pub backend: String,
    pub width: u32,
    pub height: u32,
    pub driver: Option<(String, String, String, String)>,
}

/// Diagnostics host seam (`RendererDiagnosticServices` in TS).
pub trait DiagnosticsHost {
    fn images(&self) -> Vec<ImageRow>;
    fn shaders(&self, sorted: bool) -> Vec<ShaderRow>;
    fn models(&self) -> Option<Vec<ModelRow>>;
    fn skins(&self) -> Option<Vec<SkinRow>>;
    fn modes(&self) -> Vec<ModeRow>;
    fn gfx(&self) -> GfxInfo;
    fn print(&mut self, text: &str);
}

/// `imagelist` output.
pub fn image_list(rows: &[ImageRow]) -> String {
    let mut out = String::from("ordinal width height encoding mipLevels name\n");
    for row in rows {
        out.push_str(&format!(
            "{} {} {} {} {} {}\n",
            row.ordinal, row.width, row.height, row.encoding, row.mip_levels, row.name
        ));
    }
    out.push_str(&format!("{} resident images\n", rows.len()));
    out
}

/// `shaderlist` output.
pub fn shader_list(rows: &[ShaderRow]) -> String {
    let mut out = String::from("passes lightmap iterator sort name\n");
    for row in rows {
        out.push_str(&format!(
            "{} {} {} {} {}\n",
            row.unfogged_passes, row.lightmap_index, row.iterator, row.sort, row.name
        ));
    }
    out.push_str(&format!("{} registered shaders\n", rows.len()));
    out
}

/// `modellist` output: errors when no source client registry exists.
pub fn model_list(rows: Option<&[ModelRow]>) -> Result<String, String> {
    let Some(rows) = rows else {
        return Err("No active source client model registry".to_string());
    };
    let mut out = String::from("handle kind name\n");
    for row in rows {
        out.push_str(&format!("{} {} {}\n", row.handle, row.kind, row.path));
    }
    out.push_str(&format!("{} registered models\n", rows.len()));
    Ok(out)
}

/// `skinlist` output: errors when no source client registry exists.
pub fn skin_list(rows: Option<&[SkinRow]>) -> Result<String, String> {
    let Some(rows) = rows else {
        return Err("No active source client skin registry".to_string());
    };
    let mut out = String::new();
    for row in rows {
        out.push_str(&format!("{} {}\n", row.handle, row.path));
        for (surface, shader) in &row.surfaces {
            out.push_str(&format!("  {surface} = {shader}\n"));
        }
    }
    out.push_str(&format!("{} registered skins\n", rows.len()));
    Ok(out)
}

/// `modelist` output (display modes).
pub fn mode_list(rows: &[ModeRow]) -> String {
    let mut out = String::new();
    for (index, row) in rows.iter().enumerate() {
        out.push_str(&format!(
            "{index}: {}x{} {} bit {} Hz\n",
            row.width, row.height, row.color_bits, row.refresh_hz
        ));
    }
    out.push_str(&format!("{} display modes\n", rows.len()));
    out
}

/// `gfxinfo` output.
pub fn gfx_info(info: &GfxInfo) -> String {
    let mut out = format!("backend: {}\ndrawable: {}x{}\n", info.backend, info.width, info.height);
    match &info.driver {
        None => out.push_str("driver: software renderer\n"),
        Some((vendor, renderer, version, language)) => {
            out.push_str(&format!("vendor: {vendor}\nrenderer: {renderer}\nversion: {version}\nshadingLanguage: {language}\n"));
        }
    }
    out
}

/// Dispatch one diagnostic command through the host.
pub fn dispatch<H: DiagnosticsHost>(host: &mut H, command: &str, sorted: bool) -> Result<(), String> {
    match command {
        "imagelist" => {
            let out = image_list(&host.images());
            host.print(&out);
            Ok(())
        }
        "shaderlist" => {
            let out = shader_list(&host.shaders(sorted));
            host.print(&out);
            Ok(())
        }
        "modellist" => {
            let rows = host.models();
            let out = model_list(rows.as_deref())?;
            host.print(&out);
            Ok(())
        }
        "skinlist" => {
            let rows = host.skins();
            let out = skin_list(rows.as_deref())?;
            host.print(&out);
            Ok(())
        }
        "modelist" => {
            let out = mode_list(&host.modes());
            host.print(&out);
            Ok(())
        }
        "gfxinfo" => {
            let info = host.gfx();
            host.print(&gfx_info(&info));
            Ok(())
        }
        _ => Err(format!("Unknown renderer diagnostic: {command}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        printed: Vec<String>,
        with_registry: bool,
    }

    impl Host {
        fn new() -> Self {
            Self {
                printed: Vec::new(),
                with_registry: true,
            }
        }
    }

    impl DiagnosticsHost for Host {
        fn images(&self) -> Vec<ImageRow> {
            vec![ImageRow {
                ordinal: 1,
                width: 64,
                height: 64,
                encoding: "rgba".to_string(),
                mip_levels: 2,
                name: "menu-white".to_string(),
            }]
        }
        fn shaders(&self, _sorted: bool) -> Vec<ShaderRow> {
            vec![ShaderRow {
                unfogged_passes: 1,
                lightmap_index: 0,
                iterator: "surface".to_string(),
                sort: "portals".to_string(),
                name: "textures/shared/test".to_string(),
            }]
        }
        fn models(&self) -> Option<Vec<ModelRow>> {
            if self.with_registry {
                Some(vec![ModelRow {
                    handle: 3,
                    kind: "model".to_string(),
                    path: "models/x.md2".to_string(),
                }])
            } else {
                None
            }
        }
        fn skins(&self) -> Option<Vec<SkinRow>> {
            if self.with_registry {
                Some(vec![SkinRow {
                    handle: 1,
                    path: "models/player/skin.pcx".to_string(),
                    surfaces: vec![("head".to_string(), "shaders/head".to_string())],
                }])
            } else {
                None
            }
        }
        fn modes(&self) -> Vec<ModeRow> {
            vec![ModeRow {
                width: 1920,
                height: 1080,
                color_bits: 32,
                refresh_hz: 144,
            }]
        }
        fn gfx(&self) -> GfxInfo {
            GfxInfo {
                backend: "gl".to_string(),
                width: 1920,
                height: 1080,
                driver: None,
            }
        }
        fn print(&mut self, text: &str) {
            self.printed.push(text.to_string());
        }
    }

    #[test]
    fn command_table_order() {
        assert_eq!(
            DIAGNOSTIC_COMMANDS,
            &["imagelist", "shaderlist", "modellist", "skinlist", "modelist", "gfxinfo"]
        );
    }

    #[test]
    fn image_and_shader_lists() {
        let rows = vec![ImageRow {
            ordinal: 1,
            width: 64,
            height: 64,
            encoding: "rgba".to_string(),
            mip_levels: 2,
            name: "menu-white".to_string(),
        }];
        let out = image_list(&rows);
        assert!(out.starts_with("ordinal width height encoding mipLevels name\n"));
        assert!(out.ends_with("1 resident images\n"));
        let shaders = vec![ShaderRow {
            unfogged_passes: 1,
            lightmap_index: 0,
            iterator: "surface".to_string(),
            sort: "portals".to_string(),
            name: "textures/shared/test".to_string(),
        }];
        let out = shader_list(&shaders);
        assert!(out.contains("textures/shared/test"));
        assert!(out.ends_with("1 registered shaders\n"));
    }

    #[test]
    fn model_and_skin_lists_require_registry() {
        assert_eq!(model_list(None), Err("No active source client model registry".to_string()));
        assert_eq!(skin_list(None), Err("No active source client skin registry".to_string()));
        let models = vec![ModelRow {
            handle: 3,
            kind: "model".to_string(),
            path: "models/x.md2".to_string(),
        }];
        assert!(model_list(Some(&models)).unwrap().contains("models/x.md2"));
        let skins = vec![SkinRow {
            handle: 1,
            path: "models/player/skin.pcx".to_string(),
            surfaces: vec![("head".to_string(), "shaders/head".to_string())],
        }];
        assert!(skin_list(Some(&skins)).unwrap().contains("head = shaders/head"));
    }

    #[test]
    fn mode_and_gfx_lists() {
        let modes = vec![ModeRow {
            width: 1920,
            height: 1080,
            color_bits: 32,
            refresh_hz: 144,
        }];
        let out = mode_list(&modes);
        assert!(out.contains("0: 1920x1080 32 bit 144 Hz"));
        assert!(out.ends_with("1 display modes\n"));
        let gfx = GfxInfo {
            backend: "gl".to_string(),
            width: 1920,
            height: 1080,
            driver: None,
        };
        assert!(gfx_info(&gfx).contains("driver: software renderer"));
        let gl = GfxInfo {
            driver: Some(("v".to_string(), "r".to_string(), "1.0".to_string(), "130".to_string())),
            ..gfx
        };
        assert!(gfx_info(&gl).contains("shadingLanguage: 130"));
    }

    #[test]
    fn dispatch_routes_and_rejects_unknown() {
        let mut host = Host::new();
        dispatch(&mut host, "imagelist", false).unwrap();
        assert!(host.printed.last().unwrap().contains("menu-white"));
        assert_eq!(dispatch(&mut host, "nope", false), Err("Unknown renderer diagnostic: nope".to_string()));
        host.with_registry = false;
        assert!(dispatch(&mut host, "modellist", false).is_err());
    }
}
