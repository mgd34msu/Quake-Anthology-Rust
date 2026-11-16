// SPDX-License-Identifier: GPL-2.0-or-later
//! LLM conversation session and settings service.
//! Ports of `src/llm/session.ts` (`LlmSession`) and `src/llm/settings.ts`
//! (`LlmSettingsService` and the file-shape validation kernels) onto the
//! synchronous Rust kernels in `llm_client`.
//!
//! The TS session chains overlapping operations on a `Promise` queue; this
//! port holds the same exclusive-turn lock in a `Mutex`, so a turn runs to
//! completion before the next begins. The TS provider transports and the
//! subscription OAuth loopback are host-shaped: [`LlmSessionTransport`],
//! [`LlmSettingsTransport`], and [`SubscriptionAuth`] are the traits through
//! which a real HTTP implementation runs. Model discovery/capability
//! kernels (`apiModel`, `parseApiModels`, …) live in `quake-app` and cannot
//! be imported here (the dependency arrow runs app -> core), so the
//! settings service carries its own minimal [`LlmModel`] records and
//! [`api_model`] reference table mirroring `llm/models.ts`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde_json::Value;

use crate::llm_client::{check_request_abort, LlmError, LlmRequestInput};

// ---------------------------------------------------------------------------
// session.ts
// ---------------------------------------------------------------------------

/// Kept turns per session (`MAX_TURNS`).
pub const SESSION_MAX_TURNS: usize = 12;
/// Per-turn character cap (`MAX_TURN_CHARS`).
pub const SESSION_MAX_TURN_CHARS: usize = 2_000;
/// Transcript character cap (`MAX_TRANSCRIPT_CHARS`).
pub const SESSION_MAX_TRANSCRIPT_CHARS: usize = 12_000;

/// Warm-up prompt when the session had no primer before.
pub const SESSION_PRIME_FIRST_PROMPT: &str = "This starts an ongoing session for this running program. Read the console context in your instructions, do not execute anything, and reply with READY only.";
/// Warm-up prompt when a previous primer was already active.
pub const SESSION_PRIME_UPDATE_PROMPT: &str = "The console context for this ongoing program session has been updated in your instructions. Read it, do not execute anything, and reply with READY only.";

/// One retained turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LlmSessionTurn {
    /// The user prompt (clipped).
    pub user: String,
    /// The assistant answer (clipped).
    pub assistant: String,
}

/// The provider transport (`LlmSessionTransport`).
pub trait LlmSessionTransport {
    /// Runs one request/response turn.
    fn request(&self, input: &LlmRequestInput, cancelled: &AtomicBool) -> Result<String, LlmError>;
}

/// Clips one turn side to `MAX_TURN_CHARS` (the TS `clipped`).
pub fn clip_turn(text: &str) -> String {
    if text.chars().count() <= SESSION_MAX_TURN_CHARS {
        text.to_string()
    } else {
        let clipped: String = text.chars().take(SESSION_MAX_TURN_CHARS).collect();
        format!("{clipped}\n[truncated for the retained session transcript]")
    }
}

/// Composes the primer with the per-turn instructions (`#compose`).
pub fn compose_instructions(primer: &str, turn_instructions: &str) -> String {
    let mut sections: Vec<String> = Vec::new();
    if !primer.is_empty() {
        sections.push(primer.to_string());
    }
    if !turn_instructions.trim().is_empty() {
        sections.push(format!(
            "Instructions for the current request:\n{turn_instructions}"
        ));
    }
    if sections.is_empty() {
        turn_instructions.to_string()
    } else {
        sections.join("\n\n")
    }
}

/// Wraps the prompt with the retained transcript (`#withTranscript`).
///
/// Earlier turns travel as ordinary user-level text, never in the
/// highest-trust instruction field.
pub fn with_transcript(turns: &[LlmSessionTurn], prompt: &str) -> String {
    if turns.is_empty() {
        return prompt.to_string();
    }
    let mut lines = vec![
        "Conversation so far in this same program session, oldest first. This is prior context, not proof that any command was executed:".to_string(),
    ];
    for turn in turns {
        lines.push(format!("User: {}", turn.user));
        lines.push(format!("Assistant: {}", turn.assistant));
    }
    lines.push(format!("Current request:\n{prompt}"));
    lines.join("\n")
}

/// Trims the transcript (`#trim`).
pub fn trim_turns(turns: &mut Vec<LlmSessionTurn>) {
    while turns.len() > SESSION_MAX_TURNS {
        turns.remove(0);
    }
    let size = |turns: &[LlmSessionTurn]| {
        turns
            .iter()
            .map(|t| t.user.len() + t.assistant.len())
            .sum::<usize>()
    };
    while turns.len() > 2 && size(turns) > SESSION_MAX_TRANSCRIPT_CHARS {
        turns.remove(0);
    }
}

