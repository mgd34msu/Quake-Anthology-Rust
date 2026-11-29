// SPDX-License-Identifier: GPL-2.0-or-later
//! Live OpenAI / ChatGPT Subscription OAuth, model discovery, credential persistence,
//! and console `llm_ask`/`llm_exec` runtime for the graphical client.
//!
//! Matches TS `src/llm/settings.ts` + `src/llm/auth.ts` + `src/ui/settings/llm.ts` 1:1:
//! persists `llm.json`, `chatgpt.key`, `other.key`, and `other.service` (`0o600` atomic
//! writes) in `bootstrap::llm_settings_directory()`, runs the PKCE loopback listener on
//! port `1455` on a background thread so the render loop stays live while the browser is
//! open, discovers real models from Codex/OpenAI APIs, and auto-refreshes expiring tokens.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{SystemTime, UNIX_EPOCH};

use quake_core::llm_client::{
    discover_api_models_at, discover_codex_models, login_subscription, parse_subscription,
    refresh_subscription, request_chat_completions_with_history, request_codex_with_history,
    request_openai_responses_with_history, LlmError, LlmTurn, SubscriptionCredential,
    TransportRequest, OAUTH_AUTHORIZE_URL, OAUTH_CALLBACK_PORT_DEFAULT, OAUTH_CALLBACK_TIMEOUT,
    OAUTH_TOKEN_URL, OPENAI_MODELS_BASE,
};
use quake_core::llm_session::{
    api_model, parse_other_service, parse_preferences, validate_api_key, validate_model,
    validate_other_service, LlmModel, LlmPreferences, LlmProvider, OtherService,
};
use serde_json::Value;

use crate::ui::settings::AllSettings;

/// Refresh subscription tokens 60 seconds before expiry (matches TS `settings.ts`).
const REFRESH_MARGIN_MS: f64 = 60_000.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogLoadStatus {
    Idle,
    Loading,
    Ready,
    Error(String),
}

/// Snapshot synced into `AnthologyMenus` every frame so the LLM Options menu renders
/// live sign-in status, cancel button state, discovered models, and reasoning efforts.
#[derive(Clone, Debug, Default)]
pub struct LlmMenuView {
    pub signin_pending: bool,
    pub catalog_loading: bool,
    pub models: Vec<LlmModel>,
    pub model_page: usize,
}

/// Events produced by polling background LLM workers on the main loop.
#[derive(Debug, Default)]
pub struct LlmPollOutcome {
    pub changed: bool,
    pub console_lines: Vec<String>,
    pub exec_commands: Vec<String>,
}

#[derive(Default)]
struct ChatgptKeyDoc {
    subscription: Option<SubscriptionCredential>,
    api_key: Option<String>,
}

type ModelDiscoveryResult = (
    LlmProvider,
    Result<(Vec<LlmModel>, Option<SubscriptionCredential>), String>,
);
type ConsoleRequestResult = (
    bool,
    Result<(String, Option<SubscriptionCredential>), String>,
);

pub struct LiveLlmHost {
    base_dir: PathBuf,
    preferences: LlmPreferences,
    chatgpt: ChatgptKeyDoc,
    other_key: Option<String>,
    other: OtherService,
    catalogs: HashMap<LlmProvider, Vec<LlmModel>>,
    catalog_status: HashMap<LlmProvider, CatalogLoadStatus>,
    status_message: String,
    signin_pending: bool,
    signin_cancel: Option<Arc<AtomicBool>>,
    signin_rx: Option<mpsc::Receiver<Result<SubscriptionCredential, String>>>,
    models_cancel: Option<Arc<AtomicBool>>,
    models_rx: Option<mpsc::Receiver<ModelDiscoveryResult>>,
    console_cancel: Option<Arc<AtomicBool>>,
    console_rx: Option<mpsc::Receiver<ConsoleRequestResult>>,
    conversation: Vec<LlmTurn>,
    pending_user_prompt: Option<String>,
}

/// Cap stored conversation history to the most recent 10 exchanges (20 turns).
const MAX_CONVERSATION_TURNS: usize = 20;

impl LiveLlmHost {
    /// Open and load `llm.json`, `chatgpt.key`, `other.key`, and `other.service` from `base_dir`.
    pub fn open(base_dir: PathBuf) -> Self {
        let mut host = Self {
            base_dir,
            preferences: LlmPreferences::default(),
            chatgpt: ChatgptKeyDoc::default(),
            other_key: None,
            other: OtherService {
                base_url: String::new(),
                model: String::new(),
            },
            catalogs: HashMap::new(),
            catalog_status: HashMap::new(),
            status_message: String::new(),
            signin_pending: false,
            signin_cancel: None,
            signin_rx: None,
            models_cancel: None,
            models_rx: None,
            console_cancel: None,
            console_rx: None,
            conversation: Vec::new(),
            pending_user_prompt: None,
        };
        host.load_from_disk();
        host
    }

