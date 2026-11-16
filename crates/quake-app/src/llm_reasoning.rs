// SPDX-License-Identifier: GPL-2.0-or-later
//! LLM reasoning effort and model reference table.
//! Pure core of `src/llm/models.ts` (`parseReasoningEffort`,
//! `fastestReasoningEffort`, `apiModel`, `promptCacheKey`): metadata
//! validation and the official reference efforts verified 2026-09-16.

use quake_core::llm_client::{
    check_request_abort, fetch_llm_response, read_responses, request_chat_completions,
    request_openai_responses_at, LlmError, TransportRequest,
};
use quake_foundation::sha256_hex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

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

// ---------------------------------------------------------------------------
// Live layer: Codex requests, model discovery, production wiring.
// Reuses the `llm_client` transport seams (`fetch_llm_response`,
// `read_responses`, `request_chat_completions`,
// `request_openai_responses_at`); the plaintext transport reports the
// named TLS remainder for every production `https://` endpoint below
// (documented host remainder: builds need a TLS client to reach
// `chatgpt.com` / `api.openai.com` in production; `*_at` endpoints
// take an explicit URL so loopback tests run over plaintext HTTP).
// ---------------------------------------------------------------------------

/// Production Codex responses endpoint (`llm/codex.ts`).
pub const CODEX_RESPONSES_URL: &str = "https://chatgpt.com/backend-api/codex/responses";
/// Production Codex models endpoint (`llm/models.ts`, Codex 0.162.1 compat).
pub const CODEX_MODELS_URL: &str =
    "https://chatgpt.com/backend-api/codex/models?client_version=0.162.1";
/// Production OpenAI models base (`llm/models.ts`).
pub const OPENAI_MODELS_BASE: &str = "https://api.openai.com/v1";
/// `modelJson` size cap (`llm/models.ts`).
pub const MODEL_LIST_LIMIT: usize = 4_194_304;

fn base64url_decode(segment: &str) -> Result<Vec<u8>, ()> {
    fn value(byte: u8) -> Option<u32> {
        match byte {
            b'A'..=b'Z' => Some((byte - b'A') as u32),
            b'a'..=b'z' => Some((byte - b'a' + 26) as u32),
            b'0'..=b'9' => Some((byte - b'0' + 52) as u32),
            b'-' => Some(62),
            b'_' => Some(63),
            _ => None,
        }
    }
    if segment.is_empty() || !segment.bytes().all(|b| value(b).is_some()) {
        return Err(());
    }
    let mut out = Vec::new();
    let bytes = segment.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let chunk = &bytes[index..usize::min(index + 4, bytes.len())];
        if chunk.len() == 1 {
            return Err(());
        }
        let mut accumulator: u32 = 0;
        for byte in chunk {
            accumulator = (accumulator << 6) | value(*byte).unwrap();
        }
        let bits = chunk.len() * 6;
        let bytes_out = bits / 8;
        for take in 0..bytes_out {
            let shift = bits - 8 * (take + 1);
            out.push((accumulator >> shift) as u8);
        }
        index += chunk.len();
    }
    Ok(out)
}

/// `subscriptionAccountId` (`llm/codex.ts`): JWT payload
/// `https://api.openai.com/auth.chatgpt_account_id`.
/// Any malformed token reports the TS sign-in message.
pub fn subscription_account_id(token: &str) -> Result<String, LlmError> {
    let error = || LlmError::message("Subscription credential has no valid ChatGPT account ID. Sign in again.");
    let payload = token.split('.').nth(1).ok_or_else(error)?;
    if !payload.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') || payload.is_empty() {
        return Err(error());
    }
    let bytes = base64url_decode(payload).map_err(|_| error())?;
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| error())?;
    let auth = value
        .get("https://api.openai.com/auth")
        .and_then(|item| item.as_object())
        .ok_or_else(error)?;
    let id = auth
        .get("chatgpt_account_id")
        .and_then(|item| item.as_str())
        .ok_or_else(error)?;
    if id.trim().is_empty() || id.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err(error());
    }
    Ok(id.to_string())
}

fn codex_model_name(model: &str) -> String {
    model
        .strip_prefix("openai:")
        .or_else(|| model.strip_prefix("openai/"))
        .unwrap_or(model)
        .to_string()
}

