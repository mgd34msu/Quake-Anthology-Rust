// NEEDS-LIB-REGISTRATION: pub mod app_q3_qvm_client; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 QVM client orchestrator (live class).
//! Port of `src/app/bootstrap/q3-client/qvm.ts`
//! (`QvmHeldWeapon`, `QvmPresentationArtifacts`,
//! `ApplicationQvmClientOptions`, `qvmClientCommands`,
//! `ApplicationQvmClient`): the per-seat cgame/ui guest pair,
//! the retired/generation guards, the syscall order (held-weapon
//! window, body suppression, status view, remaining chain), the
//! retained presentation artifacts, the held-weapon attachment
//! scopes, the equipment selector lifecycle, input routing, and
//! the ordered close. The equipment command fold itself is
//! already ported in `quake_network::q3_equipment`; this module
//! only decides when it applies.
//!
//! Rust adaptations vs TS:
//! - The guest modules (`QvmCgame`/`QvmUi`), artifact mount
//!   resolution, instruction hooking (`bindInvocation`/
//!   `bindFunction` observers), script/file systems and the
//!   `QvmModuleOptions` `{ artifact, host, semantics }` wiring
//!   stay with the host behind [`QvmCgameGuest`] /
//!   [`QvmUiGuest`] / [`QvmBodySubmissionHost`] /
//!   [`QvmClientSyscallChain`]; `create()`'s guest-hook bodies
//!   survive here as pure kernels where they do not need the
//!   module (`equipment_warning_state`, the held-weapon window,
//!   `held_parent`). `new()` + `install_*` / `set_ready` is the
//!   synchronous construction path.
//! - `QvmPresentationArtifact` is the retained identity record
//!   (`role`, module id, `vm/{role}.qvm` path, digest); the byte
//!   payload stays with the host `QvmModule` it loads.
//! - The TS command origin nests the caller; Rust
//!   `CommandOrigin::Script` is flat, so [`qvm_client_commands`]
//!   keeps only the session and the `q3-{role}` name.
//! - Everything is synchronous: the TS promises collapse to
//!   [`Result`], `Math.trunc` on integer milliseconds is a
//!   no-op, and `refresh` takes the host-owned `QvmMemory`
//!   allocation (the status view keeps no per-record copy).
//! - `AggregateError` cleanup failures join as
//!   `"QVM client cleanup failed: ..."`; the guest `f32`
//!   `shadowPlane` narrows to the contracts `i32` by truncation.

use quake_content::q3_equipment_presentation::EquipmentPresentance;
use quake_content::q3_players::{player_body_plan, PlayerBodyPlan};
use quake_contracts::common::{CommandContext, CommandOrigin};
use quake_contracts::identity::{ActorId, SeatId};
use quake_contracts::math::{vec3, vec4, Vec4};
use quake_contracts::scene::{
    DecodedModel, ModelPose, ModelTransform, SceneEntity, SceneEntityFlags, SceneFlagsKind,
};
use quake_contracts::session::ContentId;
use quake_contracts::time::SourceTime;
use quake_contracts::ui::{ArsenalAmmoWarning, Q3CgameEventHandling};
use quake_guest::qvm_cvar_syscalls::QvmCvarServices;
use quake_guest::qvm_image::QvmOpcode;
use quake_guest::qvm_memory::QvmMemory;
use quake_guest::qvm_render_record::{read_qvm_ref_entity, QvmRefEntity, QVM_REF_ENTITY_BYTES};
use quake_network::q3_equipment::Q3EquipmentPresentation;

pub use quake_guest::qvm_cgame_body::CG_R_ADDREFENTITYTOSCENE;
pub use quake_guest::qvm_ui::UI_DRAW_CONNECT_SCREEN;

use crate::app_q3client_status::CgameStatusView;
use crate::app_qvm_display::qvm_word_i32;

/// Key-catcher bit that routes input to the UI (`keyCatcher & 2`).
pub const UI_KEY_CATCHER: i32 = 2;

/// Guest role of a presentation module (`"ui" | "cgame"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmPresentationRole {
    Ui,
    Cgame,
}

impl QvmPresentationRole {
    pub fn name(self) -> &'static str {
        match self {
            QvmPresentationRole::Ui => "ui",
            QvmPresentationRole::Cgame => "cgame",
        }
    }
}

/// One retained presentation artifact (`QvmModuleOptions["artifact"]`
/// identity: role, module id, artifact path, digest).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmPresentationArtifact {
    pub role: QvmPresentationRole,
    pub module: String,
    pub path: String,
    pub digest: String,
}

/// Retained presentation pair (`QvmPresentationArtifacts` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmPresentationArtifacts {
    pub ui: QvmPresentationArtifact,
    pub cgame: QvmPresentationArtifact,
}