    fn load_from_disk(&mut self) {
        if let Ok(Some(text)) = read_private_file(&self.base_dir.join("llm.json")) {
            if let Ok(prefs) = parse_preferences(Some(&text)) {
                self.preferences = prefs;
            }
        }
        if let Ok(Some(text)) = read_private_file(&self.base_dir.join("chatgpt.key")) {
            if let Ok(doc) = parse_chatgpt_key_doc(&text) {
                self.chatgpt = doc;
            }
        }
        if let Ok(Some(text)) = read_private_file(&self.base_dir.join("other.key")) {
            if let Ok(k) = validate_api_key(&text) {
                self.other_key = Some(k);
            }
        }
        if let Ok(Some(text)) = read_private_file(&self.base_dir.join("other.service")) {
            if let Ok(svc) = parse_other_service(&text) {
                self.other = svc;
            }
        }
    }

    pub fn current_provider(&self) -> LlmProvider {
        self.preferences.provider
    }

    pub fn is_configured(&self, provider: LlmProvider) -> bool {
        match provider {
            LlmProvider::Subscription => self.chatgpt.subscription.is_some(),
            LlmProvider::Api => self.chatgpt.api_key.is_some(),
            LlmProvider::Other => self.other_key.is_some(),
        }
    }

    pub fn model_for(&self, provider: LlmProvider) -> String {
        match provider {
            LlmProvider::Other => self.other.model.clone(),
            _ => self
                .preferences
                .models
                .get(&provider)
                .cloned()
                .unwrap_or_default(),
        }
    }

    pub fn effort_for(&self, provider: LlmProvider) -> String {
        self.preferences
            .reasoning_efforts
            .get(&provider)
            .and_then(|v| v.clone())
            .unwrap_or_default()
    }

    /// Sync current host state into `AllSettings` + `LlmMenuView` so the menu renders live state.
    pub fn sync_to_ui(&self, settings: &mut AllSettings, view: &mut LlmMenuView) {
        let prov = self.preferences.provider;
        settings.llm_provider = prov.as_str().to_string();
        settings.llm_configured = self.is_configured(prov);
        settings.llm_model = self.model_for(prov);
        settings.llm_reasoning_effort = self.effort_for(prov);
        if !self.other.base_url.is_empty() {
            settings.llm_base_url = self.other.base_url.clone();
        } else if settings.llm_base_url.is_empty() {
            settings.llm_base_url = OPENAI_MODELS_BASE.to_string();
        }
        let cat_status = self
            .catalog_status
            .get(&prov)
            .cloned()
            .unwrap_or(CatalogLoadStatus::Idle);
        view.signin_pending = self.signin_pending;
        view.catalog_loading = cat_status == CatalogLoadStatus::Loading;
        view.models = self.catalogs.get(&prov).cloned().unwrap_or_default();

        settings.llm_status = if self.signin_pending {
            "Waiting for browser sign-in...".to_string()
        } else if cat_status == CatalogLoadStatus::Loading {
            "Loading models... Settings can still be saved.".to_string()
        } else if let CatalogLoadStatus::Error(err) = cat_status {
            err
        } else {
            self.status_message.clone()
        };
    }

    /// Switch active provider, cancel pending OAuth if leaving Subscription, persist `llm.json`,
    /// and trigger model discovery if configured.
    pub fn select_provider(&mut self, provider_id: &str) {
        let Ok(prov) = LlmProvider::parse(provider_id) else {
            return;
        };
        if prov != LlmProvider::Subscription {
            self.cancel_signin();
        }
        self.preferences.provider = prov;
        self.status_message.clear();
        if let Err(err) = self.write_preferences() {
            self.status_message = err;
            return;
        }
        if self.is_configured(prov)
            && !matches!(
                self.catalog_status.get(&prov),
                Some(CatalogLoadStatus::Ready | CatalogLoadStatus::Loading)
            )
        {
            self.start_refresh_models(prov);
        }
    }

    /// Launch OpenAI ChatGPT Subscription OAuth on a background thread (loopback port 1455 + browser).
    pub fn start_subscription_signin(&mut self) {
        if self.signin_pending {
            return;
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancelled);
        let (tx, rx) = mpsc::channel();
        self.signin_cancel = Some(cancelled);
        self.signin_rx = Some(rx);
        self.signin_pending = true;
        self.status_message = "Waiting for browser sign-in...".to_string();

        std::thread::spawn(move || {
            let result = login_subscription(
                OAUTH_AUTHORIZE_URL,
                OAUTH_TOKEN_URL,
                OAUTH_CALLBACK_PORT_DEFAULT,
                OAUTH_CALLBACK_TIMEOUT,
                &cancel_bg,
                &mut open_sign_in_browser,
            )
            .map_err(|e| e.text().to_string());
            let _ = tx.send(result);
        });
    }

    /// Cancel an in-progress OAuth browser sign-in immediately.
    pub fn cancel_signin(&mut self) {
        if let Some(flag) = self.signin_cancel.take() {
            flag.store(true, Ordering::SeqCst);
        }
        self.signin_rx = None;
        if self.signin_pending {
            self.signin_pending = false;
            self.status_message = "Sign-in canceled".to_string();
        }
    }

