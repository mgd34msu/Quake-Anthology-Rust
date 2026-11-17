// NEEDS-LIB-REGISTRATION: pub mod app_q3client_cvars; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client cvars live layer.
//! Port of `src/app/bootstrap/q3-client/cvars.ts` (`Q3ClientCvars`):
//! per-owner registry selection, Q3 vs non-Q3 registration rules,
//! `bindVm` handle table (1024 `MAX_CVARS`), `readVm` revision
//! tracking, and `infoString` projection over the existing
//! `quake-core` cvar kernels (`CvarRegistry`, `CvarFlag`,
//! `Q2CvarFlag`, `set_info_value`). [`Q3ClientCvars`] is the live
//! class over shared registries and also serves the QVM traps
//! through `quake_guest::qvm_cvar_syscalls::QvmCvarServices`.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::common::CommandDialect;
use quake_core::cvar_info::{set_info_value, InfoDialect, InfoOptions, InfoTarget};
use quake_core::cvars::{CvarFlag, CvarRead, CvarRegistry, Q2CvarFlag};
use quake_guest::qvm_cvar_syscalls::{QvmCvarServices, QvmCvarValue};

/// Maximum VM cvar handles (`MAX_CVARS`).
pub const MAX_CVARS: usize = 1024;

/// Default info-string maximum length.
pub const INFO_STRING_MAXIMUM: usize = 1024;

/// Info flag bits considered for Q3 projection.
pub const INFO_FLAGS: u32 = (CvarFlag::UserInfo as u32)
    | (CvarFlag::ServerInfo as u32)
    | (CvarFlag::SystemInfo as u32);

/// `Q2CvarFlag::Private` discriminant.
pub const Q2_PRIVATE_FLAG: u32 = 64;

/// One bound VM handle entry.
#[derive(Clone, Debug)]
pub struct VmHandle {
    pub owner: String,
    pub name: String,
    pub revision: i64,
}

/// Owner selection: Q3 names route to the Q3 owner.
pub fn owner_for(name: &str, q3_owner: &str, guest_owner: &str) -> String {
    let is_q3 = name.starts_with("sv_")
        || name.starts_with("cl_")
        || name.starts_with("cm_")
        || name.starts_with("sv")
        || name.starts_with("cl");
    if is_q3 {
        q3_owner.to_string()
    } else {
        guest_owner.to_string()
    }
}

/// Registration rule: unknown guest cvars need a Q3 seat owner.
pub fn registration_allowed(existing: bool, q3_owner: bool) -> Result<(), String> {
    if !existing && !q3_owner {
        return Err("Unknown guest cvars require a Q3 seat owner".to_string());
    }
    Ok(())
}

/// Is a cvar info-flagged for the info string?
pub fn info_flagged(flags: u32, requested: u32, q3_dialect: bool, q2_private: bool) -> bool {
    let projected = if q3_dialect {
        flags
    } else {
        flags & (CvarFlag::UserInfo.as_u32() | CvarFlag::ServerInfo.as_u32())
    };
    if (projected & requested) == 0 {
        return false;
    }
    if q2_private && (flags & Q2_PRIVATE_FLAG) != 0 {
        return false;
    }
    true
}

/// Info-string target from requested flags.
pub fn info_target(requested: u32) -> InfoTarget {
    if (requested & CvarFlag::UserInfo.as_u32()) != 0 {
        InfoTarget::ClientUserinfo
    } else {
        InfoTarget::ServerInfo
    }
}

/// Append one key/value to an info string over the kernel.
pub fn append_info_value(
    input: &str,
    key: &str,
    value: &str,
    requested: u32,
    maximum_length: usize,
) -> Result<String, String> {
    let options = InfoOptions {
        dialect: InfoDialect::Q3,
        maximum_length,
        target: info_target(requested),
        server_high_characters: false,
        print: String::new(),
    };
    set_info_value(input, key, value, &options)
}

/// `bindVm` capacity probe: handles fill to `MAX_CVARS`.
pub fn handles_full(count: usize) -> bool {
    count >= MAX_CVARS
}