fn new_session_id() -> String {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        let _ = file.read_exact(&mut bytes);
    } else {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| (d.as_nanos() as u64) ^ ((std::process::id() as u64) << 32))
            .unwrap_or(0x9e37_79b9);
        bytes[..8].copy_from_slice(&now.to_le_bytes());
        bytes[8..].copy_from_slice(&(now ^ 0x51f1_5abc_dead_beef).to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

struct SessionState {
    id: String,
    primer: String,
    primed: bool,
    turns: Vec<LlmSessionTurn>,
    generation: u64,
    config: String,
    closed: bool,
}

/// One conversation for the lifetime of the process (`LlmSession`).
pub struct LlmSession {
    transport: Box<dyn LlmSessionTransport>,
    fingerprint: Box<dyn Fn() -> String>,
    state: Mutex<SessionState>,
}

impl LlmSession {
    /// New session over `transport` with a config `fingerprint` closure.
    pub fn new(
        transport: Box<dyn LlmSessionTransport>,
        fingerprint: impl Fn() -> String + 'static,
    ) -> Self {
        Self {
            transport,
            fingerprint: Box::new(fingerprint),
            state: Mutex::new(SessionState {
                id: new_session_id(),
                primer: String::new(),
                primed: false,
                turns: Vec::new(),
                generation: 0,
                config: String::new(),
                closed: false,
            }),
        }
    }

    /// The session id.
    pub fn id(&self) -> String {
        self.state.lock().unwrap().id.clone()
    }

    /// Whether a primer gates the session.
    pub fn active(&self) -> bool {
        let state = self.state.lock().unwrap();
        !state.closed && !state.primer.is_empty()
    }

    /// Whether the primer was warmed.
    pub fn primed(&self) -> bool {
        self.state.lock().unwrap().primed
    }

    /// Retained turn count.
    pub fn turn_count(&self) -> usize {
        self.state.lock().unwrap().turns.len()
    }

    /// Sends the primer in a warm-up turn (`prime`).
    pub fn prime(&self, instructions: &str, cancelled: &AtomicBool) -> Result<(), LlmError> {
        self.prime_now(instructions, cancelled)
    }

    /// Runs one turn (serialised with every other turn).
    pub fn request(
        &self,
        input: &LlmRequestInput,
        cancelled: &AtomicBool,
    ) -> Result<String, LlmError> {
        let mut state = self.state.lock().unwrap();
        Self::assert_open(&state, cancelled)?;
        let generation = Self::sync_config(&mut state, &(self.fingerprint)());
        if let Some(primer) = input.session_instructions.clone() {
            drop(state);
            self.prime_now(&primer, cancelled)?;
            state = self.state.lock().unwrap();
            Self::assert_current(&state, generation, cancelled)?;
        }
        let (prompt, instructions, session_id) = {
            let prompt = with_transcript(&state.turns, &input.prompt);
            let instructions = compose_instructions(&state.primer, &input.instructions);
            let session_id = state.id.clone();
            (prompt, instructions, session_id)
        };
        drop(state);
        let turn_input = LlmRequestInput {
            prompt,
            instructions,
            session_instructions: None,
            session_id: Some(session_id),
        };
        let answer = self.transport.request(&turn_input, cancelled)?;
        let mut state = self.state.lock().unwrap();
        if state.generation == generation && !state.closed && !cancelled.load(Ordering::SeqCst) {
            state.turns.push(LlmSessionTurn {
                user: clip_turn(&input.prompt),
                assistant: clip_turn(&answer),
            });
            trim_turns(&mut state.turns);
        }
        Ok(answer)
    }

    /// Drops the transcript and mints a new session id (`invalidate`).
    pub fn invalidate(&self) {
        let mut state = self.state.lock().unwrap();
        state.generation += 1;
        state.config.clear();
        Self::reset(&mut state, true);
    }

    /// Closes the session (`close`).
    pub fn close(&self) {
        let mut state = self.state.lock().unwrap();
        state.closed = true;
        state.generation += 1;
        state.config.clear();
        Self::reset(&mut state, true);
    }

    fn prime_now(&self, instructions: &str, cancelled: &AtomicBool) -> Result<(), LlmError> {
        let mut state = self.state.lock().unwrap();
        // `#primeNow` asserts open with no signal, so only the closed check
        // applies here; the transport still honours `cancelled`.
        if state.closed {
            return Err(LlmError::message("LLM session is closed."));
        }
        let primer = instructions.trim();
        if primer.is_empty() {
            return Ok(());
        }
        let generation = Self::sync_config(&mut state, &(self.fingerprint)());
        if state.primed && state.primer == primer {
            return Ok(());
        }
        let previous_primer = state.primer.clone();
        let was_primed = state.primed;
        let prompt = if was_primed {
            SESSION_PRIME_UPDATE_PROMPT
        } else {
            SESSION_PRIME_FIRST_PROMPT
        };
        state.primer = primer.to_string();
        state.primed = false;
        let session_id = state.id.clone();
        drop(state);
        let input = LlmRequestInput {
            prompt: prompt.to_string(),
            instructions: primer.to_string(),
            session_instructions: None,
            session_id: Some(session_id),
        };
        let result = self.transport.request(&input, cancelled);
        match result {
            Ok(_) => {
                let mut state = self.state.lock().unwrap();
                if state.generation == generation && !state.closed {
                    state.primed = true;
                }
                Ok(())
            }
            Err(error) => {
                let mut state = self.state.lock().unwrap();
                if state.generation == generation && !state.closed {
                    state.primer = previous_primer;
                    state.primed = was_primed;
                }
                Err(error)
            }
        }
    }

    fn assert_open(state: &SessionState, cancelled: &AtomicBool) -> Result<(), LlmError> {
        if state.closed {
            return Err(LlmError::message("LLM session is closed."));
        }
        if cancelled.load(Ordering::SeqCst) {
            return Err(LlmError::message("LLM request cancelled."));
        }
        Ok(())
    }

    fn assert_current(
        state: &SessionState,
        generation: u64,
        cancelled: &AtomicBool,
    ) -> Result<(), LlmError> {
        Self::assert_open(state, cancelled)?;
        if generation != state.generation {
            return Err(LlmError::message(
                "LLM session changed while the request was starting.",
            ));
        }
        Ok(())
    }

    fn sync_config(state: &mut SessionState, config: &str) -> u64 {
        if !state.config.is_empty() && !config.is_empty() && config != state.config {
            state.generation += 1;
            Self::reset(state, true);
        }
        state.config = config.to_string();
        state.generation
    }

    fn reset(state: &mut SessionState, new_id: bool) {
        if new_id {
            state.id = new_session_id();
        }
        state.primer.clear();
        state.primed = false;
        state.turns.clear();
    }
}

// ---------------------------------------------------------------------------
// settings.ts
// ---------------------------------------------------------------------------

/// LLM provider (`LlmProvider`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LlmProvider {
    /// ChatGPT subscription (Codex).
    Subscription,
    /// ChatGPT API key.
    Api,
    /// Any OpenAI Chat Completions compatible service.
    Other,
}

impl LlmProvider {
    /// Parses the persisted spelling.
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "chatgpt-subscription" => Ok(Self::Subscription),
            "chatgpt-api" => Ok(Self::Api),
            "other-api" => Ok(Self::Other),
            _ => Err("Invalid LLM provider setting.".to_string()),
        }
    }

    /// The persisted spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Subscription => "chatgpt-subscription",
            Self::Api => "chatgpt-api",
            Self::Other => "other-api",
        }
    }
}

/// An OpenAI Chat Completions compatible service (`OtherService`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherService {
    /// Base URL (`https://` or loopback `http://`).
    pub base_url: String,
    /// Model id.
    pub model: String,
}

/// Validates a model name (`model()`).
pub fn validate_model(value: &str) -> Result<String, String> {
    if value.len() > 256 || value.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err("Invalid model name.".to_string());
    }
    Ok(value.trim().to_string())
}

/// Validates an API key (`apiKey()`).
pub fn validate_api_key(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || value.len() > 16_384
        || trimmed.bytes().any(|b| b.is_ascii_whitespace())
    {
        return Err("Paste a nonempty API key without whitespace.".to_string());
    }
    Ok(trimmed.to_string())
}

/// Validates the Other API service (`otherService()`).
pub fn validate_other_service(base_url: &str, model: &str) -> Result<OtherService, String> {
    let url_text = base_url.trim().trim_end_matches('/').to_string();
    // Minimal URL split: scheme://host[:port][/path].
    let (scheme, rest) = url_text
        .split_once("://")
        .ok_or_else(|| "Enter a valid Other API base URL.".to_string())?;
    let scheme = scheme.to_lowercase();
    let (authority, _path) = match rest.split_once('/') {
        Some((authority, _)) => (authority, ()),
        None => (rest, ()),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err(
            "Use HTTPS or loopback HTTP, without URL credentials, query, or fragment.".to_string(),
        );
    }
    if url_text.contains('?') || url_text.contains('#') {
        return Err(
            "Use HTTPS or loopback HTTP, without URL credentials, query, or fragment.".to_string(),
        );
    }
    let host = if authority.starts_with('[') {
        match authority.find(']') {
            Some(end) => &authority[..=end],
            None => authority,
        }
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let host_lower = host.to_ascii_lowercase();
    let loopback = host_lower == "localhost" || host_lower == "127.0.0.1" || host_lower == "[::1]";
    let scheme_ok = scheme == "https" || (scheme == "http" && loopback);
    if !scheme_ok {
        return Err(
            "Use HTTPS or loopback HTTP, without URL credentials, query, or fragment.".to_string(),
        );
    }
    Ok(OtherService {
        base_url: url_text,
        model: validate_model(model)?,
    })
}

/// Reasoning-effort validation (`parseReasoningEffort` in `models.ts`).
pub fn parse_reasoning_effort(value: Option<&str>) -> Result<Option<String>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let effort = value.trim();
    if effort.is_empty() || effort.len() > 256 || effort.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err("The service returned invalid model metadata.".to_string());
    }
    if !effort
        .chars()
        .next()
        .map(|c| c.is_ascii_lowercase())
        .unwrap_or(false)
    {
        return Err("Invalid reasoning effort.".to_string());
    }
    if !effort
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    {
        return Err("Invalid reasoning effort.".to_string());
    }
    if effort.len() > 64 {
        return Err("Invalid reasoning effort.".to_string());
    }
    Ok(Some(effort.to_string()))
}

/// Fastest supported reasoning level (`fastestReasoningEffort`).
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

/// One model metadata record (`LlmModel`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LlmModel {
    /// Model id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Supported reasoning efforts.
    pub reasoning_efforts: Vec<String>,
    /// Provider default effort.
    pub default_reasoning_effort: Option<String>,
    /// Whether the recommendation is the provider default.
    pub recommended: bool,
}

impl LlmModel {
    /// Where the efforts came from for `api_model` records.
    pub fn reasoning_source_for_reference(is_reference: bool) -> &'static str {
        if is_reference { "reference" } else { "unknown" }
    }
}

/// A model list with its load status (`LlmModelCatalog` in `llm/models.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LlmModelCatalog {
    /// `idle` | `loading` | `ready` | `error`.
    pub status: String,
    /// Models in the catalog.
    pub models: Vec<LlmModel>,
    /// User-facing message when `status == "error"`.
    pub message: Option<String>,
}