    /// Remove stored credential for the currently active provider (`Sign out` / `Remove stored key`).
    pub fn remove_credential(&mut self, provider_id: &str) {
        let Ok(prov) = LlmProvider::parse(provider_id) else {
            return;
        };
        if prov == LlmProvider::Subscription {
            self.cancel_signin();
        }
        let res = match prov {
            LlmProvider::Subscription => {
                self.chatgpt.subscription = None;
                self.write_chatgpt()
            }
            LlmProvider::Api => {
                self.chatgpt.api_key = None;
                self.write_chatgpt()
            }
            LlmProvider::Other => {
                self.other_key = None;
                let path = self.base_dir.join("other.key");
                if path.exists() {
                    std::fs::remove_file(&path)
                        .map_err(|_| "Could not remove other.key.".to_string())
                } else {
                    Ok(())
                }
            }
        };
        self.catalogs.remove(&prov);
        self.catalog_status.insert(prov, CatalogLoadStatus::Idle);
        match res {
            Ok(()) => self.status_message = "Credential removed.".to_string(),
            Err(err) => self.status_message = err,
        }
    }

    /// Persist model, reasoning effort, API key (if provided), and Other API base URL.
    pub fn save_settings(
        &mut self,
        provider_id: &str,
        model: &str,
        effort: &str,
        api_key_draft: &str,
        base_url_draft: &str,
    ) {
        let Ok(prov) = LlmProvider::parse(provider_id) else {
            return;
        };
        self.preferences.provider = prov;
        let clean_model = match validate_model(model) {
            Ok(m) => m,
            Err(e) => {
                self.status_message = e;
                return;
            }
        };
        let clean_effort = if effort.trim().is_empty() {
            None
        } else {
            Some(effort.trim().to_ascii_lowercase())
        };
        self.preferences
            .reasoning_efforts
            .insert(prov, clean_effort);

        let mut key_or_url_changed = false;
        match prov {
            LlmProvider::Other => {
                let svc = match validate_other_service(base_url_draft, &clean_model) {
                    Ok(s) => s,
                    Err(e) => {
                        self.status_message = e;
                        return;
                    }
                };
                if svc.base_url != self.other.base_url {
                    key_or_url_changed = true;
                }
                self.other = svc;
                if let Err(e) = self.write_other_service() {
                    self.status_message = e;
                    return;
                }
                if !api_key_draft.trim().is_empty() {
                    match validate_api_key(api_key_draft) {
                        Ok(k) => {
                            self.other_key = Some(k.clone());
                            if let Err(e) = write_private_file(&self.base_dir.join("other.key"), &k)
                            {
                                self.status_message = e;
                                return;
                            }
                            key_or_url_changed = true;
                        }
                        Err(e) => {
                            self.status_message = e;
                            return;
                        }
                    }
                }
            }
            LlmProvider::Api => {
                if !clean_model.is_empty() {
                    self.preferences.models.insert(prov, clean_model.clone());
                }
                if !api_key_draft.trim().is_empty() {
                    match validate_api_key(api_key_draft) {
                        Ok(k) => {
                            self.chatgpt.api_key = Some(k);
                            if let Err(e) = self.write_chatgpt() {
                                self.status_message = e;
                                return;
                            }
                            key_or_url_changed = true;
                        }
                        Err(e) => {
                            self.status_message = e;
                            return;
                        }
                    }
                }
            }
            LlmProvider::Subscription => {
                if !clean_model.is_empty() {
                    self.preferences.models.insert(prov, clean_model.clone());
                }
            }
        }
        if let Err(e) = self.write_preferences() {
            self.status_message = e;
            return;
        }
        self.status_message = if clean_model.is_empty() {
            "Saved. Select a model to use console requests.".to_string()
        } else {
            "Saved".to_string()
        };
        if self.is_configured(prov)
            && (key_or_url_changed
                || matches!(
                    self.catalog_status.get(&prov),
                    None | Some(CatalogLoadStatus::Idle | CatalogLoadStatus::Error(_))
                ))
        {
            self.start_refresh_models(prov);
        }
    }