/// `readVm` revision bump on value/count change.
pub fn revision_bumped(
    previous: Option<(String, f32, i32, i64)>,
    current: &(String, f32, i32, i64),
    owner_changed: bool,
) -> bool {
    if owner_changed {
        return true;
    }
    match previous {
        None => true,
        Some(prev) => {
            prev.0 != current.0 || prev.1 != current.1 || prev.2 != current.2 || prev.3 != current.3
        }
    }
}

/// A registry shared between the routing host and this layer; TS
/// passes `CvarRegistry` instances by reference and compares them
/// by identity, which maps to `Rc` pointer equality here.
pub type CvarRegistryRef = Rc<RefCell<CvarRegistry>>;

/// Constructor options of TS `Q3ClientCvars`. Every provider is
/// called on each operation, so a republished routing or registry
/// wins immediately: `owner` selects the registry for a name,
/// `visible` lists the registries `info_string` may project, and
/// `current` maps a stored owner to its published replacement.
pub struct Q3ClientCvarsOptions {
    pub owner: Box<dyn Fn(&str) -> CvarRegistryRef>,
    pub visible: Box<dyn Fn() -> Vec<CvarRegistryRef>>,
    pub current: Box<dyn Fn(&CvarRegistryRef) -> CvarRegistryRef>,
    pub print: Box<dyn Fn(&str)>,
}

/// One live `bindVm` handle entry.
struct VmCvarHandle {
    owner: CvarRegistryRef,
    name: String,
    previous_owner: CvarRegistryRef,
    previous: Option<CvarRead>,
    revision: i64,
}

/// `Q3ClientCvars` in TS: the guest-facing cvar services of one
/// routed local seat, delegating every name to its owning registry.
pub struct Q3ClientCvars {
    options: Q3ClientCvarsOptions,
    handles: RefCell<Vec<VmCvarHandle>>,
}

impl Q3ClientCvars {
    pub fn new(options: Q3ClientCvarsOptions) -> Self {
        Self {
            options,
            handles: RefCell::new(Vec::new()),
        }
    }

    /// Number of bound VM handles.
    pub fn handle_count(&self) -> usize {
        self.handles.borrow().len()
    }

    /// `get` in TS: the owning registry's snapshot for `name`.
    pub fn get(&self, name: &str) -> Option<CvarRead> {
        let owner = (self.options.owner)(name);
        let read = owner.borrow().get(name);
        read
    }

    /// `set` in TS, including its `force` flag.
    pub fn set(&self, name: &str, value: &str, force: bool) -> Option<CvarRead> {
        let owner = (self.options.owner)(name);
        let read = owner.borrow_mut().set_with_force(name, value, force);
        read
    }

    /// `setValue` in TS.
    pub fn set_value(&self, name: &str, value: f32) -> Option<CvarRead> {
        let owner = (self.options.owner)(name);
        let read = owner.borrow_mut().set_value(name, value);
        read
    }

    /// `reset` in TS. The core `reset` drops `force`, so the reset
    /// value is re-read through `find` (alias-projected, like TS)
    /// and written with the requested force.
    pub fn reset(&self, name: &str, force: bool) -> Option<CvarRead> {
        let owner = (self.options.owner)(name);
        let reset_value = owner.borrow().find(name)?.reset_value;
        let read = owner
            .borrow_mut()
            .set_with_force(name, &reset_value, force);
        read
    }

    /// `register` in TS: non-Q3 owners may only re-declare cvars
    /// they already hold, and an info-flagged alias there is an
    /// error; Q3 owners register normally. TS throws become `Err`
    /// with the same message.
    pub fn register(
        &self,
        name: &str,
        default_value: &str,
        flags: Option<u32>,
    ) -> Result<Option<CvarRead>, String> {
        let owner = (self.options.owner)(name);
        if owner.borrow().dialect != CommandDialect::Q3 {
            if owner.borrow().canonical_name(name) != name
                && (flags.unwrap_or(0) & INFO_FLAGS) != 0
            {
                return Err(format!(
                    "Cvar alias {name} requires an explicit protocol info-key mapping"
                ));
            }
            let existing = owner.borrow().get(name);
            return match existing {
                None => Err("Unknown guest cvars require a Q3 seat owner".to_string()),
                Some(read) => Ok(Some(read)),
            };
        }
        let read = owner
            .borrow_mut()
            .register(name, default_value, flags.unwrap_or(0));
        Ok(Some(read))
    }

