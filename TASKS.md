# Quake Anthology TS → Rust — Audit and Task List

Source of truth for the port. Re-read this file at the start of every
continuation. Percentages in chat are forbidden unless computed from
this file.

## Baseline (measured 2026-11-15 by the orchestrator, this session)

- Git: repository initialized this session; initial checkpoint commit
  `d5f301a` ("Initial checkpoint: existing Rust port workspace before
  Phase 0 audit", 2,034 files). `target/` (41 GB build output) is
  untracked and must stay out of commits.
- Tests: `CARGO_BUILD_JOBS=4 cargo test --workspace` → 4,479 passed,
  0 failed.
- CLI smoke (all exit 0, frame 60): `./target/debug/quake-anthology`,
  `--game q1-classic-id1 --map start`, `--dedicated`. NOTE: frame 60
  only exercises the canned simulation clock (see Task I); it is not
  gameplay evidence.
- Deterministic inventory (/tmp/inventory.py, orchestrator-run):
  2,138 TS files; 797 have a snake_case Rust filename match; exported
  function/const/class names with a snake_case Rust `pub fn` match:
  43.9% overall (content 25.8%, network 30.5%, compat 39.9%,
  formats 87.0%, contracts 96.7%). This is a name baseline only —
  the classifications below come from reading bodies.

## Audit method

9 read-only audit workers (Muse Ember, `muse-ember-1.0`, effort
`max`, one Workflow run, 2026-11-15), one per TS cluster below.
Each classified every TS file in scope as **ported** (Rust behavior
equivalent + tests exist), **partial** (some behavior, named gaps),
**stub** (fails-closed / no-op / canned), or **missing**, opening
TS+Rust bodies for partial/stub/missing claims (compat-guest worker
used header/size/test triage for non-execution-path files; every file
still classified). No cargo runs by workers; test presence is static
(`#[test]`), test passage is the orchestrator baseline above.
Prior percentages and phase claims in the old PORTING.md were ignored.

## Audit totals (all 2,138 TS files classified)

| Cluster | Files | Ported | Partial | Stub | Missing |
|---|---:|---:|---:|---:|---:|
| content/q1 | 209 | 31 | 115 | 0 | 63 |
| content/q2 (base/foundation/multiplayer/equipment) | 132 | 17 | 101 | 0 | 14 |
| content/q2 (missionpacks/rerelease) | 152 | 54 | 83 | 0 | 15 |
| content/q3 + monsters/catalog/composition/mods/archive/mounts/legacy-script/root | 218 | 79 | 119 | 2 | 18 |
| compat (q2/q3/qc/qvm) + guest | 275 | 62 | 89 | 10 | 114 |
| app/bootstrap simulation+network | 209 | 4 | 124 | 12 | 69 |
| app/bootstrap rest + ui + main/version | 231 | 5 | 194 | 3 | 29 |
| world/movement/render/materials/camera/network/bots | 417 | 295 | 90 | 2 | 30 |
| contracts/core/formats/foundation/persistence/platform/audio/text/input/settings/media/llm/console/debug/capture/types | 295 | 184 | 60 | 1 | 50 |
| **Total** | **2,138** | **731 (34.2%)** | **975 (45.6%)** | **30 (1.4%)** | **402 (18.8%)** |

Dominant pattern across content/compat/app: pure kernels, tables,
constants and generated frame data are ported with tests; the live
layer (registration functions, runtime classes, host classes,
`register*` wiring, actor execution dispatch) is missing. In Q1
content alone, 116/209 TS files are runtime-bound and Rust has 0
registration functions.

## Key execution true-states (from reading bodies)

- **Simulation is a stub.** `SharedSimulation::tick`
  (crates/quake-app/src/simulation_runtime.rs) advances a 16 ms clock
  and frame counter for Q1/Q2/Q3 kinds only; guest kinds return Err;
  no content/guest behavior is ever dispatched. Presentation assembly
  returns canned rows (health 100, visible true).
- **QuakeC:** interpreter subset executes (`qc_machine` opcode loop,
  pure numbered builtins); full program parse, executor
  capture/restore, named `ex_*` builtins, and host layers absent.
- **QVM:** integer-subset stack machine executes (`qvm_exec`);
  syscalls are validate/model only — no host dispatch; `QvmModule` /
  `QvmGame` / `QvmCgame` wrappers missing.
- **Native (PE/DLL/x86):** x86/x64 CPU execution cores are real;
  PE load is parse/map/relocate-subset only; `GuestCallRunner`
  missing; DLL host fails closed; System V libc/stdio/locale/iostream
  and most Windows runtime missing.
- **Render:** GL path does not draw (GlStub state-only, no FFI;
  renderer is validation/planning; textures behind an unimplemented
  device trait). CPU rasterizer is real but triangle assembly is
  staged/serial. Materials are largely ported.
- **Movement** uses real world collision via injected trace closures.
- **Network:** UDP transport really binds/sends/receives; SOCKS async
  control, DNS resolve, IPX host/DOSBox, HTTP downloads, unified
  channel queue missing/partial.
- **Bots:** AAS parse/reachability/estimates and decision helpers are
  real on parsed data; Q3 dispatch, `botDeathmatch` tree, and runtime
  route search/traversal are staged; nav load/preload missing.
- **CLI:** ~18 of 55 TS flags; 10 parsed values are discarded;
  unknown flags silently ignored (TS throws); dedicated mode ticks
  the canned sim instead of serving; version string drift
  (Cargo 1.2.7-dev vs TS 1.2.8-dev).
- **Host-exclude-or-replace candidates** (ported unless a worker proves a Rust equivalent is impossible, then recorded here with evidence):
  platform Bun-FFI SDL audio/render-context, IPX native sockets,
  LLM fetch + browser OAuth (llm api/auth/auth-worker/codex/request),
  console draw/llm host wiring, node:fs user file store. These are
  counted above as missing/partial, not silently dropped.

## Task weighting method (computed, not estimated)

Remaining-work units per scope: R = 0.5·partial + 0.9·stub +
1.0·missing (file counts from the audit table). Task weight =
task R ÷ total R (936.5 units, including a fixed 20 units for the
final audit). Content clusters are split 35% pure-kernel completion
(Task E) / 65% live-runtime wiring (Task F), reflecting the workers'
finding that most content partials already contain kernels and lack
runtime registration. "Itself done" = audited ported files ÷ scope
files (partial counts as not done). Goal % advances only by a task's
weight when the orchestrator verifies it complete.

| Task | Itself done | Weight (% of whole port) | Depends on |
|---|---:|---:|---|
| A Foundations completion | 80% (236/295, re-audit #3) | 8.6% | — |
| B World/movement completion | see world cluster 86% (360/417 incl. render/net/bots, re-audit #3) | 1.4% | A |
| C Render completion (real drawing) | see world cluster (above); real-draw criterion unproven | 1.2% | A, B |
| D1 QuakeC execution + hosts | see compat cluster 63% (173/275 incl. D2/D3, re-audit #3) | 2.6% | A, B |
| D2 QVM module + syscall host | see compat cluster (above) | 5.9% | A, B |
| D3 Native execution (Q2/Q3 compat + PE runner) | see compat cluster (above) | 9.3% | A, B |
| E Content pure kernels (Q1/Q2/Q3) | E+F combined: 58% fully ported (414/711, re-audit #3) | 12.0% | A (Q1 quakec bindings also D1) |
| F Content live runtime (registration/classes) | live layer landed Waves 6–13; counted inside E+F combined above | 22.3% | B, D1, D2, D3, E |
| G Bots runtime dispatch | see world cluster (above) | 1.4% | B, F |
| H Network completion | see world cluster (above) | 4.2% | A |
| I App simulation composition | 29% (61/209, re-audit #3) | 15.1% | D1, D2, D3, F, G, H |
| J App bootstrap / UI / CLI parity | 42% (98/231, re-audit #3) | 13.7% | C, I |
| K Final audit + docs | 0% | 2.1% | A–J |

Weights sum to ~100% (rounding). C and B are small by file count
but C (real GL drawing) is high-risk; file-count weights understate
it — flagged here so nobody re-derives a different number later.

## Tasks

### A — Foundations completion
Scope: TS contracts/core/formats/foundation/persistence/platform/
audio/text/input/settings/media/console (295 files; llm/debug/
capture/types included for the exclude-or-replace decisions).
Rust: quake-contracts, quake-core, quake-formats, quake-foundation,
quake-persistence, quake-platform, quake-audio.
Gaps: 60 partial (cvar aliases/mirroring, config store IO, settings
spec/layers store, text glyph resolution, png encoder, save
sidecar/world-state restore), 50 missing (incl. llm 9, platform/host
candidates above), 1 stub (vorbis decode).
Done: every scoped TS file ported or excluded with recorded reason
(host candidates ported or proven impossible with evidence recorded); no "pure core/subset"
headers remain in scope.
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-contracts -p quake-core -p quake-formats -p quake-foundation -p quake-persistence -p quake-platform -p quake-audio` (serially if RAM requires).

### B — World/movement completion
Scope: TS world/ (61) + movement/ (34). Rust: quake-world,
quake-movement.
Gaps: Q3 BSP trace stub in q3_world, combat policies and
weapon-behavior attachments missing, session/mods host traits,
inventory/authority subsets, movement type files without tests.
Done: Q3 trace returns real BSP traces with tests; policies and
weapon behaviors execute; no staged host traits in scope.
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-world -p quake-movement`.

### C — Render completion (real drawing)
Scope: TS render/ (79) + materials/ (20) + camera/ (2).
Rust: quake-render.
Gaps: GL renderer/textures/FBO are planning/staged with no draw
calls; CPU slice C triangle assembly staged; scene world emission,
q3 particle system, render patch, row worker missing.
Done: a real frame is drawn through the GL path (FFI device
implemented) and the CPU path assembles triangles end to end;
tests prove frame submission → presented pixels (goldens), not
just state validation.
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-render` + a render
smoke producing a non-empty frame artifact.

### D1 — QuakeC execution + hosts
Scope: TS compat/qc/ (38). Rust: quake-guest (qc_*).
Gaps: full QcProgram parse, executor capture/preflight/restore +
RawEntityTable, named `ex_*` builtins host layer, mod-provider
(1,489 lines), mod-actors/clients/combat/environment/messages/
pickups/protection/validation, client-host, entity-host completion.
Done: a real QC program (progs.dat fixture) loads and executes
through spawn/think/touch with host builtins dispatched; checkpoint
capture/restore round-trips in tests.
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-guest` + QC fixture
execution test added by the worker.

### D2 — QVM module + syscall host
Scope: TS compat/qvm/ (93). Rust: quake-guest (qvm_*).
Gaps: QvmModule/GuestExecutor, QvmGame/QvmCgame/UI roles, syscall
host dispatch (currently validate/model only), bot-library and
bot-navigation syscalls, file syscalls, game combat/inventory/
pickups/weapons/input bindings, mod-provider/mod-clients/
mod-presentation/mod-spatial.
Done: a real QVM artifact loads and runs frames with syscalls
dispatched to a host implementation in tests; trap faults remain
only for genuinely unimplemented traps, enumerated in code.
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-guest` + QVM
artifact execution test.

### D3 — Native execution (Q2/Q3 compat + PE runner)
Scope: TS compat/q2/ (75) + compat/q3/ (7) + guest/ (62).
Rust: quake-guest.
Gaps: GuestCallRunner invoke loop, PE load → relocate → call entry,
Q2 native mod provider dispatch (2,295→105 lines today), native
combat/pickups/actors/clients/protection, rerelease host/imports/
foreign-actors, Q3 native module (dllEntry/GetGameAPI), System V
libc/stdio/locale/iostream/C++ runtime, Windows kernel/CRT
completion, core callbacks/contracts, memory map/protect.
Done: a native game DLL fixture loads, relocates, and its exported
entry is invoked through the runner in tests; Q2/Q3 native syscall
callbacks dispatch to host implementations.
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-guest` + native
fixture invocation test.

### E — Content pure kernels (Q1/Q2/Q3)
Scope: pure-behavior gaps inside TS content/** (711 files audited;
181 ported, 418 partial, 2 stub, 110 missing across clusters).
Rust: quake-content.
Gaps include: Q1 grunt/monster/player/projectile actions as pure
functions, content/q1/quakec bindings (12 missing; needs D1),
Q2 species attack/pain/die logic, boss wrappers, checkpoints
(ctf/player/weapons), Q3 combat/missile/mover/state kernels,
composition save capture/restore, archive open/read handles,
mounts MountedContent, catalog discovery/launch resolution.
Done: scoped pure behavior matches TS with tests; no partial file
remains whose *pure* logic is incomplete (runtime wiring is F).
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-content`.

### F — Content live runtime (registration/classes)
Scope: the runtime-bound layer of TS content/** — `register*`
functions, runtime classes (Q1Foundation/Q1EntityServices/
Q1MissionPackRuntime/MissionPackPlayers/RogueTeams/RogueRunes,
Q2* entity/monster/player classes, Q2MissionPack*/Q2Rerelease
module assembly, Q3 runtime/presenter classes), composition
runtimes (Q1SourceComposition, Q2ProductRuntime), spawn/callback
registration against the world/movement/guest hosts from B/D.
Rust: quake-content + quake-world registration surfaces.
Done: content registers into a live world; a map's entities spawn
with working think/touch/pain/die callbacks for Q1, Q2, Q3 base
games in integration tests.
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-content -p quake-world`
+ spawn/callback integration tests.

### G — Bots runtime dispatch
Scope: TS bots/ runtime gaps (94 files; 70 ported).
Rust: quake-bots.
Gaps: botDeathmatch decision tree, bot*Aas dispatch, runtime route
search/traversal, nav load/preload pipeline, knowledge-q1.
Done: a bot in a test world selects goals, routes over AAS, and
issues movement/attack inputs through the runtime (not helpers).
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-bots` + runtime
route/decision integration test.

### H — Network completion
Scope: TS network/ (127). Rust: quake-network.
Gaps: SOCKS async TCP control + association, DNS resolution, IPX
host/DOSBox, HTTP download queue, unified channel queue/retry,
services (online/downloads/rankings/admin), Q3 client storage,
adapter context constructors, MVD broadcast/playback glue.
Done: two endpoints exchange a session over UDP and the unified
channel in loopback tests; SOCKS/DNS paths exercised with local
fixtures; IPX ported or proven impossible with evidence recorded.
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-network` + loopback
session test.

### I — App simulation composition
Scope: TS app/bootstrap/simulation/ + app/bootstrap/network/
(209 files; 4 ported, 12 stub). Rust: quake-app
(simulation_runtime, source_hosts, quakec_source,
native_mod_shell, q3_server_game, network_unified, transport,
e2e_slice).
Gaps: runtime.ts (12,667 lines) vs a 325-line canned clock;
source-strategy, quakec-source, physics, players, events
presentation capture, network host/remote/frame-codec layers
(69 missing), bot/monster steps returning Err.
Done: `SharedSimulation::tick` dispatches to real content/guest
behavior for Q1/Q2/Q3 and guest kinds; presentation rows are
derived from live state; CLI frame output reflects simulated
state changes (not just a counter) in tests.
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-app` + CLI smokes
(default, --game/--map, --dedicated) showing stateful frames.

### J — App bootstrap / UI / CLI parity
Scope: TS app/bootstrap root+audio+effects+q3-client+
rerelease-presentation (184) + ui/ (45) + main.ts/version.ts.
Rust: quake-app, quake-cli.
Gaps: Application/StartupApplication classes (Rust analogues are
plan validators), NativeUiController + menu parse/execute,
CLI flag surface (18/55, 10 values discarded, unknown flags
ignored), splash, crash log assembly, signal handling, LLM
settings migration, version drift 1.2.7/1.2.8.
Done: CLI accepts the TS flag surface (values consumed, unknown
flags error), default entry opens the real menu/startup flow
against Task I's simulation, dedicated mode serves instead of
ticking a canned sim.
Verify: `CARGO_BUILD_JOBS=4 cargo test -p quake-app -p quake-cli`
+ CLI parity tests (flag table) + smokes from Task I.

### K — Final audit + docs
Scope: whole workspace. Re-run the Phase 0 classification against
every TS file; every file ported or excluded with recorded reason
in this file; no in-scope stubs remain; `cargo test --workspace`
green; CLI smokes green; TASKS.md/PORTING.md/README.md state only
measured facts (test counts from an actual run on that day).
Verify: full workspace run + audit table regenerated + this file
updated task-by-task with evidence links.

## Execution rules (from the goal, condensed)

- Orchestrator only integrates; porting by Muse Ember
  (`muse-ember-1.0`) workers at effort `max`, in parallel with
  disjoint file ownership (worktrees now possible: repo exists).
- Workers never edit shared files (lib.rs, Cargo.toml, TASKS.md,
  PORTING.md, README.md); orchestrator integrates serially,
  re-runs crate tests, and only then marks progress.
- Checkpoint commits at each verified task completion (named
  files, `target/` excluded), proven with `git log`.
- `CARGO_BUILD_JOBS=4`; full workspace runs only at milestones.
- No phase-per-file doc churn; docs change only at milestones and
  must match measurements taken that day.

## Progress log

Interim goal % = Σ(task weight × Δ itself-done since Phase 0 audit),
recomputed at each green wave commit; replaced by the 9-cluster
re-audit after Wave 5.

- 2026-11-15 after Waves 1–4 green (5,055 tests): A 62→75, B 78→90,
  C 82→90, D1 18→70, D2 19→65, D3 26→60, E 25→45, F 0→40, G 74→85,
  H 54→75, I 2→35, J 2→30 (itself-done %). Weighted Σ ≈ 29.8 → **30%**.
- 2026-11-15 after Wave 5 green (5,147 tests): A 75→80, D1 70→78,
  D2 65→75, D3 60→70, I 35→45. Weighted Σ ≈ 33.5 → **34%**.

## Re-audit (2026-11-15, after Wave 5, workspace 5,147 tests)

9-cluster read-only re-audit (same method as Phase 0). Totals over
2,138 TS files: ported 921 (43.1%), partial 944, stub 5, missing 268
(Phase 0: 731 / 975 / 30 / 402). Weighted completion
(ported + 0.5·partial + 0.1·stub) = 65.2% (Phase 0: 57.1%).
Goal % is set to the strict ported share until the next re-audit.

Per cluster (P/Pa/S/M): q1 54/101/0/54 · q2a 16/113/0/3 ·
q2b 59/90/0/3 · q3+rest 113/94/2/9 · compat+guest 100/122/1/52 ·
app-sim 39/102/0/68 · app-rest+ui 39/163/1/28 ·
world/move/render/net/bots 288/103/0/26 · foundations 213/56/1/25.

Largest remaining gaps: app simulation per-family hosts (68 missing),
compat native/rerelease hosts (~45 missing), Q1 addon register layer
(37 missing), app bootstrap/UI classes (28 missing + 163 partial),
network services/client/server hosts (21 missing), guest runtime
C++/iostream/locale layers (6 missing), content live classes in
partials everywhere (spawn/callback dispatch into a live world).

## Execution protocol update (user direction, 2026-11-15)

Supersedes gate/test rules above where they conflict:
- No user sign-off on anything for this project; run autonomously.
- Porting breadth first: no test-fix rounds and no verification
  loops until the re-audit shows the port breadth closed
  (no missing, no stub). Workers do not run cargo; orchestrator
  integrates + commits each wave (compile/test debt is tracked,
  not chased mid-port). Testing and optimization happen after
  the port, when tests are rewritten for Rust.
- Goal % is recomputed and reported at every green-wave commit
  from this file's weights until the next full re-audit replaces it.
- 2026-11-15 after Wave 6 integrated (+31,654 lines across 58 files
  since re-audit): ~65 formerly missing TS files gained full Rust
  counterparts per worker reports → strict ported ≈ 986/2,138 ≈ 46%.
  Name-match proxy 805→819 files, export coverage 44.9%→45.7%
  (undercounts: most Wave 6 work filled already-named partials).
  Interim goal % set to **46%** until the next 9-cluster re-audit.
- 2026-11-15 after Wave 7 integrated (unverified per protocol):
  Wave 6-7 added ~60 new modules across guest/app/content/network;
  goal % will be recomputed by the next 9-cluster re-audit.
- 2026-11-15 after Wave 7 integrated (waves 6+7: 94 files,
  +57,751 lines since re-audit): ~135 formerly missing TS files
  gained Rust counterparts per worker reports (65 + 70) →
  strict ported ≈ 1,056/2,138 ≈ 49%. Export-name proxy
  44.9%→45.7%→46.6%. Interim goal % set to **49%**; next
  9-cluster re-audit replaces it.
- Wave 8 integrated (live wiring: sim seams, species execution,
  QVM resolver/observer/spatial, native live bindings, world-state
  replay, scene emission, bootstrap consumption). Compile/test
  debt deferred per protocol; next measurement = re-audit.
- After Wave 8 integrated (25 files, +10,551 lines): ~35 more
  formerly missing files gained counterparts → strict ported
  ≈ 1,091/2,138 ≈ 51%. Interim goal % set to **51%**.

## Re-audit after Wave 9 (2026-11-15)

Totals: ported 1,097 (51.3%), partial 921, stub 3, missing 117
(Phase 0: 731/975/30/402; first re-audit: 921/944/5/268).
Weighted completion 72.9%. Goal % = strict ported share = **51%**.

Per cluster P/Pa/S/M: q1 82/110/0/17 · q2a 16/113/0/3 ·
q2b 56/92/0/4 · q3+rest 102/110/0/6 · compat+guest 183/84/1/7 ·
app-sim 50/115/0/44 · app-rest+ui 42/179/0/10 ·
world/move/render/net/bots 306/100/0/11 · foundations 260/18/2/15.

Remaining work is now dominated by partials (live wiring inside
ported kernels) plus 117 missing files concentrated in app
simulation hosts (44), Q1 quakec/world (17), foundations (15).
- After Waves 6–10 integrated (missing-file wave): interim only;
  replaced by the next 9-cluster re-audit.

## Re-audit #2 (after Wave 10, 2026-11-15)

Totals: ported 1,178 (55.1%), partial 866, stub 2, missing 92.
Weighted completion 75.4%. Goal % = strict ported share = **55%**.

Per cluster P/Pa/S/M: q1 92/117/0/0 · q2a 16/113/0/3 ·
q2b 56/92/0/4 · q3+rest 148/70/0/0 · compat+guest 208/62/0/5 ·
app-sim 50/115/0/44 · app-rest+ui 42/179/0/10 ·
world/move/render/net/bots 306/100/0/11 · foundations 260/18/2/15.

Remaining work is partial-depth (live registration/host wiring
inside files whose kernels exist), concentrated in app bootstrap
classes, app simulation hosts, Q1/Q2 addon/base live classes.

## Re-audit #3 (after Waves 11–12, 2026-11-15)

Totals: ported 1,342 (62.8%), partial 767, stub 4, missing 25.
Weighted completion 80.7%. Goal % = strict ported share = **63%**.

Per cluster P/Pa/S/M: q1 161/48/0/0 · q2a 42/88/0/2 ·
q2b 64/85/0/3 · q3+rest 147/70/1/0 · compat+guest 173/102/0/0 ·
app-sim 61/147/0/1 · app-rest+ui 98/116/1/16 ·
world/move/render/net/bots 360/55/0/2 · foundations 236/56/2/1.

Missing (25): q2 targets.ts + ctf/checkpoint.ts; q2b modes/index,
projectiles/index, monsters/types (barrels); app-sim
q3-source-legacy.ts; app-rest 16 (client-bootstrap, precache,
startup-config, ui.ts, effects/q2-view, q3-client assets/
cinematics/collision/cvars/guest-collision/scene/visibility,
server-master-list, ui/common/index, ui/hud/wheel,
ui/library/menu); world q2pro.ts + r1q2.ts codecs;
foundations types/png.d.ts.
Stubs (4): q3 presentation/media.ts (consts only),
weapon-behavior-tool (CLI), platform/gl.ts + platform/sdl.ts
(recording/buffered devices).

Top partial gaps: app-sim runtime.ts (12,667L) + source-strategy
(4,296L) dispatch/travel/inventory; app-rest application.ts
(9,449L) local world/seat/mount orchestration + remote-application;
Q2 live classes (Q2ItemModule, Q2Monsters runner, Q2Weapons,
Q2Ballistics, Q2EntityServices, movers, perception); Q1 missionpack
world registers (17), MG3 items, final/oldnew bosses; Q2b monster
AI overrides; Q3 presentation runtimes; compat primary-player,
formatGuestBuffer, browser/render syscall dispatch, native-input;
foundations commands/cvars hubs, core/math donor views.

## Re-audit #4 (after Wave 13, 2026-11-15)

Totals: ported 1,535 (71.8% of 2,138), partial 588, stub 4,
missing 8 (cluster sums 2,135; 3 barrel files counted across
clusters differently than the 2,138 inventory).
Weighted completion 85.6%. Goal % = strict ported share = **72%**.

Per cluster P/Pa/S/M: q1 179/30/0/0 · q2a 62/69/1/0 ·
q2b 68/84/0/0 · q3+rest 135/79/0/1 · compat+guest 264/11/0/0 ·
app-sim 61/144/1/3 · app-rest+ui 128/102/1/0 ·
world/move/render/net/bots 369/47/0/1 · foundations 269/22/1/3.

Note: compat ported rose 173→264 largely because this auditor
counted seam/trait-host ports as ported where the #3 auditor
counted them partial; app-sim ported stayed 61 under a stricter
body-scale criterion (runtime.ts 12,667L vs 3,528L Rust). Treat
72% as measured under mixed strictness, consistent within each
cluster's own trend.

Missing (8): content/q3/base/records.ts; app-sim barrels
simulation/index.ts, simulation/prediction.ts, simulation/q3/
index.ts; render/worker-entry.ts; foundations media/material.ts,
platform/gl-programs.ts, types/png.d.ts.
Stubs (4): q2 foundation/callbacks.ts registry, app-sim
bot-world gate, weapon-behavior-tool (CLI), platform/gl.ts.

Top partial gaps: app-sim full SharedSimulation dispatch +
real GuestCallRunner wiring (guest worlds on Mock), ApplicationBots
service, foreign-match strategy classes, physics scene queries;
Q2 live monster/item/mover/weapon callbacks; Q2b monster AI think;
Q1 quakec derivation layer (12 files), campaign register;
Q3 presentation live layer + character services; app-rest
application.ts SDL host slice + settings controller registration;
foundations LLM Codex transport, CommandBuffer extensions,
FrameCapture, native-config absorb; world ServerBrowser,
constructNavigation, Q2 codec dispatch.

## Re-audit #5 (after phase-1 live-wiring batch, 2026-11-15) — STRICT criteria

Criteria tightened vs #3/#4: kernel/seam-only counterparts of live
TS classes count as **partial**, not ported. Earlier audits counted
seam-based live registers as ported in several clusters. The drop
below is a criteria correction, not a regression: no code was
removed; missing fell 8→1 and stubs 4→0.

Totals (strict): ported 990 (46.3%), partial 1,147, stub 0,
missing 1. Weighted completion 73.1%.
Goal % = strict ported share = **46%**.

Per cluster P/Pa/S/M: q1 44/165/0/0 · q2a 34/98/0/0 ·
q2b 61/91/0/0 · q3+rest 88/130/0/0 · compat+guest 242/33/0/0 ·
app-sim 25/184/0/0 · app-rest+ui 13/218/0/0 ·
world/move/render/net/bots 260/157/0/0 · foundations 223/71/0/1.

Missing (1): platform/controller.ts (SDL GameController FFI).
Breadth is closed: 2,137/2,138 TS files have Rust counterparts,
zero stubs. Remaining work is host wiring behind seams:
world trace/combat/inventory/damage pipelines (content live
classes), EngineSession + BSPTree scene + guest memory views
(app-sim), SDL/render/audio/FS hosts (app-rest), x87/SSE numeric
+ SparseGuestMemory + Windows/format service installs (guest),
platform FFI bodies (foundations). Next: port controller.ts,
close pure-Rust wiring gaps, then compile/test debt pass
(serialized cargo), then Task K.

## Compile milestone (2026-11-15)

`CARGO_BUILD_JOBS=4 cargo check --workspace` and
`cargo check --workspace --tests` both pass with 0 errors
(all 16 crates). Compile debt from waves 6–14 paid down
crate-by-crate (orchestrator + Ember fix workers). Next:
run test suites crate-by-crate and fix failures, port
platform/controller.ts, close host-wiring partials, Task K.

## Re-audit #10 (after closures batches 9–10, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,086 (50.8%), partial 1,045, stub 1,
missing 6. Weighted completion 75.3%.
Goal % = strict ported share = **51%**.

Auditor strictness varies run to run (q1 read 47P here vs 196P
in #8 on near-identical code; compat 92P here vs 262P in #6).
The invariant measures keep improving: 6,754+ tests passing at
last full run, workspace compiles, missing ≤10, stubs ≤5.

Per cluster P/Pa/S/M: q1 47/162/0/0 · q2a 87/44/0/1 ·
q2b 58/94/0/0 · q3+rest 92/126/0/0 · compat+guest 92/183/0/0 ·
app-sim 23/183/0/3 · app-rest+ui 22/208/0/1 ·
world/move/render/net/bots 409/8/0/0 · foundations 256/37/1/1.

Missing (6): app-sim monster-navigation, network-q2-guest,
network-q2-rerelease-native; ui/settings/gameplay.ts;
q2 foundation/monsters/actions.ts (union type); types/png.d.ts.
Stub (1): platform/gl.ts.

## Re-audit #9 (after closures batches 4–8, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,426 (66.7%), partial 701, stub 0,
missing 10 (auditor file sums 2,137; inventory is 2,138).
Weighted completion 83.1%. Goal % = strict ported share = **67%**.

Per cluster P/Pa/S/M: q1 196/13/0/0 · q2a 41/90/0/0 ·
q2b 57/95/0/0 · q3+rest 179/39/0/0 · compat+guest 232/43/0/0 ·
app-sim 54/155/0/0 · app-rest+ui 38/184/0/9 ·
world/move/render/net/bots 367/50/0/0 · foundations 262/32/0/1.

Missing (10): app/bootstrap base-arena-menu, base-arena-select-
menu, component-scene, q2-match-ui, q3-selected-weapon,
remote-seat-source, seat-hud-state, selected-q3-presentation,
startup-saves + types/png.d.ts. Stubs: 0.

## Execution protocol update (user direction, 2026-11-15)

Port only. Workers no longer write new tests; the existing
6,754-test suite remains the verification gate and must stay
green (compile check + full run at integration). Test-count
changes from here come only from tests already in flight.

## Re-audit #8 (after closures batch 3, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,407 (65.8%), partial 725, stub 5,
missing 1. Weighted completion 82.8%.
Goal % = strict ported share = **66%** (6,754 tests passing).

Per cluster P/Pa/S/M: q1 195/13/1/0 · q2a 55/77/0/0 ·
q2b 57/95/0/0 · q3+rest 146/72/0/0 · compat+guest 262/13/0/0 ·
app-sim 88/118/2/1 · app-rest+ui 24/207/0/0 ·
world/move/render/net/bots 344/73/0/0 · foundations 236/57/2/0.

Missing (1): app/bootstrap/network/recorded-source.ts.
Stubs (5): q1 missionpacks/runtime.ts composition, app-sim
actor-execution + monster-runtime shells, foundations
platform/sdl.ts + platform/gl.ts (FFI recording devices).

## Re-audit #7 (after closures batch 2, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,102 (51.5%), partial 1,018, stub 3,
missing 15. Weighted completion 75.4%.
Goal % = strict ported share = **52%**.

Auditor strictness drifted stricter again in compat/app
clusters (compat 205→49, app-sim 121→9 ported on seam-hosted
live classes; compile+tests unchanged and green: 6,681 tests
passing). Per-cluster trends under each auditor's own reading:
q1 191P, world 334P, foundations 263P are the solid core.

Per cluster P/Pa/S/M: q1 191/18/0/0 · q2a 55/77/0/0 ·
q2b 65/87/0/0 · q3+rest 104/113/0/1 · compat+guest 49/216/0/10 ·
app-sim 9/197/0/3 · app-rest+ui 32/196/3/0 ·
world/move/render/net/bots 334/83/0/0 · foundations 263/31/0/1.

Missing (15): 9 compat/guest barrels (index.ts re-exports —
covered by lib.rs pub mods, auditor artifact), rerelease
world-text live class, mods/selection.ts ModSelectionSet,
bootstrap/network q1/q2/q3 transport classes, types/png.d.ts.
Stubs (3): app-rest seat-factory, world-replacement rollback,
component-client-save.

## Re-audit #6 (after host-wiring batch, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,357 (63.5%), partial 777, stub 2,
missing 2. Weighted completion 81.6%.
Goal % = strict ported share = **63%** (was 46% at #5, same
criteria; 6,606 tests passing at audit time).

Per cluster P/Pa/S/M: q1 191/18/0/0 · q2a 50/82/0/0 ·
q2b 55/97/0/0 · q3+rest 101/117/0/0 · compat+guest 205/70/0/0 ·
app-sim 121/88/0/0 · app-rest+ui 29/202/0/0 ·
world/move/render/net/bots 383/33/0/1 · foundations 222/70/2/1.

Missing (2): types/png.d.ts, network/services/download-types.ts
(both type-only). Stubs (2): foundations FFI recording devices.
controller.ts is ported; breadth remains closed.

Top partial concentrations: app-rest live host wiring (202);
Q3 live runtimes + presentation classes (117); Q2 live monster
AI + foundation classes (179 across q2a/q2b); app-sim runtime
depth + guest worlds (88); compat native-primary/qvm live
binding classes (70); foundations FFI bodies (70); Q1 monster
drivers (18).

## Re-audit #19 (after closures batch 25, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,570 (73.4%), partial 559, stub 2,
missing 7. Weighted completion 86.5%.
Goal % = strict ported share = **73%**.

Per cluster P/Pa/S/M: q1 172/37/0/0 · q2a 54/78/0/0 ·
q2b 66/86/0/0 · q3+rest 197/21/0/0 · compat+guest 247/28/0/0 ·
app-sim 91/117/1/0 · app-rest+ui 82/143/0/6 ·
world/move/render/net/bots 400/16/1/0 · foundations 261/33/0/1.

Missing (7): app-rest component-media, model-loader,
native-held-weapon, native-q2-client, q3-client/source,
qvm-grapple-selection + types/png.d.ts. Stubs (2): identify
and port in batch 26.

## Re-audit #18 (after closures batches 23–24, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,400 (65.5%), partial 710, stub 0,
missing 28. Weighted completion 82.1%.
Goal % = strict ported share = **65%** (world auditor counted
27 index.ts barrels as missing where prior audits counted
them covered by lib.rs; app-sim again read stricter).

Per cluster P/Pa/S/M: q1 201/8/0/0 · q2a 44/88/0/0 ·
q2b 63/89/0/0 · q3+rest 135/83/0/0 · compat+guest 273/2/0/0 ·
app-sim 39/170/0/0 · app-rest+ui 119/112/0/0 ·
world/move/render/net/bots 266/124/0/27 · foundations 260/34/0/1.

## Re-audit #17 (after closures batches 21–22, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,544 (72.2%), partial 587, stub 0,
missing 7. Weighted completion 85.9%.
Goal % = strict ported share = **72%**.

Per cluster P/Pa/S/M: q1 150/59/0/0 · q2a 54/78/0/0 ·
q2b 57/95/0/0 · q3+rest 201/17/0/0 · compat+guest 267/8/0/0 ·
app-sim 75/134/0/0 · app-rest+ui 153/72/0/6 ·
world/move/render/net/bots 310/107/0/0 · foundations 277/17/0/1.

Missing (7): app-rest mod-selection, q2-native-saves,
q3-client/status, q3-client/view, q3-product, weapon-hud
(verify scores.rs coverage in batch 23) + types/png.d.ts.

## Re-audit #16 (after closures batch 20, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,566 (73.2%), partial 571, stub 0,
missing 1. Weighted completion 86.6%.
Goal % = strict ported share = **73%** (app-sim read stricter
this run: 151P→36P on grown code; invariants: missing 1,
stub 0 across audits #13–#16).

Per cluster P/Pa/S/M: q1 198/11/0/0 · q2a 81/51/0/0 ·
q2b 56/96/0/0 · q3+rest 204/14/0/0 · compat+guest 268/7/0/0 ·
app-sim 36/173/0/0 · app-rest+ui 85/146/0/0 ·
world/move/render/net/bots 363/54/0/0 · foundations 275/19/0/1.

Port breadth is closed: every TS file has a Rust counterpart,
0 stubs, sole missing is types/png.d.ts (ambient declaration).
Remaining partials are host-seam live classes + 0-test modules.
Next phase per the user's rule (tests after all code ported):
run the full existing suite, fix failures, add tests for
0-test modules, then Task K (final audit + docs + exclusions).

## Re-audit #15 (after closures batches 18–19, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,618 (75.7%), partial 519, stub 0,
missing 1. Weighted completion 87.8%.
Goal % = strict ported share = **76%**.

Per cluster P/Pa/S/M: q1 189/20/0/0 · q2a 51/81/0/0 ·
q2b 66/86/0/0 · q3+rest 205/13/0/0 · compat+guest 266/9/0/0 ·
app-sim 151/58/0/0 · app-rest+ui 38/193/0/0 ·
world/move/render/net/bots 386/31/0/0 · foundations 266/28/0/1.

Missing: 1 (types/png.d.ts ambient declaration — exclude at
Task K). Stubs: 0. Many remaining partials are 0-test live
modules (resolve in the test phase once the port is complete)
or host-seam live classes.

## Re-audit #14 (after closures batches 16–17, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,480 (69.2%), partial 643, stub 3,
missing 12. Weighted completion 84.2%.
Goal % = strict ported share = **69%**.

Per cluster P/Pa/S/M: q1 205/4/0/0 · q2a 54/78/0/0 ·
q2b 57/95/0/0 · q3+rest 214/4/0/0 · compat+guest 204/68/3/0 ·
app-sim 34/175/0/0 · app-rest+ui 66/154/0/11 ·
world/move/render/net/bots 404/13/0/0 · foundations 242/52/0/1.

Missing (12): app-rest native-held-weapon, native-q2-client,
q1-client-commands, q2-native-hud, q2-native-saves,
q3-client/qvm-scalars, q3-client/source, q3-rankings,
qvm-grapple-selection, remote-seats, sound-captions (verify
against scores.rs coverage first) + types/png.d.ts.
Stubs (3): compat cluster (identify + port in batch 18).

## Re-audit #13 (after closures batches 14–15, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,257 (58.8%), partial 878, stub 2,
missing 1. Weighted completion 79.3%.
Goal % = strict ported share = **59%**.

Per cluster P/Pa/S/M: q1 47/162/0/0 · q2a 46/86/0/0 ·
q2b 52/100/0/0 · q3+rest 123/95/0/0 · compat+guest 266/9/0/0 ·
app-sim 54/155/0/0 · app-rest+ui 32/199/0/0 ·
world/move/render/net/bots 388/28/1/0 · foundations 249/44/1/1.

Missing fell to 1 (types/png.d.ts ambient declaration).
Remaining partials are dominated by the live-class host-seam
pattern: kernels + trait seams ported, TS live class bodies
(think/touch/spawn/fire orchestration over a world) counted
partial until wired into a live host loop. Known test-side
failure: q2_monster_director::spawn_and_step_advances_frame
expects Missile where TS perception.ts attackFinished gate
returns Straight (diagnosed batch 15; code matches TS) — fix
in the test phase after the port completes.

## Re-audit #12 (after closures batches 12–13, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,186 (55.5%), partial 946, stub 1,
missing 5. Weighted completion 77.6%.
Goal % = strict ported share = **55%**.

Per cluster P/Pa/S/M: q1 196/13/0/0 · q2a 51/78/0/3 ·
q2b 62/90/0/0 · q3+rest 103/115/0/0 · compat+guest 245/30/0/0 ·
app-sim 133/76/0/0 · app-rest+ui 31/199/0/1 ·
world/move/render/net/bots 151/266/0/0 · foundations 214/79/1/1.

Auditor variance again dominates the delta vs #11 (65%):
world read 410P in #11 vs 151P here, compat 90P vs 245P, on
code that only grew (+17k lines batches 12–13). Invariants:
missing fell 20→5, stubs 0→1 (platform/sdl.ts), workspace and
test targets compile.

Missing (5): q2 foundation/weapons/index.ts (barrel),
multiplayer/ctf/grapple.ts + lmctf/grapple.ts live adapters,
ui/settings/gyro.ts menu, types/png.d.ts (ambient decl).
Stub (1): platform/sdl.ts (SdlStub recording device).

## Re-audit #11 (after closures batch 11, 2026-11-15) — STRICT criteria

Totals (strict): ported 1,381 (64.6%), partial 737, stub 0,
missing 20. Weighted completion 81.8%.
Goal % = strict ported share = **65%**.

Per cluster P/Pa/S/M: q1 181/27/0/1 · q2a 41/91/0/0 ·
q2b 61/91/0/0 · q3+rest 144/74/0/0 · compat+guest 90/175/0/10 ·
app-sim 160/48/0/1 · app-rest+ui 47/184/0/0 ·
world/move/render/net/bots 410/7/0/0 · foundations 247/40/0/8.

Missing (20): q1 addons/ctf/travel.ts; app-sim
simulation/equipment-runtime.ts; foundations core/commands/
filter.ts, core/common-error.ts, debug/world.ts, formats/images/
q3-bmp.ts, q3-pcx.ts, llm/codex.ts, text/world.ts, types/png.d.ts;
10 compat/guest index.ts barrels (covered by lib.rs pub mods,
auditor artifact). Stubs: 0.

Top partial concentrations: app-rest live hosts (184); compat
host-bound syscalls/providers (175); Q2 live classes/monsters
(182 across q2a/q2b); Q3 live runtimes/presentation (74);
app-sim SharedSimulation depth (48); foundations FFI/media (40);
Q1 grant/callback wiring (27).

## Test milestone (2026-11-15)

`CARGO_BUILD_JOBS=4 cargo test --workspace`: **6,507 passed,
0 failed**. CLI smokes all exit 0 frame 60: default (menu),
`--game q1-classic-id1 --map start`, `--dedicated`,
`--version` (1.2.8-dev), `--list-content`,
`weapon-behavior --help`. Remaining to 100%: 1 missing file
(platform/controller.ts), 1,147 partials (host wiring behind
seams), host-exclusion decisions for FFI surfaces, Task K
(final audit + docs).
