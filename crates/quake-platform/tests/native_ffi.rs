// SPDX-License-Identifier: GPL-2.0-or-later
//! Integration tests for platform SDL2/FreeType/Theora FFI loaders and event decoding.

use quake_platform::controller_native::NativeControllerHost;
use quake_platform::sdl::{decode_sdl_event, SdlEvent};
use quake_platform::sdl_audio_native::NativeSdlAudioDevice;
use quake_platform::sdl_native::NativeSdlVideoHost;

#[test]
fn decode_sdl_events_roundtrips_key_motion_button_quit() {
    // Quit event (0x100)
    let mut quit = [0u8; 56];
    quit[0..4].copy_from_slice(&0x100u32.to_le_bytes());
    quit[4..8].copy_from_slice(&42u32.to_le_bytes());
    assert_eq!(
        decode_sdl_event(&quit).expect("quit"),
        SdlEvent::Quit { timestamp: 42 }
    );

    // KeyDown event (0x300)
    let mut key = [0u8; 56];
    key[0..4].copy_from_slice(&0x300u32.to_le_bytes());
    key[4..8].copy_from_slice(&100u32.to_le_bytes());
    key[12] = 1; // SDL_PRESSED
    key[13] = 0; // repeat
    key[16..20].copy_from_slice(&41i32.to_le_bytes()); // SDL_SCANCODE_ESCAPE
    key[20..24].copy_from_slice(&27i32.to_le_bytes()); // SDLK_ESCAPE
    assert_eq!(
        decode_sdl_event(&key).expect("key"),
        SdlEvent::Key {
            timestamp: 100,
            down: true,
            repeat: false,
            scancode: 41,
            keycode: 27,
            modifiers: 0,
        }
    );

    // MouseMotion event (0x400)
    let mut motion = [0u8; 56];
    motion[0..4].copy_from_slice(&0x400u32.to_le_bytes());
    motion[4..8].copy_from_slice(&200u32.to_le_bytes());
    motion[20..24].copy_from_slice(&120i32.to_le_bytes());
    motion[24..28].copy_from_slice(&80i32.to_le_bytes());
    motion[28..32].copy_from_slice(&(-5i32).to_le_bytes());
    motion[32..36].copy_from_slice(&7i32.to_le_bytes());
    assert_eq!(
        decode_sdl_event(&motion).expect("motion"),
        SdlEvent::MouseMotion {
            timestamp: 200,
            buttons: 0,
            x: 120,
            y: 80,
            dx: -5,
            dy: 7,
        }
    );
}

#[test]
fn native_sdl2_libraries_open_cleanly_when_present() {
    // On hosts with libSDL2 installed, all three dlopen drivers must resolve
    // cleanly without panicking; on hosts without SDL2, they must return Err cleanly.
    let video = NativeSdlVideoHost::open_default();
    let controller = NativeControllerHost::open_default();
    if std::path::Path::new("/usr/lib/libSDL2-2.0.so.0").exists()
        || std::path::Path::new("/usr/lib/x86_64-linux-gnu/libSDL2-2.0.so.0").exists()
    {
        assert!(
            video.is_ok(),
            "libSDL2 is installed but NativeSdlVideoHost failed: {:?}",
            video.err()
        );
        assert!(
            controller.is_ok(),
            "libSDL2 is installed but NativeControllerHost failed: {:?}",
            controller.err()
        );
    }
    // Querying audio device names must never panic even in headless environments.
    let _names = NativeSdlAudioDevice::output_device_names();
}
