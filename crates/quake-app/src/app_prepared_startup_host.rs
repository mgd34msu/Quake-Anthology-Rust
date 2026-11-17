// NEEDS-LIB-REGISTRATION: pub mod app_prepared_startup_host; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Prepared-startup live-load host.
//! Port of the live legs of `src/app/bootstrap/prepared-startup.ts`
//! (`PreparedStartup.bindOutput` / `print` routing,
//! `refreshRegistryOutput`, `currentContext`, the `allowCommand`
//! admission gate with `noteWorldAction`, `configurationCanContinue`
//! and `isConfigurationSource`, `prepareClientCommands` staged
//! publication, the `writeconfig` console gate, and the per-seat
//! `run` binding-baseline load) over the `scores`
//! `PreparedStartup` kernel. Command buffer, cvar registries and
//! script readers stay host-bound behind the kernel seams; this
//! module owns output binding, context filtering, staged
//! binding/input publication, and the seat authoring facts the
//! `app_startup_config` stage machine consumes.

use std::collections::HashMap;

use crate::app_startup_config::{StartupDialect, StartupStages};
use crate::scores;

/// One seat origin for context filtering (TS unwraps `script` chains to
/// the base origin before `currentContext`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SeatOrigin {
    pub seat_index: Option<usize>,
    pub local_seat: bool,
}

/// Output binding handle (`bindOutput` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputBinding(u64);

/// Admission diagnostic channel (TS `allowCommand` print routing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdmissionChannel {
    /// TS `this.print`: `currentContext`-filtered, last output
    /// binding. A filtered diagnostic for a retired seat is dropped,
    /// exactly as the TS filtering drops it.
    Filtered,
    /// TS `this.options.print`: unfiltered owner print. Only the
    /// inactive-client rejection uses it, because the filtered
    /// print would drop text for that context.
    Owner,
}

/// One admission diagnostic (`print` in TS `allowCommand`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdmissionDiagnostic {
    pub text: String,
    pub channel: AdmissionChannel,
}

/// Admission verdict (`allowCommand` return in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandAdmission {
    pub allowed: bool,
    pub diagnostic: Option<AdmissionDiagnostic>,
}

/// Prepared-startup live host over the `scores` kernel.
pub struct PreparedStartupHost {
    /// The prepared kernel (seats, text queues, routing, bindings).
    pub startup: scores::PreparedStartup,
    outputs: HashMap<u64, String>,
    next_output: u64,
    /// Registry names currently bound for output.
    registry_outputs: Vec<String>,
    /// Staged binding publications (`prepareClientCommands`).
    staged: HashMap<usize, Vec<scores::StartupBinding>>,
    staged_cleared: HashMap<usize, bool>,
    staged_console: Option<Vec<scores::StartupBinding>>,
    original_console: Option<Vec<scores::StartupBinding>>,
    released: bool,
    /// Default bindings for seat authoring (TS `defaultBindings(0, dialect)`).
    default_bindings: Vec<scores::StartupBinding>,
    /// Stage machines per seat (`StartupConfig` in TS).
    stages: HashMap<usize, StartupStages>,
    dialect: StartupDialect,
}

impl PreparedStartupHost {
    /// Create the host over the prepared kernel for `dialect`.
    pub fn new(
        startup: scores::PreparedStartup,
        dialect: StartupDialect,
        default_bindings: Vec<scores::StartupBinding>,
    ) -> Self {
        let seats = startup.seats.iter().map(|seat| seat.seat_index).collect::<Vec<_>>();
        let mut stages = HashMap::new();
        for (index, seat_index) in seats.iter().enumerate() {
            stages.insert(*seat_index, StartupStages::new(index != 0));
        }
        Self {
            startup,
            outputs: HashMap::new(),
            next_output: 1,
            registry_outputs: Vec::new(),
            staged: HashMap::new(),
            staged_cleared: HashMap::new(),
            staged_console: None,
            original_console: None,
            released: false,
            default_bindings,
            stages,
            dialect,
        }
    }

    /// Command dialect for seeding paths.
    pub fn dialect(&self) -> StartupDialect {
        self.dialect
    }

    /// Bind output (`bindOutput` in TS): the last binding wins for
    /// `print`; returns the unbind handle.
    pub fn bind_output(&mut self, name: &str) -> OutputBinding {
        let id = self.next_output;
        self.next_output += 1;
        self.outputs.insert(id, name.to_string());
        self.refresh_registry_output();
        OutputBinding(id)
    }

    /// Unbind output (TS returned release).
    pub fn unbind_output(&mut self, binding: OutputBinding) {
        self.outputs.remove(&binding.0);
        self.refresh_registry_output();
    }

    /// Active print sink name, if any (TS `print` fan-out).
    pub fn print_sink(&self) -> Option<&str> {
        self.outputs
            .iter()
            .max_by_key(|(id, _)| *id)
            .map(|(_, name)| name.as_str())
    }

