// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC gameplay mods and local message retention.
//!
//! Ports `src/app/bootstrap/simulation/quakec-mod.ts` (mod preparation,
//! artifact validation, checkpoint shape checks, lifecycle guards) and
//! `src/app/bootstrap/simulation/quakec-local-messages.ts`
//! (`QuakeCLocalMessages` retained store, prompt state, presentation
//! dispatch). The QC program VM, provider, and command ports stay
//! behind the host seam trait.

use std::collections::HashMap;

use quake_contracts::content::ResolvedResourceReference;
use quake_contracts::identity::{ActorId, ProviderId};
use quake_contracts::math::Vec3;
use quake_contracts::mod_callbacks::ModCallbackDeclaration;
use quake_contracts::mods::{
    mod_instance_provider, ModDescription, ModIdentity, ModSelection, ModuleIdentity,
};
use quake_contracts::session::SimulationPresentation;
use quake_contracts::time::FrameContext;
use quake_network::q1_decoder::NetQuakeMessage;
use quake_world::session_mods::ModClientPresentationSource;

// ---------------------------------------------------------------------------
// quakec-mod.ts
// ---------------------------------------------------------------------------

/// Client presentation mapping for a prepared QuakeC mod.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCModClientPresentation {
    pub hud_mode: String,
    pub view: bool,
}

/// `prepareQuakeCMod` result.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedQuakeCMod {
    pub identity: ModIdentity,
    pub module_id: ProviderId,
    pub artifact_path: String,
    pub digest: String,
    pub revision: String,
    pub client_presentation: Option<QuakeCModClientPresentation>,
}

/// `prepareQuakeCMod`: module identity plus client-presentation mapping.
pub fn prepare_quake_c_mod(
    selection: &ModSelection,
    declaration: &ModIdentity,
    declaration_digest: &str,
    artifact_path: &str,
    program_digest: &str,
    client_hud: Option<&str>,
    client_view: Option<bool>,
) -> Result<PreparedQuakeCMod, String> {
    let module_id = mod_instance_provider(selection)?;
    let client_presentation = match (client_hud, client_view) {
        (Some(hud), Some(view)) => Some(QuakeCModClientPresentation {
            hud_mode: if hud == "none" {
                "none".to_string()
            } else {
                "replace".to_string()
            },
            view,
        }),
        _ => None,
    };
    Ok(PreparedQuakeCMod {
        identity: declaration.clone(),
        module_id,
        artifact_path: artifact_path.to_string(),
        digest: program_digest.to_string(),
        revision: declaration_digest.to_string(),
        client_presentation,
    })
}

/// `prepareMountedQuakeCMod` mounted artifact digest check.
pub fn quake_c_mounted_artifact_ok(
    mounted_digest: Option<&str>,
    expected_digest: &str,
) -> Result<(), String> {
    match mounted_digest {
        Some(digest) if digest == expected_digest => Ok(()),
        _ => Err("Selected mod program differs from its resolved artifact".to_string()),
    }
}

// ---------------------------------------------------------------------------
// `PrepareQuakeCModOptions` / `prepareMountedQuakeCMod`
// (`app/bootstrap/simulation/quakec-mod.ts`)
// ---------------------------------------------------------------------------

/// `PrepareQuakeCModOptions` in `quakec-mod.ts`.
///
/// TS `PrepareQuakeCModOptions` carries the description, the
/// declaration, its digest, the program bytes, the resolved
/// `QcModMedia` resources, and the host-bound `readScript` callback.
/// The resources map has no crate carrier, so mounted resource
/// preparation stays a host remainder behind `QuakeCModMountedContent`
/// (model/wav assets open through the same `open` seam) and script
/// reads behind `QuakeCModScriptHost`. `client_hud`/`client_view`
/// carry the declaration's client presentation explicitly because the
/// crate contract's `ModCallbackDeclaration` has no
/// `clientPresentation` field (TS `declaration.clientPresentation`).
#[derive(Clone, Debug)]
pub struct PrepareQuakeCModOptions {
    pub description: ModDescription,
    pub declaration: ModCallbackDeclaration,
    pub declaration_digest: String,
    pub program: Vec<u8>,
    pub client_hud: Option<String>,
    pub client_view: Option<bool>,
}

/// Mounted content seam for `prepareMountedQuakeCMod`'s
/// `MountedContent`. `open` mirrors `mounts.open(path)`: `None` is the
/// TS `null` (missing file). The returned tuple is `(reference, bytes)`
/// where `reference.digest` is the content digest the mount claims.
/// Resource reads (`prepareQuakeCResources` opens model/wav assets
/// through the same `open` path in TS) reuse this seam on the host;
/// callers that need prepared resources keep that as a host remainder.
pub trait QuakeCModMountedContent {
    fn open(&self, path: &str) -> Option<(ResolvedResourceReference, Vec<u8>)>;
}

/// `readScript` host remainder: decode a mounted script by name
/// (`TextDecoder().decode(file.bytes)` in TS). `None` means the
/// script file is absent from the mounts.
pub trait QuakeCModScriptHost {
    fn read_script(&self, name: &str) -> Option<String>;
}

/// `prepareQuakeCMod(options)` in `quakec-mod.ts`, kernel portion:
/// program-digest agreement plus building the `PreparedQuakeCMod`
/// identity/module from the description and declaration. The program
/// digest is the sha256 of the program bytes, exactly as
/// `loadQcProgram` computes it. Program parsing and the remaining
/// `validateQcMod` legs stay host-bound behind the loaded program;
/// the digest leg mirrors `validateQcMod`'s first gate.
pub fn prepare_quake_c_mod_from_options(
    options: PrepareQuakeCModOptions,
) -> Result<PreparedQuakeCMod, String> {
    let program_digest = format!("sha256:{}", quake_foundation::sha256_hex(&options.program));
    if options.declaration.program_digest != program_digest {
        return Err("Gameplay mod program differs from its declared artifact digest".to_string());
    }
    let module_id = mod_instance_provider(&options.description.selection)?;
    let module = ModuleIdentity {
        id: module_id.clone(),
        artifact_path: options.declaration.program_path.clone(),
        digest: program_digest.clone(),
        revision: options.declaration_digest.clone(),
    };
    let identity = ModIdentity {
        selection: options.description.selection.clone(),
        source_provider: options.description.source.provider.clone(),
        source_content: options.description.source.content.clone(),
        declaration_digest: options.declaration_digest.clone(),
        modules: vec![module],
        providers: vec![],
    };
    prepare_quake_c_mod(
        &options.description.selection,
        &identity,
        &options.declaration_digest,
        &options.declaration.program_path,
        &program_digest,
        options.client_hud.as_deref(),
        options.client_view,
    )
}