    /// `bindVm` in TS: register, reuse the handle already bound to
    /// the same current owner and canonical name, else allocate up
    /// to `MAX_CVARS`.
    pub fn bind_vm(
        &self,
        name: &str,
        default_value: &str,
        flags: Option<u32>,
    ) -> Result<i32, String> {
        let owner = (self.options.owner)(name);
        let registered = self
            .register(name, default_value, flags)?
            .ok_or_else(|| "VM cvar registration failed".to_string())?;
        let mut handles = self.handles.borrow_mut();
        if let Some(previous) = handles.iter().position(|entry| {
            Rc::ptr_eq(&(self.options.current)(&entry.owner), &owner)
                && entry.name == registered.name
        }) {
            return Ok(previous as i32);
        }
        if handles.len() == MAX_CVARS {
            return Err("MAX_CVARS".to_string());
        }
        handles.push(VmCvarHandle {
            previous_owner: owner.clone(),
            owner,
            name: registered.name,
            previous: None,
            revision: 0,
        });
        Ok(handles.len() as i32 - 1)
    }

    /// `readVm` in TS: the current owner's snapshot with its
    /// modification count replaced by this handle's revision, which
    /// bumps on owner swap or any value/number/count change.
    /// Out-of-range handles are the TS `RangeError` as `Err`; a
    /// vanished cvar reads as `None`.
    pub fn read_vm(&self, handle: i32) -> Result<Option<CvarRead>, String> {
        let mut handles = self.handles.borrow_mut();
        if handle < 0 || handle as usize >= handles.len() {
            return Err("Cvar_Update: handle out of range".to_string());
        }
        let index = handle as usize;
        let (stored_owner, name) = {
            let entry = &handles[index];
            (entry.owner.clone(), entry.name.clone())
        };
        let owner = (self.options.current)(&stored_owner);
        let Some(value) = owner.borrow().get(&name) else {
            return Ok(None);
        };
        let entry = &mut handles[index];
        if revision_bumped(
            entry.previous.as_ref().map(|previous| {
                (
                    previous.value.clone(),
                    previous.numeric_value,
                    previous.integer_value,
                    previous.modification_count,
                )
            }),
            &(
                value.value.clone(),
                value.numeric_value,
                value.integer_value,
                value.modification_count,
            ),
            !Rc::ptr_eq(&owner, &entry.previous_owner),
        ) {
            entry.revision += 1;
        }
        entry.previous_owner = owner;
        entry.previous = Some(value.clone());
        let mut result = value;
        result.modification_count = entry.revision;
        Ok(Some(result))
    }

    /// `infoString` in TS: project every visible registry's
    /// canonical snapshots owned by that registry, masking non-Q3
    /// flags to user/server info and skipping Q2-private cvars.
    /// The Rust info kernel has no print callback, so rejected
    /// pairs keep the string silently and an oversize error goes
    /// to `print` (as in `CvarRegistry::info_string`) instead of
    /// throwing like TS.
    pub fn info_string(&self, flags: u32, maximum_length: usize) -> String {
        let mut result = String::new();
        for owner in (self.options.visible)() {
            let (dialect, snapshots) = {
                let registry = owner.borrow();
                (registry.dialect, registry.canonical_snapshots(0))
            };
            for value in snapshots {
                let projected = if dialect == CommandDialect::Q3 {
                    value.flags
                } else {
                    value.flags
                        & (CvarFlag::UserInfo.as_u32() | CvarFlag::ServerInfo.as_u32())
                };
                if !Rc::ptr_eq(&(self.options.owner)(&value.name), &owner)
                    || (projected & flags) == 0
                    || (matches!(
                        dialect,
                        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
                    ) && (value.flags & Q2CvarFlag::Private as u32) != 0)
                {
                    continue;
                }
                match set_info_value(
                    &result,
                    &value.name,
                    &value.value,
                    &InfoOptions {
                        dialect: InfoDialect::Q3,
                        maximum_length,
                        target: info_target(flags),
                        server_high_characters: false,
                        print: String::new(),
                    },
                ) {
                    Ok(next) => result = next,
                    Err(message) => (self.options.print)(&format!("{message}\n")),
                }
            }
        }
        result
    }
}

