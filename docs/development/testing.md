# Verification

Start with a failure that distinguishes the original behavior from the proposed fix. Write down the observed result and an unaffected case. Preserve evidence even when the narrow reproduction is temporary. Keep durable regression coverage for likely recurrences, data loss, queue ordering, compatibility and other high-consequence failures. Use deterministic clocks and synchronization for races.

From the repository root in PowerShell, choose the checks that exercise the affected paths.

| Change | Check |
| --- | --- |
| One runtime area | `cargo test --locked -p larp-gpu --lib tile_copy_tests` is an example. Confirm the filter actually runs tests in the target checkout. |
| Runtime and CLI | `./scripts/check.ps1 -Scope Runtime` |
| Launcher | `./scripts/check.ps1 -Scope Launcher` installs locked dependencies, runs frontend tests and builds the UI before Tauri tests. |
| Packaging | `./scripts/tests/build-release.ps1` uses temporary fixtures. |
| Windows release | See [Windows release build](windows-release.md) for the GitHub Actions workflow and the manual packaging command. |
| Agent workflows | `node --test scripts/tests/pr-*.test.mjs evals/*.test.mjs` with Node 24. See [agent evaluations](../../evals/README.md). |
| Integrated candidate | `./scripts/check.ps1` plus packaging and any relevant hardware checks. |

## Current Steam Controller candidate evidence (2026-12-18)

The Steam Controller source snapshot on `main` is `34b8252c705b26e0b21729a256ef395bbb6750a3` (the parent of the documentation-only update commit). The following workflows completed successfully for that exact source SHA before the branch ref was moved to `main`:

- [Windows Checks #121](https://github.com/alex-p-nesterov/vodka/actions/runs/50339882081) — passed, including packaging checks, the HLE input-mapper tests and `scripts/check.ps1`.
- [Linux Checks #35](https://github.com/alex-p-nesterov/vodka/actions/runs/50339882041) — passed; both launcher and native-launcher jobs completed successfully. The profile tests explicitly use temporary data/cache directories so ambient Linux HOME/XDG paths cannot contaminate the fixtures.

These are commit-level CI results, not a Windows release build. The Windows release build attempt for the RC3 parent commit was cancelled; build a fresh artifact from the current `main` head before publishing.

Use the pinned toolchain and locked dependencies. Add `--offline` when dependencies are available. Keep separate Cargo targets per checkout. Check warnings, ignored tests and the actual binary identity. Check new files separately from tracked diffs.

For a user-facing change walk the real interaction when authorized. Test keyboard, focus, persistence, localized layout and the next action after the change. Use an isolated test profile. For saves, preserve the previous committed version across injected failure and shutdown. For hardware-specific work, report adapters exercised and the limitations of synthetic tests.

A reviewer should be able to reproduce the claim from the PR alone. Include commands, before and after observations, evidence and a short account of what was not tested.