fn codex_user_agent() -> String {
    let os = std::env::consts::OS;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    // `node:os` release has no std equivalent; the kernel release is
    // host-provided (documented remainder) and only colors the header.
    let release = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|text| text.trim().to_string())
        .unwrap_or_else(|_| "0".to_string());
    format!("pi ({os} {release}; {arch})")
}

static SESSION_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `crypto.randomUUID()` stand-in: 16 pseudo-random bytes shaped as
/// a v4 UUID. `/dev/urandom` when available, else time/pid/counter
/// mixing for tests.
fn generated_session_id() -> String {
    let mut bytes = [0u8; 16];
    let mut filled = false;
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        filled = file.read_exact(&mut bytes).is_ok();
    }
    if !filled {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|span| span.as_nanos() as u64)
            .unwrap_or(0);
        let counter = SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
        let seed = nanos ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ counter;
        for index in 0..16 {
            bytes[index] = ((seed >> ((index % 8) * 8)) ^ (index as u64).wrapping_mul(0x85eb_ca6b) ^ counter) as u8;
        }
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

fn session_id_of(input: &TransportRequest) -> String {
    input.session_id.clone().unwrap_or_else(generated_session_id)
}

/// `requestCodex` (`llm/codex.ts`) at an explicit endpoint: Codex
/// Responses SSE over the `llm_client` transport. `access_token` is
/// the subscription credential's bearer token.
pub fn request_codex_at(
    input: &TransportRequest,
    access_token: &str,
    url: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    check_request_abort(cancelled)?;
    let account_id = subscription_account_id(access_token)?;
    let session = session_id_of(input);
    let model = codex_model_name(&input.model);
    let instructions = if input.instructions.trim().is_empty() {
        "You are a helpful assistant.".to_string()
    } else {
        input.instructions.trim().to_string()
    };
    let mut body = serde_json::Map::new();
    body.insert("model".to_string(), serde_json::Value::String(model.clone()));
    body.insert("store".to_string(), serde_json::Value::Bool(false));
    body.insert("stream".to_string(), serde_json::Value::Bool(true));
    body.insert("instructions".to_string(), serde_json::Value::String(instructions));
    body.insert(
        "input".to_string(),
        serde_json::json!([{"role": "user", "content": [{"type": "input_text", "text": input.prompt}]}]),
    );
    if let Some(effort) = &input.reasoning_effort {
        body.insert("reasoning".to_string(), serde_json::json!({"effort": effort}));
    }
    body.insert("text".to_string(), serde_json::json!({"verbosity": "low"}));
    body.insert("prompt_cache_key".to_string(), serde_json::Value::String(prompt_cache_key(&model)));
    let payload = serde_json::to_string(&serde_json::Value::Object(body))
        .map_err(|_| LlmError::message("Invalid LLM response."))?;
    let headers = vec![
        ("authorization".to_string(), format!("Bearer {access_token}")),
        ("chatgpt-account-id".to_string(), account_id),
        ("originator".to_string(), "pi".to_string()),
        ("OpenAI-Beta".to_string(), "responses=experimental".to_string()),
        ("accept".to_string(), "text/event-stream".to_string()),
        ("content-type".to_string(), "application/json".to_string()),
        ("User-Agent".to_string(), codex_user_agent()),
        ("session_id".to_string(), session),
    ];
    let response = fetch_llm_response(url, "POST", &headers, payload.as_bytes(), cancelled, Duration::from_secs(120))?;
    if !response.ok() {
        quake_core::llm_client::cancel_response_body(&response);
        return Err(LlmError::http(response.status));
    }
    read_responses(input, &response.body, response.status, response.content_type().as_deref(), "Subscription", false, cancelled, on_text)
}

/// Production `requestCodex`: the `https://` endpoint reports the
/// transport's named TLS remainder in plaintext builds.
pub fn request_codex(
    input: &TransportRequest,
    access_token: &str,
    cancelled: &AtomicBool,
    on_text: Option<&mut dyn FnMut(&str)>,
) -> Result<String, LlmError> {
    request_codex_at(input, access_token, CODEX_RESPONSES_URL, cancelled, on_text)
}

// ---------------------------------------------------------------------------
// Model discovery (`llm/models.ts`) over the `llm_client` transport.
// ---------------------------------------------------------------------------