    /// Start background model discovery for `provider` (matches TS `refreshModels`).
    pub fn start_refresh_models(&mut self, prov: LlmProvider) {
        if !self.is_configured(prov) {
            return;
        }
        if let Some(prev) = self.models_cancel.take() {
            prev.store(true, Ordering::SeqCst);
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancelled);
        let (tx, rx) = mpsc::channel();
        self.models_cancel = Some(cancelled);
        self.models_rx = Some(rx);
        self.status_message.clear();
        self.catalog_status.insert(prov, CatalogLoadStatus::Loading);

        match prov {
            LlmProvider::Subscription => {
                let Some(cred) = self.chatgpt.subscription.clone() else {
                    return;
                };
                std::thread::spawn(move || {
                    let res = fetch_subscription_models(cred, &cancel_bg);
                    let _ = tx.send((prov, res));
                });
            }
            LlmProvider::Api => {
                let Some(key) = self.chatgpt.api_key.clone() else {
                    return;
                };
                std::thread::spawn(move || {
                    let res = discover_api_models_at(OPENAI_MODELS_BASE, &key, true, &cancel_bg)
                        .map(|m| (m, None))
                        .map_err(|e| e.text().to_string());
                    let _ = tx.send((prov, res));
                });
            }
            LlmProvider::Other => {
                let Some(key) = self.other_key.clone() else {
                    return;
                };
                let base_url = if self.other.base_url.trim().is_empty() {
                    OPENAI_MODELS_BASE.to_string()
                } else {
                    self.other.base_url.clone()
                };
                std::thread::spawn(move || {
                    let res = discover_api_models_at(&base_url, &key, false, &cancel_bg)
                        .map(|m| (m, None))
                        .map_err(|e| e.text().to_string());
                    let _ = tx.send((prov, res));
                });
            }
        }
    }

    /// Clear stored multi-turn console conversation history (`llm_clear`).
    pub fn clear_conversation(&mut self) {
        self.conversation.clear();
        self.pending_user_prompt = None;
    }

    /// Number of stored turns in the active LLM conversation.
    pub fn conversation_turns(&self) -> usize {
        self.conversation.len()
    }

    /// Start an asynchronous console `llm_ask` or `llm_exec` request on a background thread.
    pub fn start_console_request(
        &mut self,
        prompt: &str,
        instructions: &str,
        is_exec: bool,
    ) -> Result<(), String> {
        let prov = self.preferences.provider;
        if !self.is_configured(prov) {
            return Err(
                "No LLM credential configured. Open Options -> LLM options to sign in.".into(),
            );
        }
        let model = self.model_for(prov);
        if model.trim().is_empty() {
            return Err(
                "No LLM model selected. Open Options -> LLM options to pick a model.".into(),
            );
        }
        if let Some(prev) = self.console_cancel.take() {
            prev.store(true, Ordering::SeqCst);
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancelled);
        let (tx, rx) = mpsc::channel();
        self.console_cancel = Some(cancelled);
        self.console_rx = Some(rx);
        self.pending_user_prompt = Some(prompt.to_string());

        let effort = self
            .preferences
            .reasoning_efforts
            .get(&prov)
            .and_then(|e| e.clone());
        let req = TransportRequest {
            model,
            prompt: prompt.to_string(),
            instructions: instructions.to_string(),
            session_instructions: None,
            reasoning_effort: effort,
            session_id: Some(format!("quake-anthology-rs-{}", std::process::id())),
        };
        let history = self.conversation.clone();
        let sub_cred = self.chatgpt.subscription.clone();
        let api_key = self.chatgpt.api_key.clone();
        let other_key = self.other_key.clone();
        let other_url = self.other.base_url.clone();

        std::thread::spawn(move || {
            let res = match prov {
                LlmProvider::Subscription => {
                    let Some(cred) = sub_cred else {
                        let _ = tx.send((is_exec, Err("Subscription credential missing.".into())));
                        return;
                    };
                    run_subscription_request(&req, &history, cred, &cancel_bg)
                }
                LlmProvider::Api => {
                    let Some(key) = api_key else {
                        let _ = tx.send((is_exec, Err("OpenAI API key missing.".into())));
                        return;
                    };
                    request_openai_responses_with_history(&req, &history, &key, &cancel_bg, None)
                        .map(|text| (text, None))
                        .map_err(|e| e.text().to_string())
                }
                LlmProvider::Other => {
                    let Some(key) = other_key else {
                        let _ = tx.send((is_exec, Err("Other API key missing.".into())));
                        return;
                    };
                    let url = if other_url.trim().is_empty() {
                        OPENAI_MODELS_BASE.to_string()
                    } else {
                        other_url
                    };
                    request_chat_completions_with_history(
                        &req, &history, &key, &url, &cancel_bg, None,
                    )
                    .map(|text| (text, None))
                    .map_err(|e| e.text().to_string())
                }
            };
            let _ = tx.send((is_exec, res));
        });
        Ok(())
    }

    pub fn cancel_console_request(&mut self) -> bool {
        self.pending_user_prompt = None;
        if let Some(flag) = self.console_cancel.take() {
            flag.store(true, Ordering::SeqCst);
            self.console_rx = None;
            true
        } else {
            false
        }
    }