/// `prepareMountedQuakeCMod` in `quakec-mod.ts`: open the program
/// through the mounted content, verify the mounted digest, load the
/// program bytes, and run the same preparation as `prepareQuakeCMod`.
/// Mounted digest mismatches surface as
/// `"Selected mod program differs from its resolved artifact"`.
/// Resource preparation (`prepareQuakeCResources`) and script reads
/// (`readScript`) stay host remainders behind `QuakeCModMountedContent`
/// / `QuakeCModScriptHost`; they have no fake in this kernel.
pub fn prepare_mounted_quake_c_mod(
    description: &ModDescription,
    declaration: &ModCallbackDeclaration,
    declaration_digest: &str,
    client_hud: Option<&str>,
    client_view: Option<bool>,
    mounts: &impl QuakeCModMountedContent,
) -> Result<PreparedQuakeCMod, String> {
    let (reference, program) = mounts
        .open(&declaration.program_path)
        .ok_or("Selected mod program differs from its resolved artifact".to_string())?;
    quake_c_mounted_artifact_ok(Some(&reference.digest), &declaration.program_digest)?;
    let options = PrepareQuakeCModOptions {
        description: description.clone(),
        declaration: declaration.clone(),
        declaration_digest: declaration_digest.to_string(),
        program,
        client_hud: client_hud.map(str::to_string),
        client_view,
    };
    prepare_quake_c_mod_from_options(options)
}

/// QuakeC guest checkpoint shape (`validateState`).
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCModCheckpointGuest {
    pub kind: String,
    pub module_id: ProviderId,
    pub digest: String,
    pub api_kind: String,
    pub globals_len: usize,
    pub function_index: usize,
    pub call_stack_len: usize,
    pub locals_len: usize,
    pub host_state_format: String,
}

/// `validateState` gate for a prepared QuakeC mod guest.
pub fn validate_quake_c_mod_state(
    guest: Option<&QuakeCModCheckpointGuest>,
    guests_len: usize,
    providers_empty: bool,
    module_id: &ProviderId,
    program_digest: &str,
    api_kind: &str,
    initial_globals_len: usize,
) -> Result<(), String> {
    match guest {
        Some(guest)
            if guests_len == 1
                && providers_empty
                && guest.kind == "quakec"
                && &guest.module_id == module_id
                && guest.digest == program_digest
                && guest.api_kind == api_kind
                && guest.globals_len == initial_globals_len
                && guest.function_index == 0
                && guest.call_stack_len == 0
                && guest.locals_len == 0
                && guest.host_state_format == "quakec:host-v1" =>
        {
            Ok(())
        }
        _ => Err("Incompatible QuakeC gameplay mod checkpoint".to_string()),
    }
}

/// Random state kind expected when restoring a QuakeC mod.
pub fn quake_c_mod_random_state_kind() -> &'static str {
    "glibc-random"
}

/// `restore` random-state kind check.
pub fn quake_c_mod_validate_random_state(kind: &str) -> Result<(), String> {
    if kind == quake_c_mod_random_state_kind() {
        Ok(())
    } else {
        Err("Invalid QuakeC mod random state".to_string())
    }
}

/// `initialize` destination-services gate: QuakeC gameplay mods
/// need destination world services (`context.services === null`).
pub fn quake_c_mod_require_destination_services(has_services: bool) -> Result<(), String> {
    if has_services {
        Ok(())
    } else {
        Err("QuakeC gameplay mods require destination world services".to_string())
    }
}

/// `initialize` start gate: fresh starts run the source initializer;
/// restores (`context.restoring === true`) skip it.
pub fn quake_c_mod_should_initialize(restoring: bool) -> bool {
    !restoring
}

/// `restore` guest-row guard: the checkpoint's first guest must be a
/// QuakeC guest, otherwise the guest is missing.
pub fn quake_c_mod_validate_restore_guest(
    guest: Option<&QuakeCModCheckpointGuest>,
) -> Result<(), String> {
    match guest {
        Some(guest) if guest.kind == "quakec" => Ok(()),
        _ => Err("Missing QuakeC mod checkpoint".to_string()),
    }
}

/// Host seam for the QuakeC mod provider (`QcModProvider`), covering
/// the `initialize` handle's delegations in `quakec-mod.ts`:
/// `activate`, `checkpoint`, `advance`, `presentations`,
/// `clientPresentation`, `restore`, and `close`. The `register`
/// leg (callback registration with the services clock) stays a host
/// remainder behind `register_mod_callbacks`.
pub trait QuakeCModProviderBackend {
    /// Initialize the provider (skipped while restoring).
    fn initialize(&mut self);
    /// Activate match callbacks.
    fn activate_match(&mut self);
    /// Checkpoint token for the guest program.
    fn checkpoint(&mut self) -> String;
    /// Advance the provider by one frame (`advance(frame)`).
    fn advance(&mut self, frame: &FrameContext) -> Result<(), String>;
    /// Retained presentations for the frame (`presentations()`).
    fn presentations(&mut self) -> Vec<SimulationPresentation>;
    /// Client presentation source (`clientPresentation()`).
    fn client_presentation(&mut self) -> Option<Box<dyn ModClientPresentationSource>>;
    /// Restore a guest checkpoint token.
    fn restore(&mut self, token: &str) -> Result<(), String>;
    /// Close the provider.
    fn close(&mut self);
}

// ---------------------------------------------------------------------------
// quakec-local-messages.ts
// ---------------------------------------------------------------------------

