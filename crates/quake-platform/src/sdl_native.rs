// SPDX-License-Identifier: GPL-2.0-or-later
//! Concrete `dlopen`-backed [`SdlVideoHost`] over `libSDL2`.
//!
//! Uses [`crate::sdl::open_sdl2_video_library`] to bind every symbol in
//! [`crate::sdl::SDL2_VIDEO_SYMBOLS`] eagerly and forwards each
//! [`SdlVideoHost`] method to the real SDL2 C ABI.

use std::ffi::{c_char, c_int, c_void, CStr, CString};

use crate::sdl::{
    open_sdl2_video_library, NativeLibraryHandle, NativeLibraryOptions, SdlVideoHost,
    SdlWindowBackend, SDL_RGBA32,
};

#[cfg(unix)]
fn sym_addr(handle: &NativeLibraryHandle, name: &str) -> *mut c_void {
    handle
        .address(name)
        .unwrap_or_else(|| panic!("missing resolved SDL2 symbol {name}"))
}

#[cfg(unix)]
fn cstr_from_ptr(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
}

/// Live `dlopen`-backed SDL2 video/window/event/GL host.
pub struct NativeSdlVideoHost {
    #[cfg(unix)]
    handle: NativeLibraryHandle,
    #[cfg(not(unix))]
    _private: (),
}

impl NativeSdlVideoHost {
    /// Load `libSDL2` using process environment overrides and default search paths.
    pub fn open_default() -> Result<Self, String> {
        let exec = std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "/quake-anthology".to_string());
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        let options = NativeLibraryOptions::from_process(&exec, &home);
        Self::open(&options)
    }

    /// Load `libSDL2` with explicit library search options.
    pub fn open(options: &NativeLibraryOptions) -> Result<Self, String> {
        #[cfg(unix)]
        {
            let handle = open_sdl2_video_library(options).map_err(|failures| {
                let details: Vec<String> = failures
                    .iter()
                    .map(|f| format!("{}: {}", f.candidate, f.message))
                    .collect();
                format!("Failed to load SDL2 video library: {}", details.join("; "))
            })?;
            Ok(Self { handle })
        }
        #[cfg(not(unix))]
        {
            let _ = options;
            Err("NativeSdlVideoHost requires Unix dlopen".to_string())
        }
    }

    #[cfg(unix)]
    fn sdl_error(&self) -> String {
        let f: unsafe extern "C" fn() -> *const c_char =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetError")) };
        cstr_from_ptr(unsafe { f() })
    }

    #[cfg(unix)]
    fn checked(&self, rc: c_int, op: &str) -> Result<(), String> {
        if rc < 0 {
            Err(format!("{op}: {}", self.sdl_error()))
        } else {
            Ok(())
        }
    }

    #[cfg(unix)]
    fn set_hint(&self, name: &str, value: &str) -> i32 {
        let Ok(c_name) = CString::new(name) else {
            return 0;
        };
        let Ok(c_value) = CString::new(value) else {
            return 0;
        };
        let Some(addr) = self.handle.address("SDL_SetHint") else {
            return 0;
        };
        let f: unsafe extern "C" fn(*const c_char, *const c_char) -> c_int =
            unsafe { std::mem::transmute(addr) };
        unsafe { f(c_name.as_ptr(), c_value.as_ptr()) }
    }
}

#[cfg(unix)]
impl SdlVideoHost for NativeSdlVideoHost {
    fn init_subsystem(&mut self, subsystem: u32) -> Result<(), String> {
        let _ = self.set_hint("SDL_NO_SIGNAL_HANDLERS", "1");
        if (subsystem & crate::sdl::SDL_VIDEO_SUBSYSTEM) != 0 {
            let _ = self.set_hint(crate::sdl::SDL_HINT_MOUSE_RELATIVE_MODE_WARP, "0");
            let _ = self.set_hint(crate::sdl::SDL_HINT_MOUSE_RELATIVE_SYSTEM_SCALE, "0");
            // Match `quake-anthology.desktop` (`StartupWMClass=quake-anthology`) on Wayland/X11.
            let _ = self.set_hint("SDL_APP_NAME", "Quake Anthology");
            let _ = self.set_hint("SDL_VIDEO_WAYLAND_WMCLASS", "quake-anthology");
            let _ = self.set_hint("SDL_VIDEO_X11_WMCLASS", "quake-anthology");
        }
        let f: unsafe extern "C" fn(u32) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_InitSubSystem")) };
        let rc = unsafe { f(subsystem) };
        self.checked(rc, "SDL_InitSubSystem")
    }

    fn quit_subsystem(&mut self, subsystem: u32) {
        let f: unsafe extern "C" fn(u32) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_QuitSubSystem")) };
        unsafe { f(subsystem) };
    }

    fn num_video_displays(&mut self) -> Result<i64, String> {
        let f: unsafe extern "C" fn() -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetNumVideoDisplays")) };
        let count = unsafe { f() };
        self.checked(count, "SDL_GetNumVideoDisplays")?;
        Ok(i64::from(count))
    }

    fn display_bounds(&mut self, index: i64) -> Result<(i64, i64, i64, i64), String> {
        let mut rect = [0i32; 4];
        let f: unsafe extern "C" fn(c_int, *mut i32) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetDisplayBounds")) };
        let rc = unsafe { f(index as c_int, rect.as_mut_ptr()) };
        self.checked(rc, "SDL_GetDisplayBounds")?;
        Ok((
            i64::from(rect[0]),
            i64::from(rect[1]),
            i64::from(rect[2]),
            i64::from(rect[3]),
        ))
    }

