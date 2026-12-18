# Steam Controller — RC release checklist

Branch: main (snapshot from RC3 commit `34b8252c705b26e0b21729a256ef395bbb6750a3`).

This checklist separates confirmed user-reported functionality from source-level verification and optional edge-case hardening. Hardware results below are limited to Windows x64 and the transports explicitly tested.

## 1. Confirmed in the artifact-based manual test setup

The user reports that testing is performed on an application build assembled from a release artifact. The following are user-reported results, not claims of an automated hardware test.

| Device / transport | VID:PID | Result |
|---|---|---|
| Steam Controller over direct USB | 28DE:1302 | [x] End-to-end functional pass |
| Proteus Puck receiver | 28DE:1304 | [x] End-to-end functional pass |
| Nereid receiver (Steam Machine, Linux) | 28DE:1305 | Not testable — no Steam Machine available; remains unverified |

For both USB and Puck, the reported working set includes:

- [x] Ordinary controller controls.
- [x] Left and right touchpad input.
- [x] Gyroscope camera input.
- [x] Rear paddle input/actions.
- [x] General game rumble.
- [x] Discrete trackpad haptic effects.

Additional user-reported checks:

- [x] Unplug and reconnect the Steam Controller within the same game session.
- [x] Live switching between Flydigi Direwolf 2 (Bluetooth / XInput) and Steam Controller over direct USB without restarting the game.
- [x] Live switching between Flydigi Direwolf 2 (Bluetooth / XInput) and Steam Controller through Proteus Puck without restarting the game.
- [x] Flydigi Direwolf 2 remains functional as a non-Steam SDL controller; other SDL controller models are not implied.
- [x] The application build assembled from a release artifact is the test target; a duplicate development-build-versus-artifact smoke test is not required.

Firmware, exact tested artifact name/run, exact VODKA source commit and SDL3.dll SHA-256 have not yet been captured in the test record. Do not infer these values.

## 2. Source and automated verification

- [x] Windows checks passed for the exact Steam Controller source snapshot now on `main` (`34b8252c`): [Windows Checks #121](https://github.com/alex-p-nesterov/vodka/actions/runs/50339882081). This run executes `scripts/check.ps1`, packaging checks, the HLE input-mapper test suite and launcher checks.
- [x] Linux checks passed for the same source commit: [Linux Checks #35](https://github.com/alex-p-nesterov/vodka/actions/runs/50339882041). Both `launcher` and `native-launcher` jobs passed, including Linux profile tests after explicit HOME/XDG path isolation.
- [x] The two profile tests that initially failed under GitHub Linux HOME/XDG defaults were isolated to temporary data/cache directories in `launcher/src-tauri/src/profiles.rs`.
- [x] Produce and retain a Windows release artifact from the current `main` head (`e937cedb334911071ca933e26c8bb299beb0d050`): [Windows release build](https://github.com/alex-p-nesterov/vodka/actions/runs/50343931239). The artifact `vodka-windows-x64-e937cedb334911071ca933e26c8bb299beb0d050` was uploaded successfully.
- [ ] Review focused edge-case tests for mapper gates/math, timestamp handling, haptic event/report encoding, HID write failures and sensor/touchpad recovery helpers.
- [ ] Confirm there are no new compiler warnings/errors or unintended changes outside the intended Steam Controller scope.

A successful earlier Windows release build is documented in docs/development/windows-release.md, but it predates the final RC3 source snapshot. The current `main` head has its own successful Windows Checks, Linux Checks and Windows release build (all manually dispatched against `e937cedb`). The release workflow uploaded the Windows x64 artifact; its provenance is recorded in docs/development/windows-release.md.

## 3. Remaining edge-case coverage

These checks extend the confirmed baseline; they are not requests to repeat the USB/Puck functional test.

### A. Mapper and input edge cases

- [ ] Verify left-pad D-pad and both analog algorithms (hybrid / absolute), including dead-zone boundaries.
- [ ] Verify View-button fallback when the Steam left-pad mapper is disabled.
- [ ] Verify right-pad fresh baseline after touch-up/touch-down and camera delta clamping.
- [ ] Verify gyro activation gates, independent X/Y inversion, short intervals, timestamp regression and long-gap handling.
- [ ] Verify simultaneous combinations of all four paddle slots.
- [ ] Verify accelerometer shake actions and cooldown.
- [ ] Verify ordinary controls remain available when a sensor is absent/disabled.
- [ ] Exercise gyro watchdog recovery after a stalled sensor stream.
- [ ] Exercise touchpad read failure grace and full SDL gamepad reopen after sustained failures.

### B. Rumble and trackpad haptics edge cases

- [ ] Verify low-only, high-only, low+high and stop requests independently; Grip Rumble off; intensity values 0%, 50%, 100% and 200%.
- [ ] Verify rumble refresh/stop and no stuck output after mute, source-target handoff, disconnect or application exit.
- [ ] Verify left click/release and right movement ticks independently, including initial-contact/stationary-touch silence, movement threshold and cooldown.
- [ ] Verify trackpad intensity limits and the default 0x82 report bytes/selectors.
- [ ] Verify optional HIDAPI export/handle absence, failed write, retry and recovery.
- [ ] Confirm loss of trackpad HIDAPI output does not stop ordinary input or general rumble.
- [ ] Identify and record physical actuator response to the low/high SDL lanes; do not assume they mean left/right grips.

### C. Shared-controller and unavailable hardware

- [ ] Verify Auto mode does not double-send to host and native HID counterparts.
- [ ] Verify departed motor targets are stopped before replacement targets are used.
- [ ] Verify feedback-strength mute invalidates queued output and no stale rumble resumes after unmute.
- [ ] DualSense input/rumble/PadHaptics hardware validation is unavailable: no DualSense is present in the project hardware inventory.
- Nereid (28DE:1305) is the receiver built into Steam Machine, which runs Linux. No Steam Machine is available for this project, so physical Nereid validation cannot currently be performed. This is unavailable test hardware, not a failure.

## 4. Tested artifact provenance

The baseline hardware tests are already performed on a build assembled from a release artifact. Do not add a separate clean-machine install or repeat the same feature smoke test as a release blocker.

When available, append these metadata to the test record:

- GitHub Actions run URL and artifact name;
- source commit SHA used to build the tested artifact;
- SDL runtime version (3.4.20) and tested SDL3.dll SHA-256;
- controller/receiver model, VID:PID, firmware and transport;
- mapper, gyro, paddle and haptic settings used;
- test date, observed result and relevant log excerpt.

## 5. Release decision

The user-reported Windows x64 functional baseline is confirmed for direct USB and Proteus Puck, including all implemented input and output feature groups listed above. Live switching with Flydigi Direwolf 2 is confirmed through both transports, and reconnect within the same game session is reported working.

The current source CI baseline is green on the exact `main` commit (Windows Checks #121 and Linux Checks #35). Remaining work is targeted optional edge-case coverage. Do not describe Nereid or DualSense as failed: their hardware is unavailable for this project. Do not claim that every optional edge case has passed merely because the baseline functions work.
