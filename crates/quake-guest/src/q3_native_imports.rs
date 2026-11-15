// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake Live game imports.
//! Port of `src/compat/q3/native/imports.ts`
//! (`QuakeLiveGameImports`, `NativeQ3EngineServices`,
//! `NativeQ3GameServices`, `NativeQ3ServiceCoverage`,
//! `NativeQ3ServiceUnavailable`, `NativeQ3GameError`): engine service
//! slots from ioquakelive `g_public.h`. Unknown slots trap explicitly;
//! no actor ID is constructed from a guest client number.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod q3_native_imports;` to `lib.rs`.

use std::collections::HashMap;

use quake_contracts::execution::{GuestCallResult, GuestCallValue, GuestStorage};

use crate::abi_plan::{CallAbiKind, GuestCallSignature};
use crate::q3_native_memory::{read_string_at, update_guest_cvar, write_guest_string, GuestImage};
use crate::q3_native_module::native_q3_signature;

/// Engine service slot count in `imports.ts`.
pub const IMPORT_SLOT_COUNT: usize = 206;

/// `NativeQ3ServiceCoverage` in `imports.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQ3ServiceCoverage {
    pub slot: usize,
    pub name: String,
    pub implemented: bool,
    pub reached: usize,
}

/// `NativeQ3ServiceUnavailable` in `imports.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQ3ServiceUnavailable {
    pub slot: usize,
    pub service: String,
}

impl std::fmt::Display for NativeQ3ServiceUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Quake Live game import {} ({}) is unavailable in the supplied engine host",
            self.slot, self.service
        )
    }
}

impl std::error::Error for NativeQ3ServiceUnavailable {}

/// `NativeQ3GameError` in `imports.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeQ3GameError {
    pub message: String,
}

impl NativeQ3GameError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for NativeQ3GameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for NativeQ3GameError {}

/// The engine methods of `Q3SourceHost` the game imports call.
pub trait Q3EngineServices {
    fn append_console_command(&mut self, command: &str);
    fn print(&mut self, text: &str);
    fn drop_client(&mut self, client: i32, reason: &str);
    fn send_server_command(&mut self, client: i32, command: &str);
    fn set_userinfo(&mut self, client: i32, info: &str);
    fn get_userinfo(&self, client: i32) -> String;
}

/// The cvar methods of `Q3SourceHost` the game imports call.
pub trait Q3CvarServices {
    fn variable_value(&self, name: &str) -> f32;
    fn variable_string(&self, name: &str) -> String;
    fn set_cvar(&mut self, name: &str, value: &str, force: bool);
    fn bind_vm(&mut self, name: &str, value: &str, flags: i32) -> i32;
    fn read_vm(&self, handle: i32) -> Option<crate::q3_native_memory::CvarValue>;
}

/// The configstring methods of `Q3SourceHost` the game imports call.
pub trait Q3ConfigStrings {
    fn set_configstring(&mut self, index: i32, value: &str);
    fn get_configstring(&self, index: i32) -> String;
}

/// `NativeQ3EngineServices` in `imports.ts`.
pub trait NativeQ3EngineHost: Q3EngineServices + Q3CvarServices + Q3ConfigStrings {
    /// `commandArguments()` in `imports.ts`.
    fn command_arguments(&self) -> &[String];
}

/// A bound service handler.
pub type Q3ImportHandler = Box<
    dyn Fn(
        &mut dyn NativeQ3EngineHost,
        &mut GuestImage,
        &[GuestCallValue],
    ) -> Result<GuestCallResult, String>,
>;

struct BoundService {
    slot: usize,
    name: String,
    implemented: bool,
    reached: usize,
    handler: Q3ImportHandler,
}

fn pointer_argument(value: &GuestCallValue) -> Result<Option<u32>, String> {
    match value {
        GuestCallValue::Pointer(None) => Ok(None),
        GuestCallValue::Pointer(Some(address)) => Ok(Some(address.byte_offset as u32)),
        _ => Err("Guest pointer required".to_string()),
    }
}

