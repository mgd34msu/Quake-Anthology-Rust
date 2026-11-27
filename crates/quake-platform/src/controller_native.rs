// SPDX-License-Identifier: GPL-2.0-or-later
//! Concrete `dlopen`-backed [`ControllerHost`] over `libSDL2`.

use std::ffi::{c_char, c_int, c_void, CStr, CString};

use crate::controller::{ControllerHost, CONTROLLER_EVENT_BYTES, SDL2_CONTROLLER_SYMBOLS};
use crate::sdl::{
    open_native_library_with_loader, NativeLibrary, NativeLibraryHandle, NativeLibraryOptions,
};

#[cfg(unix)]
fn sym_addr(handle: &NativeLibraryHandle, name: &str) -> *mut c_void {
    handle
        .address(name)
        .unwrap_or_else(|| panic!("missing resolved SDL2 controller symbol {name}"))
}

#[cfg(unix)]
fn cstr_from_ptr(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
}

/// Live `dlopen`-backed SDL2 GameController host.
pub struct NativeControllerHost {
    #[cfg(unix)]
    handle: NativeLibraryHandle,
    #[cfg(not(unix))]
    _private: (),
}

impl NativeControllerHost {
    /// Load `libSDL2` controller symbols using default search paths.
    pub fn open_default() -> Result<Self, String> {
        let exec = std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "/quake-anthology".to_string());
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        let options = NativeLibraryOptions::from_process(&exec, &home);
        Self::open(&options)
    }

    /// Load `libSDL2` controller symbols with explicit options.
    pub fn open(options: &NativeLibraryOptions) -> Result<Self, String> {
        #[cfg(unix)]
        {
            let handle = open_native_library_with_loader(
                NativeLibrary::Sdl2,
                options,
                SDL2_CONTROLLER_SYMBOLS,
            )
            .map_err(|failures| {
                let details: Vec<String> = failures
                    .iter()
                    .map(|f| format!("{}: {}", f.candidate, f.message))
                    .collect();
                format!(
                    "Failed to load SDL2 controller library: {}",
                    details.join("; ")
                )
            })?;
            Ok(Self { handle })
        }
        #[cfg(not(unix))]
        {
            let _ = options;
            Err("NativeControllerHost requires Unix dlopen".to_string())
        }
    }
}

#[cfg(unix)]
impl ControllerHost for NativeControllerHost {
    fn set_main_ready(&mut self) {
        self.handle.call_set_main_ready();
    }

    fn set_hint(&mut self, name: &str, value: &str) -> i32 {
        let (Ok(k), Ok(v)) = (CString::new(name), CString::new(value)) else {
            return 0;
        };
        let f: unsafe extern "C" fn(*const c_char, *const c_char) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_SetHint")) };
        unsafe { f(k.as_ptr(), v.as_ptr()) }
    }

    fn get_error(&mut self) -> String {
        let f: unsafe extern "C" fn() -> *const c_char =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetError")) };
        cstr_from_ptr(unsafe { f() })
    }

    fn init_subsystem(&mut self, subsystem: u32) -> i32 {
        let f: unsafe extern "C" fn(u32) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_InitSubSystem")) };
        unsafe { f(subsystem) }
    }

    fn quit_subsystem(&mut self, subsystem: u32) {
        let f: unsafe extern "C" fn(u32) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_QuitSubSystem")) };
        unsafe { f(subsystem) };
    }

    fn get_version(&mut self) -> [u8; 3] {
        let mut ver = [0u8; 3];
        let f: unsafe extern "C" fn(*mut u8) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetVersion")) };
        unsafe { f(ver.as_mut_ptr()) };
        ver
    }

    fn get_revision(&mut self) -> String {
        let f: unsafe extern "C" fn() -> *const c_char =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetRevision")) };
        cstr_from_ptr(unsafe { f() })
    }

    fn get_ticks(&mut self) -> u32 {
        let f: unsafe extern "C" fn() -> u32 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetTicks")) };
        unsafe { f() }
    }

    fn num_joysticks(&mut self) -> i32 {
        let f: unsafe extern "C" fn() -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_NumJoysticks")) };
        unsafe { f() }
    }

    fn joystick_device_instance_id(&mut self, index: i32) -> i32 {
        let f: unsafe extern "C" fn(c_int) -> i32 = unsafe {
            std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickGetDeviceInstanceID"))
        };
        unsafe { f(index as c_int) }
    }