    fn event_state(&mut self, event_type: u32, state: i32) {
        let f: unsafe extern "C" fn(u32, c_int) -> u8 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_EventState")) };
        let _ = unsafe { f(event_type, state as c_int) };
    }

    fn create_window(
        &mut self,
        title: &str,
        x: i64,
        y: i64,
        w: i64,
        h: i64,
        flags: u32,
    ) -> Result<usize, String> {
        let c_title = CString::new(title).map_err(|_| "SDL string contains NUL".to_string())?;
        let f: unsafe extern "C" fn(*const c_char, c_int, c_int, c_int, c_int, u32) -> *mut c_void =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_CreateWindow")) };
        let ptr = unsafe {
            f(
                c_title.as_ptr(),
                x as c_int,
                y as c_int,
                w as c_int,
                h as c_int,
                flags,
            )
        };
        if ptr.is_null() {
            Err(format!("SDL_CreateWindow: {}", self.sdl_error()))
        } else {
            Ok(ptr as usize)
        }
    }

    fn destroy_window(&mut self, window: usize) {
        let f: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_DestroyWindow")) };
        unsafe { f(window as *mut c_void) };
    }

    fn window_id(&mut self, window: usize) -> Result<u32, String> {
        let f: unsafe extern "C" fn(*mut c_void) -> u32 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetWindowID")) };
        let id = unsafe { f(window as *mut c_void) };
        if id == 0 {
            Err(format!("SDL_GetWindowID: {}", self.sdl_error()))
        } else {
            Ok(id)
        }
    }

    fn window_flags(&mut self, window: usize) -> Result<u32, String> {
        let f: unsafe extern "C" fn(*mut c_void) -> u32 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetWindowFlags")) };
        Ok(unsafe { f(window as *mut c_void) })
    }

    fn gl_load_library(&mut self, driver: Option<&str>) -> Result<(), String> {
        let c_driver = match driver {
            Some(name) => Some(CString::new(name).map_err(|_| "SDL string contains NUL")?),
            None => None,
        };
        let ptr = c_driver.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
        let f: unsafe extern "C" fn(*const c_char) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_LoadLibrary")) };
        let rc = unsafe { f(ptr) };
        self.checked(rc, "SDL_GL_LoadLibrary")
    }

    fn gl_unload_library(&mut self) {
        let f: unsafe extern "C" fn() =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_UnloadLibrary")) };
        unsafe { f() };
    }