fn settings_error(message: &str) -> LlmError {
    LlmError::message(message)
}

fn model_body(
    response: &quake_core::llm_client::LlmHttpResponse,
    cancelled: &AtomicBool,
) -> Result<serde_json::Value, LlmError> {
    check_request_abort(cancelled)?;
    if response.body.len() > MODEL_LIST_LIMIT {
        return Err(settings_error("The service model list exceeded the size limit."));
    }
    if response.body.is_empty() {
        return Err(settings_error("The service returned an empty model list response."));
    }
    let value: serde_json::Value = serde_json::from_slice(&response.body)
        .map_err(|_| settings_error("The service returned an invalid model list response."))?;
    check_request_abort(cancelled)?;
    Ok(value)
}

/// `string()` in `llm/models.ts`: trimmed, bounded, control-free id.
fn model_id(text: &serde_json::Value) -> Result<String, LlmError> {
    let text = text.as_str().ok_or_else(|| settings_error("The service returned invalid model metadata."))?;
    if text.trim().is_empty() || text.len() > 256 || text.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(settings_error("The service returned invalid model metadata."));
    }
    Ok(text.trim().to_string())
}

/// `parseReasoningEffort` over a JSON scalar (null -> None).
fn json_reasoning_effort(value: Option<&serde_json::Value>) -> Result<Option<String>, LlmError> {
    match value {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() || trimmed.len() > 256 || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
                return Err(settings_error("The service returned invalid model metadata."));
            }
            if trimmed.len() > 64 {
                return Err(settings_error("Invalid reasoning effort."));
            }
            if !trimmed.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-') {
                return Err(settings_error("Invalid reasoning effort."));
            }
            let first = trimmed.as_bytes().first().copied().unwrap_or(b'!');
            if !first.is_ascii_lowercase() {
                return Err(settings_error("Invalid reasoning effort."));
            }
            Ok(Some(trimmed.to_string()))
        }
        Some(_) => Err(settings_error("Invalid reasoning effort.")),
    }
}

/// `parseApiModels` over the raw `data` list (validating ids first).
pub fn parse_api_models_value(value: &serde_json::Value, openai: bool) -> Result<Vec<LlmModel>, LlmError> {
    let data = value
        .get("data")
        .and_then(|item| item.as_array())
        .ok_or_else(|| settings_error("The service returned an invalid model list."))?;
    let ids: Vec<String> = data
        .iter()
        .map(|item| model_id(item.get("id").unwrap_or(&serde_json::Value::Null)))
        .collect::<Result<Vec<_>, _>>()?;
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    Ok(parse_api_models(&refs, openai))
}

/// `parseCodexModels` over the raw `models` list.
pub fn parse_codex_models_value(value: &serde_json::Value) -> Result<Vec<LlmModel>, LlmError> {
    let list = value
        .get("models")
        .and_then(|item| item.as_array())
        .ok_or_else(|| settings_error("The subscription service returned an invalid model list."))?;
    let mut typed: Vec<(String, Option<String>, Vec<String>, Option<String>, f64, bool)> = Vec::new();
    for item in list {
        let record = item
            .as_object()
            .ok_or_else(|| settings_error("The subscription service returned an invalid model list."))?;
        if record.get("visibility").and_then(|item| item.as_str()) != Some("list") {
            continue;
        }
        let slug = model_id(record.get("slug").unwrap_or(&serde_json::Value::Null))?;
        let levels = record
            .get("supported_reasoning_levels")
            .and_then(|item| item.as_array())
            .ok_or_else(|| settings_error("The subscription service returned invalid reasoning choices."))?;
        let mut efforts: Vec<String> = Vec::new();
        for level in levels {
            let effort = json_reasoning_effort(level.get("effort"))?
                .ok_or_else(|| settings_error("The subscription service returned invalid reasoning choices."))?;
            if !efforts.contains(&effort) {
                efforts.push(effort);
            }
        }
        let default_effort = json_reasoning_effort(record.get("default_reasoning_level"))?;
        let priority = record
            .get("priority")
            .and_then(|item| item.as_f64())
            .filter(|number| number.is_finite())
            .ok_or_else(|| settings_error("The subscription service returned invalid model priority metadata."))?;
        let display = match record.get("display_name") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(text)) => Some(model_id(&serde_json::Value::String(text.clone()))?),
            Some(_) => return Err(settings_error("The subscription service returned an invalid model list.")),
        };
        let is_default = record.get("is_default").and_then(|item| item.as_bool()).unwrap_or(false);
        typed.push((slug, display, efforts, default_effort, priority, is_default));
    }
    Ok(parse_codex_models(&typed))
}