/// Module id of a role (`q3:{role}` in TS `resolveQvmArtifact`).
pub fn artifact_module_id(role: QvmPresentationRole) -> String {
    format!("q3:{}", role.name())
}

/// Artifact path of a role (`vm/{role}.qvm` in TS `module`).
pub fn artifact_path(role: QvmPresentationRole) -> &'static str {
    match role {
        QvmPresentationRole::Ui => "vm/ui.qvm",
        QvmPresentationRole::Cgame => "vm/cgame.qvm",
    }
}

/// Retained-role check (`module` in TS).
pub fn check_artifact_role(
    artifact: &QvmPresentationArtifact,
    role: QvmPresentationRole,
) -> Result<(), String> {
    if artifact.role != role {
        return Err("Retained presentation artifact has the wrong role".to_string());
    }
    Ok(())
}

/// Message when a gamestate is retired or regenerated
/// (`assertCurrent` in TS).
pub fn retired_session_error() -> String {
    "QVM presentation belongs to a retired gamestate".to_string()
}

/// Message when the modules are not initialized
/// (`presentationArtifacts` in TS).
pub fn presentation_modules_error() -> String {
    "Presentation modules are not initialized".to_string()
}

/// `QvmUnboundSyscallError` text (`rejectQvmSyscall` in TS).
pub fn unbound_syscall_error(role: &str, code: i32) -> String {
    format!("Unbound {role} QVM syscall {code}")
}

/// Collision-map request check (`loadMap` in TS).
pub fn check_collision_map(requested: &str, current: &str) -> Result<(), String> {
    if requested != current {
        return Err(format!(
            "Cgame requested a different collision map: {requested}"
        ));
    }
    Ok(())
}

/// One held-weapon shader pass (`held.passes` entry in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct HeldWeaponPass {
    pub shader: Option<String>,
    pub color: Vec4,
    pub shader_time: f32,
}

/// One held weapon presentation (`QvmHeldWeapon` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmHeldWeapon {
    pub content: ContentId,
    pub parent: SceneEntity,
    pub passes: Vec<HeldWeaponPass>,
}

/// One live held-weapon attachment scope (`HeldWeaponInvocation`
/// in TS, not exported there).
#[derive(Clone, Debug)]
pub struct HeldWeaponInvocation {
    pub id: u64,
    pub frame: i32,
    pub end: i32,
    pub gun: i32,
    pub held: QvmHeldWeapon,
}

/// Frame start of a held scope (`end - enter.operand` in TS).
pub fn held_frame(end: i32, enter_operand: i32) -> i32 {
    end - enter_operand
}

/// Gun ref-entity pointer of a held scope (`frame + held.gun`).
pub fn held_gun(frame: i32, gun_relative: i32) -> i32 {
    frame + gun_relative
}

/// Whether `pointer` lands inside a held scope window
/// (`pointer >= frame && pointer + QVM_REF_ENTITY_BYTES <= end`
/// in TS; `i64` widening keeps the sum off the `i32` edge).
pub fn held_pointer_in_window(invocation: &HeldWeaponInvocation, pointer: i32) -> bool {
    pointer >= invocation.frame
        && pointer as i64 + QVM_REF_ENTITY_BYTES as i64 <= invocation.end as i64
}

/// Whether `pointer` is the gun ref entity (`pointer === gun`).
pub fn held_pointer_is_gun(invocation: &HeldWeaponInvocation, pointer: i32) -> bool {
    pointer == invocation.gun
}

/// Held-weapon entry validation (`enter?.opcode !== OP_ENTER`).
pub fn check_held_entry(opcode: u8) -> Result<(), String> {
    if opcode != QvmOpcode::Enter as u8 {
        return Err("Original held-weapon entry is invalid".to_string());
    }
    Ok(())
}

/// Held pass from a guest ref entity: the resolved shader name
/// (`shader?.name ?? null` in TS), the `shaderRGBA` color and
/// the `shaderTime`.
pub fn held_pass(shader: Option<String>, entity: &QvmRefEntity) -> HeldWeaponPass {
    HeldWeaponPass {
        shader,
        color: entity.shader_rgba,
        shader_time: entity.shader_time,
    }
}