fn required_pointer(value: &GuestCallValue) -> Result<u32, String> {
    pointer_argument(value)?.ok_or_else(|| "Nonnull guest pointer required".to_string())
}

fn integer_argument(value: &GuestCallValue) -> Result<i64, String> {
    match value {
        GuestCallValue::Int32(value) => Ok(*value as i64),
        GuestCallValue::Uint32(value) => Ok(*value as i64),
        GuestCallValue::Int64(value) => Ok(*value),
        GuestCallValue::Uint64(value) => Ok(*value as i64),
        _ => Err("Guest integer required".to_string()),
    }
}

fn argument(args: &[GuestCallValue], index: usize) -> Result<&GuestCallValue, String> {
    args.get(index)
        .ok_or_else(|| "Guest argument required".to_string())
}

/// Adapts the host cvar seam to the `update_guest_cvar` seam: both
/// expose the same `read_vm` lookup over `CvarValue`.
struct CvarReadVmAdapter<'a>(&'a dyn Q3CvarServices);

impl crate::q3_native_memory::CvarReadVm for CvarReadVmAdapter<'_> {
    fn read_vm(&self, handle: i32) -> Option<crate::q3_native_memory::CvarValue> {
        self.0.read_vm(handle)
    }
}

/// `QuakeLiveGameImports` in `imports.ts`.
pub struct QuakeLiveGameImports {
    image: GuestImage,
    abi: CallAbiKind,
    services: HashMap<usize, BoundService>,
}

impl QuakeLiveGameImports {
    /// `this.address = memory.allocate({ byteLength: 206 * abi.pointerBytes, ... })`.
    pub fn new(image: GuestImage, abi: CallAbiKind) -> Result<Self, String> {
        let mut imports = Self {
            image,
            abi,
            services: HashMap::new(),
        };
        for slot in 0..IMPORT_SLOT_COUNT {
            let name = format!("unbound-{slot}");
            let service_name = name.clone();
            imports.bind(
                slot,
                &name,
                &[],
                None,
                Box::new(move |_, _, _| {
                    Err(NativeQ3ServiceUnavailable {
                        slot,
                        service: service_name.clone(),
                    }
                    .to_string())
                }),
                false,
            )?;
        }
        Ok(imports)
    }

    pub fn image(&self) -> &GuestImage {
        &self.image
    }

    pub fn image_mut(&mut self) -> &mut GuestImage {
        &mut self.image
    }

    /// `coverage` in `imports.ts`.
    pub fn coverage(&self) -> Vec<NativeQ3ServiceCoverage> {
        let mut coverage: Vec<NativeQ3ServiceCoverage> = self
            .services
            .values()
            .map(|service| NativeQ3ServiceCoverage {
                slot: service.slot,
                name: service.name.clone(),
                implemented: service.implemented,
                reached: service.reached,
            })
            .collect();
        coverage.sort_by_key(|entry| entry.slot);
        coverage
    }

    fn signature(
        &self,
        parameters: &[GuestStorage],
        result: Option<GuestStorage>,
    ) -> GuestCallSignature {
        native_q3_signature(self.abi, parameters, result, false)
    }

    /// `bind` in `imports.ts`.
    pub fn bind(
        &mut self,
        slot: usize,
        name: &str,
        parameters: &[GuestStorage],
        result: Option<GuestStorage>,
        invoke: Q3ImportHandler,
        implemented: bool,
    ) -> Result<u64, String> {
        if slot >= IMPORT_SLOT_COUNT {
            return Err("Quake Live import slot outside table".to_string());
        }
        let _ = self.signature(parameters, result);
        let address = slot as u64 + 1;
        let pointer_bytes = self.abi.pointer_bytes() as usize;
        if pointer_bytes == 4 {
            self.image
                .write_pointer(slot * pointer_bytes, Some(address as u32));
        } else {
            self.image
                .write_pointer_wide(slot * pointer_bytes, Some(address));
        }
        self.services.insert(
            slot,
            BoundService {
                slot,
                name: name.to_string(),
                implemented,
                reached: 0,
                handler: invoke,
            },
        );
        Ok(address)
    }

