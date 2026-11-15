// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the environment port.

use super::*;
use serde_json::json;
#[path = "tests/env_goldens.rs"]
mod env_goldens;

fn js_num(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let a = n.abs();
    if (1e-6..1e21).contains(&a) {
        let v: f64 = format!("{n:.11e}").parse().unwrap_or(n);
        let mut text = if v == v.trunc() && v.abs() < 1e15 {
            format!("{}", v as i64)
        } else {
            format!("{v}")
        };
        if text == "-0" {
            text = "0".to_string();
        }
        return text;
    }
    n.to_string()
}

fn serr<T>(r: &Result<T, String>, kind: &str) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(message) => format!("ERR:{kind}:{message}"),
    }
}

fn summary(envs: &[ReverbEnvironment]) -> String {
    envs.iter()
        .map(|environment| {
            format!(
                "{}:{}",
                js_num(environment.dimension),
                environment
                    .reverbs
                    .iter()
                    .map(|reverb| format!(
                        "{}={}",
                        reverb
                            .materials
                            .as_ref()
                            .map_or_else(|| "*".to_string(), |names| names.join("+")),
                        reverb.preset_index
                    ))
                    .collect::<Vec<_>>()
                    .join(";")
            )
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn parse(text: &str) -> (Vec<ReverbEnvironment>, Vec<String>, Option<String>) {
    let mut warns = Vec::new();
    let result = parse_environments(text, &mut |message| warns.push(message));
    match result {
        Ok(envs) => (envs, warns, None),
        Err(message) => (Vec::new(), warns, Some(message)),
    }
}

fn trace_stub(
    fraction: f64,
    material: Option<&str>,
    sky: bool,
) -> impl Fn([f64; 3], [f64; 3], [f64; 3], [f64; 3]) -> AudioTrace {
    let material = material.map(|text| text.to_string());
    move |_start, end, _mins, _maxs| AudioTrace {
        fraction,
        end,
        material: material.clone(),
        sky,
    }
}

#[test]
fn environments_match_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    let v = |got: &mut Vec<(String, String)>,
             name: &str,
             text: String,
             warn_format: &dyn Fn(&[ReverbEnvironment], &[String]) -> String| {
        let (envs, warns, error) = parse(&text);
        let value = match error {
            Some(message) if message == "JSON Parse error" => {
                "ERR:SyntaxError:JSON Parse error".to_string()
            }
            Some(message) => format!("ERR:Error:{message}"),
            None => warn_format(&envs, &warns),
        };
        got.push((name.to_string(), value));
    };

    let environments = || {
        parse_environments(
            r#"{"environments":[{"dimension":100,"reverbs":[{"materials":["*stone*"],"preset":"cave"},{"preset":"arena"}]},{"dimension":500,"reverbs":[{"materials":["metal"],"preset":"hangar"}]}]}"#,
            &mut |_| {},
        )
        .unwrap()
    };

    v(
        &mut got,
        "pen-empty",
        json!({ "environments": [] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-basic",
        json!({ "environments": [{ "dimension": 100, "reverbs": [{ "materials": ["*stone*"], "preset": "cave" }, { "preset": "arena" }] }] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-wildcard",
        json!({ "environments": [{ "reverbs": [{ "materials": "*all", "preset": "room" }] }] })
            .to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-unknown-preset",
        json!({ "environments": [{ "reverbs": [{ "preset": "nope" }] }] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-no-reverbs",
        json!({ "environments": [{ "dimension": 42 }] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-notenv",
        json!({ "foo": 1 }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-env-notobj",
        json!({ "environments": [42] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-dim-inf",
        "{\"environments\":[{\"dimension\":NaN,\"reverbs\":[]}]}".to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-dim-str",
        json!({ "environments": [{ "dimension": "x" }] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-reverbs-notarr",
        json!({ "environments": [{ "reverbs": {} }] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-reverb-notobj",
        json!({ "environments": [{ "reverbs": [1] }] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-wild-bad",
        json!({ "environments": [{ "reverbs": [{ "materials": "stone" }] }] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-mats-notstr",
        json!({ "environments": [{ "reverbs": [{ "materials": [1] }] }] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-mats-num",
        json!({ "environments": [{ "reverbs": [{ "materials": 5 }] }] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-preset-num",
        json!({ "environments": [{ "reverbs": [{ "preset": 5 }] }] }).to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );
    v(
        &mut got,
        "pen-syntax",
        "{bad".to_string(),
        &|envs, warns| format!("{}#{}", summary(envs), warns.join(";")),
    );

    {
        let envs = environments();
        let trace = trace_stub(0.5, None, false);
        let mut er = EnvironmentReverb::new(envs.clone(), &trace).unwrap();
        got.push((
            "env-init".into(),
            format!(
                "{}/{}",
                er.preset_index(),
                js_num(er.params().map_or(-1.0, |p| p.gain))
            ),
        ));
        let er_empty = EnvironmentReverb::new(vec![], &trace).unwrap();
        got.push((
            "env-params-null-when-empty".into(),
            er_empty.params().is_none().to_string(),
        ));
        let mut er_disabled = EnvironmentReverb::new(envs.clone(), &trace).unwrap();
        er_disabled.enabled = false;
        got.push((
            "env-disabled-params".into(),
            er_disabled.params().is_none().to_string(),
        ));
        er.update([0.0, 0.0, 0.0], 1000.0).unwrap();
        got.push((
            "env-update-plain".into(),
            format!(
                "{}/{}",
                er.preset_index(),
                js_num(er.params().unwrap().gain)
            ),
        ));
        er.update([5000.0, 0.0, 0.0], 1001.0).unwrap();
        got.push(("env-update-throttled".into(), er.preset_index().to_string()));
        er.update([5000.0, 0.0, 0.0], 1013.0).unwrap();
        got.push(("env-update-probe2".into(), er.preset_index().to_string()));
        got.push((
            "env-time-nan".into(),
            serr(&er.update([0.0, 0.0, 0.0], f64::NAN), "RangeError"),
        ));
        got.push((
            "env-time-inf".into(),
            serr(&er.update([0.0, 0.0, 0.0], f64::INFINITY), "RangeError"),
        ));
    }

    {
        let envs = parse_environments(
            r#"{"environments":[{"dimension":1000000000,"reverbs":[{"materials":["STONE"],"preset":"room"},{"preset":"arena"}]}]}"#,
            &mut |_| {},
        )
        .unwrap();
        let sky = trace_stub(0.2, Some("stone"), true);
        let mut er = EnvironmentReverb::new(envs.clone(), &sky).unwrap();
        er.update([0.0, 0.0, 0.0], 0.0).unwrap();
        got.push((
            "env-sky".into(),
            format!("{}/{}", er.preset_index(), er.preset_index() == 19),
        ));
        let stone = trace_stub(0.2, Some("Stone"), false);
        let mut er2 = EnvironmentReverb::new(envs.clone(), &stone).unwrap();
        er2.update([0.0, 0.0, 0.0], 0.0).unwrap();
        got.push(("env-material".into(), er2.preset_index().to_string()));
        let full = trace_stub(1.0, None, false);
        let mut er3 = EnvironmentReverb::new(envs.clone(), &full).unwrap();
        er3.update([0.0, 0.0, 0.0], 0.0).unwrap();
        got.push(("env-full".into(), er3.preset_index().to_string()));
        let metal = trace_stub(0.2, Some("metal"), false);
        let mut er4 = EnvironmentReverb::new(envs.clone(), &metal).unwrap();
        er4.update([0.0, 0.0, 0.0], 0.0).unwrap();
        got.push(("env-nomatch".into(), er4.preset_index().to_string()));
        let mut er5 = EnvironmentReverb::new(vec![], &stone).unwrap();
        er5.update([0.0, 0.0, 0.0], 0.0).unwrap();
        got.push(("env-empty-update".into(), "ok".to_string()));
        let switch = trace_stub(0.2, Some("stone"), false);
        let mut er6 = EnvironmentReverb::new(envs, &switch).unwrap();
        er6.lerp_seconds = 2.0;
        er6.update([0.0, 0.0, 0.0], 0.0).unwrap();
        er6.update([0.0, 0.0, 0.0], 1000.0).unwrap();
        got.push((
            "env-lerp-mid".into(),
            format!(
                "{}/{}",
                er6.preset_index(),
                js_num(er6.params().unwrap().gain)
            ),
        ));
        er6.update([0.0, 0.0, 0.0], 2500.0).unwrap();
        got.push((
            "env-lerp-end".into(),
            format!(
                "{}/{}",
                er6.preset_index(),
                js_num(er6.params().unwrap().gain)
            ),
        ));
    }

    let want: Vec<(String, String)> = env_goldens::OBS
        .iter()
        .filter(|(k, _)| k.starts_with("pen-") || k.starts_with("env-"))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}