    /// Non-blocking poll called once per frame from the graphical main loop.
    pub fn poll(&mut self) -> LlmPollOutcome {
        let mut out = LlmPollOutcome::default();

        if let Some(rx) = &self.signin_rx {
            match rx.try_recv() {
                Ok(Ok(cred)) => {
                    self.signin_rx = None;
                    self.signin_cancel = None;
                    self.signin_pending = false;
                    self.chatgpt.subscription = Some(cred);
                    if let Err(err) = self.write_chatgpt() {
                        self.status_message = err;
                    } else {
                        let has_model = !self.model_for(LlmProvider::Subscription).is_empty();
                        self.status_message = if has_model {
                            "Signed in.".to_string()
                        } else {
                            "Signed in. Select a model, then save settings.".to_string()
                        };
                        self.start_refresh_models(LlmProvider::Subscription);
                    }
                    out.changed = true;
                }
                Ok(Err(err)) => {
                    self.signin_rx = None;
                    self.signin_cancel = None;
                    self.signin_pending = false;
                    self.status_message = err;
                    out.changed = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.signin_rx = None;
                    self.signin_cancel = None;
                    if self.signin_pending {
                        self.signin_pending = false;
                        self.status_message = "Subscription sign-in failed. Try again.".to_string();
                        out.changed = true;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        if let Some(rx) = &self.models_rx {
            match rx.try_recv() {
                Ok((prov, Ok((models, refreshed_cred)))) => {
                    self.models_rx = None;
                    self.models_cancel = None;
                    if let Some(cred) = refreshed_cred {
                        self.chatgpt.subscription = Some(cred);
                        let _ = self.write_chatgpt();
                    }
                    // If no model is selected yet, pick the first recommended (or first) discovered model!
                    if self.model_for(prov).is_empty() && !models.is_empty() {
                        let pick = models
                            .iter()
                            .find(|m| m.recommended)
                            .or_else(|| models.first())
                            .map(|m| m.id.clone());
                        if let Some(model_id) = pick {
                            if prov == LlmProvider::Other {
                                self.other.model = model_id;
                                let _ = self.write_other_service();
                            } else {
                                self.preferences.models.insert(prov, model_id);
                                let _ = self.write_preferences();
                            }
                        }
                    }
                    let count = models.len();
                    self.catalogs.insert(prov, models);
                    self.catalog_status.insert(prov, CatalogLoadStatus::Ready);
                    self.status_message = if self.status_message.starts_with("Signed in") {
                        format!("Signed in. Loaded {count} models.")
                    } else {
                        format!("Loaded {count} models.")
                    };
                    out.changed = true;
                }
                Ok((prov, Err(err))) => {
                    self.models_rx = None;
                    self.models_cancel = None;
                    self.catalog_status
                        .insert(prov, CatalogLoadStatus::Error(err));
                    out.changed = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.models_rx = None;
                    self.models_cancel = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        if let Some(rx) = &self.console_rx {
            match rx.try_recv() {
                Ok((is_exec, Ok((text, refreshed_cred)))) => {
                    self.console_rx = None;
                    self.console_cancel = None;
                    if let Some(cred) = refreshed_cred {
                        self.chatgpt.subscription = Some(cred);
                        let _ = self.write_chatgpt();
                    }
                    if let Some(user_prompt) = self.pending_user_prompt.take() {
                        self.conversation.push(LlmTurn {
                            role: "user".to_string(),
                            text: user_prompt,
                        });
                        self.conversation.push(LlmTurn {
                            role: "assistant".to_string(),
                            text: text.clone(),
                        });
                        if self.conversation.len() > MAX_CONVERSATION_TURNS {
                            let excess = self.conversation.len() - MAX_CONVERSATION_TURNS;
                            self.conversation.drain(..excess);
                        }
                    }
                    if is_exec {
                        for line in text.lines() {
                            for part in line.split(';') {
                                let trimmed = part.trim();
                                if !trimmed.is_empty() {
                                    out.exec_commands.push(trimmed.to_string());
                                }
                            }
                        }
                        if out.exec_commands.is_empty() {
                            out.console_lines
                                .push("LLM returned no executable commands.".to_string());
                        }
                    } else {
                        for line in text.lines() {
                            out.console_lines.push(line.to_string());
                        }
                    }
                    out.changed = true;
                }
                Ok((_, Err(err))) => {
                    self.console_rx = None;
                    self.console_cancel = None;
                    self.pending_user_prompt = None;
                    out.console_lines.push(format!("LLM error: {err}"));
                    out.changed = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.console_rx = None;
                    self.console_cancel = None;
                    self.pending_user_prompt = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        out
    }

    fn write_preferences(&self) -> Result<(), String> {
        let mut models = serde_json::Map::new();
        models.insert(
            "chatgpt-subscription".to_string(),
            Value::String(
                self.preferences
                    .models
                    .get(&LlmProvider::Subscription)
                    .cloned()
                    .unwrap_or_default(),
            ),
        );
        models.insert(
            "chatgpt-api".to_string(),
            Value::String(
                self.preferences
                    .models
                    .get(&LlmProvider::Api)
                    .cloned()
                    .unwrap_or_default(),
            ),
        );
        let mut efforts = serde_json::Map::new();
        for p in [
            LlmProvider::Subscription,
            LlmProvider::Api,
            LlmProvider::Other,
        ] {
            let val = self
                .preferences
                .reasoning_efforts
                .get(&p)
                .and_then(|v| v.clone())
                .map(Value::String)
                .unwrap_or(Value::Null);
            efforts.insert(p.as_str().to_string(), val);
        }
        let doc = serde_json::json!({
            "version": 1,
            "provider": self.preferences.provider.as_str(),
            "models": Value::Object(models),
            "reasoningEfforts": Value::Object(efforts),
        });
        let text = format!("{}\n", doc);
        write_private_file(&self.base_dir.join("llm.json"), &text)
    }

    fn write_chatgpt(&self) -> Result<(), String> {
        let sub = self.chatgpt.subscription.as_ref().map(|c| {
            serde_json::json!({
                "accessToken": c.access_token,
                "refreshToken": c.refresh_token,
                "tokenType": c.token_type,
                "expiresAt": c.expires_at.round().max(0.0) as u64,
                "scopes": c.scopes,
            })
        });
        let doc = serde_json::json!({
            "version": 1,
            "subscription": sub,
            "apiKey": self.chatgpt.api_key,
        });
        let text = format!("{}\n", doc);
        write_private_file(&self.base_dir.join("chatgpt.key"), &text)
    }

    fn write_other_service(&self) -> Result<(), String> {
        let doc = serde_json::json!({
            "baseUrl": self.other.base_url,
            "model": self.other.model,
            "transport": "openai-chat-completions",
        });
        let text = format!("{}\n", doc);
        write_private_file(&self.base_dir.join("other.service"), &text)
    }
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

fn ensure_fresh_subscription(
    mut cred: SubscriptionCredential,
    cancelled: &AtomicBool,
) -> Result<(SubscriptionCredential, bool), LlmError> {
    if cred.expires_at <= now_ms() + REFRESH_MARGIN_MS {
        cred = refresh_subscription(OAUTH_TOKEN_URL, &cred, cancelled)?;
        Ok((cred, true))
    } else {
        Ok((cred, false))
    }
}

fn fetch_subscription_models(
    cred: SubscriptionCredential,
    cancelled: &AtomicBool,
) -> Result<(Vec<LlmModel>, Option<SubscriptionCredential>), String> {
    let (cred, refreshed) =
        ensure_fresh_subscription(cred, cancelled).map_err(|e| e.text().to_string())?;
    match discover_codex_models(&cred.access_token, cancelled) {
        Ok(models) => Ok((models, refreshed.then_some(cred))),
        Err(err) if err.status() == Some(401) => {
            let renewed = refresh_subscription(OAUTH_TOKEN_URL, &cred, cancelled)
                .map_err(|e| e.text().to_string())?;
            let models = discover_codex_models(&renewed.access_token, cancelled)
                .map_err(|e| e.text().to_string())?;
            Ok((models, Some(renewed)))
        }
        Err(err) => Err(err.text().to_string()),
    }
}

fn run_subscription_request(
    req: &TransportRequest,
    history: &[LlmTurn],
    cred: SubscriptionCredential,
    cancelled: &AtomicBool,
) -> Result<(String, Option<SubscriptionCredential>), String> {
    let (cred, refreshed) =
        ensure_fresh_subscription(cred, cancelled).map_err(|e| e.text().to_string())?;
    match request_codex_with_history(req, history, &cred.access_token, cancelled, None) {
        Ok(text) => Ok((text, refreshed.then_some(cred))),
        Err(err) if err.status() == Some(401) => {
            let renewed = refresh_subscription(OAUTH_TOKEN_URL, &cred, cancelled)
                .map_err(|e| e.text().to_string())?;
            let text =
                request_codex_with_history(req, history, &renewed.access_token, cancelled, None)
                    .map_err(|e| e.text().to_string())?;
            Ok((text, Some(renewed)))
        }
        Err(err) => Err(err.text().to_string()),
    }
}

/// Open the OAuth sign-in URL in the user's system browser (detached so the worker thread
/// proceeds directly to listening on `127.0.0.1:1455/auth/callback`).
pub fn open_sign_in_browser(url: &str) -> Result<(), LlmError> {
    use std::process::{Command, Stdio};

    #[cfg(target_os = "macos")]
    let candidates: &[(&str, &[&str])] = &[("open", &[url])];
    #[cfg(target_os = "windows")]
    let candidates: &[(&str, &[&str])] = &[("cmd", &["/C", "start", "", url])];
    #[cfg(all(unix, not(target_os = "macos")))]
    let candidates: &[(&str, &[&str])] = &[("xdg-open", &[url]), ("gio", &["open", url])];

    for &(program, args) in candidates {
        if let Ok(mut child) = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            // Detach watcher thread so zombies are reaped without blocking callback wait.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok(());
        }
    }
    Err(LlmError::message("Could not open the sign-in browser."))
}

fn parse_chatgpt_key_doc(text: &str) -> Result<ChatgptKeyDoc, String> {
    if !text.trim_start().starts_with('{') {
        let key = validate_api_key(text)?;
        return Ok(ChatgptKeyDoc {
            subscription: None,
            api_key: Some(key),
        });
    }
    let parsed: Value =
        serde_json::from_str(text).map_err(|_| "Invalid chatgpt.key JSON.".to_string())?;
    let obj = parsed
        .as_object()
        .ok_or_else(|| "Invalid chatgpt.key format.".to_string())?;
    if obj.get("version") != Some(&Value::from(1)) {
        return Err("Unsupported chatgpt.key format.".to_string());
    }
    let api_key = match obj.get("apiKey") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(validate_api_key(s)?),
        _ => return Err("Invalid LLM API key.".to_string()),
    };
    let subscription = match obj.get("subscription") {
        None | Some(Value::Null) => None,
        Some(val) => Some(parse_subscription(val).map_err(|e| e.text().to_string())?),
    };
    Ok(ChatgptKeyDoc {
        subscription,
        api_key,
    })
}

fn read_private_file(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
            }
            Ok(Some(text))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(format!(
            "Could not read {}.",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("file")
        )),
    }
}

fn write_private_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|_| "Could not create LLM settings directory.".to_string())?;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = path.with_extension(format!("tmp.{}.{}", std::process::id(), nanos));
    let write_res = {
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)
                .and_then(|mut f| f.write_all(content.as_bytes()))
        }
        #[cfg(not(unix))]
        {
            std::fs::write(&tmp, content.as_bytes())
        }
    };
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "Could not save {}.",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("file")
        ));
    }
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "Could not save {}.",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("file")
        ));
    }
    Ok(())
}