    fn joystick_instance_id(&mut self, handle: usize) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void) -> i32 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickInstanceID")) };
        unsafe { f(handle as *mut c_void) }
    }

    fn joystick_is_virtual(&mut self, index: i32) -> i32 {
        let f: unsafe extern "C" fn(c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickIsVirtual")) };
        unsafe { f(index as c_int) }
    }

    fn is_game_controller(&mut self, index: i32) -> i32 {
        let f: unsafe extern "C" fn(c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_IsGameController")) };
        unsafe { f(index as c_int) }
    }

    fn game_controller_open(&mut self, index: i32) -> Option<usize> {
        let f: unsafe extern "C" fn(c_int) -> *mut c_void =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerOpen")) };
        let ptr = unsafe { f(index as c_int) };
        if ptr.is_null() {
            None
        } else {
            Some(ptr as usize)
        }
    }

    fn game_controller_close(&mut self, handle: usize) {
        let f: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerClose")) };
        unsafe { f(handle as *mut c_void) };
    }

    fn game_controller_get_joystick(&mut self, handle: usize) -> Option<usize> {
        let f: unsafe extern "C" fn(*mut c_void) -> *mut c_void =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerGetJoystick")) };
        let ptr = unsafe { f(handle as *mut c_void) };
        if ptr.is_null() {
            None
        } else {
            Some(ptr as usize)
        }
    }

    fn game_controller_get_attached(&mut self, handle: usize) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerGetAttached")) };
        unsafe { f(handle as *mut c_void) }
    }

    fn game_controller_name(&mut self, handle: usize) -> Option<Vec<u8>> {
        let f: unsafe extern "C" fn(*mut c_void) -> *const c_char =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerName")) };
        let ptr = unsafe { f(handle as *mut c_void) };
        if ptr.is_null() {
            None
        } else {
            Some(unsafe { CStr::from_ptr(ptr).to_bytes().to_vec() })
        }
    }

    fn game_controller_serial(&mut self, handle: usize) -> Option<Vec<u8>> {
        let f: unsafe extern "C" fn(*mut c_void) -> *const c_char =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerGetSerial")) };
        let ptr = unsafe { f(handle as *mut c_void) };
        if ptr.is_null() {
            None
        } else {
            Some(unsafe { CStr::from_ptr(ptr).to_bytes().to_vec() })
        }
    }

    fn game_controller_mapping(&mut self, handle: usize) -> Option<Vec<u8>> {
        let f: unsafe extern "C" fn(*mut c_void) -> *mut c_char =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerMapping")) };
        let f_free: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_free")) };
        let ptr = unsafe { f(handle as *mut c_void) };
        if ptr.is_null() {
            None
        } else {
            let bytes = unsafe { CStr::from_ptr(ptr).to_bytes().to_vec() };
            unsafe { f_free(ptr as *mut c_void) };
            Some(bytes)
        }
    }

    fn game_controller_add_mapping(&mut self, mapping: &[u8]) -> i32 {
        let trimmed = mapping.split(|&b| b == 0).next().unwrap_or(&[]);
        let Ok(c_mapping) = CString::new(trimmed) else {
            return -1;
        };
        let f: unsafe extern "C" fn(*const c_char) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerAddMapping")) };
        unsafe { f(c_mapping.as_ptr()) }
    }

    fn game_controller_update(&mut self) {
        let f: unsafe extern "C" fn() =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerUpdate")) };
        unsafe { f() };
    }

    fn game_controller_event_state(&mut self, state: i32) -> i32 {
        let f: unsafe extern "C" fn(c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerEventState")) };
        unsafe { f(state as c_int) }
    }

    fn game_controller_has_axis(&mut self, handle: usize, axis: i32) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void, c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerHasAxis")) };
        unsafe { f(handle as *mut c_void, axis as c_int) }
    }

    fn game_controller_has_button(&mut self, handle: usize, button: i32) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void, c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerHasButton")) };
        unsafe { f(handle as *mut c_void, button as c_int) }
    }

    fn game_controller_get_axis(&mut self, handle: usize, axis: i32) -> i16 {
        let f: unsafe extern "C" fn(*mut c_void, c_int) -> i16 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerGetAxis")) };
        unsafe { f(handle as *mut c_void, axis as c_int) }
    }

    fn game_controller_get_button(&mut self, handle: usize, button: i32) -> u8 {
        let f: unsafe extern "C" fn(*mut c_void, c_int) -> u8 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerGetButton")) };
        unsafe { f(handle as *mut c_void, button as c_int) }
    }

    fn game_controller_has_rumble(&mut self, handle: usize) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerHasRumble")) };
        unsafe { f(handle as *mut c_void) }
    }

    fn game_controller_has_rumble_triggers(&mut self, handle: usize) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void) -> c_int = unsafe {
            std::mem::transmute(sym_addr(
                &self.handle,
                "SDL_GameControllerHasRumbleTriggers",
            ))
        };
        unsafe { f(handle as *mut c_void) }
    }

    fn game_controller_has_led(&mut self, handle: usize) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerHasLED")) };
        unsafe { f(handle as *mut c_void) }
    }

    fn game_controller_rumble(
        &mut self,
        handle: usize,
        low: u16,
        high: u16,
        duration_ms: u32,
    ) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void, u16, u16, u32) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerRumble")) };
        unsafe { f(handle as *mut c_void, low, high, duration_ms) }
    }

    fn game_controller_rumble_triggers(
        &mut self,
        handle: usize,
        left: u16,
        right: u16,
        duration_ms: u32,
    ) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void, u16, u16, u32) -> c_int = unsafe {
            std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerRumbleTriggers"))
        };
        unsafe { f(handle as *mut c_void, left, right, duration_ms) }
    }

    fn game_controller_set_led(&mut self, handle: usize, red: u8, green: u8, blue: u8) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void, u8, u8, u8) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerSetLED")) };
        unsafe { f(handle as *mut c_void, red, green, blue) }
    }

    fn game_controller_get_num_touchpads(&mut self, handle: usize) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void) -> c_int = unsafe {
            std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerGetNumTouchpads"))
        };
        unsafe { f(handle as *mut c_void) }
    }

    fn game_controller_has_sensor(&mut self, handle: usize, sensor: i32) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void, c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerHasSensor")) };
        unsafe { f(handle as *mut c_void, sensor as c_int) }
    }

    fn game_controller_set_sensor_enabled(
        &mut self,
        handle: usize,
        sensor: i32,
        enabled: bool,
    ) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int = unsafe {
            std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerSetSensorEnabled"))
        };
        unsafe { f(handle as *mut c_void, sensor as c_int, c_int::from(enabled)) }
    }

    fn game_controller_is_sensor_enabled(&mut self, handle: usize, sensor: i32) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void, c_int) -> c_int = unsafe {
            std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerIsSensorEnabled"))
        };
        unsafe { f(handle as *mut c_void, sensor as c_int) }
    }

    fn game_controller_get_sensor_data_rate(&mut self, handle: usize, sensor: i32) -> f32 {
        let f: unsafe extern "C" fn(*mut c_void, c_int) -> f32 = unsafe {
            std::mem::transmute(sym_addr(
                &self.handle,
                "SDL_GameControllerGetSensorDataRate",
            ))
        };
        unsafe { f(handle as *mut c_void, sensor as c_int) }
    }

    fn game_controller_get_sensor_data(
        &mut self,
        handle: usize,
        sensor: i32,
        values: &mut [f32; 3],
    ) -> i32 {
        let f: unsafe extern "C" fn(*mut c_void, c_int, *mut f32, c_int) -> c_int = unsafe {
            std::mem::transmute(sym_addr(&self.handle, "SDL_GameControllerGetSensorData"))
        };
        unsafe {
            f(
                handle as *mut c_void,
                sensor as c_int,
                values.as_mut_ptr(),
                3,
            )
        }
    }

    fn peep_events(
        &mut self,
        bytes: &mut [u8; CONTROLLER_EVENT_BYTES],
        min_type: u32,
        max_type: u32,
    ) -> i32 {
        #[repr(C, align(8))]
        struct AlignedEvent([u8; CONTROLLER_EVENT_BYTES]);
        let mut aligned = AlignedEvent([0u8; CONTROLLER_EVENT_BYTES]);
        let f: unsafe extern "C" fn(*mut u8, c_int, c_int, u32, u32) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_PeepEvents")) };
        let count = unsafe { f(aligned.0.as_mut_ptr(), 1, 2, min_type, max_type) };
        if count > 0 {
            *bytes = aligned.0;
        }
        count
    }

    fn no_signal_handlers_env(&self) -> Option<String> {
        std::env::var("SDL_NO_SIGNAL_HANDLERS").ok()
    }
}