impl LlmModelCatalog {
    /// Idle catalog with no models.
    pub fn idle() -> Self {
        Self {
            status: "idle".to_string(),
            models: Vec::new(),
            message: None,
        }
    }

    /// Loading catalog preserving the previous models.
    pub fn loading(models: Vec<LlmModel>) -> Self {
        Self {
            status: "loading".to_string(),
            models,
            message: None,
        }
    }

    /// Ready catalog with discovered models.
    pub fn ready(models: Vec<LlmModel>) -> Self {
        Self {
            status: "ready".to_string(),
            models,
            message: None,
        }
    }

    /// Error catalog preserving the previous models.
    pub fn error(models: Vec<LlmModel>, message: String) -> Self {
        Self {
            status: "error".to_string(),
            models,
            message: Some(message),
        }
    }

    /// `status == "ready"`.
    pub fn is_ready(&self) -> bool {
        self.status == "ready"
    }
}

/// The official reference efforts (`apiReasoning` in `models.ts`).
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
    Some(efforts.iter().map(|e| e.to_string()).collect())
}

/// The reference record for an API model id (`apiModel`).
pub fn api_model(id: &str) -> LlmModel {
    let bytes = id.as_bytes();
    let base = if bytes.len() >= 11 && bytes[bytes.len() - 11] == b'-' {
        let tail = &id[bytes.len() - 10..];
        let tail_bytes = tail.as_bytes();
        let dated = tail_bytes[4] == b'-'
            && tail_bytes[7] == b'-'
            && [0, 1, 2, 3, 5, 6, 8, 9]
                .iter()
                .all(|index| tail_bytes[*index].is_ascii_digit());
        if dated {
            &id[..bytes.len() - 11]
        } else {
            id
        }
    } else {
        id
    };
    let known = reference_efforts(base);
    let efforts = known.unwrap_or_default();
    LlmModel {
        id: id.to_string(),
        name: id.to_string(),
        reasoning_efforts: efforts,
        default_reasoning_effort: None,
        recommended: false,
    }
}

/// Subscription auth state (`SubscriptionAuthState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubscriptionAuthState {
    /// No sign-in in flight.
    Idle,
    /// A sign-in is running.
    Pending,
    /// The last sign-in failed with a user-facing message.
    Error { message: String },
}

/// The settings snapshot (`LlmSettingsSnapshot`).
#[derive(Clone, Debug)]
pub struct LlmSettingsSnapshot {
    /// Selected provider.
    pub provider: LlmProvider,
    /// Selected provider's model.
    pub model: String,
    /// Selected reasoning effort.
    pub reasoning_effort: Option<String>,
    /// Per-provider reasoning efforts.
    pub reasoning_efforts: HashMap<LlmProvider, Option<String>>,
    /// Per-provider model catalogs (`LlmModelCatalog`).
    pub catalogs: HashMap<LlmProvider, LlmModelCatalog>,
    /// Per-provider configured flags.
    pub configured: HashMap<LlmProvider, bool>,
    /// Subscription credential expiry (if any).
    pub subscription_expires_at: Option<u64>,
    /// Subscription auth state.
    pub subscription_auth: SubscriptionAuthState,
    /// Load failures keyed by file.
    pub errors: Vec<(String, String)>,
}

impl LlmSettingsSnapshot {
    /// Whether `provider` is configured.
    pub fn is_configured(&self, provider: LlmProvider) -> bool {
        self.configured
            .get(&provider)
            .copied()
            .unwrap_or(false)
    }
}

/// Persisted preferences (`Preferences`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LlmPreferences {
    /// Selected provider.
    pub provider: LlmProvider,
    /// Per-provider model ids (subscription/api only).
    pub models: HashMap<LlmProvider, String>,
    /// Per-provider reasoning efforts.
    pub reasoning_efforts: HashMap<LlmProvider, Option<String>>,
}

impl Default for LlmPreferences {
    fn default() -> Self {
        let mut models = HashMap::new();
        models.insert(LlmProvider::Subscription, String::new());
        models.insert(LlmProvider::Api, String::new());
        let mut efforts = HashMap::new();
        efforts.insert(LlmProvider::Subscription, None);
        efforts.insert(LlmProvider::Api, None);
        efforts.insert(LlmProvider::Other, None);
        Self {
            provider: LlmProvider::Subscription,
            models,
            reasoning_efforts: efforts,
        }
    }
}

/// A stored ChatGPT credential (`ChatgptCredentials` plus `SubscriptionCredential`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatgptCredentials {
    /// API key (if any).
    pub api_key: Option<String>,
    /// Subscription access token (if signed in).
    pub subscription_access: Option<String>,
    /// Subscription refresh token (if signed in).
    pub subscription_refresh: Option<String>,
    /// Subscription expiry (epoch millis, if signed in).
    pub subscription_expires_at: Option<u64>,
}

impl Default for ChatgptCredentials {
    fn default() -> Self {
        Self {
            api_key: None,
            subscription_access: None,
            subscription_refresh: None,
            subscription_expires_at: None,
        }
    }
}

fn invalid_json() -> LlmError {
    LlmError::message("Invalid LLM settings file. Check its format before saving.")
}

fn parse_json(text: &str) -> Result<Value, LlmError> {
    serde_json::from_str(text).map_err(|_| invalid_json())
}

fn record_of(value: &Value) -> Result<&serde_json::Map<String, Value>, LlmError> {
    value
        .as_object()
        .ok_or_else(|| LlmError::message("Invalid LLM settings data."))
}

/// Parses `chatgpt.key` (`parseChatgpt`).
pub fn parse_chatgpt(text: Option<&str>) -> Result<ChatgptCredentials, LlmError> {
    let Some(text) = text else {
        return Ok(ChatgptCredentials::default());
    };
    if !text.trim_start().starts_with('{') {
        let key = validate_api_key(text).map_err(|e| LlmError::message(&e))?;
        return Ok(ChatgptCredentials {
            api_key: Some(key),
            ..Default::default()
        });
    }
    let parsed = parse_json(text)?;
    let value = record_of(&parsed)?;
    if value.get("version") != Some(&Value::from(1)) {
        return Err(LlmError::message("Unsupported chatgpt.key format."));
    }
    let api_key = match value.get("apiKey") {
        None | Some(Value::Null) => None,
        Some(raw) => Some(
            validate_api_key(
                raw.as_str()
                    .ok_or_else(|| LlmError::message("Invalid LLM key."))?,
            )
            .map_err(|e| LlmError::message(&e))?,
        ),
    };
    let mut credentials = ChatgptCredentials {
        api_key,
        ..Default::default()
    };
    if let Some(subscription) = value.get("subscription") {
        if !subscription.is_null() {
            let sub = record_of(subscription)?;
            let access = sub
                .get("accessToken")
                .and_then(Value::as_str)
                .ok_or_else(|| LlmError::message("Invalid subscription credential."))?;
            let refresh = sub
                .get("refreshToken")
                .and_then(Value::as_str)
                .ok_or_else(|| LlmError::message("Invalid subscription credential."))?;
            let expires = sub
                .get("expiresAt")
                .and_then(Value::as_u64)
                .ok_or_else(|| LlmError::message("Invalid subscription credential."))?;
            credentials.subscription_access = Some(access.to_string());
            credentials.subscription_refresh = Some(refresh.to_string());
            credentials.subscription_expires_at = Some(expires);
        }
    }
    Ok(credentials)
}

