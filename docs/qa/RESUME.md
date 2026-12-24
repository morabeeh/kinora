# QA red team — where to resume (written 2026-12-24 ~13:00 UTC)

The account hit its 5-hour usage limit (resets 16:40 UTC) while the QA work was in flight.

## State of each workstream
| Workstream | Where | State |
|---|---|---|
| core + cache | cloud session `session_01MCrk4VxXzR4M2HzTom52bz`, branch `claude/qa-core-cache` | was in its final checks; read its report / branch |
| decode + hostile images | cloud session `session_01MCrk4U4W7MD88QrpJwwHvs`, branch `claude/qa-decode` | found a rav1d abort and SVG crashes, was patching |
| video | cloud session `session_01MCrk4RzLXSGoK9BMMW1ChU` | **never started** (account session limit); send it one message to start it |
| app + UI/UX | cloud session `session_01MCrk4UE7ZBTBDLgAfXHCSj` | **never started**; same |
| edit + save chaos | local agent, worktree `.claude/worktrees/agent-a3feb3d1a8899760c`, branch `claude/qa-edit` | uncommitted edits in `crates/kinora_edit` (was rewriting `save.rs`) — not reviewed, not tested |
| platform + file chaos | local agent, worktree `.claude/worktrees/agent-a2ca2eb50a09d7784`, branch `claude/qa-platform` | 6 commits (trash, Open-with injection, single instance, atomic_write, hardware detection under cgroups/affinity, desktop entry quoting) + uncommitted watch/folder edits and `qa-chaos-files.sh` — not yet reviewed by the orchestrator |
| xtask + CI + packaging | local agent, worktree `.claude/worktrees/agent-a2bd7c27ff8894d49`, branch `claude/qa-build-pkg` | uncommitted edits in scripts, ci.yml, NSIS, Info.plist, a MIME XML — **overlaps the Phase 8 packaging session** (it owns packaging/**, xtask/src/**, ci.yml): coordinate before merging |

Local worktrees live only in this container; if it is gone, those three workstreams restart from scratch.

## Orchestrator's own work (this branch)
- `.github/workflows/qa-matrix.yml` + `xtask/scripts/qa-desktop-smoke.sh` (Windows/macOS runners). Started by editing `.github/qa-matrix-run.txt` (workflow_dispatch only works from `main`). Not run yet.
- `xtask/scripts/qa-env-matrix.sh` (Linux tiers, renderers, backends, scales, resolutions, themes, Wayland via headless Weston). Validated on 2 cases; full run not done.
- `xtask/scripts/qa-signals.sh` + the fix for **VID-SIGTERM** (SIGTERM swallowed by SDL audio's handlers when no audio server exists): `crates/kinora_video/src/process.rs`, called first in `main`. Reproduced before the fix (1/30 tries); the after-fix run is the next step.
- Open findings not yet handed out: see `docs/qa/REPORT.md` §2 (ORCH-1 triple decode at start-up, ORCH-3 ANSI codes in redirected logs, ORCH-5 no Linux high-contrast detection), plus two from the Phase 8 docs session: backend A on llvmpipe shows 0:00/0:00; backend B leaves the previous photo visible under the transport bar after Space.

## Next steps
1. After 16:40 UTC: `SendMessage` the three local agents to continue (they keep their context), message the two never-started cloud sessions.
2. Verify the SIGTERM fix with a release build: `bash xtask/scripts/qa-signals.sh target/release/kinora <out> 20` (twice).
3. Full `qa-env-matrix.sh` run (3 rounds) → `docs/qa/matrix.md`; then start the runner matrix.
4. Review + merge sub-branches (check-all + headless scripts), then ask the Phase 8 orchestrator (`session_01MCrk4SYgTchbSg1mjEnsxr`) to merge `claude/qa-hardening`. Its file ownership: fuzz → fuzz/**, test_data/corrupt/**, crash fixes in kinora_decode/kinora_edit/desktop_entry; soak → soak-*.sh, docs/perf.md; packaging → packaging/**, xtask/src/**, ci.yml, open_with/mod.rs; docs → README/CONTRIBUTING/CHANGELOG/user guide (already merged: merge the main line before touching them); a11y → .slint accessibility properties. Learning notes 27–29 and 34 are taken.