fn qvm_value(read: CvarRead) -> QvmCvarValue {
    QvmCvarValue {
        value: read.value,
        modification_count: read.modification_count,
        numeric_value: read.numeric_value,
        integer_value: read.integer_value,
    }
}

/// The QVM traps have no error channel for cvar services, so the
/// TS throws panic with their message here. The TS traps always
/// force `set`/`reset` (see `set` in `cvar-syscalls.ts`); the Rust
/// trait dropped the flag, so this impl restores it.
impl QvmCvarServices for Q3ClientCvars {
    fn bind_vm(&mut self, name: &str, default_value: &str, flags: i32) -> i32 {
        Q3ClientCvars::bind_vm(self, name, default_value, Some(flags as u32))
            .unwrap_or_else(|error| panic!("{error}"))
    }

    fn read_vm(&self, handle: i32) -> Option<QvmCvarValue> {
        Q3ClientCvars::read_vm(self, handle)
            .unwrap_or_else(|error| panic!("{error}"))
            .map(qvm_value)
    }

    fn get(&self, name: &str) -> Option<QvmCvarValue> {
        Q3ClientCvars::get(self, name).map(qvm_value)
    }

    fn set(&mut self, name: &str, value: &str) {
        Q3ClientCvars::set(self, name, value, true);
    }

    fn set_value(&mut self, name: &str, value: f32) {
        Q3ClientCvars::set_value(self, name, value);
    }

    fn reset(&mut self, name: &str) {
        Q3ClientCvars::reset(self, name, true);
    }

    fn register(&mut self, name: &str, default_value: &str, flags: i32) {
        Q3ClientCvars::register(self, name, default_value, Some(flags as u32))
            .unwrap_or_else(|error| panic!("{error}"));
    }

    fn info_string(&self, flags: i32) -> String {
        Q3ClientCvars::info_string(self, flags as u32, INFO_STRING_MAXIMUM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_routing() {
        assert_eq!(owner_for("sv_maxclients", "q3", "guest"), "q3");
        assert_eq!(owner_for("cl_run", "q3", "guest"), "q3");
        assert_eq!(owner_for("cm_noCurves", "q3", "guest"), "q3");
        assert_eq!(owner_for("scr_usekfont", "q3", "guest"), "guest");
    }

    #[test]
    fn registration_gate() {
        assert!(registration_allowed(true, false).is_ok());
        assert!(registration_allowed(false, true).is_ok());
        assert_eq!(
            registration_allowed(false, false).unwrap_err(),
            "Unknown guest cvars require a Q3 seat owner"
        );
    }

    #[test]
    fn info_flag_projection() {
        let user = CvarFlag::UserInfo.as_u32();
        let server = CvarFlag::ServerInfo.as_u32();
        assert!(info_flagged(user, user, true, false));
        assert!(info_flagged(user, user, false, false));
        assert!(!info_flagged(server, user, false, false));
        assert!(!info_flagged(user | Q2_PRIVATE_FLAG, user, false, true));
        assert_eq!(info_target(user), InfoTarget::ClientUserinfo);
        assert_eq!(info_target(server), InfoTarget::ServerInfo);
    }

    #[test]
    fn info_append_kernel() {
        let out = append_info_value(
            "",
            "name",
            "player",
            CvarFlag::UserInfo.as_u32(),
            INFO_STRING_MAXIMUM,
        )
        .unwrap();
        assert!(out.contains("name"));
        assert!(out.contains("player"));
    }

    #[test]
    fn handle_capacity_and_revision() {
        assert!(!handles_full(1023));
        assert!(handles_full(1024));
        let prev = ("10".to_string(), 10.0f32, 10i32, 3i64);
        let same = ("10".to_string(), 10.0f32, 10i32, 3i64);
        let changed = ("11".to_string(), 11.0f32, 11i32, 4i64);
        assert!(!revision_bumped(Some(prev.clone()), &same, false));
        assert!(revision_bumped(Some(prev), &changed, false));
        assert!(revision_bumped(None, &same, false));
    }
}