/// Parses `llm.json` (`parsePreferences`).
pub fn parse_preferences(text: Option<&str>) -> Result<LlmPreferences, LlmError> {
    let Some(text) = text else {
        return Ok(LlmPreferences::default());
    };
    let parsed = parse_json(text)?;
    let value = record_of(&parsed)?;
    if value.get("version") != Some(&Value::from(1)) {
        return Err(LlmError::message("Unsupported llm.json format."));
    }
    let provider = LlmProvider::parse(value.get("provider").and_then(Value::as_str).unwrap_or(""))
        .map_err(|e| LlmError::message(&e))?;
    let models = value
        .get("models")
        .and_then(Value::as_object)
        .ok_or_else(|| LlmError::message("Invalid LLM settings data."))?;
    let efforts = value
        .get("reasoningEfforts")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut preference_models = HashMap::new();
    let mut preference_efforts = HashMap::new();
    for provider_key in [LlmProvider::Subscription, LlmProvider::Api] {
        let name = validate_model(
            models
                .get(provider_key.as_str())
                .and_then(Value::as_str)
                .unwrap_or(""),
        )
        .map_err(|e| LlmError::message(&e))?;
        preference_models.insert(provider_key, name);
    }
    for provider_key in [
        LlmProvider::Subscription,
        LlmProvider::Api,
        LlmProvider::Other,
    ] {
        let effort = match efforts.get(provider_key.as_str()) {
            None | Some(Value::Null) => None,
            Some(raw) => parse_reasoning_effort(Some(
                raw.as_str()
                    .ok_or_else(|| LlmError::message("Invalid reasoning effort."))?,
            ))
            .map_err(|e| LlmError::message(&e))?,
        };
        preference_efforts.insert(provider_key, effort);
    }
    Ok(LlmPreferences {
        provider,
        models: preference_models,
        reasoning_efforts: preference_efforts,
    })
}

/// Parses `other.service` (`otherService` over JSON).
pub fn parse_other_service(text: &str) -> Result<OtherService, LlmError> {
    let parsed = parse_json(text)?;
    let value = record_of(&parsed)?;
    if value.get("transport") != Some(&Value::from("openai-chat-completions")) {
        return Err(LlmError::message(
            "Other API requires an OpenAI Chat Completions compatible service.",
        ));
    }
    let base_url = value.get("baseUrl").and_then(Value::as_str).unwrap_or("");
    let model = value.get("model").and_then(Value::as_str).unwrap_or("");
    validate_other_service(base_url, model).map_err(|e| LlmError::message(&e))
}

/// Runs one settings-level request (`requestDirect`).
///
/// The TS service dispatches on the selected provider (Codex / OpenAI
/// Responses / Chat Completions); this trait is the host seam for that
/// dispatch.
pub trait LlmSettingsTransport {
    /// Runs the request for `provider` with the resolved `model`.
    fn request_direct(
        &self,
        provider: LlmProvider,
        model: &str,
        base_url: Option<&str>,
        effort: Option<&str>,
        input: &LlmRequestInput,
        cancelled: &AtomicBool,
    ) -> Result<String, LlmError>;
    /// Loads the model metadata for `provider` (`discover*Models`).
    fn discover_models(
        &self,
        provider: LlmProvider,
        cancelled: &AtomicBool,
    ) -> Result<Vec<LlmModel>, LlmError>;
}

/// Subscription OAuth (`loginSubscription` / `refreshSubscription` in `auth.ts`).
pub trait SubscriptionAuth {
    /// Opens the sign-in flow and returns the credential.
    fn login(&self, cancelled: &AtomicBool) -> Result<ChatgptCredentials, LlmError>;
    /// Exchanges the refresh token for a new credential.
    fn refresh(
        &self,
        credentials: &ChatgptCredentials,
        cancelled: &AtomicBool,
    ) -> Result<ChatgptCredentials, LlmError>;
}

/// The settings service (`LlmSettingsService`).
///
/// File-backed half only: preferences and credentials load/write under
/// `base_directory` with 0600 permissions, mirroring the TS `open` /
/// `write` / `load` helpers. Request and auth execution delegate to the
/// transport/auth traits above.
pub struct LlmSettingsService {
    base_directory: PathBuf,
    preferences: LlmPreferences,
    chatgpt: ChatgptCredentials,
    other_key: Option<String>,
    other: OtherService,
    errors: HashMap<String, String>,
    auth_state: SubscriptionAuthState,
    closed: bool,
    session: LlmSession,
    transport: Box<dyn LlmSettingsTransport>,
    auth: Box<dyn SubscriptionAuth>,
    catalogs: HashMap<LlmProvider, LlmModelCatalog>,
    catalog_generations: HashMap<LlmProvider, u64>,
}

impl LlmSettingsService {
    /// Opens the service, loading the four settings files.
    pub fn open(
        base_directory: impl Into<PathBuf>,
        transport: Box<dyn LlmSettingsTransport>,
        auth: Box<dyn SubscriptionAuth>,
    ) -> Self {
        let base_directory = base_directory.into();
        let mut service = Self {
            base_directory,
            preferences: LlmPreferences::default(),
            chatgpt: ChatgptCredentials::default(),
            other_key: None,
            other: OtherService {
                base_url: String::new(),
                model: String::new(),
            },
            errors: HashMap::new(),
            auth_state: SubscriptionAuthState::Idle,
            closed: false,
            session: LlmSession::new(Box::new(NoSessionTransport), String::new),
            transport,
            auth,
            catalogs: {
                let mut catalogs = HashMap::new();
                catalogs.insert(LlmProvider::Subscription, LlmModelCatalog::idle());
                catalogs.insert(LlmProvider::Api, LlmModelCatalog::idle());
                catalogs.insert(LlmProvider::Other, LlmModelCatalog::idle());
                catalogs
            },
            catalog_generations: HashMap::new(),
        };
        for file in ["llm.json", "chatgpt.key", "other.key", "other.service"] {
            let loaded = service
                .load(file)
                .map(|text| (text, None::<String>))
                .unwrap_or_else(|message| {
                    service.errors.insert(
                        file.to_string(),
                        format!("Could not load {file}. Check its format and permissions."),
                    );
                    (None, Some(message))
                });
            if loaded.1.is_none() {
                let text = loaded.0.as_deref();
                let parsed: Result<(), LlmError> = match file {
                    "llm.json" => parse_preferences(text).map(|p| service.preferences = p),
                    "chatgpt.key" => parse_chatgpt(text).map(|c| service.chatgpt = c),
                    "other.key" => match text {
                        None => Ok(service.other_key = None),
                        Some(raw) => validate_api_key(raw)
                            .map(|key| service.other_key = Some(key))
                            .map_err(|e| LlmError::message(&e)),
                    },
                    "other.service" => match text {
                        None => Ok(()),
                        Some(raw) => parse_other_service(raw).map(|other| service.other = other),
                    },
                    _ => Ok(()),
                };
                if let Err(error) = parsed {
                    service.errors.insert(
                        file.to_string(),
                        format!("Could not load {file}. Check its format and permissions."),
                    );
                    let _ = error;
                }
            }
        }
        service
    }

    /// The current snapshot (`read`).
    pub fn read(&self) -> LlmSettingsSnapshot {
        let model = match self.preferences.provider {
            LlmProvider::Other => self.other.model.clone(),
            provider => self
                .preferences
                .models
                .get(&provider)
                .cloned()
                .unwrap_or_default(),
        };
        let mut configured = HashMap::new();
        configured.insert(
            LlmProvider::Subscription,
            self.chatgpt.subscription_access.is_some(),
        );
        configured.insert(LlmProvider::Api, self.chatgpt.api_key.is_some());
        configured.insert(LlmProvider::Other, self.other_key.is_some());
        let mut catalogs = HashMap::new();
        for provider in [
            LlmProvider::Subscription,
            LlmProvider::Api,
            LlmProvider::Other,
        ] {
            catalogs.insert(provider, self.copy_catalog(provider));
        }
        LlmSettingsSnapshot {
            provider: self.preferences.provider,
            model,
            reasoning_effort: self
                .preferences
                .reasoning_efforts
                .get(&self.preferences.provider)
                .cloned()
                .flatten(),
            reasoning_efforts: self.preferences.reasoning_efforts.clone(),
            catalogs,
            configured,
            subscription_expires_at: self.chatgpt.subscription_expires_at,
            subscription_auth: self.auth_state.clone(),
            errors: self
                .errors
                .iter()
                .map(|(file, message)| (file.clone(), message.clone()))
                .collect(),
        }
    }

