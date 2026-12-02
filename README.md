<p align="center">
  <img src="assets/icons/linux/hicolor/256x256/apps/quake-anthology.png" alt="Quake Anthology icon" width="144" height="144" />
</p>

<h1 align="center">Quake Anthology (Rust)</h1>

<p align="center">
  <strong>Quake, QuakeWorld, Quake II, and Quake III Arena — plus official expansions, rereleases, community add-ons, and cross-game mix-and-match — in one unified Rust engine and executable.</strong>
</p>

<p align="center">
  Rust port &amp; evolution of <a href="https://github.com/mgd34msu/quake-anthology-ts">Quake Anthology (TypeScript)</a>.
</p>

---

## Features

- **One unified engine across 5 eras & 28+ official products + add-ons**:
  - **Quake (Classic, Rerelease & QuakeWorld)**: *id1*, *Scourge of Armagon* (`hipnotic`), *Dissolution of Eternity* (`rogue`), *Dimension of the Past* (`dopa`), *Dimension of the Machine* (`mg1` BSP2), *CTF*, and *Horde* (`mg3`).
  - **Quake II (Classic & Rerelease)**: *BaseQ2*, *The Reckoning* (`xatrix`), *Ground Zero* (`rogue`), *Call of the Machine* (`mg2` BSPX `DECOUPLED_LM`), *Quake II 64* (`n64`), *CTF*, and *LMCTF*.
  - **Quake III Arena**: *BaseQ3* and *Team Arena* (`missionpack`) with bots, AAS navigation, jumppads, and arena rules.
  - **Community Add-ons**: auto-discovers installed Quake/Quake II/Quake III add-ons (such as *Arcane Dimensions*, *QDOOM*, *Underdark Overbright*, *Beyond Belief*, *Contract Revoked*, etc.), including Classic/Rerelease edition switching and `.spr` sprite monster/pickup rendering.
- **Game-First Launcher, Unified Modes & Mix-and-Match**:
  - Launch straight into the interactive launcher with **zero arguments** (`./target/release/quake-anthology`).
  - Pick any game, expansion, edition, or add-on, then choose **Campaign**, **Horde Mode** (on any map across Q1/Q2/Q3/add-ons!), **Deathmatch / Skirmish**, **CTF**, **Co-op**, or open **Customize (Mix & Match)** to combine any **map × weapons × enemies × movement physics (`q1`/`qw`/`q2`/`q3`) × player character** with a live 3D preview turntable.
- **Dual Rendering Backends**:
  - **Hardware OpenGL 2.1** (`--renderer gl`, default) via runtime `dlopen` of `libSDL2` + `SDL_GL_GetProcAddress`, supporting Q1/Q2/Q3 BSP/BSP2/BSPX decoupled lightmaps, Q3 authored shaders, Bezier patches, dynamic shadows, skyboxes, `.mdl`/`.md2`/`.md3`/`.md5`/`.spr` rendering, and Classic Accurate vs Modern Enhanced presets.
  - **Crack-free CPU software rasterizer** (`--renderer cpu`) with automatic fallback and headless software rendering (`--hidden` / `QUAKE_HEADLESS=1`).
- **Audio & Cross-Game Music**:
  - Unified SDL2 audio output + streaming Ogg Vorbis (`libvorbisfile`) and WAV soundtracks, plus opt-in binaural HRTF 3D spatial audio and BSP-room EFX reverb.
  - Full **Music** menu with live *Now playing* readout, **Gameplay music** modes (*Match map*, *Shuffle soundtrack* across any game/expansion, *Loop current track*, *Off*), **Soundtrack source** selector (*Match game / missionpack*, *Current pack only*, or any installed soundtrack), **Track** picker, **Pause/Resume**, **Next track**, and **Menu music** selection.
- **Built-in LLM Console Assistant**:
  - Supports **ChatGPT Subscription OAuth**, **OpenAI API**, and **OpenAI-compatible** endpoints in **Options → LLM options** with live model discovery and secure `0600` credential storage.
  - Context-aware console commands (`llm_ask`, `llm_exec`, `llm_clear`, `llm_cancel`) that receive live map, player position/vitals/weapons/cheats, nearby unfound secrets, and multi-turn conversation history.
- **Multiplayer & Demos**:
  - Listen and dedicated UDP networking (`LiveUdpHost`) supporting NetQuake, QuakeWorld, Quake II, Quake III, and unified `QTUC` multiplayer state sync, split-screen seats (`1`–`4`), and demo recording/playback.
- **Desktop & Platform Integration**:
  - Bundled platform icons (Linux hicolor PNGs, macOS `.icns`, Windows `.ico` embedded via `build.rs`), live SDL2 window icon with Wayland/X11 `StartupWMClass` matching, and a Linux desktop entry installer (`scripts/install-linux-desktop.sh`).

---

## Quick Start

### Prerequisites (Linux)

- Rust toolchain (`cargo`, `rustc`)
- Runtime shared libraries (loaded dynamically via `dlopen` — no C SDK headers required at build time):
  - `SDL2` (`libSDL2-2.0.so.0`)
  - `libvorbisfile` (`libvorbisfile.so.3`) for Ogg Vorbis music
  - `curl` (optional, for HTTPS LLM sign-in & requests)

