# Get started (Rust port)

The primary executable target is Linux (`x86_64`). Game data is not included.

## Install dependencies

Install a recent Rust toolchain (1.98+). No Bun or npm is needed.

Runtime shared libraries are loaded dynamically via `dlopen` when available (and fall back cleanly when absent):
- `libSDL2-2.0.so.0` — interactive window, keyboard/mouse/gamepad input, OpenGL context, and audio output
- `libGL.so.1` — hardware OpenGL 2.1 rendering (automatically falls back to the CPU software renderer if unavailable)
- `libvorbisfile.so.3` — Ogg Vorbis music & sound decoding
- `libfreetype.so.6` / `libtheoradec.so.2` — optional font & Theora video decoding

## Run the engine

From the repository root:

```sh
cargo build --release --bin quake-anthology

# Inspect discovered games (searches own folder, parent, qfiles, and Steam libraries automatically)
./target/release/quake-anthology --list-content
./target/release/quake-anthology --content-root /path/to/games --list-content

# Open the interactive Startup Menu
./target/release/quake-anthology --content-root /path/to/games --menu

# Launch directly into a game and map (OpenGL default, or pass --renderer cpu)
./target/release/quake-anthology --content-root /path/to/games --game q1-classic-id1 --map e1m1
./target/release/quake-anthology --content-root /path/to/games --game q2-classic-baseq2 --map base1
./target/release/quake-anthology --content-root /path/to/games --game q3-baseq3 --map q3dm1 --renderer cpu
```

### Controls

- **Move / Strafe**: `W A S D` or Arrow keys
- **Look**: Mouse (click inside window to capture cursor)
- **Jump / Crouch / Walk**: `Space` / `LCtrl` or `C` / `Shift`
- **Fire / Switch Weapon**: Left Click / `1`–`6` or Mouse Wheel
- **Noclip Toggle**: `N` (or console `noclip`)
- **Drop-Down Console**: `` ` `` (commands: `map <name>`, `game <product> [map]`, `noclip`, `god`, `fly`, `fov <60..120>`, `gamma <0.5..3>`, `sensitivity <n>`, `volume <0..1>`, `status`, `help`, `quit`)
- **Pause / Launcher Menu**: `Esc`
- **Screenshot**: `F12` (saves `quake_shot_NNN.ppm`)

### Headless / Offscreen frame capture

```sh
QUAKE_DUMP_FRAME=frame.ppm ./target/release/quake-anthology \
  --content-root /path/to/games --game q1-classic-id1 --map e1m1 \
  --renderer gl --hidden --width 960 --height 600 --frames 2
```

## Test and verify

```sh
cargo fmt --all -- --check
RUSTFLAGS="-D warnings" cargo check --workspace --all-targets
cargo test --workspace
```
