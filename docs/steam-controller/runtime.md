# Steam Controller: SDL runtime and host-call contract

**Implementation:** `crates/larp-hle/src/modules/gameinput/sdl.rs`  
**Branch:** `0.7.7/steamcontroller/refactor`

This page describes the SDL runtime boundary and native calls used by the Steam Controller adapter. For the full per-call signature inventory and Triton report layouts, see [protocol.md](protocol.md).

**Manual status:** USB (28DE:1302) and Proteus Puck (28DE:1304) input/output functionality is user-reported working on Windows x64. These reports are hardware observations, not CI results. Nereid (28DE:1305) remains unverified; Bluetooth PID 28DE:1303 is deliberately excluded; Linux support is not claimed.

## 1. Runtime and version contract

- Platform scope currently claimed: Windows x64.
- Project-managed SDL runtime: the release pinned by `scripts/get-runtimes.ps1` (currently SDL 3.4.20).
- Required DLL: `SDL3.dll`.
- Default location: beside the running executable.
- Override: `LARP_SDL_PATH`, naming the directory containing the DLL.
- Version query: `SDL_GetVersion() -> c_int`.

The ordinary SDL gamepad backend is not gated on an exact SDL release. The Steam-specific Triton extension requires SDL **3.4.20 or newer**. If the runtime is older than that minimum, ordinary SDL gamepad input can remain available while Steam-specific touchpad/sensor interpretation and Triton functionality are disabled. Do not describe 3.4.20 as the only accepted version.

The loader binds SDL exports dynamically. Missing required input/lifecycle exports fail SDL source initialization. HIDAPI exports are optional: their absence disables the separate trackpad-haptics output path but must not prevent ordinary gamepad input from starting.

The managed runtime package and its SHA-256 integrity pin are separate packaging concerns. A custom DLL supplied through `LARP_SDL_PATH` must provide the required SDL3 API for ordinary input; the Steam-specific extension additionally requires the reported version to meet the 3.4.20 minimum. Custom runtimes still require independent validation.

## 2. Bound SDL API families

The adapter dynamically binds the SDL entry points it uses for:

**Initialization/lifecycle:** `SDL_SetMainReady`, `SDL_SetHint`, `SDL_Init`, `SDL_Quit`, `SDL_GetError`, `SDL_free`.

**Event observation:** `SDL_AddEventWatch`, `SDL_RemoveEventWatch`, `SDL_EventEnabled`, and the event polling functions used by the explicit integration test. The production sensor path does not drain the event queue.

**Enumeration and identity:** `SDL_GetGamepads`, `SDL_OpenGamepad`, `SDL_CloseGamepad`, `SDL_GamepadConnected`, `SDL_GetGamepadName`, `SDL_GetGamepadVendorForID`, `SDL_GetGamepadProductForID`.

**Input sampling:** `SDL_GetGamepadButton`, `SDL_GetGamepadAxis`, `SDL_GetNumGamepadTouchpads`, `SDL_GetGamepadTouchpadFinger`.

**Sensors:** `SDL_GamepadHasSensor`, `SDL_SetGamepadSensorEnabled`.

**Ordinary rumble:** `SDL_RumbleGamepad`.

**Optional HIDAPI output:** `SDL_GetJoystickPathForID`, `SDL_hid_open_path`, `SDL_hid_write`, `SDL_hid_close`.

The exact Rust-side function pointer signatures, argument roles and conversions are catalogued in [protocol.md](protocol.md). Recheck them whenever the SDL runtime is upgraded.

## 3. Sensor events: passive observation, not queue ownership

The adapter registers an SDL event watch with `SDL_AddEventWatch` to observe `SDL_EVENT_GAMEPAD_SENSOR_UPDATE` events. The callback records valid gyro/accelerometer samples for the mapper. It is an observer only:

- it does not remove events from the host queue;
- it does not call `SDL_PeepEvents(SDL_GETEVENT)` to drain sensor events;
- it does not change process-wide joystick/gamepad/event enablement;
- it does not enable sensor-update events on the host's behalf.

The host must already have enabled `SDL_EVENT_GAMEPAD_SENSOR_UPDATE` for sensor samples to be delivered. If the event is disabled, Steam gyro data is unavailable; the adapter must not change the host's event policy to force it on.

The local SDL event declarations are ABI-pinned: the gamepad sensor event is 48 bytes and the enclosing event union is 128 bytes with 8-byte alignment. This protects the callback's event-buffer interpretation against an accidental local layout change.

The observer accepts only the expected sensor-update event, gyro or accelerometer data, a nonzero timestamp and three finite values. Samples are retained in arrival order per SDL joystick ID and sensor. They are not reordered by sensor timestamp because a device/driver clock may reset. The gyro mapper validates timestamp progression, skips intervals below 3.5 ms, and re-baselines on gaps over 35 ms or timestamp regression. A watchdog attempts to re-enable a stalled gyro after 750 ms, with retries no more often than every 3 seconds. Sensor enablement itself remains best effort and depends on device capability and the return value of `SDL_SetGamepadSensorEnabled`.

## 4. Device and thread lifecycle

One owner thread initializes SDL, owns the SDL handles, polls pads, performs SDL input/output calls and shuts SDL down. The common GameInput-facing reader consumes snapshots; it does not call SDL directly.

The lifecycle is:

