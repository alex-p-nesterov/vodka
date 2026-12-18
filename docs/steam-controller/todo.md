# Steam Controller — RC release checklist

**Branch:** release-candidate/steamcontroller

This page separates functionality already reported working in the current manual setup from the remaining work required for a release-quality acceptance record. A check mark in the first section reflects the current user-reported smoke test; it does not mean every transport or every test permutation has passed.

## 1. Confirmed in the current manual setup

- [x] Gyroscope camera input works.
- [x] Left and right touchpad input works.
- [x] Rear paddle input/actions work.
- [x] Haptic feedback works in the tested setup.

The tested device/receiver, firmware, transport, SDL DLL hash and exact VODKA commit still need to be written into the release record. Do not extrapolate this single functional report to every supported USB/receiver transport.

## 2. Required before release

### A. Final source and automated checks

- [ ] Run the repository check script from a clean checkout: `.\scripts\check.ps1`.
- [ ] Run the complete Windows CI/test workflow against the exact final RC commit and retain the result.
- [ ] Confirm focused Steam mapper tests pass: D-pad/click gating, analog modes, camera deltas, gyro gates/timestamps, shake and paddles.
- [ ] Confirm haptics tests pass: event generation, intensity conversion, report encoders and HID write helper behaviour.
- [ ] Confirm shared GameInput tests pass: source selection, low/high rumble routing, target handoff and feedback mute.
- [ ] Confirm there are no compiler warnings/errors or unexpected changes outside the RC branch.

### B. Real-device input matrix

For every transport that will be advertised as supported, record a separate pass/fail result:

| Device / transport | VID:PID | Result |
|---|---|---|
| Steam Controller over USB | 28DE:1302 | [ ] |
| Proteus Puck receiver | 28DE:1304 | [ ] |
| Nereid receiver | 28DE:1305 | [ ] |

For each tested transport:

- [ ] Verify all ordinary buttons and six axes, including the View-button fallback when the Steam mapper is disabled.
- [ ] Verify left-pad D-pad mode, analog hybrid mode and analog absolute mode.
- [ ] Verify right-pad camera movement, including fresh baseline after touch-up/touch-down.
- [ ] Verify gyro activation from each configured gate, independent X/Y inversion and no large jump after a missed sensor interval.
- [ ] Verify all four paddle slots independently and in simultaneous combinations.
- [ ] Verify the accelerometer shake action when the sensor and action are enabled.
- [ ] Verify basic controls still work when a sensor is unavailable or disabled.
- [ ] Verify unplug/reconnect, sleep/wake where applicable, and a fresh mapper state after reconnect.

### C. Haptic and rumble acceptance

- [ ] Verify GameInput low-only, high-only, low+high and stop requests independently.
- [ ] Verify Grip Rumble off sends stop/zero and intensity values 0%, 50%, 100% and 200%.
- [ ] Verify ordinary rumble refresh, stop latency and no stuck output after mute, target handoff, disconnect or application exit.
- [ ] Verify left trackpad click and release independently.
- [ ] Verify right trackpad movement tick, initial-contact silence, stationary-touch silence, movement threshold and cooldown.
- [ ] Verify trackpad intensity limits and the default 0x82 report bytes/selectors.
- [ ] Verify optional HIDAPI export/handle absence, failed write, retry and recovery.
- [ ] Confirm that loss of trackpad HIDAPI output does not stop ordinary input or general rumble.
- [ ] Identify and record physical actuator response to the low/high SDL lanes; do not assume they mean left/right grips.

### D. Shared controller regressions

- [ ] Verify ordinary non-Steam SDL controllers are unaffected.
- [ ] Verify native PlayStation input, rumble and PadHaptics remain independent of the Steam SDL/HIDAPI path.
- [ ] Verify Auto mode does not double-send to host and native HID counterparts.
- [ ] Verify departed motor targets are stopped before replacement targets are used.
- [ ] Verify feedback-strength mute invalidates queued output and no stale rumble resumes after unmute.

### E. Release artifact

- [ ] Build the clean package with `.\scripts\build-release.ps1`.
- [ ] Test the extracted ZIP or installer on a clean Windows x64 environment, outside the source checkout.
- [ ] Confirm the packaged SDL runtime is exactly 3.4.20 and record SDL3.dll SHA-256.
- [ ] Confirm launcher settings persist and are projected to the game process after a fresh launch.
- [ ] Smoke-test gyro, touchpads, paddles, general rumble and trackpad effects using the packaged artifact.
- [ ] Verify release checksums and ensure the published source corresponds to the exact binary commit.

## 3. Release record

For each hardware result, record:

- VODKA commit SHA and build artifact name;
- controller/receiver model, VID:PID, firmware and transport;
- Windows build and SDL 3.4.20 DLL SHA-256;
- settings used (Steam mapper, gyro gates, paddle assignments and haptic toggles);
- test case, pass/fail, observed behaviour and relevant log excerpt;
- whether the check used a development build or the extracted release artifact.

## 4. Release decision

The current manual report establishes that the core feature set works in one test setup. The RC should be treated as release-ready only after the final-commit automated checks, advertised transport matrix, haptic stop/failure cases, shared-controller regressions and packaged-artifact smoke test have recorded results. If a transport is not tested, either test it before release or narrow the published support statement.