const STATE_SERVER_VARS: usize = 0;
const STATE_SET_VIEWS: usize = 1;
const STATE_SEQUENCE: usize = 2;
const STATE_LEVEL_COMPLETED: usize = 3;
const STATE_BACK_TO_LOBBY: usize = 4;
const STATE_PROMPT_BEGIN: usize = 5;
const STATE_PROMPT_CHOICE: usize = 6;
const STATE_STAT: usize = 7;
const STATE_LIGHT_STYLE: usize = 8;
const STATE_NAME: usize = 9;
#[allow(dead_code)]
const STATE_COLORS: usize = 10;
const STATE_FRAGS: usize = 11;
const STATE_PING: usize = 12;
const STATE_SOCIAL: usize = 13;
const STATE_PLAYER_INFO: usize = 14;
const STATE_SET_VIEW: usize = 15;
const STATE_SET_ANGLE: usize = 16;
const STATE_PAUSE: usize = 17;
const STATE_CD_TRACK: usize = 18;
const STATE_FOG: usize = 19;
const STATE_SKYBOX: usize = 20;
const STATE_INTERMISSION: usize = 21;

fn state_key(category: usize) -> usize {
    category
}

fn state_key_d(category: usize, discriminator: usize) -> usize {
    discriminator * 32 + category
}

type LocalMessageState = HashMap<usize, NetQuakeMessage>;

fn stat_key(index: i64) -> usize {
    state_key_d(STATE_STAT, index as usize)
}

/// `QuakeCLocalMessages`: client-owned service state, separate from
/// the module's authoritative edict fields.
pub struct QuakeCLocalMessages {
    baseline: LocalMessageState,
    clients: HashMap<ActorId, LocalMessageState>,
    baseline_view: Option<ActorId>,
    views: HashMap<ActorId, ActorId>,
}

impl QuakeCLocalMessages {
    /// Empty retained store.
    pub fn new() -> Self {
        QuakeCLocalMessages {
            baseline: HashMap::new(),
            clients: HashMap::new(),
            baseline_view: None,
            views: HashMap::new(),
        }
    }

    fn retained(state: &mut LocalMessageState, message: &NetQuakeMessage) -> Result<(), String> {
        match message {
            NetQuakeMessage::ServerVars { .. } => {
                state.insert(state_key(STATE_SERVER_VARS), message.clone());
            }
            NetQuakeMessage::SetViews { .. } => {
                state.insert(state_key(STATE_SET_VIEWS), message.clone());
            }
            NetQuakeMessage::Sequence { .. } => {
                state.insert(state_key(STATE_SEQUENCE), message.clone());
            }
            NetQuakeMessage::LevelCompleted => {
                state.insert(state_key(STATE_LEVEL_COMPLETED), message.clone());
            }
            NetQuakeMessage::BackToLobby => {
                state.insert(state_key(STATE_BACK_TO_LOBBY), message.clone());
            }
            NetQuakeMessage::PromptBegin { .. } | NetQuakeMessage::PromptClear => {
                let keys: Vec<usize> = state
                    .keys()
                    .copied()
                    .filter(|key| key % 32 == STATE_PROMPT_BEGIN || key % 32 == STATE_PROMPT_CHOICE)
                    .collect();
                for key in keys {
                    state.remove(&key);
                }
                state.insert(state_key(STATE_PROMPT_BEGIN), message.clone());
            }
            NetQuakeMessage::PromptChoice { .. } => {
                let begin = state.get(&state_key(STATE_PROMPT_BEGIN));
                let begin_nonempty = matches!(begin, Some(NetQuakeMessage::PromptBegin { text, .. }) if !text.is_empty());
                if begin_nonempty {
                    let count = state
                        .values()
                        .filter(|value| matches!(value, NetQuakeMessage::PromptChoice { .. }))
                        .count();
                    state.insert(state_key_d(STATE_PROMPT_CHOICE, count), message.clone());
                }
            }
            NetQuakeMessage::Stat { index, .. } => {
                if *index < 0 || *index >= 32 {
                    return Err("Invalid NetQuake client stat".to_string());
                }
                state.insert(stat_key(*index), message.clone());
            }
            NetQuakeMessage::KilledMonster | NetQuakeMessage::FoundSecret => {
                let index = if matches!(message, NetQuakeMessage::KilledMonster) {
                    14
                } else {
                    13
                };
                let old = state.get(&stat_key(index)).cloned();
                let value = match old {
                    Some(NetQuakeMessage::Stat { value, .. }) => value + 1,
                    _ => 1,
                };
                state.insert(stat_key(index), NetQuakeMessage::Stat { index, value });
            }
            NetQuakeMessage::SpawnedMonster { value } => {
                let old = state.get(&stat_key(12)).cloned();
                let base = match old {
                    Some(NetQuakeMessage::Stat { value, .. }) => value,
                    _ => 0,
                };
                state.insert(
                    stat_key(12),
                    NetQuakeMessage::Stat {
                        index: 12,
                        value: base + *value,
                    },
                );
            }
            NetQuakeMessage::LightStyle { index, .. } => {
                state.insert(
                    state_key_d(STATE_LIGHT_STYLE, *index as usize),
                    message.clone(),
                );
            }
            NetQuakeMessage::Name { slot, .. } => {
                state.insert(state_key_d(STATE_NAME, *slot as usize), message.clone());
            }
            // `colors` has no canonical-decoder carrier (opcode 17
            // decodes as `Frag`); the TS colors arm folds into frags
            // retention here. See module docs.
            NetQuakeMessage::Frag { slot, .. } => {
                state.insert(state_key_d(STATE_FRAGS, *slot as usize), message.clone());
            }
            NetQuakeMessage::Ping { slot, .. } => {
                state.insert(state_key_d(STATE_PING, *slot as usize), message.clone());
            }
            NetQuakeMessage::Social { slot, .. } => {
                state.insert(state_key_d(STATE_SOCIAL, *slot as usize), message.clone());
            }
            NetQuakeMessage::PlayerInfo { slot, .. } => {
                state.insert(
                    state_key_d(STATE_PLAYER_INFO, *slot as usize),
                    message.clone(),
                );
            }
            NetQuakeMessage::SetView { .. } => {
                state.insert(state_key(STATE_SET_VIEW), message.clone());
            }
            NetQuakeMessage::SetAngle { .. } => {
                state.insert(state_key(STATE_SET_ANGLE), message.clone());
            }
            NetQuakeMessage::Pause { .. } => {
                state.insert(state_key(STATE_PAUSE), message.clone());
            }
            NetQuakeMessage::CdTrack { .. } => {
                state.insert(state_key(STATE_CD_TRACK), message.clone());
            }
            NetQuakeMessage::Fog { .. } => {
                state.insert(state_key(STATE_FOG), message.clone());
            }
            NetQuakeMessage::Skybox { .. } => {
                state.insert(state_key(STATE_SKYBOX), message.clone());
            }
            NetQuakeMessage::Intermission
            | NetQuakeMessage::Finale { .. }
            | NetQuakeMessage::Cutscene { .. } => {
                state.insert(state_key(STATE_INTERMISSION), message.clone());
            }
            _ => {}
        }
        Ok(())
    }