    fn table_offset(&self, slot: usize) -> usize {
        slot * self.abi.pointer_bytes() as usize
    }

    pub fn slot_callback(&self, slot: usize) -> Result<u64, String> {
        if slot >= IMPORT_SLOT_COUNT {
            return Err("Quake Live import slot outside table".to_string());
        }
        if self.abi.pointer_bytes() == 4 {
            Ok(self
                .image
                .read_pointer(self.table_offset(slot))?
                .unwrap_or(0) as u64)
        } else {
            read_u64_at(&self.image, self.table_offset(slot))
        }
    }

    fn service_text(
        image: &GuestImage,
        args: &[GuestCallValue],
        index: usize,
    ) -> Result<String, String> {
        let offset = required_pointer(argument(args, index)?)? as usize;
        read_string_at(image, offset)
    }

    fn service_integer(args: &[GuestCallValue], index: usize) -> Result<i64, String> {
        integer_argument(argument(args, index)?)
    }

    /// `updateCvar(address)` in `imports.ts`.
    fn update_cvar(
        host: &dyn Q3CvarServices,
        image: &mut GuestImage,
        address: usize,
    ) -> Result<(), String> {
        update_guest_cvar(image, &CvarReadVmAdapter(host), address)
    }

    fn write_string(
        image: &mut GuestImage,
        address: usize,
        value: &str,
        capacity: usize,
    ) -> Result<(), String> {
        write_guest_string(image, address, value, capacity)
    }

    /// Dispatch one service slot (`record.reached++` then `invoke`).
    pub fn invoke(
        &mut self,
        host: &mut dyn NativeQ3EngineHost,
        slot: usize,
        args: &[GuestCallValue],
    ) -> Result<GuestCallResult, String> {
        if slot >= IMPORT_SLOT_COUNT {
            return Err("Quake Live import slot outside table".to_string());
        }
        let handler = match self.services.get_mut(&slot) {
            Some(service) => {
                service.reached += 1;
                &mut *service.handler
            }
            None => {
                return Err(NativeQ3ServiceUnavailable {
                    slot,
                    service: format!("unbound-{slot}"),
                }
                .to_string())
            }
        };
        handler(host, &mut self.image, args)
    }

