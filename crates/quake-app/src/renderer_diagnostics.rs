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
pub const DIAGNOSTIC_COMMANDS: &[&str] = &[
    "imagelist",
    "shaderlist",
    "modellist",
    "skinlist",
    "modelist",
    "gfxinfo",
];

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
    let mut out = format!(
        "backend: {}\ndrawable: {}x{}\n",
        info.backend, info.width, info.height
    );
    match &info.driver {
        None => out.push_str("driver: software renderer\n"),
        Some((vendor, renderer, version, language)) => {
            out.push_str(&format!("vendor: {vendor}\nrenderer: {renderer}\nversion: {version}\nshadingLanguage: {language}\n"));
        }
    }
    out
}

/// Dispatch one diagnostic command through the host.
pub fn dispatch<H: DiagnosticsHost>(
    host: &mut H,
    command: &str,
    sorted: bool,
) -> Result<(), String> {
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
