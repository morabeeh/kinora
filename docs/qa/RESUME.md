# QA red team — where to resume (updated 2026-12-24 ~16:45 UTC)

## State of each workstream
| Workstream | Where | State |
|---|---|---|
| core + cache | cloud, `claude/qa-core-cache` | **done, merged** into `claude/qa-hardening` (16 fixes) |
| decode + hostile images | cloud `session_01MCrk4U4W7MD88QrpJwwHvs`, `claude/qa-decode` | running (app run over the corpus); also asked to fix ORCH-6 (missing file reported as "damaged") |
| video | cloud `session_01MCrk4RzLXSGoK9BMMW1ChU`, `claude/qa-video` | asked to start at 16:42 (was blocked by the session limit) |
| app + UI/UX | cloud `session_01MCrk4UE7ZBTBDLgAfXHCSj`, `claude/qa-app-ux` | asked to start at 16:42; also owns a11y F1 (Tab stops), CACHE-03/04, ORCH-1/3/5 |
| edit + save chaos | local agent, worktree `.claude/worktrees/agent-a3feb3d1a8899760c`, `claude/qa-edit` | resumed 16:41 |
| platform + file chaos | local agent, worktree `.claude/worktrees/agent-a2ca2eb50a09d7784`, `claude/qa-platform` | resumed 16:41; must merge `claude/qa-hardening` (watch.rs conflict with 0ce7282) |
| xtask + CI + packaging | local agent, worktree `.claude/worktrees/agent-a2bd7c27ff8894d49`, `claude/qa-build-pkg` | resumed 16:41; packaging/**, xtask/src/**, ci.yml are Phase 8's → findings only |
| PKG-VULKAN (Windows can't start without vulkan-1.dll) | Phase 8 `claude/p8-packaging` | fix in progress there; our qa-matrix will verify |

Local worktrees exist only in this container.

## Orchestrator's own work on `claude/qa-hardening`
- Fixes: VID-SIGTERM (232c52e), PLAT-WATCH-LOOP (0ce7282, also cured the backend-A-black symptom).
- Tools: `qa-matrix.yml` + `qa-desktop-smoke.sh` (runners; start by editing `.github/qa-matrix-run.txt`), `qa-env-matrix.sh` (Linux), `qa-signals.sh`.
- Results: `docs/qa/matrix.md` (Linux before-fix table; after-fix run in progress in the scratchpad, `envm2`), `docs/qa/REPORT.md`.

## Next steps
1. Fill `matrix.md` §2 from the after-fix run; re-run the runner matrix once Phase 8's PKG-VULKAN fix is merged into the main line (merge it here first); re-run the macOS arm64 jobs (GitHub capacity cancelled them twice).
2. Review + merge each sub-branch (check-all + relevant headless scripts on a release build), then send the Phase 8 orchestrator (`session_01MCrk4SYgTchbSg1mjEnsxr`) branch, head, changed files, checks. Flag: core-cache added two lines to `docs/learning/00-start-here.md` (Phase 8 asked nobody to edit the index); platform touches `open_with/desktop_entry.rs` (also touched by Phase 8 fuzz).
3. Final: REPORT.md complete, summaries to `@parent`, Phase 8 and the owner.