/// `discoverApiModels` at an explicit base URL.
pub fn discover_api_models_at(
    base_url: &str,
    api_key: &str,
    openai: bool,
    cancelled: &AtomicBool,
) -> Result<Vec<LlmModel>, LlmError> {
    check_request_abort(cancelled)?;
    let url = format!("{}/models", base_url.trim_end_matches('/'));
    let headers = vec![
        ("authorization".to_string(), format!("Bearer {api_key}")),
        ("accept".to_string(), "application/json".to_string()),
    ];
    let response = fetch_llm_response(&url, "GET", &headers, &[], cancelled, Duration::from_secs(30))?;
    if !response.ok() {
        quake_core::llm_client::cancel_response_body(&response);
        return Err(LlmError::http(response.status));
    }
    parse_api_models_value(&model_body(&response, cancelled)?, openai)
}

/// `discoverCodexModels` at an explicit URL.
pub fn discover_codex_models_at(
    access_token: &str,
    url: &str,
    cancelled: &AtomicBool,
) -> Result<Vec<LlmModel>, LlmError> {
    check_request_abort(cancelled)?;
    let account_id = subscription_account_id(access_token)?;
    let headers = vec![
        ("authorization".to_string(), format!("Bearer {access_token}")),
        ("chatgpt-account-id".to_string(), account_id),
        ("originator".to_string(), "pi".to_string()),
        ("accept".to_string(), "application/json".to_string()),
    ];
    let response = fetch_llm_response(url, "GET", &headers, &[], cancelled, Duration::from_secs(30))?;
    if !response.ok() {
        quake_core::llm_client::cancel_response_body(&response);
        return Err(LlmError::http(response.status));
    }
    parse_codex_models_value(&model_body(&response, cancelled)?)
}

/// Production `discoverCodexModels` (TLS remainder in plaintext builds).
pub fn discover_codex_models(
    access_token: &str,
    cancelled: &AtomicBool,
) -> Result<Vec<LlmModel>, LlmError> {
    discover_codex_models_at(access_token, CODEX_MODELS_URL, cancelled)
}

// ---------------------------------------------------------------------------
// Production transport wiring (`llm/settings.ts` `requestDirect`).
// ---------------------------------------------------------------------------

/// Stable session fingerprint for `LlmSession` invalidation
/// (provider + model + reasoning effort over the session).
pub fn session_fingerprint(provider: &str, model: &str, effort: Option<&str>) -> String {
    format!("{provider}\0{model}\0{}", effort.unwrap_or(""))
}

/// Production transport over the `llm_client` seams: subscription
/// (Codex) / API (OpenAI Responses) / other (Chat Completions).
/// URL overrides allow plaintext loopback tests; production defaults
/// report the TLS remainder.
pub struct ProductionLlmTransport {
    pub subscription_token: Option<String>,
    pub api_key: Option<String>,
    pub other_key: Option<String>,
    pub other_base_url: Option<String>,
    pub codex_url: Option<String>,
    pub codex_models_url: Option<String>,
    pub openai_responses_url: Option<String>,
    pub openai_models_base: Option<String>,
}