### Build

```sh
cargo build --release --bin quake-anthology
```

### Run

```sh
# Launch directly into the interactive menu (auto-discovers installed Steam/local games)
./target/release/quake-anthology

# Install Linux desktop entry + application icons (~/.local/share/applications & hicolor icons)
./scripts/install-linux-desktop.sh

# Jump straight into a specific game and map
./target/release/quake-anthology --game q1-classic-id1 --map e1m1
./target/release/quake-anthology --game q2-rerelease-mg2
./target/release/quake-anthology --game q3-baseq3 --map q3dm1

# Mix & match across games and editions
./target/release/quake-anthology --game q2-classic-baseq2 --map-game q3-baseq3 --map q3dm1 --movement q1
./target/release/quake-anthology --game q3-baseq3 --map-game q1-classic-id1 --map e1m1 --movement q3
./target/release/quake-anthology --game q1-rerelease-id1 --map-game q2-rerelease-mg2 --movement q1

# List all discovered games, expansions, and add-ons
./target/release/quake-anthology --list-content

# Run a dedicated UDP server
./target/release/quake-anthology --game q2-classic-baseq2 --map base1 --dedicated --listen-q2 27910
```

### Verify & Test

```sh
cargo fmt --all -- --check
RUSTFLAGS="-D warnings" cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

---

## Controls & Console

- **Movement & Combat**: `WASD` move, Mouse look, `Space` jump, `Left Click` fire, `1`–`9` / Scroll wheel switch weapons, `Esc` menu, `` ` `` toggle drop-down console (with `Tab` autocomplete).
- **Useful Console Commands**:
  - Game & Mix: `map <name>`, `game <product> [map]`, `mapgame <product> [map]`, `weapons <q1|q2|q3|product>`, `movement <q1|q2|q3|qw>`, `preset <name>`, `save [slot]`, `load [slot]`
  - Cheats & Debug: `god`, `noclip`, `fly`, `notarget`, `give <all|health|armor|weapons|ammo|keys>`, `kill`, `status`, `profiler <0|1>`
  - Audio & Visuals: `fov`, `gamma`, `sensitivity`, `volume`, `music_volume`, `music_next`, `music_pause`, `music_resume`, `music_info`, `visual_preset <classic|modern>`, `hud_style <auto|q1|q2|q3>`
  - Built-in LLM: `llm_ask <question>`, `llm_exec <request>`, `llm_clear`, `llm_cancel`

---

## Workspace Layout

| Crate | Purpose |
| --- | --- |
| `quake-foundation` | `EventRing`, `BoundedQueue`, `StringTable`, `IdIndex`, `StampSet`, `CleanupStack`, binary I/O |
| `quake-contracts` | Math types, identity, time, numeric profiles, command dialects, content & scene contracts |
| `quake-core` | Vector/angle math, RNG, cvar registry, console session, HUD/seat helpers, HTTPS LLM client |
| `quake-formats` | Q1/Q2/Q3 BSP/BSP2/BSPX, MDL/MD2/MD3/MD4/MD5/SPR, WAL/TGA/PCX/PNG/JPEG, PAK/PK3/KPF archives |
| `quake-content` | Game-root, Steam & add-on discovery (`id1`/`baseq2`/`baseq3`), product catalog, campaign & weapon modules |
| `quake-world` | Actor registry, bodies, scheduler, clocks, Q1/Q2/Q3 collision & spatial broadphase |
| `quake-movement` | NetQuake, QuakeWorld, Quake II Classic/Rerelease/N64, and Quake III Arena movement physics |
| `quake-persistence` | `QTSAVE5` save container & checkpoint serialization |
| `quake-network` | Unified `QTUC` packet protocol plus NetQuake, QuakeWorld, Q2, and Q3 networking |
| `quake-guest` | QuakeC VM, Q3 QVM interpreter, and native guest loaders |
| `quake-render` | Hardware OpenGL 2.1 (`GlRenderer`), CPU `SoftwareRenderer`, shaders, lightmaps, and model pipelines |
| `quake-audio` | WAV/Vorbis decoding, 3D spatial `UnifiedAudio` mixer, HRTF/EFX reverb, and streaming music player |
| `quake-platform` | Runtime `dlopen` drivers for SDL2 video/audio/gamepad, `libvorbisfile`, FreeType, and Theora |
| `quake-app` | Bootstrap plans, simulation runtime, settings schemas, UI runtime, and network hosts |
| `quake-bots` | Q1/Q2/Q3 bot AI, weights/weapons library, and AAS navigation |
| `quake-cli` | Playable `quake-anthology` executable: GL/CPU host, gameplay simulation, menus/HUD/console, audio & LLM hosts |

---

## Game Data

Original game assets are **not** included. Point `--content-root` at your legally obtained copies, or let Quake Anthology auto-discover them from your Steam library, workspace directory, parent directory, or `qfiles`. Games are recognized by `id1`, `baseq2`, or `baseq3` (case-insensitive).

## License

GPL-2.0-or-later, matching the TypeScript upstream. Original game data remains subject to its respective owners' licenses.
