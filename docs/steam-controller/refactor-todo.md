# Steam Controller refactor status

Scope: harden the Steam Controller (Triton) integration on branch `0.7.7/steamcontroller/refactor`.

This page tracks implementation and engineering validation. It deliberately separates deterministic fake-backend tests, real-SDL integration tests, CI and physical hardware reports. Passing one category does not establish the others.

## Implemented: SDL compatibility boundary

- [x] Ordinary SDL gamepad startup/input is not rejected solely because the SDL version differs from 3.4.20.
- [x] Steam-specific Triton features require SDL 3.4.20 or newer.
- [x] A Steam device detected below the minimum can retain ordinary SDL input while its extended Steam path is disabled with a diagnostic.
- [x] Unit coverage exercises the minimum-version gate and ordinary SDL mapping when the Steam extension is unavailable.

The version comparison is a minimum check (`version >= 3.4.20`), not an exact-version match. Keep the general SDL backend independent of the Steam-specific minimum.

## Implemented: SDL event ownership

- [x] Observe sensor updates with `SDL_AddEventWatch`.
- [x] Do not consume host events with `SDL_PeepEvents(SDL_GETEVENT)`.
- [x] Do not modify process-wide joystick/gamepad/event enablement.
- [x] Respect the host's existing `SDL_EVENT_GAMEPAD_SENSOR_UPDATE` enablement.
- [x] Fake observer/queue-contract coverage verifies that observing a sensor event does not consume it.
- [x] An ignored real-SDL integration test verifies that the event watch captures an injected sensor event while the host can still retrieve it from the SDL queue.

The real-SDL test requires `SDL3.dll` and is explicitly ignored in the ordinary unit-test suite. It must be run deliberately against the project-managed runtime; its presence in source is not evidence that it ran in every CI workflow.

## Implemented: HID haptics isolation

- [x] Keep the known/default 0x82 command report as the normal production path.
- [x] Gate experimental 0x81, 0x83, 0x84 and 0x85 report formats behind `LARP_STEAM_HAPTICS_EXPERIMENTAL=1`; the normal `LARP_STEAM_HAPTICS=1` opt-in is also required to use haptics.
- [x] Keep HIDAPI exports and the output handle optional.
- [x] Close failed output handles and retry missing/failed opens with a bounded 2-second backoff.
- [x] Keep ordinary SDL gamepad input independent of HIDAPI open/write failures.
- [x] Fake-HID tests cover missing exports, null path/open failures, short-write rejection, close/reopen behavior and retry gating.

Experimental report formats remain experimental. Fake report-encoding and transport tests do not establish physical actuator behavior or a stable public API.

## Implemented: fake lifecycle and recovery coverage

The fake backend now drives the production `Thread`/pad lifecycle paths rather than testing only isolated policy helpers. Coverage includes:

- [x] SDL gamepad open, removal, close and reconnect with fresh handles.
- [x] Lost SDL handle replacement and retention of a live pad when gamepad-list refresh fails.
- [x] Failed initial open suppression until device removal/reappearance.
- [x] Failed reopen backoff and recovery.
- [x] Sensor enable/disable/re-enable calls, unavailable/failed sensor handling and sensor re-arming on a replacement gamepad handle.
- [x] Gyro stall detection, failed re-enable and later recovery.
- [x] Touchpad read grace/release, persistent-failure reopen and sensor restoration.
- [x] Optional HID haptics failure/retry behavior without losing ordinary input.
- [x] Shutdown closes the SDL input and optional HID output handles exactly once, removes the event watch and calls SDL quit once.

These are deterministic fake-backend tests. They exercise the thread/pad lifecycle logic but do not emulate the SDL runtime, operating-system device enumeration, actual USB/Bluetooth transports or physical controller behavior.

## Remaining engineering validation

- [ ] Run the ignored real-SDL event-watch integration test explicitly against the project-managed SDL runtime in the Windows environment and retain the run evidence.
- [ ] Run/retain the current Windows CI check and release-build results for the latest source commit. CI verifies build/test behavior, not hardware behavior.
- [ ] Investigate any remaining lifecycle issues found by real SDL runtime testing; add real-runtime coverage where a fake backend cannot establish the contract.

## Hardware and platform status

| Device / platform | Current evidence |
|---|---|
| Steam Controller USB 28DE:1302, Windows x64 | User-reported working |
| Proteus Puck 28DE:1304, Windows x64 | User-reported working |
| Nereid 28DE:1305 | Unverified; no Steam Machine hardware available |
| Native Bluetooth 28DE:1303 | Deliberately excluded |
| Linux | Support not claimed |

Keep hardware observations explicitly attributed as user-reported until independently reproduced and recorded with source SHA, artifact identity, firmware and SDL runtime version/hash. Do not count CI or fake-backend tests as hardware validation.

## Upstream boundary

- Do not create or update an upstream PR without explicit approval.
- Do not push this branch or its commits to `skuza-oss/vodka`.