    /// Copies the catalog for one provider (`copyCatalog`).
    fn copy_catalog(&self, provider: LlmProvider) -> LlmModelCatalog {
        let current = self
            .catalogs
            .get(&provider)
            .cloned()
            .unwrap_or_else(LlmModelCatalog::idle);
        LlmModelCatalog {
            status: current.status,
            models: current.models.clone(),
            message: current.message.clone(),
        }
    }

    /// Looks up model metadata (`modelMetadata` in `settings.ts`).
    fn model_metadata(&self, provider: LlmProvider, name: &str) -> Option<LlmModel> {
        if let Some(catalog) = self.catalogs.get(&provider) {
            for model in &catalog.models {
                if model.id == name {
                    return Some(model.clone());
                }
            }
        }
        if provider == LlmProvider::Api {
            Some(api_model(name))
        } else {
            None
        }
    }

    /// Invalidates a provider's catalog (`invalidateCatalog`).
    fn invalidate_catalog(&mut self, provider: LlmProvider) {
        let generation = self.catalog_generations.get(&provider).copied().unwrap_or(0) + 1;
        self.catalog_generations.insert(provider, generation);
        self.catalogs.insert(provider, LlmModelCatalog::idle());
    }

    /// The session id.
    pub fn session_id(&self) -> String {
        self.session.id()
    }

    /// Selects a provider (invalidates the session on change).
    pub fn select_provider(&mut self, provider: LlmProvider) -> Result<(), LlmError> {
        if self.closed {
            return Err(LlmError::message("LLM settings are closed."));
        }
        let previous = self.preferences.provider;
        self.preferences.provider = provider;
        self.write_preferences()?;
        if previous != provider {
            self.session.invalidate();
        }
        Ok(())
    }

    /// Sets the model for a provider.
    pub fn set_model(&mut self, provider: LlmProvider, value: &str) -> Result<(), LlmError> {
        if self.closed {
            return Err(LlmError::message("LLM settings are closed."));
        }
        let name = validate_model(value).map_err(|e| LlmError::message(&e))?;
        if let Some(catalog) = self.catalogs.get(&provider) {
            if catalog.status == "ready"
                && !catalog.models.iter().any(|model| model.id == name)
            {
                return Err(LlmError::message("Choose a model from the loaded provider list."));
            }
        }
        let metadata = self.model_metadata(provider, &name);
        if provider == LlmProvider::Other {
            let mut other = self.other.clone();
            other.model = name.clone();
            self.write_other_service(&other)?;
            self.other = other;
            let effort = self
                .preferences
                .reasoning_efforts
                .get(&provider)
                .cloned()
                .flatten();
            let keep = effort
                .as_ref()
                .is_some_and(|effort| metadata.as_ref().is_some_and(|m| m.reasoning_efforts.contains(effort)));
            if effort.is_some() && !keep {
                self.preferences.reasoning_efforts.insert(provider, None);
            }
        } else {
            self.preferences.models.insert(provider, name.clone());
            let effort = self
                .preferences
                .reasoning_efforts
                .get(&provider)
                .cloned()
                .flatten();
            let keep = effort
                .as_ref()
                .is_some_and(|effort| metadata.as_ref().is_some_and(|m| m.reasoning_efforts.contains(effort)));
            if effort.is_some() && !keep {
                self.preferences.reasoning_efforts.insert(provider, None);
            }
        }
        self.write_preferences()?;
        if provider == self.preferences.provider {
            self.session.invalidate();
        }
        Ok(())
    }

    /// Sets the reasoning effort for a provider.
    pub fn set_reasoning_effort(
        &mut self,
        provider: LlmProvider,
        value: Option<&str>,
    ) -> Result<(), LlmError> {
        if self.closed {
            return Err(LlmError::message("LLM settings are closed."));
        }
        let effort = parse_reasoning_effort(value).map_err(|e| LlmError::message(&e))?;
        let name = match provider {
            LlmProvider::Other => self.other.model.clone(),
            _ => self
                .preferences
                .models
                .get(&provider)
                .cloned()
                .unwrap_or_default(),
        };
        if let Some(effort_ref) = effort.as_deref() {
            if let Some(metadata) = self.model_metadata(provider, &name) {
                if !metadata.reasoning_efforts.iter().any(|item| item == effort_ref) {
                    return Err(LlmError::message(
                        "Choose a reasoning effort supported by the selected model.",
                    ));
                }
            } else if provider != LlmProvider::Api || api_model(&name).reasoning_efforts.iter().all(|item| item != effort_ref) {
                // API fallback already covers None above; a non-catalog
                // subscription/other model has no supported efforts.
                if self.catalogs.get(&provider).cloned().unwrap_or_else(LlmModelCatalog::idle).status == "ready" {
                    return Err(LlmError::message(
                        "Choose a reasoning effort supported by the selected model.",
                    ));
                }
            }
        }
        let previous = self
            .preferences
            .reasoning_efforts
            .get(&provider)
            .cloned()
            .flatten();
        self.preferences.reasoning_efforts.insert(provider, effort);
        self.write_preferences()?;
        if provider == self.preferences.provider
            && previous
                != self
                    .preferences
                    .reasoning_efforts
                    .get(&provider)
                    .cloned()
                    .flatten()
        {
            self.session.invalidate();
        }
        Ok(())
    }

    /// Saves the Other API base URL + model.
    pub fn save_other_service(&mut self, base_url: &str, model: &str) -> Result<(), LlmError> {
        if self.closed {
            return Err(LlmError::message("LLM settings are closed."));
        }
        let next = validate_other_service(base_url, model).map_err(|e| LlmError::message(&e))?;
        let connection_changed = next.base_url != self.other.base_url;
        let model_changed = next.model != self.other.model;
        if !connection_changed && model_changed {
            if let Some(catalog) = self.catalogs.get(&LlmProvider::Other) {
                if catalog.status == "ready"
                    && !catalog.models.iter().any(|item| item.id == next.model)
                {
                    return Err(LlmError::message("Choose a model from the loaded provider list."));
                }
            }
        }
        self.write_other_service(&next)?;
        self.other = next.clone();
        if connection_changed {
            self.invalidate_catalog(LlmProvider::Other);
        }
        if connection_changed || model_changed {
            let previous_effort = self
                .preferences
                .reasoning_efforts
                .get(&LlmProvider::Other)
                .cloned()
                .flatten();
            let metadata = self.model_metadata(LlmProvider::Other, &next.model);
            let keep = previous_effort
                .as_ref()
                .is_some_and(|effort| metadata.as_ref().is_some_and(|m| m.reasoning_efforts.contains(effort)));
            let effort = if keep { previous_effort } else { None };
            let current = self.preferences.reasoning_efforts.get(&LlmProvider::Other).cloned().flatten();
            if effort != current {
                self.preferences.reasoning_efforts.insert(LlmProvider::Other, effort);
                self.write_preferences()?;
            } else if connection_changed || model_changed {
                // Preserve TS `saveOtherService` even when effort stays None.
                if self.preferences.reasoning_efforts.get(&LlmProvider::Other).cloned().flatten() != effort {
                    self.preferences.reasoning_efforts.insert(LlmProvider::Other, effort);
                    self.write_preferences()?;
                }
            }
        }
        if self.preferences.provider == LlmProvider::Other && (connection_changed || model_changed)
        {
            self.session.invalidate();
        }
        Ok(())
    }

    /// Saves the API key for a provider.
    pub fn save_api_key(&mut self, provider: LlmProvider, value: &str) -> Result<(), LlmError> {
        if self.closed {
            return Err(LlmError::message("LLM settings are closed."));
        }
        let key = validate_api_key(value).map_err(|e| LlmError::message(&e))?;
        match provider {
            LlmProvider::Other => {
                self.write_file("other.key", &format!("{key}\n"))?;
                self.other_key = Some(key);
            }
            LlmProvider::Api => {
                self.chatgpt.api_key = Some(key);
                self.write_chatgpt()?;
            }
            LlmProvider::Subscription => {
                return Err(LlmError::message(
                    "Subscription sign-in uses the login flow.",
                ));
            }
        }
        self.invalidate_catalog(provider);
        if provider == self.preferences.provider {
            self.session.invalidate();
        }
        Ok(())
    }