/// Fallback static OpenAI model choices when no remote catalog has loaded yet.
pub fn fallback_models_for_provider(provider: &str) -> Vec<LlmModel> {
    match provider {
        "chatgpt-subscription" => [
            "gpt-6.2-sol",
            "gpt-5.4",
            "gpt-5.3-codex",
            "gpt-5.2-codex",
            "gpt-5.1-codex-mini",
            "gpt-5",
        ]
        .iter()
        .map(|id| api_model(id))
        .collect(),
        _ => ["gpt-5.4", "gpt-5", "gpt-4.1", "gpt-4.1-mini", "o4-mini"]
            .iter()
            .map(|id| api_model(id))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    #[test]
    fn chatgpt_key_and_preferences_roundtrip_matches_ts_schema() {
        let tmp = std::env::temp_dir().join(format!(
            "quake-anthology-llm-host-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let mut host = LiveLlmHost::open(tmp.clone());
        assert!(!host.is_configured(LlmProvider::Subscription));

        host.chatgpt.subscription = Some(SubscriptionCredential {
            access_token: "acc-test-token".into(),
            refresh_token: "ref-test-token".into(),
            token_type: "Bearer".into(),
            expires_at: 1_900_000_000_000.0,
            scopes: vec!["openid".into(), "offline_access".into()],
        });
        host.write_chatgpt().expect("write chatgpt.key");
        host.save_settings("chatgpt-subscription", "gpt-5.3-codex", "medium", "", "");

        // Re-open from disk and verify exact roundtrip!
        let reloaded = LiveLlmHost::open(tmp.clone());
        assert!(reloaded.is_configured(LlmProvider::Subscription));
        assert_eq!(
            reloaded.model_for(LlmProvider::Subscription),
            "gpt-5.3-codex"
        );
        assert_eq!(reloaded.effort_for(LlmProvider::Subscription), "medium");
        let sub = reloaded
            .chatgpt
            .subscription
            .as_ref()
            .expect("subscription");
        assert_eq!(sub.access_token, "acc-test-token");
        assert_eq!(sub.refresh_token, "ref-test-token");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn login_subscription_end_to_end_with_local_oauth_token_server() {
        // Spin up a local mock token server mimicking `https://auth.openai.com/oauth/token`
        let token_srv = TcpListener::bind(("127.0.0.1", 0)).expect("bind token server");
        let token_port = token_srv.local_addr().unwrap().port();
        let token_url = format!("http://127.0.0.1:{token_port}/oauth/token");
        let srv_handle = std::thread::spawn(move || {
            let (mut stream, _) = token_srv.accept().expect("accept token req");
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        raw.extend_from_slice(&buf[..n]);
                        if let Some(hdr_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            let hdr = String::from_utf8_lossy(&raw[..hdr_end]);
                            let cl: usize = hdr
                                .lines()
                                .find_map(|l| {
                                    let (k, v) = l.split_once(':')?;
                                    k.eq_ignore_ascii_case("content-length")
                                        .then(|| v.trim().parse().ok())
                                        .flatten()
                                })
                                .unwrap_or(0);
                            if raw.len() >= hdr_end + 4 + cl {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let req = String::from_utf8_lossy(&raw);
            assert!(req.contains("grant_type=authorization_code"), "req={req}");
            assert!(req.contains("code=test_auth_code_123"), "req={req}");
            assert!(req.contains("code_verifier="), "req={req}");
            let body = r#"{"access_token":"tok_abc","refresh_token":"ref_xyz","token_type":"Bearer","expires_in":3600,"scope":"openid profile email offline_access"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let cancelled = AtomicBool::new(false);
        let cred = login_subscription(
            OAUTH_AUTHORIZE_URL,
            &token_url,
            0, // ephemeral loopback port for test
            Duration::from_secs(5),
            &cancelled,
            &mut |auth_url: &str| {
                // Verify authorize URL has exact OpenAI Codex OAuth query parameters!
                assert!(auth_url.starts_with("https://auth.openai.com/oauth/authorize?"));
                assert!(auth_url.contains("client_id=app_EMoamEEZ73f0CkXaXp7hrann"));
                assert!(auth_url.contains("codex_cli_simplified_flow=true"));
                assert!(auth_url.contains("originator=pi"));
                assert!(auth_url.contains("code_challenge_method=S256"));
                // Extract `redirect_uri` port and `state`, then simulate browser callback!
                let query = auth_url.split_once('?').unwrap().1;
                let mut state = String::new();
                let mut redirect = String::new();
                for pair in query.split('&') {
                    if let Some((k, v)) = pair.split_once('=') {
                        if k == "state" {
                            state = v.to_string();
                        } else if k == "redirect_uri" {
                            redirect = v
                                .replace("%3A", ":")
                                .replace("%2F", "/");
                        }
                    }
                }
                let port: u16 = redirect
                    .strip_prefix("http://localhost:")
                    .unwrap()
                    .split('/')
                    .next()
                    .unwrap()
                    .parse()
                    .unwrap();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(20));
                    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                    let req = format!(
                        "GET /auth/callback?code=test_auth_code_123&state={state} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n"
                    );
                    let _ = s.write_all(req.as_bytes());
                    let mut resp = String::new();
                    let _ = s.read_to_string(&mut resp);
                    assert!(resp.contains("200 OK"));
                    assert!(resp.contains("Authorization received"));
                });
                Ok(())
            },
        )
        .expect("OAuth login must succeed");

        srv_handle.join().unwrap();
        assert_eq!(cred.access_token, "tok_abc");
        assert_eq!(cred.refresh_token, "ref_xyz");
        assert_eq!(cred.token_type, "Bearer");
    }

    #[test]
    fn codex_models_url_uses_modern_client_version_and_chat_sends_multiturn_history() {
        let url = quake_core::llm_client::codex_models_url();
        assert!(
            url.starts_with("https://chatgpt.com/backend-api/codex/models?client_version="),
            "unexpected codex models url: {url}"
        );
        assert!(
            !url.ends_with("0.162.1"),
            "codex models url must not remain pinned to old 0.162.1: {url}"
        );

        // Verify multi-turn conversation history is serialized into `/chat/completions` requests.
        let srv = TcpListener::bind(("127.0.0.1", 0)).expect("bind mock llm");
        let port = srv.local_addr().unwrap().port();
        let captured = Arc::new(std::sync::Mutex::new(String::new()));
        let cap_clone = Arc::clone(&captured);
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = srv.accept().expect("accept");
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        raw.extend_from_slice(&buf[..n]);
                        if let Some(hdr_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            let hdr = String::from_utf8_lossy(&raw[..hdr_end]);
                            let cl: usize = hdr
                                .lines()
                                .find_map(|l| {
                                    let (k, v) = l.split_once(':')?;
                                    k.eq_ignore_ascii_case("content-length")
                                        .then(|| v.trim().parse().ok())
                                        .flatten()
                                })
                                .unwrap_or(0);
                            if raw.len() >= hdr_end + 4 + cl {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            *cap_clone.lock().unwrap() = String::from_utf8_lossy(&raw).into_owned();
            let sse = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Secret is ahead-left.\"}}]}\n\ndata: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse.len(),
                sse
            );
            let _ = stream.write_all(resp.as_bytes());
        });

        let req = TransportRequest {
            model: "test-model".into(),
            prompt: "where is that secret?".into(),
            instructions: "Map: e1m1".into(),
            session_instructions: None,
            session_id: None,
            reasoning_effort: None,
        };
        let history = vec![
            LlmTurn {
                role: "user".into(),
                text: "I am on e1m1".into(),
            },
            LlmTurn {
                role: "assistant".into(),
                text: "Got it, e1m1.".into(),
            },
        ];
        let cancelled = AtomicBool::new(false);
        let reply = request_chat_completions_with_history(
            &req,
            &history,
            "sk-test-key",
            &format!("http://127.0.0.1:{port}"),
            &cancelled,
            None,
        )
        .expect("chat completions request succeeds");
        handle.join().unwrap();
        assert_eq!(reply, "Secret is ahead-left.");
        let body = captured.lock().unwrap();
        assert!(body.contains("Bearer sk-test-key"), "auth header missing");
        assert!(body.contains("I am on e1m1"), "prior user turn missing");
        assert!(
            body.contains("Got it, e1m1."),
            "prior assistant turn missing"
        );
        assert!(
            body.contains("where is that secret?"),
            "current turn missing"
        );
    }
}