    /// The implemented services of `imports.ts`, bound as the class
    /// binds them in source order.
    pub fn bind_implemented(&mut self) -> Result<(), String> {
        use GuestStorage::{Int32, Pointer};
        self.bind(
            0,
            "SendConsoleCommand",
            &[Pointer],
            None,
            Box::new(|host, image, args| {
                host.append_console_command(&Self::service_text(image, args, 0)?);
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        // The shipped G_Printf formats into its own buffer before this
        // call. Its x64 call site passes only the buffer, without a
        // variadic AL argument count.
        self.bind(
            2,
            "Printf",
            &[Pointer],
            None,
            Box::new(|host, image, args| {
                host.print(&Self::service_text(image, args, 0)?);
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        self.bind(
            11,
            "Cvar_VariableValue",
            &[Pointer],
            Some(GuestStorage::Float32),
            Box::new(|host, image, args| {
                let value = host.variable_value(&Self::service_text(image, args, 0)?);
                let _ = image;
                Ok(GuestCallResult::Value(GuestCallValue::Float32(value)))
            }),
            true,
        )?;
        self.bind(
            12,
            "Cvar_Update",
            &[Pointer],
            None,
            Box::new(|host, image, args| {
                let address = required_pointer(argument(args, 0)?)? as usize;
                Self::update_cvar(host, image, address)?;
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        self.bind(
            13,
            "Cvar_VariableStringBuffer",
            &[Pointer, Pointer, Int32],
            None,
            Box::new(|host, image, args| {
                let address = required_pointer(argument(args, 1)?)? as usize;
                let value = host.variable_string(&Self::service_text(image, args, 0)?);
                Self::write_string(
                    image,
                    address,
                    &value,
                    Self::service_integer(args, 2)? as usize,
                )?;
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        self.bind(
            15,
            "Cvar_Set",
            &[Pointer, Pointer],
            None,
            Box::new(|host, image, args| {
                let name = Self::service_text(image, args, 0)?;
                let value = Self::service_text(image, args, 1)?;
                host.set_cvar(&name, &value, true);
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        self.bind(
            17,
            "Cvar_Register",
            &[Pointer, Pointer, Pointer, Int32],
            None,
            Box::new(|host, image, args| {
                let address = pointer_argument(argument(args, 0)?)?;
                let name = Self::service_text(image, args, 1)?;
                let value = Self::service_text(image, args, 2)?;
                let handle = host.bind_vm(&name, &value, Self::service_integer(args, 3)? as i32);
                if let Some(address) = address {
                    image.write_int32(address as usize, handle);
                    image.write_int32(address as usize + 4, -1);
                    Self::update_cvar(host, image, address as usize)?;
                }
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        self.bind(
            18,
            "Argv",
            &[Int32, Pointer, Int32],
            None,
            Box::new(|host, image, args| {
                let address = required_pointer(argument(args, 1)?)? as usize;
                let value = host
                    .command_arguments()
                    .get(Self::service_integer(args, 0)? as usize)
                    .cloned()
                    .unwrap_or_default();
                Self::write_string(
                    image,
                    address,
                    &value,
                    Self::service_integer(args, 2)? as usize,
                )?;
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        self.bind(
            20,
            "Argc",
            &[],
            Some(Int32),
            Box::new(|host, _, _| {
                Ok(GuestCallResult::Value(GuestCallValue::Int32(
                    host.command_arguments().len() as i32,
                )))
            }),
            true,
        )?;
        self.bind(
            23,
            "DropClient",
            &[Int32, Pointer],
            None,
            Box::new(|host, image, args| {
                host.drop_client(
                    Self::service_integer(args, 0)? as i32,
                    &Self::service_text(image, args, 1)?,
                );
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        self.bind(
            24,
            "SendServerCommand",
            &[Int32, Pointer],
            None,
            Box::new(|host, image, args| {
                host.send_server_command(
                    Self::service_integer(args, 0)? as i32,
                    &Self::service_text(image, args, 1)?,
                );
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        self.bind(
            25,
            "SetConfigstring",
            &[Int32, Pointer],
            None,
            Box::new(|host, image, args| {
                host.set_configstring(
                    Self::service_integer(args, 0)? as i32,
                    &Self::service_text(image, args, 1)?,
                );
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        self.bind(
            26,
            "GetConfigstring",
            &[Int32, Pointer, Int32],
            None,
            Box::new(|host, image, args| {
                let address = required_pointer(argument(args, 1)?)? as usize;
                let value = host.get_configstring(Self::service_integer(args, 0)? as i32);
                Self::write_string(
                    image,
                    address,
                    &value,
                    Self::service_integer(args, 2)? as usize,
                )?;
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        self.bind(
            28,
            "GetUserinfo",
            &[Int32, Pointer, Int32],
            None,
            Box::new(|host, image, args| {
                let address = required_pointer(argument(args, 1)?)? as usize;
                let value = host.get_userinfo(Self::service_integer(args, 0)? as i32);
                Self::write_string(
                    image,
                    address,
                    &value,
                    Self::service_integer(args, 2)? as usize,
                )?;
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        self.bind(
            29,
            "SetUserinfo",
            &[Int32, Pointer],
            None,
            Box::new(|host, image, args| {
                host.set_userinfo(
                    Self::service_integer(args, 0)? as i32,
                    &Self::service_text(image, args, 1)?,
                );
                Ok(GuestCallResult::Void)
            }),
            true,
        )?;
        Ok(())
    }
}

fn read_u64_at(image: &GuestImage, offset: usize) -> Result<u64, String> {
    let bytes = image.read_bytes(offset, 8)?;
    Ok(u64::from_le_bytes(bytes.try_into().unwrap()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        args: Vec<String>,
        config: HashMap<i32, String>,
        cvars: HashMap<String, f32>,
        printed: Vec<String>,
    }

    impl Q3EngineServices for Host {
        fn append_console_command(&mut self, command: &str) {
            self.printed.push(command.to_string());
        }
        fn print(&mut self, text: &str) {
            self.printed.push(text.to_string());
        }
        fn drop_client(&mut self, _client: i32, _reason: &str) {}
        fn send_server_command(&mut self, _client: i32, _command: &str) {}
        fn set_userinfo(&mut self, _client: i32, _info: &str) {}
        fn get_userinfo(&self, _client: i32) -> String {
            "ui".to_string()
        }
    }

    impl Q3CvarServices for Host {
        fn variable_value(&self, name: &str) -> f32 {
            *self.cvars.get(name).unwrap_or(&0.0)
        }
        fn variable_string(&self, name: &str) -> String {
            self.cvars
                .get(name)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }
        fn set_cvar(&mut self, name: &str, value: &str, _force: bool) {
            self.cvars
                .insert(name.to_string(), value.parse().unwrap_or(0.0));
        }
        fn bind_vm(&mut self, name: &str, value: &str, _flags: i32) -> i32 {
            self.cvars
                .insert(name.to_string(), value.parse().unwrap_or(0.0));
            1
        }
        fn read_vm(&self, _handle: i32) -> Option<crate::q3_native_memory::CvarValue> {
            None
        }
    }

    impl Q3ConfigStrings for Host {
        fn set_configstring(&mut self, index: i32, value: &str) {
            self.config.insert(index, value.to_string());
        }
        fn get_configstring(&self, index: i32) -> String {
            self.config.get(&index).cloned().unwrap_or_default()
        }
    }

    impl NativeQ3EngineHost for Host {
        fn command_arguments(&self) -> &[String] {
            &self.args
        }
    }

    fn address(offset: u32) -> GuestCallValue {
        GuestCallValue::Pointer(Some(quake_contracts::execution::GuestAddress {
            address_space: "q3".to_string(),
            byte_offset: offset as i64,
        }))
    }

    #[test]
    fn coverage_tracks_reached() {
        let mut imports = QuakeLiveGameImports::new(
            GuestImage::new(4096),
            CallAbiKind::WindowsI386 {
                call: crate::abi_plan::I386Call::Cdecl,
            },
        )
        .unwrap();
        imports.bind_implemented().unwrap();
        let coverage = imports.coverage();
        assert_eq!(coverage.len(), 206);
        assert!(
            coverage
                .iter()
                .find(|entry| entry.slot == 20)
                .unwrap()
                .implemented
        );
        assert!(imports.slot_callback(0).unwrap() >= 1);
        assert!(imports
            .bind(
                999,
                "oob",
                &[],
                None,
                Box::new(|_, _, _| Ok(GuestCallResult::Void)),
                true
            )
            .is_err());
        let mut host = Host {
            args: vec!["q3".to_string()],
            config: HashMap::new(),
            cvars: HashMap::new(),
            printed: Vec::new(),
        };
        let result = imports.invoke(&mut host, 20, &[]).unwrap();
        assert_eq!(result, GuestCallResult::Value(GuestCallValue::Int32(1)));
        assert!(
            imports.invoke(&mut host, 200, &[]).is_err(),
            "unbound traps"
        );
        assert_eq!(
            imports
                .coverage()
                .iter()
                .find(|entry| entry.slot == 20)
                .unwrap()
                .reached,
            1
        );
    }
}