    /// Refresh bound registries: with output bindings present, the
    /// source/movement/fallback owners plus routed visibles are bound.
    pub fn refresh_registry_output(&mut self) {
        if self.outputs.is_empty() {
            self.registry_outputs.clear();
            return;
        }
        let mut registries = vec![
            "source".to_string(),
            "movement".to_string(),
            "fallback".to_string(),
        ];
        for owner in self.startup.cvar_visible() {
            if !registries.contains(&owner) {
                registries.push(owner);
            }
        }
        self.registry_outputs = registries;
    }

    /// Currently bound registries (TS `registryOutputs` keys).
    pub fn registry_outputs(&self) -> &[String] {
        &self.registry_outputs
    }

    /// `currentContext` (TS): non-local origins pass; local seats must
    /// be active and retained with matching seat context.
    pub fn current_context(&self, origin: &SeatOrigin) -> bool {
        if !origin.local_seat {
            return true;
        }
        let Some(index) = origin.seat_index else {
            return true;
        };
        self.startup.active_seat_ids.contains(&index)
            && self.startup.seats.iter().any(|seat| seat.seat_index == index)
    }

    /// Command admission (`allowCommand` in TS), in TS order: the Q3
    /// product map gate (filtered `Unknown command`), the
    /// inactive-client rejection (owner print, since the filtered
    /// print would drop that context), the deferred-command
    /// world-action mark while pending, and — only under
    /// `startup.restrict_shared` (TS `restrictSharedConfiguration`)
    /// — the saved secondary-seat configuration gate. `origin` is
    /// the already script-unwrapped base origin (see
    /// [`SeatOrigin`]); `gate` carries the routing-owner facts the
    /// saved-configuration gate reads.
    pub fn allow_command(
        &mut self,
        origin: &SeatOrigin,
        argv: &[String],
        q3_map_commands: &[String],
        gate: &scores::SeatGateInput,
    ) -> CommandAdmission {
        let name = argv
            .first()
            .map(|text| scores::startup_ascii_fold(text))
            .unwrap_or_default();
        if self.dialect == StartupDialect::Q3
            && ["devmap", "spmap", "spdevmap"].contains(&name.as_str())
            && !q3_map_commands.contains(&name)
        {
            return CommandAdmission {
                allowed: false,
                diagnostic: Some(AdmissionDiagnostic {
                    text: format!("Unknown command \"{name}\"\n"),
                    channel: AdmissionChannel::Filtered,
                }),
            };
        }
        if !self.current_context(origin) {
            return CommandAdmission {
                allowed: false,
                diagnostic: Some(AdmissionDiagnostic {
                    text: "Command ignored because its local client is inactive or has retired.\n"
                        .to_string(),
                    channel: AdmissionChannel::Owner,
                }),
            };
        }
        let (allowed, print) = self.startup.allow_command(argv, q3_map_commands, gate);
        CommandAdmission {
            allowed,
            diagnostic: print.map(|text| AdmissionDiagnostic {
                text,
                channel: AdmissionChannel::Filtered,
            }),
        }
    }

    /// Mark a world action while startup work is pending
    /// (`noteWorldAction` in TS).
    pub fn note_world_action(&mut self) {
        self.startup.note_world_action();
    }

    /// Whether configuration may continue (`configurationCanContinue`
    /// in TS: no world action has interrupted the load).
    pub fn configuration_can_continue(&self) -> bool {
        self.startup.configuration_can_continue()
    }

    /// Whether the current startup script owns the command source
    /// (`isConfigurationSource` in TS:
    /// `currentStartup?.ownsSource(source) ?? false`). TS
    /// `currentStartup` is the profile continuation's active config
    /// when a continuation is on the stack — a continuation without
    /// one yields `false` with no fallback to the run config — and
    /// the run config otherwise. `profile_ownership` is `None`
    /// without a continuation, `Some(None)` for a continuation
    /// without an active config, and `Some(Some(owns))` for its
    /// config verdict; `active_ownership` is the run config
    /// verdict. Callers compute the verdicts with
    /// `StartupConfig::owns_source` (`app_startup_config`).
    pub fn is_configuration_source(
        profile_ownership: Option<Option<bool>>,
        active_ownership: Option<bool>,
    ) -> bool {
        match profile_ownership {
            Some(ownership) => ownership.unwrap_or(false),
            None => active_ownership.unwrap_or(false),
        }
    }

    /// Stage client-command inputs for publication (TS
    /// `prepareClientCommands` legs): clones live bindings into staged
    /// tables and remembers console bindings. The candidate-isolation
    /// guard runs via the scores kernel.
    pub fn stage_client_commands(
        &mut self,
        candidate_overlaps_live: bool,
        console_bindings: Option<Vec<scores::StartupBinding>>,
    ) -> Result<(), String> {
        scores::prepare_client_commands_isolated(candidate_overlaps_live)?;
        self.staged.clear();
        self.staged_cleared.clear();
        for seat in &self.startup.seats {
            self.staged.insert(seat.seat_index, seat.input_bindings.clone());
            self.staged_cleared.insert(seat.seat_index, false);
        }
        self.original_console = console_bindings.clone();
        self.staged_console = console_bindings;
        self.released = false;
        Ok(())
    }

