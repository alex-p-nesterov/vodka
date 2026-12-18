# Steam Controller — RC release checklist

**Branch:** release-candidate/steamcontroller

This page records user-reported functional passes for direct USB and Proteus Puck separately from remaining release-quality acceptance work. These results do not imply Nereid acceptance or completion of every edge-case test.

## 1. Confirmed in the current manual setup — USB and Proteus Puck

The user reports that VODKA starts and all implemented Steam Controller functions are available through both direct USB and the Proteus Puck receiver on Windows x64.

- [x] Direct USB controller identified by the supported 28DE:1302 hardware ID — user-reported end-to-end functional pass.
- [x] Proteus Puck receiver identified by the supported 28DE:1304 hardware ID — user-reported end-to-end functional pass.
- [x] Ordinary controller controls.
- [x] Left and right touchpad input.
- [x] Gyroscope camera input.
- [x] Rear paddle input/actions.
- [x] General game rumble.
- [x] Discrete trackpad haptic effects.

For both transports, the reported working set includes all listed input and output functions. Firmware, SDL3.dll SHA-256 and exact VODKA build identity were not supplied. These are user-reported functional results, not substitutes for automated checks or edge-case testing.

The tested device/receiver, firmware, transport, SDL DLL hash and exact VODKA commit still need to be written into the release record.

## 2. Required before release

### A. Final source and automated checks

- [ ] Run the repository check script from a clean checkout: `.\scripts\check.ps1`.
- [ ] Run the complete Windows CI/test workflow against the exact final RC commit and retain the result.
- [ ] Confirm focused Steam mapper tests pass: D-pad/click gating, analog modes, camera deltas, gyro gates/timestamps, shake and paddles.
- [ ] Confirm haptics tests pass: event generation, intensity conversion, report encoders and HID write helper behaviour.
- [ ] Confirm shared GameInput tests pass: source selection, low/high rumble routing, target handoff and feedback mute.
- [ ] Confirm there are no compiler warnings/errors or unexpected changes outside the RC branch.

### B. Real-device input matrix

USB and Proteus Puck have separate user-reported functional passes. Nereid is listed for protocol completeness: it is the receiver built into Steam Machine (Linux). No Steam Machine is available for this project, so a physical Nereid test cannot currently be performed; this is an unavailable test environment, not a test failure.

| Device / transport | VID:PID | Result |
|---|---|---|
| Steam Controller over USB | 28DE:1302 | [x] User-reported end-to-end functional pass |
| Proteus Puck receiver | 28DE:1304 | [x] User-reported end-to-end functional pass |
| Nereid receiver (Steam Machine, Linux) | 28DE:1305 | Not testable — no Steam Machine available |

For each tested transport:

- [ ] Verify all ordinary buttons and six axes, including the View-button fallback when the Steam mapper is disabled.
- [ ] Verify left-pad D-pad mode, analog hybrid mode and analog absolute mode.
- [ ] Verify right-pad camera movement, including fresh baseline after touch-up/touch-down.
- [ ] Verify gyro activation from each configured gate, independent X/Y inversion and no large jump after a missed sensor interval.
- [ ] Verify all four paddle slots independently and in simultaneous combinations.
- [ ] Verify the accelerometer shake action when the sensor and action are enabled.
- [ ] Verify basic controls still work when a sensor is unavailable or disabled.
- [x] Unplug and reconnect the Steam Controller within the same game session — user-reported pass.
- [ ] Confirm a fresh mapper state after reconnect.

### C. Haptic and rumble acceptance

- [x] General rumble is available through direct USB and Puck in the reported functional tests.
- [ ] Verify low-only, high-only, low+high and stop requests independently; verify Grip Rumble off and intensity values 0%, 50%, 100% and 200%.
- [ ] Verify ordinary rumble refresh, stop latency and no stuck output after mute, target handoff, disconnect or application exit.
- [x] Trackpad haptic functionality is available through direct USB and Puck in the reported functional tests.
- [ ] Verify left click/release and right movement ticks independently, including initial-contact/stationary-touch silence, movement threshold and cooldown.
- [ ] Verify trackpad intensity limits and the default 0x82 report bytes/selectors.
- [ ] Verify optional HIDAPI export/handle absence, failed write, retry and recovery.
- [ ] Confirm that loss of trackpad HIDAPI output does not stop ordinary input or general rumble.
- [ ] Identify and record physical actuator response to the low/high SDL lanes; do not assume they mean left/right grips.

### D. Shared controller regressions

**User-reported manual check:** switching live between the XInput Flydigi Direwolf 2 over Bluetooth and the Steam Controller works without restarting the game. The Steam Controller was tested through both direct USB and the Proteus Puck receiver.

- [x] Live switching between Flydigi Direwolf 2 (Bluetooth / XInput) and Steam Controller over direct USB, without a game restart.
- [x] Live switching between Flydigi Direwolf 2 (Bluetooth / XInput) and Steam Controller through the Proteus Puck receiver, without a game restart.
- [x] Flydigi Direwolf 2 (Bluetooth / XInput) remains functional as a non-Steam SDL controller — user-reported pass; other SDL controller models are not implied.
- [ ] Verify native PlayStation input, rumble and PadHaptics remain independent of the Steam SDL/HIDAPI path — **not testable currently: no DualSense controller is available in the project hardware inventory.**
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

The current user report establishes that all implemented Steam Controller functions work through both direct USB and the Proteus Puck receiver. It does not close automated checks, haptic stop/failure cases, shared-controller regressions or the packaged-artifact smoke test. Nereid is the Steam Machine Linux receiver; no Steam Machine is available for testing, so that transport remains unverified and cannot currently be tested. Keep hardware claims limited to the two tested Windows x64 transports.