/// Held parent scene entity (`parent` literal in TS). The ref
/// entity must be a model; the decoded model is already
/// resolved by the caller, so the undecodable-model error has
/// no leg here.
pub fn held_parent(
    entity: &QvmRefEntity,
    actor: ActorId,
    resource: quake_contracts::content::ResolvedResourceReferenceStripped,
    model: DecodedModel,
) -> Result<SceneEntity, String> {
    if entity.kind != "model" {
        return Err("Original weapon parent is not a model".to_string());
    }
    Ok(SceneEntity {
        opacity: None,
        actor: Some(actor),
        resource,
        model,
        transform: ModelTransform {
            origin: entity.origin,
            axis: entity.axis.clone(),
            scale: vec3(1.0, 1.0, 1.0),
        },
        previous_origin: entity.old_origin,
        pose: ModelPose::Frame {
            frame: entity.frame,
            previous_frame: entity.old_frame,
            back_lerp: entity.back_lerp as f64,
        },
        skin: entity.skin_num,
        color: vec4(1.0, 1.0, 1.0, 1.0),
        shader_time: SourceTime::Seconds(entity.shader_time as f64),
        lighting_origin: entity.lighting_origin,
        shadow_plane: entity.shadow_plane as i32,
        flags: SceneEntityFlags {
            kind: SceneFlagsKind::Q3,
            bits: entity.render_flags as i64,
        },
        attachments: Vec::new(),
    })
}

/// `player()` frame plan for one player (`player_body_plan` in
/// `quake-content`, port of the `player()` gates in `players.ts`):
/// the caller passes the same scalars `player()` reads off the
/// snapshot, the entity and the client info. The legs/torso/head
/// submission, pose, tag attachment, sprite/shadow/splash polys
/// and the `addPlayerWeapon` view-model body stay with the
/// presentation layers that own their hosts; this QVM client
/// consumes the plan's shared legs (held, HUD, view).
#[allow(clippy::too_many_arguments)]
pub fn player_frame_plan(
    client_num: i32,
    entity_number: i32,
    snap_client_num: i32,
    info_valid: bool,
    camera_mode: bool,
    rendering_third_person: bool,
    shadows: i32,
    shadow_visible: bool,
    missionpack: bool,
    game_type: i32,
    body_hidden: bool,
    legs_default: bool,
    torso_default: bool,
    head_default: bool,
) -> Result<PlayerBodyPlan, String> {
    player_body_plan(
        client_num,
        entity_number,
        snap_client_num,
        info_valid,
        camera_mode,
        rendering_third_person,
        shadows,
        shadow_visible,
        missionpack,
        game_type,
        body_hidden,
        legs_default,
        torso_default,
        head_default,
    )
}

/// Warning state word (`warning.states` selection in TS).
pub fn equipment_warning_state(warning: ArsenalAmmoWarning, states: (i32, i32, i32)) -> i32 {
    match warning {
        ArsenalAmmoWarning::Empty => states.0,
        ArsenalAmmoWarning::Low => states.1,
        ArsenalAmmoWarning::NoneWarning => states.2,
    }
}

/// Command source for one role (`qvmClientCommands` in TS).
/// The TS origin nests the caller; the flat Rust script origin
/// keeps only the session and the `q3-{role}` name.
pub fn qvm_client_command_context(
    context: &CommandContext,
    role: QvmPresentationRole,
) -> CommandContext {
    CommandContext {
        session: context.session.clone(),
        origin: CommandOrigin::Script {
            name: format!("q3-{}", role.name()),
            caller: Box::new(context.origin.clone()),
        },
        producer: context.producer.clone(),
    }
}

/// Command buffer seam (`Pick<CommandBuffer, "executeNow" |
/// "insert" | "append">` in TS).
pub trait QvmCommandBuffer {
    fn execute_now(&mut self, text: &str, source: &CommandContext) -> i32;
    fn insert(&mut self, text: &str, source: &CommandContext);
    fn append(&mut self, text: &str, source: &CommandContext);
}

/// Role-routed command services (`qvmClientCommands` in TS):
/// every call carries the role's [`CommandContext`].
pub struct QvmClientCommands<B> {
    buffer: B,
    source: CommandContext,
}

/// `qvmClientCommands` in TS.
pub fn qvm_client_commands<B: QvmCommandBuffer>(
    buffer: B,
    context: &CommandContext,
    role: QvmPresentationRole,
) -> QvmClientCommands<B> {
    QvmClientCommands {
        buffer,
        source: qvm_client_command_context(context, role),
    }
}

impl<B: QvmCommandBuffer> QvmClientCommands<B> {
    pub fn source(&self) -> &CommandContext {
        &self.source
    }

    pub fn execute_now(&mut self, text: &str) -> i32 {
        self.buffer.execute_now(text, &self.source)
    }

    pub fn insert(&mut self, text: &str) {
        self.buffer.insert(text, &self.source);
    }

    pub fn append(&mut self, text: &str) {
        self.buffer.append(text, &self.source);
    }
}