impl ProductionLlmTransport {
    fn missing_key(&self) -> LlmError {
        settings_error("Paste an API key before loading models.")
    }
    fn subscription_token(&self) -> Result<&str, LlmError> {
        self.subscription_token
            .as_deref()
            .ok_or_else(|| settings_error("Sign in with ChatGPT before using the subscription provider."))
    }
    fn request_subscription(
        &self,
        input: &TransportRequest,
        cancelled: &AtomicBool,
        on_text: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String, LlmError> {
        self.request_subscription_at(input, cancelled, on_text)
    }
    fn request_subscription_at(
        &self,
        input: &TransportRequest,
        cancelled: &AtomicBool,
        on_text: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String, LlmError> {
        let token = self.subscription_token()?;
        let url = self.codex_url.as_deref().unwrap_or(CODEX_RESPONSES_URL);
        request_codex_at(input, token, url, cancelled, on_text)
    }
    fn request_api(
        &self,
        input: &TransportRequest,
        cancelled: &AtomicBool,
        on_text: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String, LlmError> {
        let key = self.api_key.as_deref().ok_or_else(|| self.missing_key())?;
        let url = self
            .openai_responses_url
            .as_deref()
            .unwrap_or("https://api.openai.com/v1/responses");
        request_openai_responses_at(input, key, url, cancelled, on_text)
    }
    fn request_other(
        &self,
        input: &TransportRequest,
        cancelled: &AtomicBool,
        on_text: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String, LlmError> {
        let key = self.other_key.as_deref().ok_or_else(|| self.missing_key())?;
        let base = self
            .other_base_url
            .as_deref()
            .ok_or_else(|| settings_error("Enter a valid Other API base URL."))?;
        request_chat_completions(input, key, base, cancelled, on_text)
    }
}

impl quake_core::llm_session::LlmSettingsTransport for ProductionLlmTransport {
    fn request_direct(
        &self,
        provider: quake_core::llm_session::LlmProvider,
        model: &str,
        base_url: Option<&str>,
        effort: Option<&str>,
        input: &quake_core::llm_client::LlmRequestInput,
        cancelled: &AtomicBool,
    ) -> Result<String, LlmError> {
        check_request_abort(cancelled)?;
        let transport = TransportRequest {
            prompt: input.prompt.clone(),
            instructions: input.instructions.clone(),
            session_instructions: input.session_instructions.clone(),
            session_id: input.session_id.clone(),
            model: model.to_string(),
            reasoning_effort: effort.map(str::to_string),
        };
        match provider {
            quake_core::llm_session::LlmProvider::Subscription => self.request_subscription(&transport, cancelled, None),
            quake_core::llm_session::LlmProvider::Api => self.request_api(&transport, cancelled, None),
            quake_core::llm_session::LlmProvider::Other => {
                let _ = base_url;
                self.request_other(&transport, cancelled, None)
            }
        }
    }
    fn discover_models(
        &self,
        provider: quake_core::llm_session::LlmProvider,
        cancelled: &AtomicBool,
    ) -> Result<Vec<quake_core::llm_session::LlmModel>, LlmError> {
        check_request_abort(cancelled)?;
        let to_session = |models: Vec<LlmModel>| -> Vec<quake_core::llm_session::LlmModel> {
            models
                .into_iter()
                .map(|model| quake_core::llm_session::LlmModel {
                    id: model.id,
                    name: model.name,
                    reasoning_efforts: model.reasoning_efforts,
                    default_reasoning_effort: model.default_reasoning_effort,
                    recommended: model.recommended,
                })
                .collect()
        };
        match provider {
            quake_core::llm_session::LlmProvider::Subscription => {
                let token = self.subscription_token()?;
                let url = self.codex_models_url.as_deref().unwrap_or(CODEX_MODELS_URL);
                let models = discover_codex_models_at(token, url, cancelled)?;
                check_request_abort(cancelled)?;
                Ok(to_session(models))
            }
            quake_core::llm_session::LlmProvider::Api => {
                let key = self.api_key.as_deref().ok_or_else(|| self.missing_key())?;
                let base = self.openai_models_base.as_deref().unwrap_or(OPENAI_MODELS_BASE);
                let models = discover_api_models_at(base, key, true, cancelled)?;
                check_request_abort(cancelled)?;
                Ok(to_session(models))
            }
            quake_core::llm_session::LlmProvider::Other => {
                let key = self.other_key.as_deref().ok_or_else(|| self.missing_key())?;
                let base = self
                    .other_base_url
                    .as_deref()
                    .ok_or_else(|| settings_error("Enter a valid Other API base URL."))?;
                let models = discover_api_models_at(base, key, false, cancelled)?;
                check_request_abort(cancelled)?;
                Ok(to_session(models))
            }
        }
    }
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

    fn encode_segment(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHABET[(triple >> 18) as usize & 63] as char);
            out.push(ALPHABET[(triple >> 12) as usize & 63] as char);
            if chunk.len() > 1 {
                out.push(ALPHABET[(triple >> 6) as usize & 63] as char);
            }
            if chunk.len() > 2 {
                out.push(ALPHABET[triple as usize & 63] as char);
            }
        }
        out
    }

    fn token_with_payload(payload: &serde_json::Value) -> String {
        let raw = serde_json::to_vec(payload).unwrap();
        format!("header.{}.sig", encode_segment(&raw))
    }

    #[test]
    fn subscription_account_id_parsing() {
        let token = token_with_payload(&serde_json::json!({
            "https://api.openai.com/auth": {"chatgpt_account_id": "acct-123"}
        }));
        assert_eq!(subscription_account_id(&token).unwrap(), "acct-123");
        // Malformed segments, missing auth, empty/control ids all fail.
        assert!(subscription_account_id("no-dots").is_err());
        assert!(subscription_account_id("a.!!!.c").is_err());
        assert!(subscription_account_id(&token_with_payload(&serde_json::json!({ "other": {} }))).is_err());
        assert!(subscription_account_id(
            &token_with_payload(&serde_json::json!({"https://api.openai.com/auth": {"chatgpt_account_id": "  "}}))
        )
        .is_err());
        assert!(subscription_account_id(
            &token_with_payload(&serde_json::json!({"https://api.openai.com/auth": {"chatgpt_account_id": "a b"}}))
        )
        .is_err());
        assert!(subscription_account_id(
            &token_with_payload(&serde_json::json!({"https://api.openai.com/auth": {"chatgpt_account_id": 42}}))
        )
        .is_err());
        assert!(subscription_account_id("header..sig").is_err());
    }

    #[test]
    fn model_value_parsing() {
        let api = serde_json::json!({"data": [{"id": "gpt-5.4"}, {"id": "text-embedding-3"}, {"id": "gpt-5.4"}]});
        let models = parse_api_models_value(&api, true).unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "gpt-5.4");
        assert!(parse_api_models_value(&serde_json::json!({"data": "x"}), true).is_err());
        assert!(parse_api_models_value(&serde_json::json!({"data": [{"id": ""}]}), true).is_err());
        let codex = serde_json::json!({"models": [
            {"visibility": "hidden", "slug": "hidden", "supported_reasoning_levels": [], "priority": 1.0},
            {"visibility": "list", "slug": "gpt-5-low", "display_name": "Low", "supported_reasoning_levels": [{"effort": "low"}], "default_reasoning_level": "low", "priority": 20.0, "is_default": false},
            {"visibility": "list", "slug": "gpt-5-high", "supported_reasoning_levels": [{"effort": "high"}], "default_reasoning_level": null, "priority": 10.0, "is_default": true}
        ]});
        let models = parse_codex_models_value(&codex).unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "gpt-5-high");
        assert!(models[0].recommended);
        assert!(parse_codex_models_value(&serde_json::json!({"models": {}})).is_err());
    }

