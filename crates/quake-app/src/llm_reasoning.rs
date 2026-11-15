// SPDX-License-Identifier: GPL-2.0-or-later
//! LLM reasoning effort and model reference table.
//! Pure core of `src/llm/models.ts` (`parseReasoningEffort`,
//! `fastestReasoningEffort`, `apiModel`, `promptCacheKey`): metadata
//! validation and the official reference efforts verified 2026-09-16.

use quake_foundation::sha256_hex;

/// Reasoning effort validation.
pub fn parse_reasoning_effort(value: Option<&str>) -> Option<String> {
    let value = value?;
    let effort = value.trim();
    assert!(
        !effort.is_empty() && effort.len() <= 256 && !effort.bytes().any(|byte| byte < 0x20 || byte == 0x7f),
        "The service returned invalid model metadata."
    );
    let mut chars = effort.chars();
    let first = chars.next().unwrap();
    assert!(first.is_ascii_lowercase(), "Invalid reasoning effort.");
    assert!(
        chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-'),
        "Invalid reasoning effort."
    );
    assert!(effort.len() <= 64, "Invalid reasoning effort.");
    Some(effort.to_string())
}

/// Fastest supported reasoning level, cheapest first.
pub fn fastest_reasoning_effort(efforts: &[String]) -> Option<String> {
    if efforts.is_empty() {
        return None;
    }
    for preferred in ["none", "minimal", "low"] {
        if efforts.iter().any(|effort| effort == preferred) {
            return Some(preferred.to_string());
        }
    }
    Some(efforts[0].clone())
}

/// Reference efforts by model id.
fn reference_efforts(id: &str) -> Option<Vec<String>> {
    let efforts: &[&str] = match id {
        "gpt-5" => &["minimal", "low", "medium", "high"],
        "gpt-5-pro" => &["high"],
        "gpt-5.2-pro" => &["medium", "high", "xhigh"],
        "gpt-5.4" => &["none", "low", "medium", "high", "xhigh"],
        "gpt-5.4-pro" => &["medium", "high", "xhigh"],
        "gpt-5.4-mini" => &["none", "low", "medium", "high", "xhigh"],
        "gpt-5.4-nano" => &["none", "low", "medium", "high", "xhigh"],
        "gpt-5.6-sol" => &["none", "low", "medium", "high", "xhigh", "max"],
        "gpt-5.1" => &["none", "low", "medium", "high"],
        "gpt-5.2" => &["none", "low", "medium", "high", "xhigh"],
        "gpt-5.5" => &["none", "low", "medium", "high", "xhigh"],
        "gpt-5.5-pro" => &["medium", "high", "xhigh"],
        "gpt-6-astra" => &["low", "medium", "high", "xhigh", "max"],
        "gpt-5.6-terra" => &["none", "low", "medium", "high", "xhigh", "max"],
        "gpt-5.6-luna" => &["none", "low", "medium", "high", "xhigh", "max"],
        _ => return None,
    };
    Some(efforts.iter().map(|effort| effort.to_string()).collect())
}