/// Constructor options (`ApplicationQvmClientOptions` in TS).
/// Deep owners (services, media, session, connection, queries,
/// browser, keys, the syscall chain) stay behind the guest /
/// chain seams; every provider here is called live, as in TS.
pub struct ApplicationQvmClientOptions {
    pub artifacts: Option<QvmPresentationArtifacts>,
    pub seat: SeatId,
    pub command_context: CommandContext,
    pub map: String,
    pub connection_generation: Box<dyn Fn() -> i64>,
    pub assert_current: Box<dyn Fn() -> Result<(), String>>,
    pub status_visible: Option<Box<dyn Fn() -> bool>>,
    pub now_ms: Box<dyn Fn() -> i64>,
    pub key_catcher: Box<dyn Fn() -> i32>,
    pub view_weapon_visible: Option<Box<dyn Fn() -> bool>>,
    pub equipment_weapon: Option<Box<dyn Fn() -> Option<Q3EquipmentPresentation>>>,
    pub held_weapon_actor: Option<Box<dyn Fn(i32) -> Option<ActorId>>>,
    pub body_capture_active: Option<Box<dyn Fn() -> bool>>,
    pub body_overrides_active: Option<Box<dyn Fn() -> bool>>,
}

/// Cgame guest seam (`QvmCgame` in TS).
pub trait QvmCgameGuest {
    fn supports_input_events(&self) -> bool;
    fn draw_active_frame(&mut self, time: i64, demo_playback: bool) -> Result<(), String>;
    fn console_command(&mut self, argv: &[String]) -> Result<bool, String>;
    fn key_event(&mut self, key: i32, down: bool) -> Result<(), String>;
    fn mouse_event(&mut self, x: i32, y: i32) -> Result<(), String>;
    fn event_handling(&mut self, mode: Q3CgameEventHandling) -> Result<(), String>;
    fn shutdown(&mut self) -> Result<(), String>;
    fn retire(&mut self);
    fn bind_hud_selector(&mut self, instruction: i32) -> Result<(), String>;
    fn unbind_hud_selector(&mut self);
}

/// UI guest seam (`QvmUi` in TS).
pub trait QvmUiGuest {
    fn draw_connect_screen(&mut self, overlay: bool) -> Result<(), String>;
    fn invoke_draw_connect_screen(&mut self) -> Result<(), String>;
    fn refresh(&mut self, now_ms: i64) -> Result<(), String>;
    fn console_command(&mut self, now_ms: i64, argv: &[String]) -> Result<bool, String>;
    fn key_event(&mut self, key: i32, down: bool) -> Result<(), String>;
    fn mouse_event(&mut self, x: i32, y: i32) -> Result<(), String>;
    fn shutdown(&mut self) -> Result<(), String>;
    fn retire(&mut self);
}

/// Body-submission seam (`QvmBodySubmissions` in TS). The
/// `suppress` leg maps the primitives to the guest
/// `BodyHostCall` for the `qagame`/`cgame`/`ui` role and reads
/// the ref entity from `memory`, returning whether the call is
/// hidden/captured.
pub trait QvmBodySubmissionHost {
    fn suppress(
        &self,
        is_engine: bool,
        role: Option<QvmPresentationRole>,
        code: i32,
        words: &[u8],
        memory: &QvmMemory,
    ) -> Result<bool, String>;
    fn enable(&mut self, on: bool);
    fn captures_player_meshes(&self) -> bool;
    fn close(&mut self) -> Result<(), String>;
}

/// Full call role (`call.role` in TS): `Other` covers the
/// non-presentation `qagame` role the gate rejects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmClientRole {
    Cgame,
    Ui,
    Other,
}

impl QvmClientRole {
    pub fn presentation(self) -> Option<QvmPresentationRole> {
        match self {
            QvmClientRole::Cgame => Some(QvmPresentationRole::Cgame),
            QvmClientRole::Ui => Some(QvmPresentationRole::Ui),
            QvmClientRole::Other => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            QvmClientRole::Cgame => "cgame",
            QvmClientRole::Ui => "ui",
            QvmClientRole::Other => "qagame",
        }
    }
}

/// One host call as the client sees it (`QvmHostCall` in
/// `compat/qvm/syscalls.ts`, reduced to the fields `qvm.ts`
/// reads). `words` is the raw little-endian word tuple: word 0
/// at byte 0 is the trap number, arguments follow at 4, 8, ...
#[derive(Clone, Copy, Debug)]
pub struct QvmClientCall<'a> {
    pub is_engine: bool,
    pub role: QvmClientRole,
    pub code: i32,
    pub words: &'a [u8],
    pub abi_profile: Option<&'a str>,
}