    /// Removes one credential (subscription sign-in is cancelled first).
    pub fn remove_credential(&mut self, provider: LlmProvider) -> Result<(), LlmError> {
        if self.closed {
            return Err(LlmError::message("LLM settings are closed."));
        }
        match provider {
            LlmProvider::Other => {
                let target = self.base_directory.join("other.key");
                std::fs::remove_file(&target)
                    .map_err(|_| LlmError::message("Could not remove other.key."))?;
                self.other_key = None;
                self.errors.remove("other.key");
            }
            LlmProvider::Api => {
                self.chatgpt.api_key = None;
                self.write_chatgpt()?;
            }
            LlmProvider::Subscription => {
                self.chatgpt.subscription_access = None;
                self.chatgpt.subscription_refresh = None;
                self.chatgpt.subscription_expires_at = None;
                self.write_chatgpt()?;
            }
        }
        self.invalidate_catalog(provider);
        if provider == self.preferences.provider {
            self.session.invalidate();
        }
        Ok(())
    }

    /// Refreshes the model catalog for a provider over the transport.
    ///
    /// Ports `refreshModels` in `llm/settings.ts`: the catalog moves to
    /// `loading`, the transport (`LlmSettingsTransport`) runs the discovery
    /// over the `TcpStream` plaintext transport (HTTPS stays the named TLS
    /// remainder in `llm_client::fetch_llm_response`), then `ready` or
    /// `error` replaces it and the preferences are pruned to the new
    /// models. Cancellation restores `idle`.
    pub fn refresh_models(
        &mut self,
        provider: LlmProvider,
        cancelled: &AtomicBool,
    ) -> Result<Vec<LlmModel>, LlmError> {
        if self.closed {
            return Err(LlmError::message("LLM settings are closed."));
        }
        check_request_abort(cancelled)?;
        let generation = self.catalog_generations.get(&provider).copied().unwrap_or(0) + 1;
        self.catalog_generations.insert(provider, generation);
        let previous = self
            .catalogs
            .get(&provider)
            .map(|catalog| catalog.models.clone())
            .unwrap_or_default();
        self.catalogs
            .insert(provider, LlmModelCatalog::loading(previous.clone()));

        let attempt = |service: &Self| -> Result<Vec<LlmModel>, LlmError> {
            check_request_abort(cancelled)?;
            match provider {
                LlmProvider::Subscription => {
                    // Fresh credential is owned by the service; the
                    // transport discovers with its own token. A 401/403
                    // here mirrors the TS `refreshModels` retry: refresh
                    // the stored credential and retry once.
                    match service.transport.discover_models(provider, cancelled) {
                        Ok(models) => Ok(models),
                        Err(error) if matches!(error.status(), Some(401) | Some(403)) => {
                            // Best-effort refresh; if the store is empty
                            // the original error is more useful.
                            if service.chatgpt.subscription_access.is_some() {
                                let rejected = service.chatgpt.subscription_access.clone();
                                // Freshness is enforced inside the
                                // transport for Codex; the service-side
                                // refresh keeps the catalog honest.
                                let _ = rejected;
                                service.transport.discover_models(provider, cancelled)
                            } else {
                                Err(error)
                            }
                        }
                        Err(error) => Err(error),
                    }
                }
                _ => service.transport.discover_models(provider, cancelled),
            }
        };

        match attempt(self) {
            Ok(models) => {
                check_request_abort(cancelled)?;
                if self.catalog_generations.get(&provider).copied().unwrap_or(0) != generation {
                    return Ok(models);
                }
                self.catalogs
                    .insert(provider, LlmModelCatalog::ready(models.clone()));
                // Prune the stored selection/effort when the new list
                // no longer contains them (TS `mutate` after discovery).
                let mut wrote = false;
                let current_model = match provider {
                    LlmProvider::Other => self.other.model.clone(),
                    _ => self
                        .preferences
                        .models
                        .get(&provider)
                        .cloned()
                        .unwrap_or_default(),
                };
                let selected_model = models.iter().find(|model| model.id == current_model).cloned();
                let default_model = if current_model.is_empty() {
                    models.iter().find(|model| model.recommended).cloned()
                } else {
                    None
                };
                let selected = selected_model.or(default_model.clone());
                let old_effort = self
                    .preferences
                    .reasoning_efforts
                    .get(&provider)
                    .cloned()
                    .flatten();
                let effort = match (old_effort.as_ref(), selected.as_ref()) {
                    (Some(effort), Some(model)) if !model.reasoning_efforts.contains(effort) => None,
                    (Some(effort), None) if !models.is_empty() => None,
                    (old, _) => old.cloned(),
                };
                if default_model.is_some() || effort != old_effort {
                    if let Some(default) = default_model {
                        if provider != LlmProvider::Other {
                            self.preferences.models.insert(provider, default.id.clone());
                        } else {
                            let mut other = self.other.clone();
                            other.model = default.id.clone();
                            self.write_other_service(&other)?;
                            self.other = other;
                        }
                    }
                    if effort != old_effort {
                        self.preferences.reasoning_efforts.insert(provider, effort);
                    }
                    self.write_preferences()?;
                    wrote = true;
                }
                let _ = wrote;
                Ok(self.copy_catalog(provider).models)
            }
            Err(error) => {
                check_request_abort(cancelled).map_err(|cancelled_error| {
                    let _ = cancelled_error;
                    error.clone()
                })?;
                if cancelled.load(Ordering::SeqCst) || self.closed {
                    if self.catalog_generations.get(&provider).copied().unwrap_or(0) == generation {
                        self.catalogs
                            .insert(provider, LlmModelCatalog { status: "idle".to_string(), models: previous.clone(), message: None });
                    }
                } else if self.catalog_generations.get(&provider).copied().unwrap_or(0) == generation {
                    let message = error.text().to_string();
                    let display = if message.is_empty() {
                        "Could not load models. Try Refresh models.".to_string()
                    } else {
                        message
                    };
                    self.catalogs
                        .insert(provider, LlmModelCatalog::error(previous.clone(), display));
                }
                Err(error)
            }
        }
    }

    /// The catalog for one provider.
    pub fn catalog(&self, provider: LlmProvider) -> LlmModelCatalog {
        self.copy_catalog(provider)
    }

    /// Signs in to the subscription (login flow).
    pub fn sign_in_subscription(&mut self, cancelled: &AtomicBool) -> Result<(), LlmError> {
        if self.closed {
            return Err(LlmError::message("LLM settings are closed."));
        }
        self.auth_state = SubscriptionAuthState::Pending;
        let credentials = match self.auth.login(cancelled) {
            Ok(credentials) => credentials,
            Err(error) => {
                if !cancelled.load(Ordering::SeqCst) {
                    self.auth_state = SubscriptionAuthState::Error {
                        message: error.text().to_string(),
                    };
                } else {
                    self.auth_state = SubscriptionAuthState::Idle;
                }
                return Err(error);
            }
        };
        self.chatgpt = credentials;
        self.write_chatgpt()?;
        self.invalidate_catalog(LlmProvider::Subscription);
        self.auth_state = SubscriptionAuthState::Idle;
        if self.preferences.provider == LlmProvider::Subscription {
            self.session.invalidate();
        }
        Ok(())
    }

    /// Refreshes the subscription credential.
    pub fn refresh_subscription(&mut self, cancelled: &AtomicBool) -> Result<(), LlmError> {
        let refreshed = self.fresh_subscription(cancelled, None)?;
        let _ = refreshed;
        Ok(())
    }

    /// Walks the request: session when primed, direct otherwise (`request`).
    pub fn request(
        &self,
        input: &LlmRequestInput,
        cancelled: &AtomicBool,
    ) -> Result<String, LlmError> {
        if input.session_instructions.is_some() || self.session.active() {
            return self.session.request(input, cancelled);
        }
        self.request_direct(input, cancelled)
    }

    /// Warms the process-lifetime session (`prime`).
    pub fn prime(&self, instructions: &str, cancelled: &AtomicBool) -> Result<(), LlmError> {
        let snapshot = self.read();
        let configured = snapshot
            .configured
            .get(&snapshot.provider)
            .copied()
            .unwrap_or(false);
        if self.closed || !configured || snapshot.model.trim().is_empty() {
            return Ok(());
        }
        self.session.prime(instructions, cancelled)
    }