    fn serve_once(status: u16, content_type: &str, body: &str) -> u16 {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let port = address.port();
        let content_type = content_type.to_string();
        let body = body.to_string();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 4096];
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            // Read headers until \r\n\r\n then consume the Content-Length body
            // so POST clients don't RST the server before it responds.
            while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => request.extend_from_slice(&chunk[..count]),
                }
                if request.len() > 65536 {
                    break;
                }
            }
            if let Some(header_end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                let header = String::from_utf8_lossy(&request[..header_end]).to_lowercase();
                let mut remaining: usize = 0;
                for line in header.lines() {
                    if let Some(v) = line.split_once(':') {
                        if v.0.trim() == "content-length" {
                            remaining = v.1.trim().parse().unwrap_or(0);
                        }
                    }
                }
                let already_have = request.len() - (header_end + 4);
                if already_have < remaining {
                    let mut need = remaining - already_have;
                    while need > 0 {
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(count) => {
                                need = need.saturating_sub(count);
                                request.extend_from_slice(&chunk[..count]);
                            }
                        }
                    }
                }
            }
            let response = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        port
    }

    #[test]
    fn discovery_loopback() {
        let port = serve_once(200, "application/json", "{\"data\":[{\"id\":\"gpt-5.4\"},{\"id\":\"text-embedding-3\"}]}");
        let cancelled = AtomicBool::new(false);
        let models = discover_api_models_at(&format!("http://127.0.0.1:{port}"), "key", true, &cancelled).unwrap();
        assert_eq!(models.len(), 1);
        let port = serve_once(200, "application/json", "{\"models\":[{\"visibility\":\"list\",\"slug\":\"gpt-5\",\"supported_reasoning_levels\":[{\"effort\":\"low\"}],\"default_reasoning_level\":\"low\",\"priority\":1.0,\"is_default\":true}]}");
        let token = token_with_payload(&serde_json::json!({
            "https://api.openai.com/auth": {"chatgpt_account_id": "acct-1"}
        }));
        let models = discover_codex_models_at(&token, &format!("http://127.0.0.1:{port}/models"), &cancelled).unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "gpt-5");
        // HTTP errors carry the status; empty bodies fail as settings errors.
        let port = serve_once(429, "application/json", "{}");
        let error = discover_api_models_at(&format!("http://127.0.0.1:{port}"), "key", true, &cancelled).unwrap_err();
        assert_eq!(error.status(), Some(429));
        let port = serve_once(200, "application/json", "");
        assert!(discover_api_models_at(&format!("http://127.0.0.1:{port}"), "key", true, &cancelled).is_err());
    }

    #[test]
    fn codex_loopback_and_tls_remainder() {
        let body = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hi\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[{\"type\":\"message\",\"content\":[{\"type\":\"output_text\",\"text\":\"Hi\"}]}]}}\n\n";
        let port = serve_once(200, "text/event-stream", body);
        let token = token_with_payload(&serde_json::json!({
            "https://api.openai.com/auth": {"chatgpt_account_id": "acct-9"}
        }));
        let input = TransportRequest {
            prompt: "hi".to_string(),
            instructions: "  ".to_string(),
            session_instructions: None,
            session_id: Some("session-1".to_string()),
            model: "openai:gpt-5".to_string(),
            reasoning_effort: Some("low".to_string()),
        };
        let cancelled = AtomicBool::new(false);
        let mut seen = String::new();
        let text = request_codex_at(&input, &token, &format!("http://127.0.0.1:{port}/responses"), &cancelled, Some(&mut |piece: &str| seen.push_str(piece))).unwrap();
        assert_eq!(text, "Hi");
        assert_eq!(seen, "Hi");
        // Production https reports the named TLS remainder.
        let error = request_codex(&input, &token, &cancelled, None).unwrap_err();
        assert!(error.text().contains("TLS"));
        assert!(discover_codex_models(&token, &cancelled).unwrap_err().text().contains("TLS"));
        // Session fingerprints differ per provider/model/effort.
        assert_eq!(session_fingerprint("p", "m", Some("low")), session_fingerprint("p", "m", Some("low")));
        assert_ne!(session_fingerprint("p", "m", Some("low")), session_fingerprint("p", "m", Some("high")));
    }

    #[test]
    fn production_transport_dispatch() {
        use quake_core::llm_session::{LlmProvider, LlmSettingsTransport};
        let body = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hello\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\" world\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
        let port = serve_once(200, "text/event-stream", body);
        let transport = ProductionLlmTransport {
            subscription_token: None,
            api_key: None,
            other_key: Some("key".to_string()),
            other_base_url: Some(format!("http://127.0.0.1:{port}")),
            codex_url: None,
            codex_models_url: None,
            openai_responses_url: None,
            openai_models_base: None,
        };
        let cancelled = AtomicBool::new(false);
        let input = quake_core::llm_client::LlmRequestInput {
            prompt: "hi".to_string(),
            instructions: "i".to_string(),
            session_instructions: None,
            session_id: None,
        };
        let text = transport.request_direct(LlmProvider::Other, "m", None, None, &input, &cancelled).unwrap();
        assert_eq!(text, "Hello world");
        // Missing keys fail with the settings message, not a transport guess.
        let bare = ProductionLlmTransport {
            subscription_token: None,
            api_key: None,
            other_key: None,
            other_base_url: None,
            codex_url: None,
            codex_models_url: None,
            openai_responses_url: None,
            openai_models_base: None,
        };
        assert!(transport.request_direct(LlmProvider::Api, "m", None, None, &input, &cancelled).is_err());
        assert!(bare.discover_models(LlmProvider::Api, &cancelled).is_err());
    }
}