    /// `admit(actor)`: copy the baseline into a fresh client state.
    pub fn admit(&mut self, actor: &ActorId) {
        if !self.clients.contains_key(actor) {
            self.clients.insert(actor.clone(), self.baseline.clone());
            if let Some(view) = self.baseline_view.clone() {
                self.views.insert(actor.clone(), view);
            }
        }
    }

    /// `hasClient(actor)`.
    pub fn has_client(&self, actor: &ActorId) -> bool {
        self.clients.contains_key(actor)
    }

    /// `retire(actor)`.
    pub fn retire(&mut self, actor: &ActorId) {
        self.clients.remove(actor);
        self.views.remove(actor);
        if self.baseline_view.as_ref() == Some(actor) {
            self.baseline_view = None;
        }
        let cleared: Vec<ActorId> = self
            .views
            .iter()
            .filter(|(_, target)| *target == actor)
            .map(|(recipient, _)| recipient.clone())
            .collect();
        for recipient in cleared {
            self.views.remove(&recipient);
        }
    }

    /// `receive(messages, actor, viewTarget?)`.
    pub fn receive(
        &mut self,
        messages: &[NetQuakeMessage],
        actor: Option<&ActorId>,
        view_target: Option<Option<&ActorId>>,
    ) -> Result<(), String> {
        if let Some(actor) = actor {
            self.admit(actor);
        }
        for message in messages {
            if let NetQuakeMessage::SetView { .. } = message {
                if let Some(view_target) = view_target {
                    match (actor, view_target) {
                        (None, target) => {
                            self.baseline_view = target.cloned();
                            let recipients: Vec<ActorId> = self.clients.keys().cloned().collect();
                            for recipient in recipients {
                                match target {
                                    None => {
                                        self.views.remove(&recipient);
                                    }
                                    Some(view) => {
                                        self.views.insert(recipient, view.clone());
                                    }
                                }
                            }
                        }
                        (Some(actor), target) => match target {
                            None => {
                                self.views.remove(actor);
                            }
                            Some(view) => {
                                self.views.insert(actor.clone(), view.clone());
                            }
                        },
                    }
                }
            }
        }
        match actor {
            None => {
                for message in messages {
                    let mut baseline = std::mem::take(&mut self.baseline);
                    Self::retained(&mut baseline, message)?;
                    self.baseline = baseline;
                    let clients: Vec<ActorId> = self.clients.keys().cloned().collect();
                    for recipient in clients {
                        let state = self.clients.get_mut(&recipient).expect("listed client");
                        Self::retained(state, message)?;
                    }
                }
            }
            Some(actor) => {
                self.admit(actor);
                let state = self
                    .clients
                    .get_mut(actor)
                    .ok_or("Missing local QC client state")?;
                for message in messages {
                    Self::retained(state, message)?;
                }
            }
        }
        Ok(())
    }

    /// `stat(actor, index)`.
    pub fn stat(&self, actor: &ActorId, index: i64) -> Option<i64> {
        match self
            .clients
            .get(actor)
            .and_then(|state| state.get(&stat_key(index)))
        {
            Some(NetQuakeMessage::Stat { value, .. }) => Some(*value),
            _ => None,
        }
    }

    /// `angles(actor)`.
    pub fn angles(&self, actor: &ActorId) -> Option<Vec3> {
        match self
            .clients
            .get(actor)
            .and_then(|state| state.get(&state_key(STATE_SET_ANGLE)))
        {
            Some(NetQuakeMessage::SetAngle { angles }) => Some(Vec3 {
                x: angles.0[0],
                y: angles.0[1],
                z: angles.0[2],
            }),
            _ => None,
        }
    }

    /// `view(actor)`.
    pub fn view(&self, actor: &ActorId) -> Option<i64> {
        match self
            .clients
            .get(actor)
            .and_then(|state| state.get(&state_key(STATE_SET_VIEW)))
        {
            Some(NetQuakeMessage::SetView { entity }) => Some(*entity),
            _ => None,
        }
    }

    /// `viewTarget(actor)`.
    pub fn view_target(&self, actor: &ActorId) -> Option<ActorId> {
        self.views.get(actor).cloned()
    }

    /// `captureViews()`.
    pub fn capture_views(&self) -> (Option<ActorId>, Vec<(ActorId, ActorId)>) {
        (
            self.baseline_view.clone(),
            self.views
                .iter()
                .map(|(actor, target)| (actor.clone(), target.clone()))
                .collect(),
        )
    }

    /// `restoreViews(baseline, clients)`.
    pub fn restore_views(
        &mut self,
        baseline: Option<ActorId>,
        clients: Vec<(ActorId, ActorId)>,
    ) -> Result<(), String> {
        self.baseline_view = baseline;
        self.views.clear();
        for (actor, target) in clients {
            if !self.clients.contains_key(&actor) || self.views.contains_key(&actor) {
                return Err("Invalid retained QC view recipient".to_string());
            }
            self.views.insert(actor, target);
        }
        Ok(())
    }