1. **Initialize:** load the SDL API, initialize the gamepad subsystem and install the passive sensor event watch when the Steam sensor path is requested and the host has enabled the relevant event.
2. **Discover:** enumerate SDL gamepad IDs and identify supported Steam devices using SDL vendor/product queries.
3. **Open input:** open an SDL gamepad handle. The SDL handle is the authoritative input transport.
4. **Configure Steam sensors:** when the Steam extension is enabled and a sensor is available, request gyro/accelerometer enablement and track whether SDL actually accepted it.
5. **Open optional haptics:** when trackpad haptics are opted in and the necessary HIDAPI exports/path are available, open a separate HIDAPI output handle. This handle is not a second input reader.
6. **Read and publish:** sample buttons, axes and touchpad contacts, consume sensor samples recorded by the event watch, run the Steam mapper and publish the resulting pad snapshot. Ordinary rumble is issued through SDL on the owner thread; discrete trackpad effects use the separate HIDAPI output handle.
7. **Recover:** on disconnect, close resources. If a live SDL handle is lost while the device remains listed, close it and attempt a fresh open. Touchpad read failures retain the last contact for at most 125 ms, then treat it as released; continuous failures for 2 seconds trigger a gamepad reopen, with a 5-second reopen backoff. Requested sensors are re-armed on the replacement handle. A stalled gyro is independently re-enabled with a 3-second retry interval. Missing/failed HID output is retried with a 2-second backoff and does not take down SDL input.
8. **Stop:** close each optional HID handle and SDL gamepad handle once, remove the event watch if installed, and call `SDL_Quit` on the same thread that initialized SDL.

A failed gamepad-list update does not by itself prove that an existing live pad disappeared; the implementation retains the live handle until enumeration can be trusted again. A refused initial open is not retried on every poll while the same device remains listed; removal clears that refusal so a later reappearance can be attempted.

## 5. Optional HIDAPI output handle

The SDL gamepad handle remains the input owner. The extra HIDAPI handle is opened only for supported Steam devices when trackpad haptics are enabled and is used for output only. This avoids creating a competing input reader.

The output writer emits reports from a closed set of encoders rather than forwarding arbitrary game-controlled report data. A failed write is logged and may be retried on a later eligible event; failure does not tear down the SDL pad or stop ordinary input. A successful host write means only that the API accepted the bytes, not that an actuator physically responded.

The known/default command report is the normal path. Experimental report formats are gated behind `LARP_STEAM_HAPTICS_EXPERIMENTAL=1`, in addition to the normal `LARP_STEAM_HAPTICS=1` opt-in. Do not describe experimental formats as a stable public API or as hardware-validated by fake-backend tests.

## 6. SDL rumble call

General rumble uses:

```c
bool SDL_RumbleGamepad(SDL_Gamepad *gamepad,
                       Uint16 low_frequency_rumble,
                       Uint16 high_frequency_rumble,
                       Uint32 duration_ms);
```

The VODKA binding uses an opaque gamepad pointer, two `u16` motor levels, a `u32` duration and a `bool` return. The Steam settings layer gates/scales the two levels independently before the call. A nonzero request is issued for 2000 ms and refreshed after one second while still held. A zero request sends a stop with duration zero.

Do not infer that the low and high parameters are confirmed left/right grip outputs. Their physical mapping remains a hardware-validation item.

## 7. GameInput and SDL ownership boundary

The GameInput callback and common rumble mailbox do not make SDL or HIDAPI calls. They publish motor values and route changes. The common output worker invokes the active source's rumble callback; the SDL source receives that request and performs the native call on the SDL owner thread.

Discrete trackpad haptic events follow a different path: the SDL polling thread runs the pure mapper, receives a semantic effect, encodes the Triton report and writes it through the separate HIDAPI handle.

This split keeps:
- GameInput source selection and host/HID rumble routing in the shared wrapper;
- Steam mapping/state transitions in `steam.rs`;
- SDL API calls and native handle lifecycle in `sdl.rs`;
- native PlayStation haptic output in its separate implementation.

## 8. Runtime change checklist

Before changing SDL or HIDAPI bindings:

1. Record the exact SDL release, source commit, Windows build provenance and DLL SHA-256.
2. Update the managed runtime package/integrity pin through the normal packaging process.
3. Review all declared function pointer signatures against the selected headers.
4. Recheck event structure sizes/alignment, event type constants, sensor timestamps, touchpad access and VID/PID calls.
5. Recheck HIDAPI path/handle behavior and report writes on each supported transport.
6. Run software tests and the complete Windows CI workflow.
7. Keep user-reported USB/Puck hardware results separate from CI evidence. Record actual actuator response and exact build/runtime details when available; Nereid remains unverified.

Do not add a process-wide SDL version gate. Keep the minimum-version check limited to the Steam-specific extension and retain the runtime download's SHA-256 integrity checks.

## 9. Artifact-based validation record

The user reports that USB/Puck functional tests are run against an application build assembled from a release artifact. Record the provenance of the tested build when available:

- GitHub Actions run URL and artifact name;
- source commit SHA used to build the artifact;
- SHA-256 of the tested SDL3.dll and its reported version;
- controller/receiver, VID:PID, transport and firmware;
- settings used and any relevant logs.

Do not treat CI or fake-backend tests as proof of physical actuator response. Do not create a duplicate development-build-versus-artifact smoke-test task solely to repeat the same reported baseline validation.