/// Remaining syscall chain (`qvmCommonSyscall` through the
/// scalar leg in TS), entered after the held-weapon, body and
/// status legs. `arguments` is the shared server-command word
/// list: the chain reads it (the common leg) and may replace it
/// (the server-command translation leg).
pub trait QvmClientSyscallChain {
    fn dispatch(
        &mut self,
        role: QvmPresentationRole,
        call: &QvmClientCall<'_>,
        memory: &mut QvmMemory,
        arguments: &mut Vec<String>,
    ) -> Result<i32, String>;
}

/// QVM presentation client (`ApplicationQvmClient` in TS).
pub struct ApplicationQvmClient {
    options: ApplicationQvmClientOptions,
    generation: i64,
    retired: bool,
    ready: bool,
    ui_artifact: Option<QvmPresentationArtifact>,
    cgame_artifact: Option<QvmPresentationArtifact>,
    arguments: Vec<String>,
    status: CgameStatusView,
    body_submissions: Option<Box<dyn QvmBodySubmissionHost>>,
    equipment: Option<Q3EquipmentPresentation>,
    equipment_profile: Option<EquipmentPresentance>,
    equipment_hud_requested: bool,
    equipment_view_visible: bool,
    equipment_selector_bound: bool,
    cgame: Option<Box<dyn QvmCgameGuest>>,
    ui: Option<Box<dyn QvmUiGuest>>,
    held_invocations: Vec<HeldWeaponInvocation>,
    held_weapons: Vec<QvmHeldWeapon>,
    next_invocation_id: u64,
}

impl ApplicationQvmClient {
    /// Synchronous construction (`constructor` in TS). The
    /// status view wraps the given cvar source, visible by
    /// default unless `status_visible` says otherwise. Guest
    /// modules, body submissions and the equipment profile are
    /// installed by the host (`create` in TS).
    pub fn new(
        mut options: ApplicationQvmClientOptions,
        status_source: Box<dyn QvmCvarServices>,
    ) -> Self {
        let generation = (options.connection_generation)();
        let visible = options
            .status_visible
            .take()
            .unwrap_or_else(|| Box::new(|| true));
        let status = CgameStatusView::new(status_source, visible);
        let (ui_artifact, cgame_artifact) = match &options.artifacts {
            Some(retained) => (Some(retained.ui.clone()), Some(retained.cgame.clone())),
            None => (None, None),
        };
        Self {
            options,
            generation,
            retired: false,
            ready: false,
            ui_artifact,
            cgame_artifact,
            arguments: Vec::new(),
            status,
            body_submissions: None,
            equipment: None,
            equipment_profile: None,
            equipment_hud_requested: false,
            equipment_view_visible: false,
            equipment_selector_bound: false,
            cgame: None,
            ui: None,
            held_invocations: Vec::new(),
            held_weapons: Vec::new(),
            next_invocation_id: 0,
        }
    }

    pub fn options(&self) -> &ApplicationQvmClientOptions {
        &self.options
    }

    pub fn install_cgame(&mut self, cgame: Box<dyn QvmCgameGuest>) {
        self.cgame = Some(cgame);
    }

    pub fn install_ui(&mut self, ui: Box<dyn QvmUiGuest>) {
        self.ui = Some(ui);
    }

    pub fn install_body_submissions(&mut self, submissions: Box<dyn QvmBodySubmissionHost>) {
        self.body_submissions = Some(submissions);
    }

    pub fn set_ready(&mut self, ready: bool) {
        self.ready = ready;
    }

    pub fn set_equipment_profile(&mut self, profile: Option<EquipmentPresentance>) {
        self.equipment_profile = profile;
    }

    /// Current equipment selection.
    pub fn equipment(&self) -> Option<Q3EquipmentPresentation> {
        self.equipment
    }

    /// `sharedHeldWeapons` in TS.
    pub fn shared_held_weapons(&self) -> &[QvmHeldWeapon] {
        &self.held_weapons
    }

    /// `sharedEquipmentHud` in TS.
    pub fn shared_equipment_hud(&self) -> bool {
        self.equipment_hud_requested
    }

    /// `sharedEquipmentViewVisible` in TS: `null` without a
    /// qualified profile.
    pub fn shared_equipment_view_visible(&self) -> Option<bool> {
        self.equipment_profile
            .as_ref()
            .map(|_| self.equipment_view_visible)
    }

    /// Shared held weapons for one player frame (`present_player_weapon`
    /// in `quake-content`, the `addPlayerWeapon` leg of `player()` in
    /// `players.ts`): the held weapons attach only on the full frame
    /// (`weapon_wanted`); on every early return the frame carries
    /// none. The `addPlayerWeapon` view-model body behind
    /// `present_player_weapon` dispatches through `PlayerPresentationHost`
    /// seams this client does not own. HUD/view shared legs stay as
    /// posted by the guest.
    pub fn shared_held_weapons_for_frame(&self, plan: &PlayerBodyPlan) -> &[QvmHeldWeapon] {
        if plan.weapon_wanted {
            self.shared_held_weapons()
        } else {
            &[]
        }
    }

