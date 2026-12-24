## What and why

<!-- What does this change, and why? Link the issue: "Fixes #123". -->

## How it was tested

<!-- OS(es), and what you ran or clicked. Only list what you actually ran. -->

## Checklist

- [ ] `cargo xtask check-all` passes (fmt, clippy `-D warnings`, tests, cargo deny)
- [ ] Tests added or updated for the change (unit tests, or a scripted UI test in `xtask/scripts/`)
- [ ] No new dependency — or, for each new one: name, version, licence, why, and one alternative (see CONTRIBUTING.md)
- [ ] No new `#[allow]` — or each has a comment with the reason and is listed here
- [ ] `unsafe` only in `kinora_video` / `kinora_platform`, each block with `// SAFETY:`
- [ ] User-visible change: `CHANGELOG.md` updated (and the user guide, if it changes how something is used)
- [ ] Commit messages follow Conventional Commits
- [ ] Nothing out of scope (no AI, cloud, accounts, telemetry, network calls)
