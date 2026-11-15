// SPDX-License-Identifier: GPL-2.0-or-later
//! SDL stub: records the surface and posts state, no FFI.
//! Port of `src/platform/` (subset).

use crate::input::KeyCode;

pub struct SdlSurface {
    pub width: u32,
    pub height: u32,
}

pub struct SdlStub {
    surface: SdlSurface,
    keys_pressed: u32,
    quit_requested: bool,
}

impl SdlStub {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            surface: SdlSurface { width, height },
            keys_pressed: 0,
            quit_requested: false,
        }
    }

    pub fn press_key(&mut self, _key: KeyCode) {
        self.keys_pressed += 1;
    }

    pub fn request_quit(&mut self) {
        self.quit_requested = true;
    }

    pub fn polls_quit(&self) -> bool {
        self.quit_requested
    }

    pub fn keys_pressed(&self) -> u32 {
        self.keys_pressed
    }

    pub fn surface(&self) -> &SdlSurface {
        &self.surface
    }
}

/// `sourceClipboardBytes`: Win32 `strtok(data, "\n\r\b")` keeps
/// leading delimiters; the first token (plus its NUL) is kept.
pub fn source_clipboard_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut length = 0usize;
    let mut token = false;
    for byte in bytes {
        if *byte == 0 {
            break;
        }
        let delimiter = *byte == 10 || *byte == 13 || *byte == 8;
        if delimiter && token {
            break;
        }
        if !delimiter {
            token = true;
        }
        length += 1;
    }
    let mut result = vec![0u8; length + 1];
    result[..length].copy_from_slice(&bytes[..length]);
    result
}

/// `sdlDisplayIndex`: invalid indexes fall back to the main display.
pub fn sdl_display_index(requested: i64, count: i64) -> Result<i64, String> {
    if count <= 0 {
        return Err("SDL has no video displays".to_string());
    }
    Ok(if requested < 0 || requested >= count { 0 } else { requested })
}

/// `SdlDisplayMode` in `src/platform/sdl.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SdlDisplayMode {
    pub width: i64,
    pub height: i64,
    pub color_bits: i64,
    pub refresh_rate: i64,
}

/// `SdlDisplayModeRequest` in `src/platform/sdl.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SdlDisplayModeRequest {
    pub width: i64,
    pub height: i64,
    pub color_bits: i64,
    pub min_refresh: i64,
    pub max_refresh: i64,
}

/// `sdlMatchingDisplayMode`: the last exact matching mode wins.
pub fn sdl_matching_display_mode(
    modes: &[SdlDisplayMode],
    request: &SdlDisplayModeRequest,
) -> Option<usize> {
    let mut selected = None;
    for (index, mode) in modes.iter().enumerate() {
        if mode.width != request.width
            || mode.height != request.height
            || mode.color_bits != request.color_bits
        {
            continue;
        }
        if request.min_refresh != 0 && mode.refresh_rate < request.min_refresh {
            continue;
        }
        if request.max_refresh != 0 && mode.refresh_rate > request.max_refresh {
            continue;
        }
        selected = Some(index);
    }
    selected
}

/// `SdlEvent` in `src/platform/sdl.ts`: the decoded `SDL_Event` layout.
#[derive(Clone, Debug, PartialEq)]
pub enum SdlEvent {
    Quit { timestamp: u32 },
    Window { timestamp: u32, event: u8, data1: i32, data2: i32 },
    Key { timestamp: u32, down: bool, repeat: bool, scancode: i32, keycode: i32, modifiers: u16 },
    Text { timestamp: u32, text: String },
    MouseMotion { timestamp: u32, buttons: u32, x: i32, y: i32, dx: i32, dy: i32 },
    MouseButton { timestamp: u32, down: bool, button: u8, clicks: u8, x: i32, y: i32 },
    MouseWheel { timestamp: u32, x: i32, y: i32, precise_x: f32, precise_y: f32, flipped: bool },
    JoystickAxis { timestamp: u32, instance: i32, axis: u8, value: i16 },
    JoystickHat { timestamp: u32, instance: i32, hat: u8, value: u8 },
    JoystickButton { timestamp: u32, instance: i32, button: u8, down: bool },
    JoystickRemoved { timestamp: u32, instance: i32 },
    Unsupported { timestamp: u32, event_type: u32 },
}

fn sdl_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn sdl_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn sdl_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

