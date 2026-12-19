# Steam Controller refactor TODO

Scope: harden the Steam Controller (Triton) integration on branch `0.7.7/steamcontroller/refactor`.
This checklist tracks source-level work separately from hardware validation. Do not treat CI as proof of physical-device behavior.

## P1 — SDL compatibility boundary

- [x] Do not reject SDL startup solely because its version is not exactly 3.4.20.
- [x] Keep ordinary SDL gamepad enumeration, buttons, axes and rumble available on other SDL versions.
- [x] Gate only the Triton-specific mapper, sensor/touchpad interpretation and raw HID haptics on the exact supported SDL version.
- [x] Emit a diagnostic when a Steam Controller is detected but its extended path is disabled by the SDL version.
- [x] Add unit coverage for the supported-version gate and for ordinary SDL mapping when the Steam extension is unavailable.
- [x] Run the Windows HLE test/check workflow against this branch and verify no warnings or regressions (run #125: 344 passed; full checks passed).

Implementation note: SDL 3.4.20 remains the only version accepted for the current Triton-specific mapping. A different version is not assumed compatible with the extended Steam path; it is simply no longer allowed to disable the general SDL backend.

## P2 — SDL event ownership and isolation

- [x] Audit process-wide SDL event enablement and queue ownership.
- [x] Avoid changing event state that can interfere with other SDL consumers in the same process.
- [x] Observe timestamped sensor updates with `SDL_AddEventWatch` instead of removing them from the host queue with `SDL_PeepEvents(SDL_GETEVENT)`.
- [x] Stop changing process-wide joystick/gamepad/event enablement; respect the host's current sensor-event enablement.
- [x] Add unit coverage for the passive sensor watcher callback.
- [x] Add a deterministic observer/host-queue contract test proving the callback records a sensor sample without consuming the queued event.
- [ ] Run an integration test against the supported SDL 3.4.20 runtime proving the host can retrieve sensor events after the event watch observes them.

Implementation note: the watcher is installed only when Steam Controller support is requested and the host has already enabled `SDL_EVENT_GAMEPAD_SENSOR_UPDATE`. It never vetoes or consumes events. When the host has disabled sensor updates, Steam gyro data is unavailable and the module logs a warning rather than changing the host's event policy.

## P2 — HID haptics safety and validation

- [x] Keep the known/default 0x82 command report as the production path until other report formats are verified on hardware.
- [x] Gate experimental 0x81, 0x83, 0x84 and 0x85 report formats behind `LARP_STEAM_HAPTICS_EXPERIMENTAL=1`; `LARP_STEAM_HAPTIC_REPORT` alone cannot select them.
- [x] Close failed HID output handles and retry failed/missing opens with a bounded 2-second backoff; ordinary SDL gamepad input stays on its independent handle.
- [x] Cover short-write rejection and retry-backoff gating with unit tests.
- [x] Add fake-HID tests for each missing export, null path/open failures, short-write rejection, close and reopen behavior.
- [ ] Record physical actuator behavior and the exact device/firmware/transport used.

Implementation note: experimental reports still require the separate `LARP_STEAM_HAPTICS=1` opt-in. The experimental switch only chooses the report encoder; it does not enable haptics by itself. Fake-HID tests exercise the optional transport boundary; full SDL pad lifecycle/recovery coverage remains a separate outstanding item below.

## Current backend test seam

- Sensor setup/re-arm and HID output now share narrow `SensorBackend` and `HapticsBackend` contracts between production SDL calls and deterministic fake-backend tests. Coverage verifies sensor enable/disable/re-enable, replacement-handle setup, unavailable/failed sensors, HID short-write failure, output-handle close/reopen, and ordinary input independence.
- Production `Thread::plug`, `Thread::read`, and gamepad recovery use these helpers. The fake tests exercise the exact backend helpers used by those paths, but do not yet instantiate a complete fake `Thread`/`Pad` or SDL event queue. The full end-to-end gamepad/HID lifecycle and real SDL 3.4.20 event-queue integration items below remain open.

## P2 — Lifecycle and recovery tests

- [ ] Cover SDL gamepad open/close and reconnect lifecycle with a fake SDL API, including handle ownership and close counts.
  - [x] Extract and test the lifecycle decisions for a live handle, removal, lost handle, reopen backoff and successful return to the live state.
  - [x] Add fake SDL lifecycle coverage for open/close ownership, reconnect, failed reopen/backoff and lost handles.
- [ ] Cover HID handle close/reopen and failures without losing ordinary controller input with an end-to-end fake SDL/HID lifecycle test.
- [x] Cover sensor watchdog behavior across timestamp regression, stalls and retry backoff at the state-machine level.
- [ ] Exercise sensor disable/re-enable calls through a fake SDL API integrated with the pad lifecycle.
- [x] Cover touchpad grace, release, persistent failure and recovery alongside sensor watchdog transitions.
- [ ] Exercise full gamepad reopen and sensor re-enable through a fake SDL API integrated with the pad lifecycle.
- [x] Verify ordinary SDL button/axis mapping remains available when Steam-specific features and the optional HID transport are unavailable.
- [ ] Add an end-to-end fake SDL/HID pad test proving ordinary input remains live while HID haptics open/write/recovery fails.

## P3 — Cleanup and documentation

- [x] Normalize formatting in `haptics.rs`, especially `set_live_mode`.
- [ ] Keep hardware-reported results clearly separated from automated CI evidence.
- [ ] Record exact source SHA, SDL runtime version and SDL3.dll SHA-256 for future artifact-based hardware sessions.

## Upstream boundary

- [ ] Do not create or update an upstream PR without explicit approval.
- [ ] Do not push this branch or its commits to `skuza-oss/vodka`.