    fn gl_set_attribute(&mut self, attribute: i64, value: i64) -> Result<(), String> {
        let f: unsafe extern "C" fn(c_int, c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_SetAttribute")) };
        let rc = unsafe { f(attribute as c_int, value as c_int) };
        self.checked(rc, "SDL_GL_SetAttribute")
    }

    fn gl_create_context(&mut self, window: usize) -> Result<usize, String> {
        let f: unsafe extern "C" fn(*mut c_void) -> *mut c_void =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_CreateContext")) };
        let ctx = unsafe { f(window as *mut c_void) };
        if ctx.is_null() {
            Err(format!("SDL_GL_CreateContext: {}", self.sdl_error()))
        } else {
            Ok(ctx as usize)
        }
    }

    fn gl_delete_context(&mut self, context: usize) {
        let f: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_DeleteContext")) };
        unsafe { f(context as *mut c_void) };
    }

    fn gl_make_current(&mut self, window: usize, context: Option<usize>) -> Result<(), String> {
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_MakeCurrent")) };
        let ctx = context.map_or(std::ptr::null_mut(), |c| c as *mut c_void);
        let rc = unsafe { f(window as *mut c_void, ctx) };
        self.checked(rc, "SDL_GL_MakeCurrent")
    }

    fn gl_get_attribute(&mut self, attribute: i64) -> Result<Option<i64>, String> {
        let mut value: c_int = 0;
        let f: unsafe extern "C" fn(c_int, *mut c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_GetAttribute")) };
        let rc = unsafe { f(attribute as c_int, &mut value) };
        if rc < 0 {
            Ok(None)
        } else {
            Ok(Some(i64::from(value)))
        }
    }

    fn gl_get_proc_address(&mut self, name: &str) -> Result<usize, String> {
        let c_name = CString::new(name).map_err(|_| "SDL string contains NUL".to_string())?;
        let f: unsafe extern "C" fn(*const c_char) -> *mut c_void =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_GetProcAddress")) };
        let ptr = unsafe { f(c_name.as_ptr()) };
        if ptr.is_null() {
            Err(format!("SDL_GL_GetProcAddress({name}) returned null"))
        } else {
            Ok(ptr as usize)
        }
    }

    fn gl_get_renderer_name(&mut self) -> Result<String, String> {
        let addr = self.gl_get_proc_address("glGetString")?;
        let gl_get_string: unsafe extern "C" fn(u32) -> *const c_char =
            unsafe { std::mem::transmute(addr) };
        // GL_RENDERER = 0x1F01
        let ptr = unsafe { gl_get_string(0x1f01) };
        Ok(cstr_from_ptr(ptr))
    }

    fn create_renderer(&mut self, window: usize) -> Result<usize, String> {
        // Prefer accelerated/software fallback: index -1, flags 0 (or software 0x1 if needed).
        let f: unsafe extern "C" fn(*mut c_void, c_int, u32) -> *mut c_void =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_CreateRenderer")) };
        let mut ptr = unsafe { f(window as *mut c_void, -1, 0) };
        if ptr.is_null() {
            ptr = unsafe { f(window as *mut c_void, -1, 1) };
        }
        if ptr.is_null() {
            Err(format!("SDL_CreateRenderer: {}", self.sdl_error()))
        } else {
            Ok(ptr as usize)
        }
    }

    fn destroy_renderer(&mut self, renderer: usize) {
        let f: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_DestroyRenderer")) };
        unsafe { f(renderer as *mut c_void) };
    }

    fn renderer_output_size(&mut self, renderer: usize) -> Result<(i64, i64), String> {
        let (mut w, mut h): (c_int, c_int) = (0, 0);
        let f: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetRendererOutputSize")) };
        let rc = unsafe { f(renderer as *mut c_void, &mut w, &mut h) };
        self.checked(rc, "SDL_GetRendererOutputSize")?;
        Ok((i64::from(w), i64::from(h)))
    }

    fn create_texture(
        &mut self,
        renderer: usize,
        width: i64,
        height: i64,
    ) -> Result<usize, String> {
        let f: unsafe extern "C" fn(*mut c_void, u32, c_int, c_int, c_int) -> *mut c_void =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_CreateTexture")) };
        // SDL_TEXTUREACCESS_STREAMING = 1
        let ptr = unsafe {
            f(
                renderer as *mut c_void,
                SDL_RGBA32,
                1,
                width as c_int,
                height as c_int,
            )
        };
        if ptr.is_null() {
            Err(format!("SDL_CreateTexture: {}", self.sdl_error()))
        } else {
            Ok(ptr as usize)
        }
    }

    fn destroy_texture(&mut self, texture: usize) {
        let f: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_DestroyTexture")) };
        unsafe { f(texture as *mut c_void) };
    }

    fn set_texture_blend_mode(&mut self, texture: usize, mode: i64) -> Result<(), String> {
        let f: unsafe extern "C" fn(*mut c_void, c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_SetTextureBlendMode")) };
        let rc = unsafe { f(texture as *mut c_void, mode as c_int) };
        self.checked(rc, "SDL_SetTextureBlendMode")
    }

    fn update_texture(&mut self, texture: usize, width: i64, rgba: &[u8]) -> Result<(), String> {
        if width <= 0 {
            return Err(format!("SDL_UpdateTexture: invalid width {width}"));
        }
        let pitch_usize = (width as usize)
            .checked_mul(4)
            .ok_or_else(|| "SDL_UpdateTexture: width pitch overflow".to_string())?;
        if rgba.len() < pitch_usize || !rgba.len().is_multiple_of(pitch_usize) {
            return Err(format!(
                "SDL_UpdateTexture: rgba buffer length {} does not match row pitch {}",
                rgba.len(),
                pitch_usize
            ));
        }
        let f: unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void, c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_UpdateTexture")) };
        let pitch = pitch_usize as c_int;
        let rc = unsafe {
            f(
                texture as *mut c_void,
                std::ptr::null(),
                rgba.as_ptr() as *const c_void,
                pitch,
            )
        };
        self.checked(rc, "SDL_UpdateTexture")
    }

    fn render_copy(&mut self, renderer: usize, texture: usize) -> Result<(), String> {
        let f: unsafe extern "C" fn(
            *mut c_void,
            *mut c_void,
            *const c_void,
            *const c_void,
        ) -> c_int = unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_RenderCopy")) };
        let rc = unsafe {
            f(
                renderer as *mut c_void,
                texture as *mut c_void,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        self.checked(rc, "SDL_RenderCopy")
    }

    fn render_present(&mut self, renderer: usize) {
        let f: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_RenderPresent")) };
        unsafe { f(renderer as *mut c_void) };
    }

    fn render_read_pixels(
        &mut self,
        renderer: usize,
        width: i64,
        height: i64,
    ) -> Result<Vec<u8>, String> {
        if width <= 0 || height <= 0 {
            return Err(format!(
                "SDL_RenderReadPixels: invalid dimensions {width}x{height}"
            ));
        }
        let byte_len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or_else(|| "SDL_RenderReadPixels: buffer size overflow".to_string())?;
        let mut pixels = vec![0u8; byte_len];
        let f: unsafe extern "C" fn(*mut c_void, *const c_void, u32, *mut c_void, c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_RenderReadPixels")) };
        let rc = unsafe {
            f(
                renderer as *mut c_void,
                std::ptr::null(),
                SDL_RGBA32,
                pixels.as_mut_ptr() as *mut c_void,
                (width * 4) as c_int,
            )
        };
        self.checked(rc, "SDL_RenderReadPixels")?;
        Ok(pixels)
    }

    fn drawable_size(
        &mut self,
        window: usize,
        backend: SdlWindowBackend,
    ) -> Result<(i64, i64), String> {
        let (mut w, mut h): (c_int, c_int) = (0, 0);
        if backend == SdlWindowBackend::Gl {
            let f: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) =
                unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_GetDrawableSize")) };
            unsafe { f(window as *mut c_void, &mut w, &mut h) };
        } else {
            let f: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) =
                unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetWindowSizeInPixels")) };
            unsafe { f(window as *mut c_void, &mut w, &mut h) };
        }
        Ok((i64::from(w), i64::from(h)))
    }

    fn logical_size(&mut self, window: usize) -> Result<(i64, i64), String> {
        let (mut w, mut h): (c_int, c_int) = (0, 0);
        let f: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetWindowSize")) };
        unsafe { f(window as *mut c_void, &mut w, &mut h) };
        Ok((i64::from(w), i64::from(h)))
    }

    fn set_window_size(&mut self, window: usize, width: i64, height: i64) {
        let f: unsafe extern "C" fn(*mut c_void, c_int, c_int) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_SetWindowSize")) };
        unsafe { f(window as *mut c_void, width as c_int, height as c_int) };
    }

    fn set_window_fullscreen(&mut self, window: usize, flags: u32) -> Result<(), String> {
        let f: unsafe extern "C" fn(*mut c_void, u32) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_SetWindowFullscreen")) };
        let rc = unsafe { f(window as *mut c_void, flags) };
        self.checked(rc, "SDL_SetWindowFullscreen")
    }

    fn show_window(&mut self, window: usize) {
        let f: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_ShowWindow")) };
        unsafe { f(window as *mut c_void) };
    }

    fn hide_window(&mut self, window: usize) {
        let f: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_HideWindow")) };
        unsafe { f(window as *mut c_void) };
    }

    fn window_position(&mut self, window: usize) -> Result<(i64, i64), String> {
        let (mut x, mut y): (c_int, c_int) = (0, 0);
        let f: unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetWindowPosition")) };
        unsafe { f(window as *mut c_void, &mut x, &mut y) };
        Ok((i64::from(x), i64::from(y)))
    }

    fn set_window_position(&mut self, window: usize, x: i64, y: i64) -> Result<(), String> {
        let f: unsafe extern "C" fn(*mut c_void, c_int, c_int) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_SetWindowPosition")) };
        unsafe { f(window as *mut c_void, x as c_int, y as c_int) };
        Ok(())
    }

    fn window_display_index(&mut self, window: usize) -> Result<i64, String> {
        let f: unsafe extern "C" fn(*mut c_void) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetWindowDisplayIndex")) };
        let idx = unsafe { f(window as *mut c_void) };
        self.checked(idx, "SDL_GetWindowDisplayIndex")?;
        Ok(i64::from(idx))
    }

    fn window_display_mode(&mut self, window: usize) -> Result<Vec<u8>, String> {
        let mut mode = vec![0u8; 24];
        let f: unsafe extern "C" fn(*mut c_void, *mut u8) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetWindowDisplayMode")) };
        let rc = unsafe { f(window as *mut c_void, mode.as_mut_ptr()) };
        self.checked(rc, "SDL_GetWindowDisplayMode")?;
        Ok(mode)
    }

    fn current_display_mode(&mut self, display: i64) -> Result<Vec<u8>, String> {
        let mut mode = vec![0u8; 24];
        let f: unsafe extern "C" fn(c_int, *mut u8) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetCurrentDisplayMode")) };
        let rc = unsafe { f(display as c_int, mode.as_mut_ptr()) };
        self.checked(rc, "SDL_GetCurrentDisplayMode")?;
        Ok(mode)
    }

    fn num_display_modes(&mut self, display: i64) -> Result<i64, String> {
        let f: unsafe extern "C" fn(c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetNumDisplayModes")) };
        let count = unsafe { f(display as c_int) };
        self.checked(count, "SDL_GetNumDisplayModes")?;
        Ok(i64::from(count))
    }

    fn display_mode(&mut self, display: i64, ordinal: i64) -> Result<Vec<u8>, String> {
        let mut mode = vec![0u8; 24];
        let f: unsafe extern "C" fn(c_int, c_int, *mut u8) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetDisplayMode")) };
        let rc = unsafe { f(display as c_int, ordinal as c_int, mode.as_mut_ptr()) };
        self.checked(rc, "SDL_GetDisplayMode")?;
        Ok(mode)
    }

    fn closest_display_mode(
        &mut self,
        display: i64,
        requested: &[u8],
    ) -> Result<Option<Vec<u8>>, String> {
        if requested.len() < 24 {
            return Err(format!(
                "SDL_GetClosestDisplayMode: mode buffer too short ({} < 24)",
                requested.len()
            ));
        }
        #[repr(C, align(8))]
        struct AlignedMode([u8; 24]);
        let mut req_aligned = AlignedMode([0u8; 24]);
        req_aligned.0.copy_from_slice(&requested[..24]);
        let mut closest_aligned = AlignedMode([0u8; 24]);
        let f: unsafe extern "C" fn(c_int, *const u8, *mut u8) -> *mut c_void =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetClosestDisplayMode")) };
        let ptr = unsafe {
            f(
                display as c_int,
                req_aligned.0.as_ptr(),
                closest_aligned.0.as_mut_ptr(),
            )
        };
        if ptr.is_null() {
            Ok(None)
        } else {
            Ok(Some(closest_aligned.0.to_vec()))
        }
    }

    fn set_window_display_mode(&mut self, window: usize, mode: &[u8]) -> Result<(), String> {
        if mode.len() < 24 {
            return Err(format!(
                "SDL_SetWindowDisplayMode: mode buffer too short ({} < 24)",
                mode.len()
            ));
        }
        #[repr(C, align(8))]
        struct AlignedMode([u8; 24]);
        let mut mode_aligned = AlignedMode([0u8; 24]);
        mode_aligned.0.copy_from_slice(&mode[..24]);
        let f: unsafe extern "C" fn(*mut c_void, *const u8) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_SetWindowDisplayMode")) };
        let rc = unsafe { f(window as *mut c_void, mode_aligned.0.as_ptr()) };
        self.checked(rc, "SDL_SetWindowDisplayMode")
    }

    fn display_name(&mut self, display: i64) -> Result<String, String> {
        let f: unsafe extern "C" fn(c_int) -> *const c_char =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetDisplayName")) };
        let ptr = unsafe { f(display as c_int) };
        if ptr.is_null() {
            Err(format!("SDL_GetDisplayName: {}", self.sdl_error()))
        } else {
            Ok(cstr_from_ptr(ptr))
        }
    }

    fn window_op(&mut self, window: usize, op: &str) {
        let symbol = match op {
            "maximize" => "SDL_MaximizeWindow",
            "minimize" => "SDL_MinimizeWindow",
            "restore" => "SDL_RestoreWindow",
            "raise" => "SDL_RaiseWindow",
            _ => return,
        };
        let f: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, symbol)) };
        unsafe { f(window as *mut c_void) };
    }

    fn gl_swap_window(&mut self, window: usize) {
        let f: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_SwapWindow")) };
        unsafe { f(window as *mut c_void) };
    }

    fn gl_set_swap_interval(&mut self, interval: i64) -> Result<(), String> {
        let f: unsafe extern "C" fn(c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_SetSwapInterval")) };
        let rc = unsafe { f(interval as c_int) };
        self.checked(rc, "SDL_GL_SetSwapInterval")
    }

    fn gl_get_swap_interval(&mut self) -> Result<i64, String> {
        let f: unsafe extern "C" fn() -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GL_GetSwapInterval")) };
        Ok(i64::from(unsafe { f() }))
    }

    fn ticks(&mut self) -> u32 {
        let f: unsafe extern "C" fn() -> u32 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetTicks")) };
        unsafe { f() }
    }

    fn pump_events(&mut self) {
        let f: unsafe extern "C" fn() =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_PumpEvents")) };
        unsafe { f() };
    }

    fn peep_events(&mut self, minimum: u32, maximum: u32) -> Result<Vec<[u8; 56]>, String> {
        #[repr(C, align(8))]
        #[derive(Clone, Copy)]
        struct AlignedEvent([u8; 56]);
        let mut buf = [AlignedEvent([0u8; 56]); 64];
        let f: unsafe extern "C" fn(*mut u8, c_int, c_int, u32, u32) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_PeepEvents")) };
        // SDL_GETEVENT = 2
        let count = unsafe { f(buf.as_mut_ptr() as *mut u8, 64, 2, minimum, maximum) };
        self.checked(count, "SDL_PeepEvents")?;
        Ok(buf[..count as usize].iter().map(|e| e.0).collect())
    }

    fn push_event(&mut self, bytes: &[u8; 56]) -> Result<(), String> {
        #[repr(C, align(8))]
        struct AlignedEvent([u8; 56]);
        let aligned = AlignedEvent(*bytes);
        let f: unsafe extern "C" fn(*const u8) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_PushEvent")) };
        let rc = unsafe { f(aligned.0.as_ptr()) };
        if rc == 0 {
            return Err("SDL_PushEvent: event was filtered".to_string());
        }
        self.checked(rc, "SDL_PushEvent")
    }

    fn set_relative_mouse_mode(&mut self, enabled: bool) -> Result<(), String> {
        let f: unsafe extern "C" fn(c_int) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_SetRelativeMouseMode")) };
        let rc = unsafe { f(c_int::from(enabled)) };
        self.checked(rc, "SDL_SetRelativeMouseMode")
    }

    fn relative_mouse_mode(&mut self) -> i32 {
        let f: unsafe extern "C" fn() -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetRelativeMouseMode")) };
        unsafe { f() }
    }

    fn start_text_input(&mut self) {
        let f: unsafe extern "C" fn() =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_StartTextInput")) };
        unsafe { f() };
    }

    fn stop_text_input(&mut self) {
        let f: unsafe extern "C" fn() =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_StopTextInput")) };
        unsafe { f() };
    }

    fn window_gamma_ramp(&mut self, window: usize, write: &[u16; 256]) -> Result<(), String> {
        let f: unsafe extern "C" fn(*mut c_void, *const u16, *const u16, *const u16) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_SetWindowGammaRamp")) };
        let rc = unsafe {
            f(
                window as *mut c_void,
                write.as_ptr(),
                write.as_ptr(),
                write.as_ptr(),
            )
        };
        self.checked(rc, "SDL_SetWindowGammaRamp")
    }

    fn calculate_gamma_ramp(&mut self, gamma: f32, ramp: &mut [u16; 256]) {
        let f: unsafe extern "C" fn(f32, *mut u16) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_CalculateGammaRamp")) };
        unsafe { f(gamma, ramp.as_mut_ptr()) };
    }

    fn read_window_gamma_ramp(&mut self, window: usize) -> Option<[u16; 256]> {
        let mut r = [0u16; 256];
        let mut g = [0u16; 256];
        let mut b = [0u16; 256];
        let f: unsafe extern "C" fn(*mut c_void, *mut u16, *mut u16, *mut u16) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetWindowGammaRamp")) };
        let rc = unsafe {
            f(
                window as *mut c_void,
                r.as_mut_ptr(),
                g.as_mut_ptr(),
                b.as_mut_ptr(),
            )
        };
        if rc == 0 {
            Some(r)
        } else {
            None
        }
    }

    fn num_joysticks(&mut self) -> Result<i64, String> {
        let f: unsafe extern "C" fn() -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_NumJoysticks")) };
        let n = unsafe { f() };
        self.checked(n, "SDL_NumJoysticks")?;
        Ok(i64::from(n))
    }

    fn joystick_open(&mut self, index: i64) -> Result<Option<usize>, String> {
        let f: unsafe extern "C" fn(c_int) -> *mut c_void =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickOpen")) };
        let ptr = unsafe { f(index as c_int) };
        if ptr.is_null() {
            Ok(None)
        } else {
            Ok(Some(ptr as usize))
        }
    }

    fn joystick_close(&mut self, joystick: usize) {
        let f: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickClose")) };
        unsafe { f(joystick as *mut c_void) };
    }

    fn joystick_description(
        &mut self,
        joystick: usize,
    ) -> Result<(i32, i64, i64, i64, i64, String), String> {
        let ptr = joystick as *mut c_void;
        let f_id: unsafe extern "C" fn(*mut c_void) -> i32 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickInstanceID")) };
        let f_axes: unsafe extern "C" fn(*mut c_void) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickNumAxes")) };
        let f_btns: unsafe extern "C" fn(*mut c_void) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickNumButtons")) };
        let f_hats: unsafe extern "C" fn(*mut c_void) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickNumHats")) };
        let f_balls: unsafe extern "C" fn(*mut c_void) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickNumBalls")) };
        let f_name: unsafe extern "C" fn(*mut c_void) -> *const c_char =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickName")) };
        let id = unsafe { f_id(ptr) };
        let axes = unsafe { f_axes(ptr) };
        let btns = unsafe { f_btns(ptr) };
        let hats = unsafe { f_hats(ptr) };
        let balls = unsafe { f_balls(ptr) };
        let name = cstr_from_ptr(unsafe { f_name(ptr) });
        Ok((
            id,
            i64::from(axes),
            i64::from(btns),
            i64::from(hats),
            i64::from(balls),
            name,
        ))
    }

    fn joystick_update(&mut self) {
        let f: unsafe extern "C" fn() =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickUpdate")) };
        unsafe { f() };
    }

    fn joystick_button(&mut self, joystick: usize, button: i64) -> Result<i64, String> {
        let f: unsafe extern "C" fn(*mut c_void, c_int) -> u8 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickGetButton")) };
        Ok(i64::from(unsafe {
            f(joystick as *mut c_void, button as c_int)
        }))
    }

    fn joystick_axis(&mut self, joystick: usize, axis: i64) -> Result<i64, String> {
        let f: unsafe extern "C" fn(*mut c_void, c_int) -> i16 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickGetAxis")) };
        Ok(i64::from(unsafe {
            f(joystick as *mut c_void, axis as c_int)
        }))
    }

    fn joystick_hat(&mut self, joystick: usize, hat: i64) -> Result<i64, String> {
        let f: unsafe extern "C" fn(*mut c_void, c_int) -> u8 =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_JoystickGetHat")) };
        Ok(i64::from(unsafe {
            f(joystick as *mut c_void, hat as c_int)
        }))
    }

    fn open_url(&mut self, url: &str) -> Result<(), String> {
        let c_url = CString::new(url).map_err(|_| "SDL string contains NUL".to_string())?;
        let f: unsafe extern "C" fn(*const c_char) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_OpenURL")) };
        let rc = unsafe { f(c_url.as_ptr()) };
        if rc == 0 {
            Ok(())
        } else {
            Err(self.sdl_error())
        }
    }

    fn set_window_icon_rgba(
        &mut self,
        window: usize,
        width: i32,
        height: i32,
        rgba: &[u8],
    ) -> Result<(), String> {
        if width <= 0 || height <= 0 {
            return Err(format!("Invalid window icon dimensions {width}x{height}"));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| "Window icon dimensions overflow".to_string())?;
        if rgba.len() != expected {
            return Err(format!(
                "Window icon RGBA buffer length mismatch: expected {expected}, got {}",
                rgba.len()
            ));
        }
        let (rmask, gmask, bmask, amask): (u32, u32, u32, u32) = if cfg!(target_endian = "little") {
            (0x0000_00ff, 0x0000_ff00, 0x00ff_0000, 0xff00_0000)
        } else {
            (0xff00_0000, 0x00ff_0000, 0x0000_ff00, 0x0000_00ff)
        };
        let create_surface: unsafe extern "C" fn(
            *mut c_void,
            c_int,
            c_int,
            c_int,
            c_int,
            u32,
            u32,
            u32,
            u32,
        ) -> *mut c_void =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_CreateRGBSurfaceFrom")) };
        let set_icon: unsafe extern "C" fn(*mut c_void, *mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_SetWindowIcon")) };
        let free_surface: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_FreeSurface")) };

        let surface = unsafe {
            create_surface(
                rgba.as_ptr() as *mut c_void,
                width as c_int,
                height as c_int,
                32,
                (width * 4) as c_int,
                rmask,
                gmask,
                bmask,
                amask,
            )
        };
        if surface.is_null() {
            return Err(format!("SDL_CreateRGBSurfaceFrom: {}", self.sdl_error()));
        }
        unsafe {
            set_icon(window as *mut c_void, surface);
            free_surface(surface);
        }
        Ok(())
    }

    fn set_clipboard_text(&mut self, text: &str) -> Result<(), String> {
        let c_text = CString::new(text).map_err(|_| "SDL string contains NUL".to_string())?;
        let f: unsafe extern "C" fn(*const c_char) -> c_int =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_SetClipboardText")) };
        let rc = unsafe { f(c_text.as_ptr()) };
        self.checked(rc, "SDL_SetClipboardText")
    }

    fn get_clipboard_text(&mut self) -> Option<Vec<u8>> {
        let f_get: unsafe extern "C" fn() -> *mut c_char =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_GetClipboardText")) };
        let f_free: unsafe extern "C" fn(*mut c_void) =
            unsafe { std::mem::transmute(sym_addr(&self.handle, "SDL_free")) };
        let ptr = unsafe { f_get() };
        if ptr.is_null() {
            return None;
        }
        let bytes = unsafe { CStr::from_ptr(ptr).to_bytes().to_vec() };
        unsafe { f_free(ptr as *mut c_void) };
        Some(bytes)
    }
}

/// Snapshot of one frame of SDL2 GameController input with deadzones, response curves, and gyro (Item 24).
#[derive(Clone, Copy, Debug, Default)]
pub struct GamepadFrame {
    pub connected: bool,
    pub move_x: f32,
    pub move_y: f32,
    pub look_x: f32,
    pub look_y: f32,
    pub gyro_x: f32,
    pub gyro_y: f32,
    pub attack: bool,
    pub jump: bool,
    pub crouch: bool,
    pub next_weapon: bool,
    pub prev_weapon: bool,
    pub weapon_wheel: bool,
    pub menu_pressed: bool,
}

/// Live `dlopen`-backed SDL2 GameController + gyro + haptic rumble reader.
pub struct NativeGamepad {
    #[cfg(unix)]
    lib: Option<*mut c_void>,
    #[cfg(unix)]
    controller: *mut c_void,
    #[cfg(unix)]
    gyro_enabled: bool,
    prev_lb: bool,
    prev_rb: bool,
    prev_start: bool,
}

impl NativeGamepad {
    /// Open the first connected SDL2 GameController if available (never fails if none connected).
    pub fn open_default() -> Self {
        #[cfg(unix)]
        {
            let mut pad = Self {
                lib: None,
                controller: std::ptr::null_mut(),
                gyro_enabled: false,
                prev_lb: false,
                prev_rb: false,
                prev_start: false,
            };
            let candidates = [b"libSDL2-2.0.so.0\0".as_slice(), b"libSDL2.so\0".as_slice()];
            for cand in candidates {
                let h = unsafe {
                    libc::dlopen(
                        cand.as_ptr() as *const c_char,
                        libc::RTLD_NOW | libc::RTLD_GLOBAL,
                    )
                };
                if !h.is_null() {
                    pad.lib = Some(h);
                    break;
                }
            }
            if let Some(h) = pad.lib {
                // SDL_INIT_GAMECONTROLLER = 0x2000
                if let Some(init_fn) = Self::sym(h, b"SDL_InitSubSystem\0") {
                    let f: unsafe extern "C" fn(u32) -> c_int =
                        unsafe { std::mem::transmute(init_fn) };
                    let _ = unsafe { f(0x2000) };
                }
                pad.try_attach();
            }
            pad
        }
        #[cfg(not(unix))]
        {
            Self {
                prev_lb: false,
                prev_rb: false,
                prev_start: false,
            }
        }
    }

    #[cfg(unix)]
    fn sym(lib: *mut c_void, name: &[u8]) -> Option<*mut c_void> {
        let p = unsafe { libc::dlsym(lib, name.as_ptr() as *const c_char) };
        if p.is_null() {
            None
        } else {
            Some(p)
        }
    }

    #[cfg(unix)]
    fn try_attach(&mut self) {
        if !self.controller.is_null() {
            return;
        }
        let Some(h) = self.lib else { return };
        let (Some(num_fn), Some(is_gc_fn), Some(open_fn)) = (
            Self::sym(h, b"SDL_NumJoysticks\0"),
            Self::sym(h, b"SDL_IsGameController\0"),
            Self::sym(h, b"SDL_GameControllerOpen\0"),
        ) else {
            return;
        };
        let num_joy: unsafe extern "C" fn() -> c_int = unsafe { std::mem::transmute(num_fn) };
        let is_gc: unsafe extern "C" fn(c_int) -> c_int = unsafe { std::mem::transmute(is_gc_fn) };
        let open_gc: unsafe extern "C" fn(c_int) -> *mut c_void =
            unsafe { std::mem::transmute(open_fn) };
        let n = unsafe { num_joy() };
        for i in 0..n {
            if unsafe { is_gc(i) } != 0 {
                let ctrl = unsafe { open_gc(i) };
                if !ctrl.is_null() {
                    self.controller = ctrl;
                    // Enable gyro sensor if present (SDL_SENSOR_GYRO = 2).
                    if let (Some(has_s), Some(set_s)) = (
                        Self::sym(h, b"SDL_GameControllerHasSensor\0"),
                        Self::sym(h, b"SDL_GameControllerSetSensorEnabled\0"),
                    ) {
                        let has_fn: unsafe extern "C" fn(*mut c_void, c_int) -> c_int =
                            unsafe { std::mem::transmute(has_s) };
                        let set_fn: unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int =
                            unsafe { std::mem::transmute(set_s) };
                        if unsafe { has_fn(ctrl, 2) } != 0 && unsafe { set_fn(ctrl, 2, 1) } == 0 {
                            self.gyro_enabled = true;
                        }
                    }
                    break;
                }
            }
        }
    }

    /// Apply radial deadzone + exponential response curve to a 2D stick pair.
    pub fn shape_stick(raw_x: f32, raw_y: f32, deadzone: f32, curve: f32) -> (f32, f32) {
        let mag = (raw_x * raw_x + raw_y * raw_y).sqrt();
        let dz = deadzone.clamp(0.02, 0.45);
        if mag <= dz {
            return (0.0, 0.0);
        }
        let norm = ((mag - dz) / (1.0 - dz)).clamp(0.0, 1.0);
        let curved = norm.powf(curve.clamp(1.0, 3.0));
        let scale = curved / mag.max(1e-5);
        (raw_x * scale, raw_y * scale)
    }

    /// Poll current gamepad axes, gyro, and buttons.
    pub fn poll(&mut self, deadzone: f32, curve: f32) -> GamepadFrame {
        let mut frame = GamepadFrame::default();
        #[cfg(unix)]
        {
            let Some(h) = self.lib else { return frame };
            if let Some(upd_fn) = Self::sym(h, b"SDL_GameControllerUpdate\0") {
                let f: unsafe extern "C" fn() = unsafe { std::mem::transmute(upd_fn) };
                unsafe { f() };
            }
            if self.controller.is_null() {
                self.try_attach();
            }
            if self.controller.is_null() {
                return frame;
            }
            if let Some(att_fn) = Self::sym(h, b"SDL_GameControllerGetAttached\0") {
                let f: unsafe extern "C" fn(*mut c_void) -> c_int =
                    unsafe { std::mem::transmute(att_fn) };
                if unsafe { f(self.controller) } == 0 {
                    if let Some(close_fn) = Self::sym(h, b"SDL_GameControllerClose\0") {
                        let cf: unsafe extern "C" fn(*mut c_void) =
                            unsafe { std::mem::transmute(close_fn) };
                        unsafe { cf(self.controller) };
                    }
                    self.controller = std::ptr::null_mut();
                    self.gyro_enabled = false;
                    return frame;
                }
            }
            frame.connected = true;
            if let Some(axis_fn) = Self::sym(h, b"SDL_GameControllerGetAxis\0") {
                let get_axis: unsafe extern "C" fn(*mut c_void, c_int) -> i16 =
                    unsafe { std::mem::transmute(axis_fn) };
                let ax = |id: c_int| (unsafe { get_axis(self.controller, id) } as f32) / 32767.0;
                let (mx, my) = Self::shape_stick(ax(0), ax(1), deadzone, curve);
                let (lx, ly) = Self::shape_stick(ax(2), ax(3), deadzone, curve);
                frame.move_x = mx;
                frame.move_y = my;
                frame.look_x = lx;
                frame.look_y = ly;
                let lt = ax(4);
                let rt = ax(5);
                frame.attack = rt > 0.25;
                frame.weapon_wheel = lt > 0.35;
            }
            if let Some(btn_fn) = Self::sym(h, b"SDL_GameControllerGetButton\0") {
                let get_btn: unsafe extern "C" fn(*mut c_void, c_int) -> u8 =
                    unsafe { std::mem::transmute(btn_fn) };
                let btn = |id: c_int| unsafe { get_btn(self.controller, id) } != 0;
                frame.jump = btn(0); // A
                frame.crouch = btn(1) || btn(7); // B or LStick
                let start = btn(6);
                let lb = btn(9);
                let rb = btn(10);
                frame.prev_weapon = lb && !self.prev_lb;
                frame.next_weapon = rb && !self.prev_rb;
                frame.menu_pressed = start && !self.prev_start;
                self.prev_lb = lb;
                self.prev_rb = rb;
                self.prev_start = start;
            }
            if self.gyro_enabled {
                if let Some(s_fn) = Self::sym(h, b"SDL_GameControllerGetSensorData\0") {
                    let get_s: unsafe extern "C" fn(*mut c_void, c_int, *mut f32, c_int) -> c_int =
                        unsafe { std::mem::transmute(s_fn) };
                    let mut data = [0.0f32; 3];
                    if unsafe { get_s(self.controller, 2, data.as_mut_ptr(), 3) } == 0 {
                        frame.gyro_x = -data[1]; // yaw rate rad/s
                        frame.gyro_y = -data[0]; // pitch rate rad/s
                    }
                }
            }
        }
        #[cfg(not(unix))]
        {
            let _ = (deadzone, curve);
        }
        frame
    }

    /// Trigger dual-motor haptic rumble (`0.0..=1.0`, duration in ms).
    pub fn rumble(&mut self, low: f32, high: f32, duration_ms: u32) {
        #[cfg(unix)]
        {
            if self.controller.is_null() {
                return;
            }
            if let Some(h) = self.lib {
                if let Some(r_fn) = Self::sym(h, b"SDL_GameControllerRumble\0") {
                    let rf: unsafe extern "C" fn(*mut c_void, u16, u16, u32) -> c_int =
                        unsafe { std::mem::transmute(r_fn) };
                    let l = (low.clamp(0.0, 1.0) * 65535.0) as u16;
                    let hi = (high.clamp(0.0, 1.0) * 65535.0) as u16;
                    let _ = unsafe { rf(self.controller, l, hi, duration_ms) };
                }
            }
        }
        #[cfg(not(unix))]
        {
            let _ = (low, high, duration_ms);
        }
    }
}

impl Drop for NativeGamepad {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            if !self.controller.is_null() {
                if let Some(h) = self.lib {
                    if let Some(close_fn) = Self::sym(h, b"SDL_GameControllerClose\0") {
                        let cf: unsafe extern "C" fn(*mut c_void) =
                            unsafe { std::mem::transmute(close_fn) };
                        unsafe { cf(self.controller) };
                    }
                }
                self.controller = std::ptr::null_mut();
            }
            if let Some(h) = self.lib.take() {
                unsafe {
                    libc::dlclose(h);
                }
            }
        }
    }
}
