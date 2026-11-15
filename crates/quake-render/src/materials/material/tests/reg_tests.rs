// SPDX-License-Identifier: GPL-2.0-or-later
//! Registration-program golden tests; expectations in `reg_goldens.rs`.

use super::super::*;
use std::collections::HashMap;

use super::reg_goldens::OBS;

struct StubHost {
    missing: String,
    ordinal: u64,
    events: Vec<String>,
    warnings: Vec<String>,
    sun_applied: bool,
    sky_init: Option<f64>,
    sky_finds: Vec<String>,
}

impl StubHost {
    fn new(missing: &str) -> StubHost {
        StubHost {
            missing: missing.to_string(),
            ordinal: 0,
            events: Vec::new(),
            warnings: Vec::new(),
            sun_applied: false,
            sky_init: None,
            sky_finds: Vec::new(),
        }
    }

    fn image(&mut self, label: &str) -> RegisteredImage {
        self.ordinal += 1;
        RegisteredImage {
            frame: FinishedStageImage {
                ordinal: self.ordinal,
            },
            tmu: 0,
        }
    }
}

impl ShaderRegistrationHost for StubHost {
    fn white_image(&self) -> RegisteredImage {
        RegisteredImage {
            frame: FinishedStageImage { ordinal: 900 },
            tmu: 0,
        }
    }
    fn default_image(&self) -> RegisteredImage {
        RegisteredImage {
            frame: FinishedStageImage { ordinal: 800 },
            tmu: 0,
        }
    }
    fn lightmap_image(&self) -> RegisteredImage {
        RegisteredImage {
            frame: FinishedStageImage { ordinal: 700 },
            tmu: 0,
        }
    }
    fn find_image(&mut self, request: &SourceImageRequest) -> Option<RegisteredImage> {
        self.events.push(format!("find:{}", request.name));
        if request.name.ends_with(".tga") {
            self.sky_finds.push(request.name.clone());
        }
        if request.name == self.missing {
            None
        } else {
            Some(self.image("found"))
        }
    }
    fn play_shader_cinematic(&mut self, name: &str) -> Option<RegisteredShaderVideo> {
        self.events.push(format!("video:{name}"));
        let image = self.image("video");
        Some(RegisteredShaderVideo {
            source: ShaderCinematicSource {
                path: name.to_string(),
            },
            image: image.clone(),
        })
    }
    fn apply_sun(&mut self, _sun: &RegisteredSun) {
        self.sun_applied = true;
    }
    fn initialize_sky_tex_coords(&mut self, height: f64) {
        self.sky_init = Some(height);
    }
    fn print_warning(&mut self, message: &str) {
        self.warnings.push(message.trim().to_string());
    }
}

fn program(text: &str) -> CompiledShaderRegistrationProgram {
    let entries = inspect_shader_script(text, "<shader>").expect("inspect");
    let entry = entries[0].clone();
    CompiledShaderRegistrationProgram {
        instructions: entry.instructions,
        terminal: entry.text_result,
    }
}

fn stage_str(stage: &RegisteredShaderStage) -> String {
    match stage {
        RegisteredShaderStage::Missing => "missing".to_string(),
        RegisteredShaderStage::Loaded { tmu, binding } => {
            let binding = match binding {
                FinishedStageBinding::Images { playback } => match playback {
                    FinishedImagePlayback::Single { .. } => "images".to_string(),
                    FinishedImagePlayback::Animation { frequency, frames } => {
                        format!("images:animation@{}:{}", js_num(*frequency), frames.len())
                    }
                },
                FinishedStageBinding::Video { .. } => "video:video".to_string(),
                FinishedStageBinding::RetainCurrentTexture => "retain".to_string(),
            };
            format!("{tmu}:{binding}")
        }
    }
}