/// Strip a trailing `-YYYY-MM-DD` date suffix.
fn strip_date_suffix(id: &str) -> &str {
    let bytes = id.as_bytes();
    if bytes.len() >= 11 && bytes[bytes.len() - 11] == b'-' {
        let tail = &id[bytes.len() - 10..];
        let valid_digits = tail.bytes().enumerate().all(|(index, byte)| {
            if index == 4 || index == 7 {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        });
        if valid_digits {
            return &id[..bytes.len() - 11];
        }
    }
    id
}

/// LLM model with reference efforts.
#[derive(Clone, Debug, PartialEq)]
pub struct LlmModel {
    pub id: String,
    pub name: String,
    pub reasoning_efforts: Vec<String>,
    pub default_reasoning_effort: Option<String>,
    pub reasoning_source: &'static str,
    pub recommended: bool,
}

/// `apiModel`: reference efforts, unknown source, id as display name.
pub fn api_model(id: &str) -> LlmModel {
    let efforts = reference_efforts(strip_date_suffix(id));
    LlmModel {
        id: id.to_string(),
        name: id.to_string(),
        reasoning_efforts: efforts.clone().unwrap_or_default(),
        default_reasoning_effort: None,
        reasoning_source: if efforts.is_some() { "reference" } else { "unknown" },
        recommended: false,
    }
}

/// `parseApiModels`: a model list `data: [{id}]` becomes sorted models;
/// non-OpenAI services keep the unknown claim; non-chat ids are skipped
/// for OpenAI.
pub fn parse_api_models(data: &[&str], openai: bool) -> Vec<LlmModel> {
    let mut models: Vec<LlmModel> = Vec::new();
    for id in data {
        if openai && non_chat_id(id) {
            continue;
        }
        let model = if openai {
            api_model(id)
        } else {
            LlmModel {
                id: (*id).to_string(),
                name: (*id).to_string(),
                reasoning_efforts: Vec::new(),
                default_reasoning_effort: None,
                reasoning_source: "unknown",
                recommended: false,
            }
        };
        if let Some(existing) = models.iter_mut().find(|existing| existing.id == model.id) {
            *existing = model;
        } else {
            models.push(model);
        }
    }
    models.sort_by(|a, b| a.name.cmp(&b.name));
    models
}

fn non_chat_id(id: &str) -> bool {
    // Port of NON_CHAT in models.ts: audio/embedding/image/similarity models.
    let lower = id.to_ascii_lowercase();
    [
        "embedding", "whisper", "tts", "dall-e", "davinci", "babbage", "moderation", "text-search",
        "similarity", "transcribe", "speech", "realtime", "image",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
        || lower.starts_with("ada")
}

/// `parseCodexModels`: listed slug models with reasoning levels, sorted
/// by server priority; the first visible model becomes recommended. The
/// TS signature takes parsed JSON values; Rust takes typed inputs.
pub fn parse_codex_models(
    models: &[(String, Option<String>, Vec<String>, Option<String>, f64, bool)],
) -> Vec<LlmModel> {
    let mut prioritized: Vec<(f64, LlmModel)> = Vec::new();
    for (slug, display_name, efforts, default_effort, priority, is_default) in models {
        let model = LlmModel {
            id: slug.clone(),
            name: display_name.clone().unwrap_or_else(|| slug.clone()),
            reasoning_efforts: efforts.clone(),
            default_reasoning_effort: default_effort.clone().filter(|default| efforts.contains(default)),
            reasoning_source: "provider",
            recommended: *is_default,
        };
        prioritized.push(( *priority, model));
    }
    prioritized.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut ordered: Vec<LlmModel> = Vec::new();
    for (_, model) in prioritized {
        if let Some(existing) = ordered.iter_mut().find(|existing| existing.id == model.id) {
            *existing = model;
        } else {
            ordered.push(model);
        }
    }
    let first = ordered.first().map(|model| model.id.clone());
    for model in &mut ordered {
        model.recommended = first.as_ref() == Some(&model.id);
    }
    ordered
}

/// `promptCacheKey`: stable per-model cache key over the static prefix.
pub fn prompt_cache_key(model: &str) -> String {
    let stripped = model.strip_prefix("openai:").or_else(|| model.strip_prefix("openai/")).unwrap_or(model);
    sha256_hex(format!("quake-typescript:{stripped}").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasoning_effort_validation() {
        assert_eq!(parse_reasoning_effort(None), None);
        assert_eq!(parse_reasoning_effort(Some("low")), Some("low".to_string()));
        assert_eq!(parse_reasoning_effort(Some("  medium  ")), Some("medium".to_string()));
        assert!(std::panic::catch_unwind(|| parse_reasoning_effort(Some("Low"))).is_err());
        assert!(std::panic::catch_unwind(|| parse_reasoning_effort(Some("has space"))).is_err());
        assert!(std::panic::catch_unwind(|| parse_reasoning_effort(Some(""))).is_err());
    }

    #[test]
    fn fastest_picks_cheapest() {
        assert_eq!(fastest_reasoning_effort(&[]), None);
        let efforts = vec!["high".to_string(), "low".to_string()];
        assert_eq!(fastest_reasoning_effort(&efforts), Some("low".to_string()));
        let efforts = vec!["high".to_string(), "medium".to_string()];
        assert_eq!(fastest_reasoning_effort(&efforts), Some("high".to_string()));
    }

    #[test]
    fn reference_table_and_date_stripping() {
        let model = api_model("gpt-5.4");
        assert_eq!(model.reasoning_source, "reference");
        assert_eq!(model.reasoning_efforts.len(), 5);
        let dated = api_model("gpt-5.2-2025-08-07");
        assert_eq!(dated.reasoning_source, "reference");
        let unknown = api_model("gpt-9");
        assert_eq!(unknown.reasoning_source, "unknown");
        assert!(unknown.reasoning_efforts.is_empty());
    }

    #[test]
    fn api_model_list() {
        let models = parse_api_models(&["gpt-5.4", "text-embedding-3", "gpt-9"], true);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "gpt-5.4");
        assert_eq!(models[0].reasoning_source, "reference");
        assert_eq!(models[1].id, "gpt-9");
        assert_eq!(models[1].reasoning_source, "unknown");
        let all = parse_api_models(&["text-embedding-3"], false);
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn codex_model_list() {
        let models = parse_codex_models(&[
            ("gpt-5-low".into(), Some("GPT-5 Low".into()), vec!["low".into()], Some("low".into()), 20.0, false),
            ("gpt-5-high".into(), None, vec!["high".into()], None, 10.0, true),
        ]);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "gpt-5-high");
        assert_eq!(models[0].name, "gpt-5-high");
        assert!(models[0].recommended);
        assert!(!models[1].recommended);
        assert_eq!(models[1].default_reasoning_effort, Some("low".to_string()));
    }

    #[test]
    fn prompt_cache_key_strips_provider_prefix() {
        assert_eq!(prompt_cache_key("openai:gpt-5"), prompt_cache_key("gpt-5"));
        assert_eq!(prompt_cache_key("openai/gpt-5"), prompt_cache_key("gpt-5"));
        assert_ne!(prompt_cache_key("gpt-5"), prompt_cache_key("gpt-5.4"));
        assert_eq!(prompt_cache_key("gpt-5").len(), 64);
    }
}
