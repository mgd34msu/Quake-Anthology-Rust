# Quake Anthology — Rust port

Rust port of [Quake Anthology (TypeScript)](https://github.com/mgd34msu/quake-anthology-ts).
Quake, Quake II, and Quake III Arena — plus expansions, rerelease
editions, QuakeWorld, and mods — in one engine and one executable.

**Status: playable end-to-end with hardware OpenGL 2.1, CPU software rendering, SDL2 window/input/audio/controller FFI, and UDP networking.**
All 16 workspace crates compile with zero warnings (`RUSTFLAGS="-D warnings" cargo check --workspace --all-targets`), clean `cargo fmt --all -- --check`, and a passing automated test suite.

## Highlights

- **Single unified engine across 5 eras & 28+ official products**:
  - Plays **Quake (Classic & Rerelease / QuakeWorld)** + *Scourge of Armagon* (`hipnotic`), *Dissolution of Eternity* (`rogue`), *CTF*, *Dimension of the Past* (`dopa`), *Dimension of the Machine* (`mg1` BSP2), and *Horde* (`mg3`), **Quake II (Classic & Rerelease)** + *The Reckoning* (`xatrix`), *Ground Zero* (`rogue`), *CTF*, *LMCTF*, *Call of the Machine* (`mg2` BSPX `DECOUPLED_LM`), and *Quake II 64* (`n64`), and **Quake III Arena** + *Team Arena* (`missionpack`) from one unified executable.
  - **Cross-game & cross-edition mix-and-match**: combine any product's weapons, movement physics (`q1`/`qw`/`q2`/`q3`), and map independently (e.g., Quake II weapons + Q1 movement on Q3 `q3dm1`, Q3 weapons on Q1 `e1m1`, Q1 Rerelease weapons on Q2 Call of the Machine `mgu1m1`, Q1 Hipnotic weapons on Q3 Team Arena `mpteam1`, or Q3 Team Arena weapons on Quake II 64 `outpost`).
- **Dual rendering backends with pixel-accurate GL ↔ CPU parity**:
  - **Hardware OpenGL 2.1** (`--renderer gl`, default) via runtime `dlopen` of `libSDL2-2.0.so.0` + `SDL_GL_GetProcAddress` (`NativeGlDevice` + `GlRenderer<NativeGlDevice>`), with GPU world-space vertex projection, single-pass Q1/Q2 multitexture lightmaps, BSPX `DECOUPLED_LM` remastered lighting, Q3 authored shaders, Bezier patch tessellation, skyboxes/clouds, and `tag_barrel` weapon attachments.
  - **Crack-free CPU software rasterizer** (`--renderer cpu`) with zero-copy `Arc` texture sharing, incremental span stepping, and automatic fallback to an SDL2 CPU window or headless software buffer (`QUAKE_HEADLESS=1` / `--hidden`).
- **Fast streaming content & archive layer**:
  - Streaming file-backed `.pak`/`.pk3`/`.kpf` archive access (handles multi-GB rerelease archives with minimal RAM), single-pass catalog discovery, and O(1) sampled fingerprinting on large archives (reserving exact SHA-256 strictly for small VM/DLL verification, save sidecars, and network downloads).
- **Interactive gameplay & UI**:
  - Startup / Pause Launcher Menu (`--menu` / `Esc`) with built-in `[MIX]` presets and all discovered games/expansions with live hot-reload.
  - First-person Quake movement and BSP collision (Q1 clipnodes, Q2/Q3 convex brushes, moving inline doors/plats/buttons, Q3 jumppads & teleporters), mouse look, expansion-aware weapon rosters (`1`–`9` / wheel), hitscan & projectile combat, viewmodel rendering (`.mdl` / `.md2` / `.md3`), HUD + crosshair, and drop-down console (`` ` ``) supporting `map`, `game`, `mapgame`, `weapons`, `movement`, `preset`, `give`, `kill`, `noclip`, `god`, `fly`, `fov`, `gamma`, `sensitivity`, `volume`, `status`, `help`, and `quit`.
- **Native `dlopen` platform drivers (Linux)**:
  - SDL2 Video/Events/OpenGL (`NativeSdlVideoHost`), SDL2 Audio (`NativeSdlAudioDevice`), SDL2 GameController (`NativeControllerHost`), Ogg Vorbis (`DlopenVorbisHost` via `libvorbisfile.so.3`), FreeType (`NativeFreeTypeHost` via `libfreetype.so.6`), and Theora (`DlopenTheoraHost` via `libtheoradec.so.2`).
- **Networking**:
  - Dedicated and listen UDP server/client host (`LiveUdpHost`) serving out-of-band `getstatus`, `getinfo`, `getchallenge`, and framed `QTUC` unified multiplayer state sync.

## Build, test, and run

```sh
cargo build --release --bin quake-anthology
cargo test --workspace
cargo fmt --all -- --check

# Launch interactive launcher menu (auto-discovers installed games & mix presets)
./target/release/quake-anthology --menu

# Jump straight into Quake, Quake II, Quake II Call of the Machine, or Quake III Arena
./target/release/quake-anthology --content-root /path/to/games --game q1-classic-id1 --map e1m1
./target/release/quake-anthology --content-root /path/to/games --game q2-rerelease-mg2
./target/release/quake-anthology --content-root /path/to/games --game q3-baseq3 --map q3dm1

# Mix & match across games and editions
./target/release/quake-anthology --content-root /path/to/games --game q2-classic-baseq2 --map-game q3-baseq3 --map q3dm1 --movement q1
./target/release/quake-anthology --content-root /path/to/games --game q3-baseq3 --map-game q1-classic-id1 --map e1m1 --movement q3
./target/release/quake-anthology --content-root /path/to/games --game q1-rerelease-id1 --map-game q2-rerelease-mg2 --movement q1

# List all discovered games & expansions
./target/release/quake-anthology --content-root /path/to/games --list-content

# Run a dedicated UDP server
./target/release/quake-anthology --content-root /path/to/games --game q2-classic-baseq2 --map base1 --dedicated --listen-q2 27910
```

## Workspace layout

| Crate | TypeScript source | Contents |
| --- | --- | --- |
| `quake-foundation` | `src/foundation/` | `EventRing`, `BoundedQueue`, `StringTable`, `IdIndex`, `StampSet`, `CleanupStack`, binary IO |
| `quake-contracts` | `src/contracts/` | Math shapes, identity, time, numeric profiles, command dialect, content & scene contracts |
| `quake-core` | `src/core/` | Vector/angle math, Q_rand + `nativeAtoi`/`Atof`, cvar registry, command tokenizing, info strings, console session |
| `quake-formats` | `src/formats/` + `src/content/archive/` | Q1/Q2/Q3 BSP, MDL/MD2/MD3/MD4/MD5/SPR, WAL/TGA/PCX/PNG/JPEG, PAK/PK3 archives |
| `quake-content` | `src/content/` | Game-root & Steam discovery (`id1`/`baseq2`/`baseq3`), product catalog, campaign & weapon modules |
| `quake-world` | `src/world/` | Actor registry, bodies, scheduler, clocks, Q1/Q2/Q3 collision & spatial broadphase |
| `quake-movement` | `src/movement/` | NetQuake, QuakeWorld, Q2 classic/rerelease, Q3A physics & movement presets |
| `quake-persistence` | `src/persistence/` + `src/core/save-value.ts` | QTSAVE5 container, checkpoint value envelope |
| `quake-network` | `src/network/` | Unified packet (`QTUC`), NetQuake/QW/Q2/Q3 protocols, peer table, reliability, handshake |
| `quake-guest` | `src/guest/` | QuakeC VM, Q3 QVM interpreter, x86-64 / System V / Windows guest loaders |
| `quake-render` | `src/render/` | Hardware OpenGL 2.1 (`NativeGlDevice` + `GlRenderer`), CPU `SoftwareRenderer`, shaders, lightmaps, models |
| `quake-audio` | `src/audio/` | WAV/Vorbis decode (`DlopenVorbisHost`), 3D spatial `UnifiedAudio` mixer, reverb & underwater filters |
| `quake-platform` | `src/platform/` | SDL2 video/audio/controller `dlopen` hosts, FreeType & Theora FFI, paths & input mapping |
| `quake-app` | `src/app/` | Bootstrap plan, simulation runtime, startup validation, UI runtime, network hosts |
| `quake-bots` | `src/bots/` | Q1/Q2/Q3 bot behavior, chat/weights/weapons library, AAS navigation |
| `quake-cli` | `src/main.ts` | Playable executable: OpenGL/CPU display host, audio host, player controller, menu/HUD/console, UDP host |

## Game data

Not included. Point `--content-root` at your legally obtained copies (or place them in the workspace directory, its parent, `qfiles`, or a Steam library). A game is recognized by `id1`, `baseq2`, or `baseq3` (case-insensitive) under any parent folder names.

## License

GPL-2.0-or-later, matching the TypeScript tree. Original game data is separate and not relicensed.
