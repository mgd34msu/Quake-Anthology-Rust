# Get started (Rust port)

The current executable build target is Linux. Game data is not included.

## Install dependencies

Install a recent Rust toolchain (1.98+). No Bun or npm is needed.
The native libraries below are needed only when the corresponding
backend lands (OpenGL, FreeType, Vorbis, Theora, SDL2) — the current
CLI runs without them.

## Run the workspace

From the repository:

```sh
cargo build --workspace
./target/debug/quake-anthology --content-root /path/to/games --list-content
./target/debug/quake-anthology --content-root /path/to/games --menu
```

Without launch selections, startup prints the stub message.
Use `--menu` to request the menu explicitly. Without `--content-root`,
the current port lists the working directory; full search (executable
folder, parent, Steam libraries, `--steam`) is in `src/content/roots.ts`
and is being ported. Games are recognized by their `id1`, `baseq2`,
and `baseq3` base directories under any parent folder names.

List products discovered under the installed content root or inspect launch options:

```sh
./target/debug/quake-anthology --content-root /path/to/games --list-content
./target/debug/quake-anthology --help
```

Discovery does not prove that a mod's executable interface and gameplay are
supported. See the TypeScript tree's `docs/mod-compatibility.md` before
mixing components.

## Test

```sh
cargo test --workspace   # 115 tests, no game data needed
cargo clippy --workspace --all-targets
cargo fmt --all
```
