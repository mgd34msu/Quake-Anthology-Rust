# Porting status

Superseded as a log. The audited status, task list, weights, and
completion criteria live in TASKS.md (Phase 0 audit, 2026-11-15,
conducted by 9 parallel read-only audit workers against the TS
source, with all prior phase/percentage claims discarded).

Measured baseline at the audit (orchestrator-run, same day):

- `CARGO_BUILD_JOBS=4 cargo test --workspace` — 4,479 passed, 0 failed.
- CLI smokes (default, `--game q1-classic-id1 --map start`,
  `--dedicated`) exit 0 at frame 60 — this exercises the canned
  simulation clock only, not gameplay (see Task I in TASKS.md).

Historical phase-by-phase notes (Phases 1–2234, 15,207 lines) were
removed in the Phase 0 rewrite; they are preserved in git history
(initial checkpoint commit).