    pub fn is_retired(&self) -> bool {
        self.retired
    }

    /// Server-command argument words (`arguments` in TS).
    pub fn arguments(&self) -> &[String] {
        &self.arguments
    }

    /// `assertCurrent` in TS: the session currency plus the
    /// retired/generation guard.
    pub fn assert_current(&self) -> Result<(), String> {
        (self.options.assert_current)()?;
        if self.retired || (self.options.connection_generation)() != self.generation {
            return Err(retired_session_error());
        }
        Ok(())
    }

    /// Open a held-weapon scope (the `held.entry` hook in TS:
    /// `frame`/`gun` from the `OP_ENTER` operand). Returns the
    /// scope id for `finish`/`complete`; scopes must unwind in
    /// order.
    pub fn push_held_invocation(
        &mut self,
        end: i32,
        enter_operand: i32,
        gun_relative: i32,
        held: QvmHeldWeapon,
    ) -> u64 {
        let id = self.next_invocation_id;
        self.next_invocation_id += 1;
        let frame = held_frame(end, enter_operand);
        self.held_invocations.push(HeldWeaponInvocation {
            id,
            frame,
            end,
            gun: held_gun(frame, gun_relative),
            held,
        });
        id
    }

    /// Close a held scope (`finish` in TS): the scope must be
    /// innermost.
    pub fn finish_held_invocation(&mut self, id: u64) -> Result<(), String> {
        match self.held_invocations.pop() {
            Some(invocation) if invocation.id == id => Ok(()),
            _ => Err("Original weapon attachment scopes unwound out of order".to_string()),
        }
    }

    /// Complete a held scope (`complete` in TS): with passes,
    /// the weapon joins the frame list before the scope winds.
    pub fn complete_held_invocation(&mut self, id: u64) -> Result<(), String> {
        let Some(invocation) = self
            .held_invocations
            .iter()
            .rev()
            .find(|invocation| invocation.id == id)
        else {
            return Err("Original weapon attachment scopes unwound out of order".to_string());
        };
        if !invocation.held.passes.is_empty() {
            self.held_weapons.push(invocation.held.clone());
        }
        Ok(())
    }

    /// Record a loaded artifact (`module` store leg in TS).
    pub fn record_artifact(
        &mut self,
        role: QvmPresentationRole,
        artifact: QvmPresentationArtifact,
    ) -> Result<(), String> {
        check_artifact_role(&artifact, role)?;
        match role {
            QvmPresentationRole::Ui => self.ui_artifact = Some(artifact),
            QvmPresentationRole::Cgame => self.cgame_artifact = Some(artifact),
        }
        Ok(())
    }

    /// Retained pair (`presentationArtifacts` in TS).
    pub fn presentation_artifacts(&self) -> Result<QvmPresentationArtifacts, String> {
        match (&self.ui_artifact, &self.cgame_artifact) {
            (Some(ui), Some(cgame)) => Ok(QvmPresentationArtifacts {
                ui: ui.clone(),
                cgame: cgame.clone(),
            }),
            _ => Err(presentation_modules_error()),
        }
    }

    /// Syscall host (`host` in TS): currency, held-weapon
    /// window, body suppression, role gate, the status view for
    /// the cgame role, then the remaining chain. `shader_for_handle`
    /// resolves a custom-shader handle to its name (the TS
    /// `resources.shaderForHandle(...).name ?? null` leg).
    pub fn host(
        &mut self,
        call: &QvmClientCall<'_>,
        memory: &mut QvmMemory,
        shader_for_handle: &dyn Fn(i32) -> Option<String>,
        chain: &mut dyn QvmClientSyscallChain,
    ) -> Result<i32, String> {
        self.assert_current()?;
        if call.is_engine
            && call.role == QvmClientRole::Cgame
            && call.code == CG_R_ADDREFENTITYTOSCENE
        {
            let pointer = qvm_word_i32(call.words, 4)?;
            let in_window = matches!(
                self.held_invocations.last(),
                Some(invocation) if held_pointer_in_window(invocation, pointer)
            );
            if in_window {
                let is_gun = matches!(
                    self.held_invocations.last(),
                    Some(invocation) if held_pointer_is_gun(invocation, pointer)
                );
                if is_gun {
                    let (offset, length) = memory.span(pointer, QVM_REF_ENTITY_BYTES, 0)?;
                    let entity = read_qvm_ref_entity(&memory.bytes()[offset..offset + length])?;
                    let shader = shader_for_handle(entity.custom_shader);
                    if let Some(invocation) = self.held_invocations.last_mut() {
                        invocation.held.passes.push(held_pass(shader, &entity));
                    }
                }
                return Ok(0);
            }
        }
        if let Some(submissions) = self.body_submissions.as_ref() {
            if submissions.suppress(
                call.is_engine,
                call.role.presentation(),
                call.code,
                call.words,
                memory,
            )? {
                return Ok(0);
            }
        }
        let Some(role) = call.role.presentation() else {
            return Err(unbound_syscall_error(call.role.name(), call.code));
        };
        if role == QvmPresentationRole::Cgame {
            if let Some(result) = self.status.syscall(call.words, memory)? {
                return Ok(result);
            }
        }
        chain.dispatch(role, call, memory, &mut self.arguments)
    }