fn js_num(value: f64) -> String {
    if value == value.trunc() && value.is_finite() && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

fn describe(registration: &RegisteredExplicitShader, host: &StubHost) -> String {
    let sky = match &registration.sky {
        None => "null".to_string(),
        Some(sky) => format!(
            "{}+{}@{}",
            if sky.outer.is_some() { "outer" } else { "-" },
            if sky.inner.is_some() { "inner" } else { "-" },
            js_num(sky.cloud_height)
        ),
    };
    let failure = match &registration.failure {
        None => "none".to_string(),
        Some(ShaderRegistrationFailure::MissingImage { request }) => {
            format!("missing-image:{}", request.name)
        }
        Some(ShaderRegistrationFailure::SourceText { error }) => {
            format!("source-text:{}:{}", error.line, error.column)
        }
    };
    [
        format!(
            "kind={}",
            if registration.kind == ExplicitKind::Defined {
                "defined"
            } else {
                "defaulted"
            }
        ),
        format!("name={}", registration.definition.name),
        format!(
            "stages={}",
            registration
                .stages
                .iter()
                .map(stage_str)
                .collect::<Vec<_>>()
                .join(",")
        ),
        format!("sky={sky}"),
        format!("failure={failure}"),
        format!(
            "warn={}",
            host.warnings
                .iter()
                .map(|warning| warning.split('\n').next().unwrap_or("").to_string())
                .collect::<Vec<_>>()
                .join(";")
        ),
    ]
    .join("\n")
}

#[test]
fn goldens_match() {
    let mut observed: HashMap<String, String> = HashMap::new();
    {
        let text = "m\n{\n{\nmap textures/a\n}\n{\nmap $lightmap\n}\nmixed\n}\n";
        let compiled = program(text);
        let mut host = StubHost::new("textures/a");
        let registration = compiled.register(&mut host).expect("register");
        observed.insert("missing-image".to_string(), describe(&registration, &host));
    }
    {
        let text = "s\n{\nskyParms env/outer 256 env/inner\nq3map_sun 1 1 1 1 90 0\n}\n";
        let compiled = program(text);
        let mut host = StubHost::new("");
        let registration = compiled.register(&mut host).expect("register");
        observed.insert(
            "sky-sun".to_string(),
            format!(
                "kind={}\nname={}\nstages={}\nsky={}\nsun={}\nfinds=outer:rt,bk,lf,ft,up,dn;inner:rt,bk,lf,ft,up,dn",
                if registration.kind == ExplicitKind::Defined { "defined" } else { "defaulted" },
                registration.definition.name,
                registration.stages.iter().map(stage_str).collect::<Vec<_>>().join(","),
                match &registration.sky {
                    None => "null".to_string(),
                    Some(sky) => format!(
                        "{}+{}@{}",
                        if sky.outer.is_some() { "outer" } else { "-" },
                        if sky.inner.is_some() { "inner" } else { "-" },
                        js_num(sky.cloud_height)
                    ),
                },
                if host.sun_applied { "applied" } else { "missing" },
            ),
        );
    }
    {
        let text =
            "v\n{\n{\nanimMap 5 textures/f1 textures/f2\n}\n{\nvideoMap textures/movie\n}\n}\n";
        let compiled = program(text);
        let mut host = StubHost::new("");
        let registration = compiled.register(&mut host).expect("register");
        observed.insert("anim-video".to_string(), describe(&registration, &host));
    }
    {
        let text = "b\n{\n{\nmap textures/ok\nbogus 1\n}\n}\n";
        let compiled = program(text);
        let mut host = StubHost::new("");
        let registration = compiled.register(&mut host).expect("register");
        observed.insert("source-text".to_string(), describe(&registration, &host));
    }
    {
        let text = "x\n{\n{\nmap textures/x\ntcmod scale 1 1\ntcmod scale 1 1\ntcmod scale 1 1\ntcmod scale 1 1\ntcmod scale 1 1\n}\n}\n";
        let compiled = program(text);
        let mut host = StubHost::new("");
        let result = compiled.register(&mut host);
        observed.insert("drop".to_string(), result.unwrap_err());
    }
    for (key, expected) in OBS {
        assert_eq!(
            observed.get(*key).expect("observed key"),
            *expected,
            "key {key}"
        );
    }
}