    /// `sessionState(actor)`.
    pub fn session_state(&self, actor: &ActorId) -> QuakeCLocalSessionState {
        let state = self.clients.get(actor);
        let server_vars = state
            .and_then(|state| state.get(&state_key(STATE_SERVER_VARS)))
            .and_then(|message| match message {
                NetQuakeMessage::ServerVars { text } => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let views = state
            .and_then(|state| state.get(&state_key(STATE_SET_VIEWS)))
            .and_then(|message| match message {
                NetQuakeMessage::SetViews { value } => Some(*value as i64),
                _ => None,
            })
            .unwrap_or(1);
        let sequence = state
            .and_then(|state| state.get(&state_key(STATE_SEQUENCE)))
            .and_then(|message| match message {
                NetQuakeMessage::Sequence { value } => Some(*value as i64),
                _ => None,
            })
            .unwrap_or(0);
        QuakeCLocalSessionState {
            server_vars,
            views,
            sequence,
            level_completed: state
                .is_some_and(|state| state.contains_key(&state_key(STATE_LEVEL_COMPLETED))),
            back_to_lobby: state
                .is_some_and(|state| state.contains_key(&state_key(STATE_BACK_TO_LOBBY))),
        }
    }

    /// `prompt(actor)`.
    pub fn prompt(&self, actor: &ActorId) -> QuakeCLocalPrompt {
        let messages = self.clients.get(actor);
        let begin = messages.and_then(|messages| messages.get(&state_key(STATE_PROMPT_BEGIN)));
        match begin {
            Some(NetQuakeMessage::PromptBegin { text, .. }) if !text.is_empty() => {
                let mut choices = Vec::new();
                if let Some(messages) = messages {
                    for message in messages.values() {
                        if let NetQuakeMessage::PromptChoice { text, impulse } = message {
                            choices.push((text.clone(), *impulse));
                        }
                    }
                }
                QuakeCLocalPrompt {
                    actor: actor.clone(),
                    title: text.clone(),
                    choices,
                    clear: false,
                }
            }
            _ => QuakeCLocalPrompt {
                actor: actor.clone(),
                title: String::new(),
                choices: Vec::new(),
                clear: true,
            },
        }
    }

    /// `answerPrompt(actor, impulse)`.
    pub fn answer_prompt(&mut self, actor: &ActorId, impulse: i64) -> Result<bool, String> {
        let prompt = self.prompt(actor);
        if prompt.clear || !prompt.choices.iter().any(|(_, choice)| *choice == impulse) {
            return Ok(false);
        }
        self.receive(&[NetQuakeMessage::PromptClear], Some(actor), None)?;
        Ok(true)
    }

    /// `intermission(actor)`.
    pub fn intermission(&self, actor: &ActorId) -> bool {
        self.clients
            .get(actor)
            .is_some_and(|state| state.contains_key(&state_key(STATE_INTERMISSION)))
    }

    /// `presentation(actor)`: retained presentation messages.
    pub fn presentation(&self, actor: &ActorId) -> Vec<NetQuakeMessage> {
        self.clients
            .get(actor)
            .map(|state| {
                state
                    .values()
                    .filter(|message| {
                        matches!(
                            message,
                            NetQuakeMessage::Skybox { .. }
                                | NetQuakeMessage::Name { .. }
                                | NetQuakeMessage::Frag { .. }
                                | NetQuakeMessage::Ping { .. }
                                | NetQuakeMessage::Social { .. }
                                | NetQuakeMessage::PlayerInfo { .. }
                                | NetQuakeMessage::PromptBegin { .. }
                                | NetQuakeMessage::PromptChoice { .. }
                                | NetQuakeMessage::PromptClear
                                | NetQuakeMessage::LightStyle { .. }
                                | NetQuakeMessage::Intermission
                                | NetQuakeMessage::Finale { .. }
                                | NetQuakeMessage::Cutscene { .. }
                                | NetQuakeMessage::CdTrack { .. }
                                | NetQuakeMessage::Pause { .. }
                        )
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `capture()`.
    pub fn capture(&self) -> (Vec<NetQuakeMessage>, Vec<(ActorId, Vec<NetQuakeMessage>)>) {
        (
            self.baseline.values().cloned().collect(),
            self.clients
                .iter()
                .map(|(actor, messages)| (actor.clone(), messages.values().cloned().collect()))
                .collect(),
        )
    }

    /// `restore(baseline, clients)`.
    pub fn restore(
        &mut self,
        baseline: Vec<NetQuakeMessage>,
        clients: Vec<(ActorId, Vec<NetQuakeMessage>)>,
    ) -> Result<(), String> {
        self.baseline.clear();
        self.clients.clear();
        self.baseline_view = None;
        self.views.clear();
        for message in &baseline {
            Self::retained(&mut self.baseline, message)?;
        }
        for (actor, messages) in clients {
            if self.clients.contains_key(&actor) {
                return Err("Duplicate restored local QC client".to_string());
            }
            let mut state: LocalMessageState = HashMap::new();
            for message in &messages {
                Self::retained(&mut state, message)?;
            }
            self.clients.insert(actor, state);
        }
        Ok(())
    }
}

/// `sessionState` result.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCLocalSessionState {
    pub server_vars: String,
    pub views: i64,
    pub sequence: i64,
    pub level_completed: bool,
    pub back_to_lobby: bool,
}

/// `prompt` result.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCLocalPrompt {
    pub actor: ActorId,
    pub title: String,
    pub choices: Vec<(String, i64)>,
    pub clear: bool,
}

/// Source camera view (`quakeCLocalView` result).
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCLocalCameraView {
    pub origin: Vec3,
    pub view_height: f64,
    pub angles: Vec3,
}

/// Source camera targets retain the generation captured by
/// `WriteEntity` (`quakeCLocalView`).
pub fn quake_c_local_view<S: QuakeCLocalViewState>(
    actor: &ActorId,
    state: &S,
    read: &dyn Fn(&ActorId) -> Option<(Vec3, Vec3)>,
    offset: &dyn Fn(&ActorId) -> Vec3,
) -> Option<QuakeCLocalCameraView> {
    let intermission = state.view_intermission(actor);
    let target = state.view_target(actor);
    if !intermission && target.as_ref().is_none_or(|target| target == actor) {
        return None;
    }
    let viewed = read(target.as_ref().unwrap_or(actor))?;
    let offset = if intermission {
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    } else {
        offset(actor)
    };
    Some(QuakeCLocalCameraView {
        origin: Vec3 {
            x: viewed.0.x + offset.x,
            y: viewed.0.y + offset.y,
            z: viewed.0.z + offset.z,
        },
        view_height: offset.z as f64,
        angles: state.view_angles(actor).unwrap_or(viewed.1),
    })
}

/// View state read by `quakeCLocalView`.
pub trait QuakeCLocalViewState {
    /// Intermission flag.
    fn view_intermission(&self, actor: &ActorId) -> bool;
    /// Camera target.
    fn view_target(&self, actor: &ActorId) -> Option<ActorId>;
    /// Retained set-angle.
    fn view_angles(&self, actor: &ActorId) -> Option<Vec3>;
}

impl QuakeCLocalViewState for QuakeCLocalMessages {
    fn view_intermission(&self, actor: &ActorId) -> bool {
        self.intermission(actor)
    }
    fn view_target(&self, actor: &ActorId) -> Option<ActorId> {
        self.view_target(actor)
    }
    fn view_angles(&self, actor: &ActorId) -> Option<Vec3> {
        self.angles(actor)
    }
}

/// Q1 sound channel decoded from a wire index (`soundChannel`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1SoundChannel {
    Auto,
    Weapon,
    Voice,
    Item,
    Body,
    Extended(i64),
}

/// Wire index to channel; an unknown index errors like the TS decoder.
pub fn q1_sound_channel_from_index(index: i64) -> Result<Q1SoundChannel, String> {
    match index {
        0 => Ok(Q1SoundChannel::Auto),
        1 => Ok(Q1SoundChannel::Weapon),
        2 => Ok(Q1SoundChannel::Voice),
        3 => Ok(Q1SoundChannel::Item),
        4 => Ok(Q1SoundChannel::Body),
        5..=7 => Ok(Q1SoundChannel::Extended(index)),
        _ => Err("Invalid local QC sound channel".to_string()),
    }
}

/// Presentation event emitted by `presentQuakeCLocalMessage`.
#[derive(Clone, Debug, PartialEq)]
pub enum QuakeCLocalPresentationEvent {
    MonsterTotal {
        total: i64,
    },
    MonsterKilled {
        actor: ActorId,
        total: i64,
        found: i64,
    },
    Secret {
        actor: ActorId,
        total: i64,
        found: i64,
    },
    LightStyle {
        style: i64,
        pattern: String,
    },
    Effect {
        actor: ActorId,
        origin: Vec3,
    },
    Achievement {
        id: String,
    },
    Sound {
        actor: ActorId,
        path: String,
        channel: Q1SoundChannel,
        origin: Vec3,
        volume: f64,
        attenuation: f64,
    },
    Ambient {
        path: String,
        origin: Vec3,
        volume: f64,
        attenuation: f64,
    },
    StopSound {
        actor: ActorId,
        channel: i64,
    },
    StaticModel {
        path: String,
        frame: i64,
        color_map: i64,
        skin: i64,
        origin: Vec3,
        angles: Vec3,
    },
    Intermission {
        origin: Vec3,
        angles: Vec3,
        map: String,
        exit_after: f64,
        track: i64,
    },
    Finale {
        text: String,
        stage: i64,
    },
}

/// Network message emitted by `presentQuakeCLocalMessage`.
#[derive(Clone, Debug, PartialEq)]
pub enum QuakeCLocalNetworkEvent {
    Print {
        text: String,
    },
    CenterPrint {
        text: String,
    },
    CommandText {
        text: String,
    },
    Disconnect {
        reason: String,
    },
    Damage {
        armor: i64,
        blood: i64,
        source: Vec3,
    },
    Particle {
        origin: Vec3,
        direction: Vec3,
        count: i64,
        color: i64,
    },
}

/// Host seam for local message presentation (`QuakeCLocalMessageHost`).
pub trait QuakeCLocalMessageHost {
    /// Actor for a wire entity index.
    fn actor_for(&self, index: i64) -> ActorId;
    /// Message recipients.
    fn recipients(&self) -> Vec<ActorId>;
    /// Source actor.
    fn source_actor(&self) -> ActorId;
    /// Current map.
    fn map(&self) -> String;
    /// Current seconds.
    fn seconds(&self) -> f64;
    /// Camera origin/angles for an actor.
    fn camera(&self, actor: &ActorId) -> (Vec3, Vec3);
    /// Sound path for an index.
    fn sound(&self, index: i64) -> String;
    /// Model path for an index.
    fn model(&self, index: i64) -> String;
    /// Emit a presentation event.
    fn emit(&mut self, event: QuakeCLocalPresentationEvent, recipient: Option<ActorId>);
    /// Emit a network message.
    fn message(&mut self, event: QuakeCLocalNetworkEvent, actor: Option<ActorId>);
    /// Start a music track.
    fn music(&mut self, track: i64);
    /// Set view angles for an actor.
    fn angles(&mut self, actor: &ActorId, angles: Vec3);
    /// Set pause state.
    fn pause(&mut self, paused: bool);
    /// Set the sky name.
    fn sky(&mut self, name: &str, recipient: Option<ActorId>);
    /// Client metadata hook.
    fn client_metadata(&mut self, message: &NetQuakeMessage, recipient: Option<ActorId>);
    /// Session transition hook.
    fn session(&mut self, kind: &str, recipient: Option<ActorId>);
    /// Prompt hook.
    fn prompt(&mut self, prompt: QuakeCLocalPrompt);
    /// Fog hook.
    fn fog(
        &mut self,
        density: f64,
        color: Vec3,
        transition_seconds: f64,
        recipient: Option<ActorId>,
    );
}

/// `presentQuakeCLocalMessage`: decoded source services use the same
/// common presentation events as source-authored TS games.
pub fn present_quake_c_local_message<H: QuakeCLocalMessageHost>(
    message: &NetQuakeMessage,
    target: Option<&ActorId>,
    state: &QuakeCLocalMessages,
    host: &mut H,
) -> Result<(), String> {
    let recipients: Vec<ActorId> = match target {
        None => host.recipients(),
        Some(target) => vec![target.clone()],
    };
    match message {
        NetQuakeMessage::ServerVars { .. }
        | NetQuakeMessage::SetViews { .. }
        | NetQuakeMessage::Sequence { .. } => {}
        NetQuakeMessage::LevelCompleted => host.session("level-completed", target.cloned()),
        NetQuakeMessage::BackToLobby => host.session("back-to-lobby", target.cloned()),
        NetQuakeMessage::PromptBegin { .. }
        | NetQuakeMessage::PromptChoice { .. }
        | NetQuakeMessage::PromptClear => {
            for actor in &recipients {
                host.prompt(state.prompt(actor));
            }
        }
        NetQuakeMessage::Stat { index, value } => {
            if *index == 12 {
                host.emit(
                    QuakeCLocalPresentationEvent::MonsterTotal { total: *value },
                    None,
                );
            }
        }
        NetQuakeMessage::Nop | NetQuakeMessage::SetView { .. } => {}
        NetQuakeMessage::Name { .. }
        | NetQuakeMessage::Frag { .. }
        | NetQuakeMessage::Ping { .. }
        | NetQuakeMessage::Social { .. }
        | NetQuakeMessage::PlayerInfo { .. } => {
            host.client_metadata(message, target.cloned());
        }
        NetQuakeMessage::Skybox { text } => host.sky(text, target.cloned()),
        NetQuakeMessage::RawPrint { text }
        | NetQuakeMessage::Chat { text }
        | NetQuakeMessage::BotChat { text } => {
            host.message(
                QuakeCLocalNetworkEvent::Print { text: text.clone() },
                target.cloned(),
            );
        }
        NetQuakeMessage::Print { text } => {
            host.message(
                QuakeCLocalNetworkEvent::Print { text: text.clone() },
                target.cloned(),
            );
        }
        NetQuakeMessage::CenterPrint { text } => {
            host.message(
                QuakeCLocalNetworkEvent::CenterPrint { text: text.clone() },
                target.cloned(),
            );
        }
        NetQuakeMessage::StuffText { text } => {
            host.message(
                QuakeCLocalNetworkEvent::CommandText { text: text.clone() },
                target.cloned(),
            );
        }
        NetQuakeMessage::Disconnect => {
            host.message(
                QuakeCLocalNetworkEvent::Disconnect {
                    reason: "Source disconnected client".to_string(),
                },
                target.cloned(),
            );
        }
        NetQuakeMessage::SetAngle { angles } => {
            let angles = Vec3 {
                x: angles.0[0],
                y: angles.0[1],
                z: angles.0[2],
            };
            for actor in &recipients {
                host.angles(actor, angles);
            }
        }
        NetQuakeMessage::LightStyle { index, value } => {
            host.emit(
                QuakeCLocalPresentationEvent::LightStyle {
                    style: *index,
                    pattern: value.clone(),
                },
                None,
            );
        }
        NetQuakeMessage::CdTrack { track, .. } => host.music(*track),
        NetQuakeMessage::Pause { paused } => host.pause(*paused),
        NetQuakeMessage::Fog {
            density,
            color,
            transition_seconds,
        } => {
            host.fog(
                *density,
                Vec3 {
                    x: color.0[0],
                    y: color.0[1],
                    z: color.0[2],
                },
                *transition_seconds,
                target.cloned(),
            );
        }
        NetQuakeMessage::BonusFlash => {
            for actor in &recipients {
                let (origin, _) = host.camera(actor);
                host.emit(
                    QuakeCLocalPresentationEvent::Effect {
                        actor: actor.clone(),
                        origin,
                    },
                    Some(actor.clone()),
                );
            }
        }
        NetQuakeMessage::Achievement { text } => {
            host.emit(
                QuakeCLocalPresentationEvent::Achievement { id: text.clone() },
                target.cloned(),
            );
        }
        NetQuakeMessage::SpawnedMonster { .. } => {
            for actor in &recipients {
                host.emit(
                    QuakeCLocalPresentationEvent::MonsterTotal {
                        total: state.stat(actor, 12).unwrap_or(0),
                    },
                    Some(actor.clone()),
                );
            }
        }
        NetQuakeMessage::LocalSound { index } => {
            for actor in &recipients {
                let listener = state.view_target(actor).unwrap_or_else(|| actor.clone());
                host.emit(
                    QuakeCLocalPresentationEvent::Sound {
                        actor: listener,
                        path: host.sound(*index),
                        channel: Q1SoundChannel::Auto,
                        origin: Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 0.0,
                        },
                        volume: 1.0,
                        attenuation: 1.0,
                    },
                    Some(actor.clone()),
                );
            }
        }
        NetQuakeMessage::Damage {
            armor,
            blood,
            source,
        } => {
            host.message(
                QuakeCLocalNetworkEvent::Damage {
                    armor: *armor,
                    blood: *blood,
                    source: Vec3 {
                        x: source.0[0],
                        y: source.0[1],
                        z: source.0[2],
                    },
                },
                target.cloned(),
            );
        }
        NetQuakeMessage::Particle {
            origin,
            direction,
            count,
            color,
        } => {
            host.message(
                QuakeCLocalNetworkEvent::Particle {
                    origin: Vec3 {
                        x: origin.0[0],
                        y: origin.0[1],
                        z: origin.0[2],
                    },
                    direction: Vec3 {
                        x: direction.0[0],
                        y: direction.0[1],
                        z: direction.0[2],
                    },
                    count: *count,
                    color: *color,
                },
                target.cloned(),
            );
        }
        NetQuakeMessage::KilledMonster | NetQuakeMessage::FoundSecret => {
            let secret = matches!(message, NetQuakeMessage::FoundSecret);
            for actor in &recipients {
                let event = if secret {
                    QuakeCLocalPresentationEvent::Secret {
                        actor: actor.clone(),
                        total: state.stat(actor, 11).unwrap_or(0),
                        found: state.stat(actor, 13).unwrap_or(0),
                    }
                } else {
                    QuakeCLocalPresentationEvent::MonsterKilled {
                        actor: actor.clone(),
                        total: state.stat(actor, 12).unwrap_or(0),
                        found: state.stat(actor, 14).unwrap_or(0),
                    }
                };
                host.emit(event, Some(actor.clone()));
            }
        }
        NetQuakeMessage::Intermission => {
            for actor in &recipients {
                let (origin, angles) = host.camera(actor);
                host.emit(
                    QuakeCLocalPresentationEvent::Intermission {
                        origin,
                        angles,
                        map: host.map(),
                        exit_after: host.seconds() + 5.0,
                        track: 0,
                    },
                    Some(actor.clone()),
                );
            }
        }
        NetQuakeMessage::Finale { text } => {
            host.emit(
                QuakeCLocalPresentationEvent::Finale {
                    text: text.clone(),
                    stage: 4,
                },
                None,
            );
        }
        NetQuakeMessage::Cutscene { text } => {
            host.emit(
                QuakeCLocalPresentationEvent::Finale {
                    text: text.clone(),
                    stage: 1,
                },
                None,
            );
        }
        NetQuakeMessage::SellScreen => {
            host.message(
                QuakeCLocalNetworkEvent::CommandText {
                    text: "help\n".to_string(),
                },
                target.cloned(),
            );
        }
        NetQuakeMessage::Sound {
            entity,
            channel,
            index,
            volume,
            attenuation,
            origin,
        } => {
            let channel = q1_sound_channel_from_index(*channel)?;
            host.emit(
                QuakeCLocalPresentationEvent::Sound {
                    actor: host.actor_for(*entity),
                    path: host.sound(*index),
                    channel,
                    origin: Vec3 {
                        x: origin.0[0],
                        y: origin.0[1],
                        z: origin.0[2],
                    },
                    volume: *volume as f64 / 255.0,
                    attenuation: *attenuation,
                },
                target.cloned(),
            );
        }
        NetQuakeMessage::StaticSound {
            index,
            volume,
            attenuation,
            origin,
            ..
        } => {
            host.emit(
                QuakeCLocalPresentationEvent::Ambient {
                    path: host.sound(*index),
                    origin: Vec3 {
                        x: origin.0[0],
                        y: origin.0[1],
                        z: origin.0[2],
                    },
                    volume: *volume as f64 / 255.0,
                    attenuation: *attenuation,
                },
                target.cloned(),
            );
        }
        NetQuakeMessage::StopSound { entity, channel } => {
            host.emit(
                QuakeCLocalPresentationEvent::StopSound {
                    actor: host.actor_for(*entity),
                    channel: *channel,
                },
                target.cloned(),
            );
        }
        NetQuakeMessage::Static { state: entity } => {
            host.emit(
                QuakeCLocalPresentationEvent::StaticModel {
                    path: host.model(entity.model_index as i64),
                    frame: entity.frame as i64,
                    color_map: entity.color_map as i64,
                    skin: entity.skin as i64,
                    origin: Vec3 {
                        x: entity.origin.0[0],
                        y: entity.origin.0[1],
                        z: entity.origin.0[2],
                    },
                    angles: Vec3 {
                        x: entity.angles.0[0],
                        y: entity.angles.0[1],
                        z: entity.angles.0[2],
                    },
                },
                target.cloned(),
            );
        }
        NetQuakeMessage::TemporaryEntity { .. } => {}
        _ => {
            return Err(format!(
                "Unsupported local QuakeC service {}",
                net_quake_message_kind(message)
            ));
        }
    }
    Ok(())
}

fn net_quake_message_kind(message: &NetQuakeMessage) -> &'static str {
    match message {
        NetQuakeMessage::Nop => "nop",
        NetQuakeMessage::Disconnect => "disconnect",
        NetQuakeMessage::KilledMonster => "killed-monster",
        NetQuakeMessage::FoundSecret => "found-secret",
        NetQuakeMessage::Intermission => "intermission",
        NetQuakeMessage::SellScreen => "sell-screen",
        NetQuakeMessage::BonusFlash => "bonus-flash",
        NetQuakeMessage::LevelCompleted => "level-completed",
        NetQuakeMessage::BackToLobby => "back-to-lobby",
        NetQuakeMessage::Print { .. } => "print",
        NetQuakeMessage::CenterPrint { .. } => "center-print",
        NetQuakeMessage::StuffText { .. } => "stufftext",
        NetQuakeMessage::Finale { .. } => "finale",
        NetQuakeMessage::Cutscene { .. } => "cutscene",
        NetQuakeMessage::Skybox { .. } => "skybox",
        NetQuakeMessage::Achievement { .. } => "achievement",
        NetQuakeMessage::BotChat { .. } => "botchat",
        NetQuakeMessage::RawPrint { .. } => "raw-print",
        NetQuakeMessage::Chat { .. } => "chat",
        NetQuakeMessage::ServerVars { .. } => "server-vars",
        NetQuakeMessage::Time { .. } => "time",
        NetQuakeMessage::Version { .. } => "version",
        NetQuakeMessage::Stat { .. } => "stat",
        NetQuakeMessage::SetView { .. } => "set-view",
        NetQuakeMessage::SetAngle { .. } => "set-angle",
        NetQuakeMessage::ServerInfo { .. } => "server-info",
        NetQuakeMessage::LightStyle { .. } => "light-style",
        NetQuakeMessage::Name { .. } => "name",
        NetQuakeMessage::UpdateColors { .. } => "colors",
        NetQuakeMessage::Frag { .. } => "frags",
        NetQuakeMessage::ClientData { .. } => "client-data",
        NetQuakeMessage::Entity { .. } => "entity",
        NetQuakeMessage::Baseline { .. } => "baseline",
        NetQuakeMessage::Static { .. } => "static",
        NetQuakeMessage::Sound { .. } => "sound",
        NetQuakeMessage::StaticSound { .. } => "static-sound",
        NetQuakeMessage::StopSound { .. } => "stop-sound",
        NetQuakeMessage::LocalSound { .. } => "local-sound",
        NetQuakeMessage::Damage { .. } => "damage",
        NetQuakeMessage::Particle { .. } => "particle",
        NetQuakeMessage::TemporaryEntity { .. } => "temporary-entity",
        NetQuakeMessage::Pause { .. } => "pause",
        NetQuakeMessage::Signon { .. } => "signon",
        NetQuakeMessage::CdTrack { .. } => "cd-track",
        NetQuakeMessage::Fog { .. } => "fog",
        NetQuakeMessage::SpawnedMonster { .. } => "spawned-monster",
        NetQuakeMessage::SetViews { .. } => "set-views",
        NetQuakeMessage::Ping { .. } => "ping",
        NetQuakeMessage::Social { .. } => "social",
        NetQuakeMessage::PlayerInfo { .. } => "player-info",
        NetQuakeMessage::Sequence { .. } => "sequence",
        NetQuakeMessage::PromptBegin { .. } => "prompt-begin",
        NetQuakeMessage::PromptChoice { .. } => "prompt-choice",
        NetQuakeMessage::PromptClear => "prompt-clear",
    }
}
