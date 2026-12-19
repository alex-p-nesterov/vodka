# Verification

Choose checks that exercise the affected paths. A useful regression test distinguishes the original behavior from the proposed fix and includes an unaffected case. Preserve evidence for failures, and keep durable coverage for likely recurrences, data loss, queue ordering, compatibility and other high-consequence behavior. Use deterministic clocks and synchronization for race-sensitive tests.

## Common checks

Run commands from the repository root in PowerShell.

| Change | Check |
|---|---|
| One runtime area | Run the focused Cargo test for the affected crate/module. For example: `cargo test --locked -p larp-gpu --lib tile_copy_tests`. Confirm that the filter actually runs tests in the current checkout. |
| Runtime and CLI | `./scripts/check.ps1 -Scope Runtime` |
| Launcher | `./scripts/check.ps1 -Scope Launcher` |
| Packaging | `./scripts/tests/build-release.ps1` |
| Agent workflows | `node --test scripts/tests/pr-*.test.mjs evals/*.test.mjs` with Node 24. See [agent evaluations](../../evals/README.md). |
| Integrated candidate | `./scripts/check.ps1`, packaging checks and relevant integration/hardware checks. |

Use the pinned toolchain and locked dependencies. Add `--offline` when dependencies are available. Keep separate Cargo targets per checkout. Check compiler warnings, ignored tests and the identity of the binary actually exercised. Inspect new files as well as tracked diffs.

## Integration and hardware evidence

For user-facing changes, exercise the real interaction when authorized. For hardware-specific work, state which adapters and transports were exercised and distinguish physical-device results from synthetic tests.

For SDL-backed code, distinguish:
- pure mapper/unit tests;
- fake-backend tests of lifecycle and failure policy;
- tests against a real SDL runtime;
- manual physical-device validation.

A fake backend can verify ownership and recovery decisions but cannot prove SDL ABI compatibility, operating-system device enumeration or physical actuator response. A successful HID write likewise does not prove that an actuator moved.

A reviewer should be able to reproduce claims from the change description. Include the relevant commands, observed results, evidence links where appropriate and a concise account of what was not tested. Do not keep dated CI snapshots, commit-specific status notes or artifact expiration details in this evergreen guide; record those with the corresponding change or release.