    /// Staged bindings for one seat.
    pub fn staged_bindings(&self, seat_index: usize) -> Option<&[scores::StartupBinding]> {
        self.staged.get(&seat_index).map(Vec::as_slice)
    }

    /// Bind on a staged seat (TS `staged.bind`).
    pub fn stage_bind(&mut self, seat_index: usize, binding: scores::StartupBinding) {
        if let Some(table) = self.staged.get_mut(&seat_index) {
            if let Some(existing) = table.iter_mut().find(|b| b.physical == binding.physical) {
                *existing = binding;
            } else {
                table.push(binding);
            }
        }
    }

    /// Unbind on a staged seat (TS `staged.unbind`).
    pub fn stage_unbind(&mut self, seat_index: usize, physical: &str) {
        if let Some(table) = self.staged.get_mut(&seat_index) {
            table.retain(|b| b.physical != physical);
        }
    }

    /// Mark a staged seat cleared (TS `staged.clearStates`).
    pub fn stage_clear_states(&mut self, seat_index: usize) {
        self.staged_cleared.insert(seat_index, true);
    }

    /// `validatePublication`: console and client bindings must be
    /// unchanged since staging.
    pub fn validate_publication(&self) -> Result<(), String> {
        if let (Some(staged), Some(original)) = (&self.staged_console, &self.original_console) {
            if staged != original {
                return Err("Console bindings changed during preparation".to_string());
            }
        }
        for seat in &self.startup.seats {
            if let Some(staged) = self.staged.get(&seat.seat_index) {
                if *staged != seat.input_bindings {
                    return Err("Client bindings changed during preparation".to_string());
                }
            }
        }
        Ok(())
    }

    /// Release staged inputs after validation (TS `releaseInputs`).
    pub fn release_inputs(&mut self, _time: f64) -> Result<(), String> {
        self.validate_publication()?;
        self.released = true;
        Ok(())
    }

    /// Whether inputs were released.
    pub fn is_released(&self) -> bool {
        self.released
    }

    /// Publish staged bindings into the live seats (TS `publish`).
    pub fn publish(&mut self) -> Result<(), String> {
        self.validate_publication()?;
        for seat in &mut self.startup.seats {
            if let Some(staged) = self.staged.get(&seat.seat_index).cloned() {
                seat.input_bindings = staged;
            }
        }
        self.staged_console = self.original_console.clone();
        Ok(())
    }

    /// Load one seat's authored bindings (TS `run` binding legs):
    /// secondary seats inherit the primary baseline plus defaults;
    /// the primary seat authors from its live input and the defaults.
    pub fn load_seat_bindings(&mut self, seat_index: usize) -> Result<(), String> {
        let position = self
            .startup
            .seats
            .iter()
            .position(|seat| seat.seat_index == seat_index)
            .ok_or("Active seat is not retained by this client".to_string())?;
        if seat_index != 0 {
            let primary = self
                .startup
                .seats
                .first()
                .and_then(|seat| seat.authored_bindings.clone())
                .unwrap_or_default();
            let selected = self.startup.seats[position].selected_bindings.clone();
            let defaults = if selected.is_empty() {
                self.default_bindings.clone()
            } else {
                selected
            };
            let baseline = scores::inherited_binding_baseline(&primary, &defaults);
            self.startup.seats[position].authored_bindings = Some(baseline);
        } else {
            let defaults = self.startup.seats[position].selected_bindings.clone();
            let defaults = if defaults.is_empty() {
                self.default_bindings.clone()
            } else {
                defaults
            };
            let authored = scores::apply_selected_binding_defaults(
                &mut self.startup.seats[position],
                &defaults,
            );
            self.startup.seats[position].authored_bindings = Some(authored);
        }
        if let Some(stages) = self.stages.get_mut(&seat_index) {
            if !stages.defaults_applied {
                stages.defaults_applied = true;
            }
        }
        Ok(())
    }

    /// Server-console `writeconfig` gate (TS `writeconfig` command):
    /// console origins only, no extra filename arguments.
    pub fn writeconfig_gate(origin_is_local_console: bool, argv_len: usize) -> Result<String, String> {
        if !origin_is_local_console {
            return Err("writeconfig requires a local console.\n".to_string());
        }
        if argv_len > 2 {
            return Err("writeconfig [filename]\n".to_string());
        }
        Ok("config.cfg".to_string())
    }

    /// Dialect buffer limit via the kernel.
    pub fn buffer_limit(&self) -> usize {
        self.startup.buffer_limit()
    }

    /// Pending work via the kernel.
    pub fn pending(&self) -> bool {
        self.startup.pending()
    }

    /// Advance one frame via the kernel.
    pub fn advance_frame(&mut self) -> Result<bool, String> {
        self.startup.advance_frame()
    }

    /// Drive frames until done or world-action (TS `execute` loop).
    pub fn execute(
        &mut self,
        next_frame: &mut dyn FnMut(),
        apply_launch: &mut dyn FnMut(),
    ) -> Result<(), String> {
        self.startup.execute(next_frame, apply_launch)
    }
}