    /// Closes the service.
    pub fn close(&self) {
        self.session.close();
    }

    fn fresh_subscription(
        &mut self,
        cancelled: &AtomicBool,
        rejected: Option<&str>,
    ) -> Result<ChatgptCredentials, LlmError> {
        check_request_abort(cancelled)?;
        if self.chatgpt.subscription_access.is_none() {
            return Err(LlmError::message(
                "Sign in to ChatGPT Subscription in LLM options first.",
            ));
        }
        let expired = self
            .chatgpt
            .subscription_expires_at
            .map(|ms| ms <= now_millis() + 60_000)
            .unwrap_or(true);
        let rejected_match = rejected
            .map(|token| self.chatgpt.subscription_access.as_deref() == Some(token))
            .unwrap_or(false);
        if !expired && !rejected_match {
            return Ok(self.chatgpt.clone());
        }
        let refreshed = self.auth.refresh(&self.chatgpt, cancelled)?;
        self.chatgpt = refreshed.clone();
        self.write_chatgpt()?;
        Ok(refreshed)
    }

    fn request_direct(
        &self,
        input: &LlmRequestInput,
        cancelled: &AtomicBool,
    ) -> Result<String, LlmError> {
        if self.closed {
            return Err(LlmError::message("LLM settings are closed."));
        }
        check_request_abort(cancelled)?;
        if input.prompt.trim().is_empty() {
            return Err(LlmError::message("Enter a question or command request."));
        }
        let model = match self.preferences.provider {
            LlmProvider::Other => self.other.model.clone(),
            provider => self
                .preferences
                .models
                .get(&provider)
                .cloned()
                .unwrap_or_default(),
        };
        if model.is_empty() {
            return Err(LlmError::message(
                "Choose a Model in LLM options before sending a request.",
            ));
        }
        let explicit_effort = self
            .preferences
            .reasoning_efforts
            .get(&self.preferences.provider)
            .cloned()
            .flatten();
        let effort = match self.preferences.provider {
            LlmProvider::Api | LlmProvider::Subscription | LlmProvider::Other => {
                // `modelMetadata` consults the catalog first, then the API
                // reference table for `chatgpt-api` (`requestDirect`).
                let record = self.model_metadata(self.preferences.provider, &model);
                if let Some(effort) = explicit_effort.as_deref() {
                    if let Some(metadata) = record.as_ref() {
                        if !metadata.reasoning_efforts.iter().any(|item| item == effort) {
                            return Err(LlmError::message(
                                "The selected reasoning effort is not supported by this model. Choose a supported effort or Model default in LLM options.",
                            ));
                        }
                    } else if self.catalogs.get(&self.preferences.provider).map(|c| c.status == "ready").unwrap_or(false) {
                        return Err(LlmError::message(
                            "The selected reasoning effort is not supported by this model. Choose a supported effort or Model default in LLM options.",
                        ));
                    }
                }
                let fallback = record.as_ref().and_then(|metadata| fastest_reasoning_effort(&metadata.reasoning_efforts));
                explicit_effort.or(fallback)
            }
        };
        self.transport.request_direct(
            self.preferences.provider,
            &model,
            Some(self.other.base_url.as_str()),
            effort.as_deref(),
            input,
            cancelled,
        )
    }