/// `decodeSdlEvent` in `src/platform/sdl.ts`.
pub fn decode_sdl_event(bytes: &[u8]) -> Result<SdlEvent, String> {
    let event_type = sdl_u32(bytes, 0);
    let timestamp = sdl_u32(bytes, 4);
    Ok(match event_type {
        0x100 => SdlEvent::Quit { timestamp },
        0x200 => SdlEvent::Window {
            timestamp,
            event: bytes[12],
            data1: sdl_i32(bytes, 16),
            data2: sdl_i32(bytes, 20),
        },
        0x300 | 0x301 => SdlEvent::Key {
            timestamp,
            down: event_type == 0x300,
            repeat: bytes[13] != 0,
            scancode: sdl_i32(bytes, 16),
            keycode: sdl_i32(bytes, 20),
            modifiers: u16::from_le_bytes(bytes[24..26].try_into().unwrap()),
        },
        0x303 => {
            let text_bytes = &bytes[12..44];
            let end = text_bytes.iter().position(|byte| *byte == 0).unwrap_or(text_bytes.len());
            let text = String::from_utf8(text_bytes[..end].to_vec())
                .map_err(|_| "Invalid SDL text event".to_string())?;
            SdlEvent::Text { timestamp, text }
        }
        0x400 => SdlEvent::MouseMotion {
            timestamp,
            buttons: sdl_u32(bytes, 16),
            x: sdl_i32(bytes, 20),
            y: sdl_i32(bytes, 24),
            dx: sdl_i32(bytes, 28),
            dy: sdl_i32(bytes, 32),
        },
        0x401 | 0x402 => SdlEvent::MouseButton {
            timestamp,
            down: event_type == 0x401,
            button: bytes[16],
            clicks: bytes[18],
            x: sdl_i32(bytes, 20),
            y: sdl_i32(bytes, 24),
        },
        0x403 => SdlEvent::MouseWheel {
            timestamp,
            x: sdl_i32(bytes, 16),
            y: sdl_i32(bytes, 20),
            precise_x: sdl_f32(bytes, 28),
            precise_y: sdl_f32(bytes, 32),
            flipped: sdl_u32(bytes, 24) == 1,
        },
        0x600 => SdlEvent::JoystickAxis {
            timestamp,
            instance: sdl_i32(bytes, 8),
            axis: bytes[12],
            value: i16::from_le_bytes(bytes[16..18].try_into().unwrap()),
        },
        0x602 => SdlEvent::JoystickHat {
            timestamp,
            instance: sdl_i32(bytes, 8),
            hat: bytes[12],
            value: bytes[13],
        },
        0x603 | 0x604 => SdlEvent::JoystickButton {
            timestamp,
            instance: sdl_i32(bytes, 8),
            button: bytes[12],
            down: event_type == 0x603,
        },
        0x606 => SdlEvent::JoystickRemoved {
            timestamp,
            instance: sdl_i32(bytes, 8),
        },
        _ => SdlEvent::Unsupported {
            timestamp,
            event_type,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_helpers() {
        assert_eq!(sdl_display_index(1, 2).unwrap(), 1);
        assert_eq!(sdl_display_index(5, 2).unwrap(), 0);
        assert_eq!(sdl_display_index(-1, 2).unwrap(), 0);
        assert!(sdl_display_index(0, 0).is_err());
        let modes = [
            SdlDisplayMode { width: 1920, height: 1080, color_bits: 32, refresh_rate: 144 },
            SdlDisplayMode { width: 1920, height: 1080, color_bits: 32, refresh_rate: 240 },
        ];
        let request = SdlDisplayModeRequest {
            width: 1920,
            height: 1080,
            color_bits: 32,
            min_refresh: 100,
            max_refresh: 0,
        };
        assert_eq!(sdl_matching_display_mode(&modes, &request), Some(1));
        assert_eq!(sdl_matching_display_mode(&modes[..1], &request), Some(0));
    }

    #[test]
    fn event_decode() {
        let mut quit = vec![0u8; 56];
        quit[0..4].copy_from_slice(&0x100u32.to_le_bytes());
        quit[4..8].copy_from_slice(&42u32.to_le_bytes());
        assert_eq!(decode_sdl_event(&quit).unwrap(), SdlEvent::Quit { timestamp: 42 });
        let mut key = vec![0u8; 56];
        key[0..4].copy_from_slice(&0x300u32.to_le_bytes());
        key[4..8].copy_from_slice(&7u32.to_le_bytes());
        key[13] = 1;
        key[16..20].copy_from_slice(&65i32.to_le_bytes());
        key[20..24].copy_from_slice(&97i32.to_le_bytes());
        key[24..26].copy_from_slice(&5u16.to_le_bytes());
        assert_eq!(
            decode_sdl_event(&key).unwrap(),
            SdlEvent::Key {
                timestamp: 7,
                down: true,
                repeat: true,
                scancode: 65,
                keycode: 97,
                modifiers: 5,
            }
        );
        let mut unknown = vec![0u8; 56];
        unknown[0..4].copy_from_slice(&0x999u32.to_le_bytes());
        unknown[4..8].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(
            decode_sdl_event(&unknown).unwrap(),
            SdlEvent::Unsupported { timestamp: 1, event_type: 0x999 }
        );
    }

    #[test]
    fn clipboard_token() {
        assert_eq!(source_clipboard_bytes(b"hello world\0"), b"hello world\0");
        assert_eq!(source_clipboard_bytes(b"first\nsecond\0"), b"first\0");
        assert_eq!(source_clipboard_bytes(b"\nlead\0"), b"\nlead\0");
    }

    #[test]
    fn stub_records_surface_and_quit() {
        let mut stub = SdlStub::new(800, 600);
        stub.press_key(KeyCode::Up);
        assert_eq!(stub.keys_pressed(), 1);
        assert_eq!(stub.surface().width, 800);
        stub.request_quit();
        assert!(stub.polls_quit());
    }
}