    /// Connect screen (`updateScreen` in TS): the UI role
    /// invokes the connect-screen export on its own module,
    /// every other role asks the UI guest for the overlay.
    pub fn update_screen(&mut self, call: &QvmClientCall<'_>) -> Result<(), String> {
        self.assert_current()?;
        if call.role == QvmClientRole::Ui {
            if let Some(ui) = self.ui.as_mut() {
                ui.invoke_draw_connect_screen()?;
            }
        } else if let Some(ui) = self.ui.as_mut() {
            ui.draw_connect_screen(true)?;
        }
        Ok(())
    }

    /// One frame (`draw` in TS): guards, the equipment
    /// selector, the cgame draw, then the UI refresh while the
    /// UI catcher bit is set.
    pub fn draw(&mut self, time: i64, demo_playback: bool) -> Result<(), String> {
        self.assert_current()?;
        if !self.ready || self.cgame.is_none() {
            return Err("QVM cgame has not initialized".to_string());
        }
        let hide_bodies = self
            .options
            .body_overrides_active
            .as_ref()
            .map(|active| active())
            .unwrap_or(false);
        let capture_bodies = self
            .options
            .body_capture_active
            .as_ref()
            .map(|active| active())
            .unwrap_or(false);
        if (hide_bodies || capture_bodies) && self.body_submissions.is_none() {
            return Err(
                "This cgame needs an artifact-matched cgame-presentation.json declaration for body replacements"
                    .to_string(),
            );
        }
        if capture_bodies
            && !self
                .body_submissions
                .as_ref()
                .map(|submissions| submissions.captures_player_meshes())
                .unwrap_or(false)
        {
            return Err(
                "This cgame needs artifact-matched player mesh call sites for component body materials"
                    .to_string(),
            );
        }
        if let Some(submissions) = self.body_submissions.as_mut() {
            submissions.enable(hide_bodies || capture_bodies);
        }
        let view_hidden = !self
            .options
            .view_weapon_visible
            .as_ref()
            .map(|visible| visible())
            .unwrap_or(true);
        if view_hidden && self.equipment_profile.is_none() {
            return Err(
                "Component camera control requires a qualified original view-weapon boundary"
                    .to_string(),
            );
        }
        self.equipment = self
            .options
            .equipment_weapon
            .as_ref()
            .and_then(|weapon| weapon());
        if self.equipment.is_some() && self.equipment_profile.is_none() {
            return Err(
                "Selected weapon presentation requires a qualified original cgame HUD boundary"
                    .to_string(),
            );
        }
        if self.equipment.is_some()
            && self.equipment_profile.is_some()
            && !self.equipment_selector_bound
        {
            let instruction = self
                .equipment_profile
                .as_ref()
                .map(|profile| profile.hud)
                .unwrap_or(0);
            if let Some(cgame) = self.cgame.as_mut() {
                cgame.bind_hud_selector(instruction)?;
            }
            self.equipment_selector_bound = true;
        } else if self.equipment.is_none() && self.equipment_selector_bound {
            if let Some(cgame) = self.cgame.as_mut() {
                cgame.unbind_hud_selector();
            }
            self.equipment_selector_bound = false;
        }
        self.equipment_hud_requested = false;
        self.equipment_view_visible = false;
        self.held_weapons.clear();
        if let Some(cgame) = self.cgame.as_mut() {
            cgame.draw_active_frame(time, demo_playback)?;
        }
        let catcher = (self.options.key_catcher)();
        if catcher & UI_KEY_CATCHER != 0 {
            let now = (self.options.now_ms)();
            if let Some(ui) = self.ui.as_mut() {
                ui.refresh(now)?;
            }
        }
        Ok(())
    }

    /// Status refresh (`refreshStatus` in TS): no-op once
    /// retired; the host-owned `QvmMemory` allocation is passed
    /// through to the status view.
    pub fn refresh_status(&mut self, memory: &mut QvmMemory) -> Result<(), String> {
        if self.retired {
            return Ok(());
        }
        self.assert_current()?;
        self.status.refresh(memory)
    }