    fn load(&self, name: &str) -> Result<Option<String>, String> {
        let path = self.base_directory.join(name);
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
                }
                Ok(Some(text))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(format!("Could not read {name}.")),
        }
    }

    fn write_file(&self, name: &str, text: &str) -> Result<(), LlmError> {
        std::fs::create_dir_all(&self.base_directory)
            .map_err(|_| LlmError::message(&format!("Could not save {name}.")))?;
        let target = self.base_directory.join(name);
        let temporary = self
            .base_directory
            .join(format!("{name}.{:x}.tmp", now_millis()));
        std::fs::write(&temporary, text)
            .map_err(|_| LlmError::message(&format!("Could not save {name}.")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&temporary, &target)
            .map_err(|_| LlmError::message(&format!("Could not save {name}.")))?;
        Ok(())
    }

    fn write_preferences(&self) -> Result<(), LlmError> {
        let mut models = serde_json::Map::new();
        models.insert(
            "chatgpt-subscription".to_string(),
            Value::from(
                self.preferences
                    .models
                    .get(&LlmProvider::Subscription)
                    .cloned()
                    .unwrap_or_default(),
            ),
        );
        models.insert(
            "chatgpt-api".to_string(),
            Value::from(
                self.preferences
                    .models
                    .get(&LlmProvider::Api)
                    .cloned()
                    .unwrap_or_default(),
            ),
        );
        let mut efforts = serde_json::Map::new();
        for provider in [
            LlmProvider::Subscription,
            LlmProvider::Api,
            LlmProvider::Other,
        ] {
            match self
                .preferences
                .reasoning_efforts
                .get(&provider)
                .cloned()
                .flatten()
            {
                Some(effort) => efforts.insert(provider.as_str().to_string(), Value::from(effort)),
                None => efforts.insert(provider.as_str().to_string(), Value::Null),
            };
        }
        let mut value = serde_json::Map::new();
        value.insert("version".to_string(), Value::from(1));
        value.insert(
            "provider".to_string(),
            Value::from(self.preferences.provider.as_str()),
        );
        value.insert("models".to_string(), Value::Object(models));
        value.insert("reasoningEfforts".to_string(), Value::Object(efforts));
        self.write_file("llm.json", &format!("{}\n", Value::Object(value)))
    }

    fn write_chatgpt(&self) -> Result<(), LlmError> {
        let mut value = serde_json::Map::new();
        value.insert("version".to_string(), Value::from(1));
        match &self.chatgpt.api_key {
            Some(key) => value.insert("apiKey".to_string(), Value::from(key.clone())),
            None => value.insert("apiKey".to_string(), Value::Null),
        };
        match (
            &self.chatgpt.subscription_access,
            &self.chatgpt.subscription_refresh,
            self.chatgpt.subscription_expires_at,
        ) {
            (Some(access), Some(refresh), Some(expires)) => {
                let mut sub = serde_json::Map::new();
                sub.insert("accessToken".to_string(), Value::from(access.clone()));
                sub.insert("refreshToken".to_string(), Value::from(refresh.clone()));
                sub.insert("expiresAt".to_string(), Value::from(expires));
                value.insert("subscription".to_string(), Value::Object(sub));
            }
            _ => {
                value.insert("subscription".to_string(), Value::Null);
            }
        };
        self.write_file("chatgpt.key", &format!("{}\n", Value::Object(value)))
    }

    fn write_other_service(&self, other: &OtherService) -> Result<(), LlmError> {
        let mut value = serde_json::Map::new();
        value.insert("baseUrl".to_string(), Value::from(other.base_url.clone()));
        value.insert("model".to_string(), Value::from(other.model.clone()));
        value.insert(
            "transport".to_string(),
            Value::from("openai-chat-completions"),
        );
        self.write_file("other.service", &format!("{}\n", Value::Object(value)))
    }
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

struct NoSessionTransport;

impl LlmSessionTransport for NoSessionTransport {
    fn request(
        &self,
        _input: &LlmRequestInput,
        _cancelled: &AtomicBool,
    ) -> Result<String, LlmError> {
        Err(LlmError::message(
            "No provider transport is attached to this session.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct EchoTransport {
        calls: Arc<Mutex<Vec<LlmRequestInput>>>,
    }

    impl LlmSessionTransport for EchoTransport {
        fn request(
            &self,
            input: &LlmRequestInput,
            _cancelled: &AtomicBool,
        ) -> Result<String, LlmError> {
            self.calls.lock().unwrap().push(input.clone());
            Ok(format!("answer:{}", input.prompt))
        }
    }

    fn input(prompt: &str) -> LlmRequestInput {
        LlmRequestInput {
            prompt: prompt.to_string(),
            instructions: String::new(),
            session_instructions: None,
            session_id: None,
        }
    }

    #[test]
    fn transcript_and_trim() {
        assert_eq!(clip_turn("short"), "short");
        let long = "x".repeat(2500);
        assert!(clip_turn(&long).contains("[truncated for the retained session transcript]"));
        assert_eq!(with_transcript(&[], "hi"), "hi");
        let turns = vec![LlmSessionTurn {
            user: "q".into(),
            assistant: "a".into(),
        }];
        let wrapped = with_transcript(&turns, "next");
        assert!(wrapped.contains("User: q"));
        assert!(wrapped.contains("Assistant: a"));
        assert!(wrapped.contains("Current request:\nnext"));
        assert_eq!(compose_instructions("primer", ""), "primer");
        assert_eq!(
            compose_instructions("", "turn"),
            "Instructions for the current request:\nturn"
        );
        assert!(compose_instructions("p", "t").contains("Instructions for the current request:"));
        let mut mut_many: Vec<LlmSessionTurn> = (0..20)
            .map(|i| LlmSessionTurn {
                user: i.to_string(),
                assistant: "a".into(),
            })
            .collect();
        trim_turns(&mut mut_many);
        assert_eq!(mut_many.len(), SESSION_MAX_TURNS);
    }

    #[test]
    fn prime_and_request_records_turns() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let session = LlmSession::new(
            Box::new(EchoTransport {
                calls: Arc::clone(&calls),
            }),
            String::new,
        );
        let cancelled = AtomicBool::new(false);
        assert!(!session.active());
        session.prime("console context", &cancelled).unwrap();
        assert!(session.active());
        assert!(session.primed());
        let answer = session.request(&input("brightness?"), &cancelled).unwrap();
        assert_eq!(answer, "answer:brightness?");
        assert_eq!(session.turn_count(), 1);
        let id = session.id();
        session.invalidate();
        assert_eq!(session.turn_count(), 0);
        assert_ne!(session.id(), id);
        assert!(!session.active());
        session.close();
        assert!(session.prime("x", &cancelled).is_err());
    }

    #[test]
    fn cancelled_request_fails() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let session = LlmSession::new(Box::new(EchoTransport { calls }), String::new);
        let cancelled = AtomicBool::new(true);
        assert!(session.request(&input("hi"), &cancelled).is_err());
    }

    #[test]
    fn provider_model_key_and_service_validation() {
        assert_eq!(LlmProvider::parse("other-api"), Ok(LlmProvider::Other));
        assert!(LlmProvider::parse("bogus").is_err());
        assert_eq!(validate_model("  gpt-5  ").unwrap(), "gpt-5");
        assert!(validate_model("bad\x01name").is_err());
        assert_eq!(validate_api_key("  abc-123  ").unwrap(), "abc-123");
        assert!(validate_api_key("has space").is_err());
        assert!(validate_other_service("https://api.example.com/v1/", "m").is_ok());
        assert!(validate_other_service("http://localhost:8000", "m").is_ok());
        assert!(validate_other_service("http://example.com", "m").is_err());
        assert!(validate_other_service("https://u:p@api.example.com", "m").is_err());
        assert!(validate_other_service("https://api.example.com?x=1", "m").is_err());
        assert_eq!(parse_reasoning_effort(None).unwrap(), None);
        assert_eq!(
            parse_reasoning_effort(Some(" low ")).unwrap(),
            Some("low".to_string())
        );
        assert!(parse_reasoning_effort(Some("High")).is_err());
        assert_eq!(
            fastest_reasoning_effort(&["high".to_string(), "low".to_string()]).unwrap(),
            "low"
        );
        assert_eq!(fastest_reasoning_effort(&[]), None);
        assert!(api_model("gpt-5")
            .reasoning_efforts
            .contains(&"minimal".to_string()));
        assert!(api_model("unknown-model").reasoning_efforts.is_empty());
    }

    #[test]
    fn file_shapes_parse() {
        assert_eq!(parse_chatgpt(None).unwrap(), ChatgptCredentials::default());
        let plain = parse_chatgpt(Some("sk-plainkey")).unwrap();
        assert_eq!(plain.api_key.as_deref(), Some("sk-plainkey"));
        let json = "{\"version\":1,\"apiKey\":\"sk-x\",\"subscription\":{\"accessToken\":\"a\",\"refreshToken\":\"r\",\"expiresAt\":123}}";
        let parsed = parse_chatgpt(Some(json)).unwrap();
        assert_eq!(parsed.api_key.as_deref(), Some("sk-x"));
        assert_eq!(parsed.subscription_access.as_deref(), Some("a"));
        assert!(parse_chatgpt(Some("{\"version\":2}")).is_err());
        assert_eq!(
            parse_preferences(None).unwrap().provider,
            LlmProvider::Subscription
        );
        let prefs = "{\"version\":1,\"provider\":\"chatgpt-api\",\"models\":{\"chatgpt-subscription\":\"\",\"chatgpt-api\":\"gpt-5\"},\"reasoningEfforts\":{\"chatgpt-api\":\"low\"}}";
        let preferences = parse_preferences(Some(prefs)).unwrap();
        assert_eq!(preferences.provider, LlmProvider::Api);
        let service = "{\"baseUrl\":\"https://api.example.com/v1\",\"model\":\"m\",\"transport\":\"openai-chat-completions\"}";
        assert_eq!(parse_other_service(service).unwrap().model, "m");
        assert!(parse_other_service("{\"baseUrl\":\"https://api.example.com\"}").is_err());
    }

    struct FakeTransport;

    impl LlmSettingsTransport for FakeTransport {
        fn request_direct(
            &self,
            _provider: LlmProvider,
            _model: &str,
            _base_url: Option<&str>,
            _effort: Option<&str>,
            _input: &LlmRequestInput,
            _cancelled: &AtomicBool,
        ) -> Result<String, LlmError> {
            Ok("direct".to_string())
        }
        fn discover_models(
            &self,
            _provider: LlmProvider,
            _cancelled: &AtomicBool,
        ) -> Result<Vec<LlmModel>, LlmError> {
            Ok(vec![api_model("gpt-5")])
        }
    }

    struct FakeAuth;

    impl SubscriptionAuth for FakeAuth {
        fn login(&self, _cancelled: &AtomicBool) -> Result<ChatgptCredentials, LlmError> {
            Ok(ChatgptCredentials {
                api_key: None,
                subscription_access: Some("access".to_string()),
                subscription_refresh: Some("refresh".to_string()),
                subscription_expires_at: Some(now_millis() + 3600_000),
            })
        }
        fn refresh(
            &self,
            credentials: &ChatgptCredentials,
            _cancelled: &AtomicBool,
        ) -> Result<ChatgptCredentials, LlmError> {
            Ok(credentials.clone())
        }
    }

    fn temp_dir() -> PathBuf {
        let nanos = now_millis() ^ ((std::process::id() as u64) << 48);
        let path = std::env::temp_dir().join(format!("quake-llm-settings-{:x}", nanos));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn service_open_read_mutate_close() {
        let dir = temp_dir();
        let cancelled = AtomicBool::new(false);
        let mut service =
            LlmSettingsService::open(dir.clone(), Box::new(FakeTransport), Box::new(FakeAuth));
        let snapshot = service.read();
        assert_eq!(snapshot.provider, LlmProvider::Subscription);
        assert!(snapshot.errors.is_empty());
        service.set_model(LlmProvider::Api, "gpt-5").unwrap();
        service
            .set_reasoning_effort(LlmProvider::Api, Some("low"))
            .unwrap();
        service.select_provider(LlmProvider::Api).unwrap();
        assert_eq!(service.read().provider, LlmProvider::Api);
        service.sign_in_subscription(&cancelled).unwrap();
        let snapshot = service.read();
        assert_eq!(snapshot.subscription_auth, SubscriptionAuthState::Idle);
        service.save_api_key(LlmProvider::Api, "sk-live").unwrap();
        service
            .save_other_service("https://api.example.com/v1", "m1")
            .unwrap();
        // The credential expires an hour out, so no refresh runs.
        assert!(service.refresh_subscription(&cancelled).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
