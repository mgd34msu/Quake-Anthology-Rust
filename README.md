# Quake Anthology — Rust port

Rust port of [Quake Anthology (TypeScript)](https://github.com/mgd34msu/quake-anthology-ts).
Quake, Quake II, and Quake III Arena — plus expansions, rerelease
editions, QuakeWorld, and mods — in one engine and one executable.

**Status: foundation + world port, not yet a playable game.** The TypeScript
tree is 564,601 lines across 2,138 `.ts` files. This workspace ports the
lowest layers first (foundation → contracts → core → formats → content →
world → movement → persistence → network → CLI) with tests mirroring the
TS suites. See [PORTING.md](PORTING.md) for the layer-by-layer map and
what remains.

## Build and test

```sh
cargo build --workspace
cargo test --workspace   # 4985 tests, no game data needed
cargo clippy --workspace --all-targets
cargo fmt --all
./target/debug/quake-anthology --version
./target/debug/quake-anthology --help
./target/debug/quake-anthology --list-content --content-root /path/to/games
```

## Workspace layout

| Crate | TypeScript source | Contents |
| --- | --- | --- |
| `quake-foundation` | `src/foundation/` | `EventRing`, `BoundedQueue`, `StringTable`, `IdIndex`, `StampSet`, `CleanupStack`, binary IO |
| `quake-contracts` | `src/contracts/` | Math shapes, identity, time, numeric profiles, command dialect, content ids |
| `quake-core` | `src/core/` | Vector/angle math, Q_rand + `nativeAtoi`/`Atof`, cvar registry, command tokenizing, info strings |
| `quake-formats` | `src/formats/` + `src/content/archive/` | BSP kind, PAK directory |
| `quake-content` | `src/content/roots.ts` | Game-root discovery (`id1`/`baseq2`/`baseq3`) |
| `quake-world` | `src/world/` | Actor registry, bodies, scheduler, clocks, spatial broadphase |
| `quake-movement` | `src/movement/` | Physics presets, walk kernels (friction/accelerate/water/clip) |
| `quake-persistence` | `src/persistence/` + `src/core/save-value.ts` | QTSAVE5 container, checkpoint value envelope |
| `quake-network` | `src/network/` | Unified packet (`QTUC`), peer table, reliability, handshake, opcodes |
| `quake-guest` | `src/guest/` | Guest memory, QVM opcodes/header |
| `quake-render` | `src/render/` | Render device (gl/cpu/null) |
| `quake-audio` | `src/audio/` | WAV decode, mono mix |
| `quake-platform` | `src/platform/` | Paths, native library names |
| `quake-app` | `src/app/bootstrap/` | Bootstrap plan, startup validation, qts:// transport |
| `quake-cli` | `src/main.ts` | Executable: `--version`, `--help`, `--list-content`, launch flags |

## Game data

Not included. Point `--content-root` at your legally obtained copies,
as in the TS README. Detection matches `docs/content-layout.md`: a game
is recognized by `id1`, `baseq2`, or `baseq3` (case-insensitive) under any
parent folder names.

## License

GPL-2.0-or-later, matching the TypeScript tree. Original game data is
separate and not relicensed.