    /// Console command (`command` in TS): the cgame first,
    /// then the UI.
    pub fn command(&mut self, argv: &[String]) -> Result<bool, String> {
        self.assert_current()?;
        if let Some(cgame) = self.cgame.as_mut() {
            if cgame.console_command(argv)? {
                return Ok(true);
            }
        }
        let now = (self.options.now_ms)();
        match self.ui.as_mut() {
            Some(ui) => ui.console_command(now, argv),
            None => Ok(false),
        }
    }

    /// Key event (`keyEvent` in TS): the UI catcher wins, else
    /// the cgame when it takes input events.
    pub fn key_event(&mut self, key: i32, down: bool) -> Result<(), String> {
        self.assert_current()?;
        if (self.options.key_catcher)() & UI_KEY_CATCHER != 0 {
            if let Some(ui) = self.ui.as_mut() {
                ui.key_event(key, down)?;
            }
        } else if self
            .cgame
            .as_ref()
            .map(|cgame| cgame.supports_input_events())
            .unwrap_or(false)
        {
            if let Some(cgame) = self.cgame.as_mut() {
                cgame.key_event(key, down)?;
            }
        }
        Ok(())
    }

    /// Mouse event (`mouseEvent` in TS), like `key_event`.
    pub fn mouse_event(&mut self, x: i32, y: i32) -> Result<(), String> {
        self.assert_current()?;
        if (self.options.key_catcher)() & UI_KEY_CATCHER != 0 {
            if let Some(ui) = self.ui.as_mut() {
                ui.mouse_event(x, y)?;
            }
        } else if self
            .cgame
            .as_ref()
            .map(|cgame| cgame.supports_input_events())
            .unwrap_or(false)
        {
            if let Some(cgame) = self.cgame.as_mut() {
                cgame.mouse_event(x, y)?;
            }
        }
        Ok(())
    }

    /// Input capture test (`capturesInput` in TS).
    pub fn captures_input(&self) -> bool {
        let catcher = (self.options.key_catcher)();
        match &self.cgame {
            Some(cgame) if cgame.supports_input_events() => catcher != 0,
            _ => catcher & UI_KEY_CATCHER != 0,
        }
    }

    /// Event handling mode (`eventHandling` in TS): `none`
    /// without cgame input events is a no-op.
    pub fn event_handling(&mut self, mode: Q3CgameEventHandling) -> Result<(), String> {
        self.assert_current()?;
        if matches!(mode, Q3CgameEventHandling::None)
            && self
                .cgame
                .as_ref()
                .map(|cgame| !cgame.supports_input_events())
                .unwrap_or(false)
        {
            return Ok(());
        }
        if let Some(cgame) = self.cgame.as_mut() {
            cgame.event_handling(mode)?;
        }
        Ok(())
    }

    /// Shutdown (`shutdown` in TS): both guests first, then
    /// `close` runs in the `finally` position.
    pub fn shutdown(&mut self) -> Result<(), String> {
        if self.retired {
            return Ok(());
        }
        let mut failure: Option<String> = None;
        if let Some(cgame) = self.cgame.as_mut() {
            if let Err(error) = cgame.shutdown() {
                failure = Some(error);
            }
        }
        if let Some(ui) = self.ui.as_mut() {
            if let Err(error) = ui.shutdown() {
                if failure.is_none() {
                    failure = Some(error);
                }
            }
        }
        self.close()?;
        if let Some(error) = failure {
            return Err(error);
        }
        Ok(())
    }

    /// Ordered close (`close` in TS): body submissions, the
    /// equipment selector, the frame lists, then the guest
    /// retires; failures aggregate as one message.
    pub fn close(&mut self) -> Result<(), String> {
        if self.retired {
            return Ok(());
        }
        self.retired = true;
        self.ready = false;
        let mut failures: Vec<String> = Vec::new();
        if let Some(mut submissions) = self.body_submissions.take() {
            if let Err(error) = submissions.close() {
                failures.push(error);
            }
        }
        if self.equipment_selector_bound {
            if let Some(cgame) = self.cgame.as_mut() {
                cgame.unbind_hud_selector();
            }
            self.equipment_selector_bound = false;
        }
        self.held_weapons.clear();
        self.equipment_view_visible = false;
        self.equipment = None;
        if let Some(cgame) = self.cgame.as_mut() {
            cgame.retire();
        }
        if let Some(ui) = self.ui.as_mut() {
            ui.retire();
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "QVM client cleanup failed: {}",
                failures.join("; ")
            ))
        }
    }
}
