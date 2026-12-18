# Steam Controller: SDL runtime and host-call contract — RC

**Branch:** `release-candidate/steamcontroller`  
**Primary implementation:** `crates/larp-hle/src/modules/gameinput/sdl.rs`.

This page describes the host runtime and the native calls made by the Steam Controller adapter. For the full per-call signature inventory and Triton report layouts, see [protocol.md](protocol.md).

**Manual status:** the user confirms that the Steam Controller starts and all implemented input/output functions work through the Proteus Puck receiver (28DE:1304) on Windows x64. USB is not covered by this Puck result. Nereid (28DE:1305) is the receiver built into Steam Machine, which runs Linux; no Steam Machine is available for this project's testing, so Nereid cannot currently be physically tested and remains unverified. A clean packaged-runtime check and lifecycle/failure edge cases remain separate acceptance items.

## 1. Runtime contract

- Platform scope: Windows x64.
- Required runtime: **exactly SDL 3.4.20**.
- Required DLL: `SDL3.dll`.
- Default location: beside the running executable.
- Override: `LARP_SDL_PATH`, which names the directory containing the DLL.
- Version query: `SDL_GetVersion() -> c_int`; any version other than the encoded 3.4.20 value is rejected before the gamepad service starts.

The loader binds SDL exports dynamically. Missing required input/polling exports fail source initialization. The additional HIDAPI exports are optional: their absence disables discrete Triton output but must not prevent ordinary gamepad input from starting.

The managed runtime package and its SHA-256 integrity pin are separate packaging concerns; this Steam mapper change does not replace that binary or weaken the normal integrity policy. A custom DLL supplied through `LARP_SDL_PATH` still has to satisfy the exact version gate and must be validated independently.

## 2. Bound SDL API families

The adapter binds the SDL 3.4 API entry points it uses for:

**Initialization/lifecycle:** `SDL_SetMainReady`, `SDL_SetHint`, `SDL_Init`, `SDL_Quit`, `SDL_GetError`, `SDL_free`.

**Event polling:** `SDL_SetJoystickEventsEnabled`, `SDL_SetGamepadEventsEnabled`, `SDL_SetEventEnabled`, `SDL_PeepEvents`, `SDL_UpdateGamepads`.

**Enumeration and identity:** `SDL_GetGamepads`, `SDL_OpenGamepad`, `SDL_CloseGamepad`, `SDL_GamepadConnected`, `SDL_GetGamepadName`, `SDL_GetGamepadVendorForID`, `SDL_GetGamepadProductForID`.

**Input sampling:** `SDL_GetGamepadButton`, `SDL_GetGamepadAxis`, `SDL_GetNumGamepadTouchpads`, `SDL_GetGamepadTouchpadFinger`.

**Sensors:** `SDL_GamepadHasSensor`, `SDL_SetGamepadSensorEnabled`.

**Ordinary rumble:** `SDL_RumbleGamepad`.

The exact Rust-side function pointer signatures, argument roles and conversions are catalogued in [protocol.md](protocol.md). The source uses explicit C ABI function pointer types and dynamic export lookup; these signatures must be rechecked whenever the SDL runtime is upgraded.

## 3. SDL ABI assumptions and sensor events

The adapter defines the SDL event structures locally. Compile-time checks pin the gamepad sensor event size to 48 bytes and the enclosing SDL event union to 128 bytes with 8-byte alignment. This prevents a mismatched declaration from silently corrupting the event buffer when SDL writes events into it.

Only `SDL_EVENT_GAMEPAD_SENSOR_UPDATE` is enabled for the mapper's sensor path. The queue drain is bounded to four batches of 64 events per poll. Samples are accepted only when:
- the event type is the expected sensor-update event;
- sensor is gyro or accelerometer;
- timestamp is nonzero;
- all three values are finite;
- timestamp is newer than the stored sample for that device/sensor.

The adapter keeps the newest sample per SDL joystick ID and sensor. It does not hand stale samples to the mapper. Sensor enablement is best effort and depends on both device capability and the return value of `SDL_SetGamepadSensorEnabled`.

## 4. Device and thread lifecycle

The SDL source has one owner thread. That thread:
1. initializes SDL and loads the dynamic API;
2. enumerates and opens gamepads;
3. matches supported Triton IDs using SDL VID/PID functions;
4. samples controls and enabled sensors;
5. runs the per-device Steam processor;
6. calls SDL rumble and writes optional raw-HID output;
7. closes both the optional output handle and gamepad on disconnect/teardown;
8. calls `SDL_Quit` from the same thread that initialized it.

The Steam processor itself is pure state translation. It has no SDL function pointers or native handles. The common GameInput poller receives the resulting snapshots through the existing source abstraction.

## 5. Raw HIDAPI output handle

The adapter looks up these optional SDL HIDAPI exports:

- `SDL_GetJoystickPathForID(id)` obtains the exact device path SDL associated with the live joystick.
- `SDL_hid_open_path(path)` opens a separate output handle.
- `SDL_hid_write(handle, report, length)` writes a typed short haptic report.
- `SDL_hid_close(handle)` closes the handle.

The ordinary SDL gamepad handle remains the input owner. The extra handle is used for output only, so the mapper does not create a second input reader that competes with SDL. Opening a haptic handle is conditional on both a supported Steam device and enabled trackpad haptics.

The output writer creates a byte vector from a closed set of report encoders. It does not pass arbitrary game-controlled report data to HIDAPI. A write failure logs one warning until output succeeds again; later eligible events may retry. The failure does not tear down the SDL pad or stop input. A successful return proves only that the host API accepted the bytes, not that an actuator responded.

## 6. SDL rumble call

General rumble uses:

```c
bool SDL_RumbleGamepad(SDL_Gamepad *gamepad,
                       Uint16 low_frequency_rumble,
                       Uint16 high_frequency_rumble,
                       Uint32 duration_ms);
```

The VODKA binding uses an opaque gamepad pointer, two `u16` motor levels, a `u32` duration and a `bool` return. The Steam settings layer gates/scales the two levels independently before the call. A nonzero request is issued for 2000 ms and refreshed after one second while still held. A zero request sends a stop with duration zero.

Do not infer that the low and high parameters are confirmed left/right grip outputs. Their physical mapping is still an explicit hardware-validation item.

## 7. GameInput and SDL ownership boundary

The GameInput callback and common rumble mailbox do not make SDL or HIDAPI calls. They publish motor values and route changes. The common output worker invokes the active source's rumble callback; the SDL source receives that request and performs the native call on the SDL owner thread.

Discrete trackpad haptic events follow a different path: the SDL polling thread runs the pure mapper, receives a semantic effect, encodes the Triton short report and writes it through the separate HIDAPI handle.

This split keeps:
- GameInput source selection and host/HID rumble routing in the shared wrapper;
- Steam mapping/state transitions in `steam.rs`;
- SDL API calls and native handle lifecycle in `sdl.rs`;
- native PlayStation haptic output in its separate implementation.

The Steam Controller output paths documented here are general SDL rumble and discrete trackpad effects.

## 8. Runtime change checklist

Before changing SDL or HIDAPI bindings:

1. Record the exact SDL release, source commit, Windows build provenance and DLL SHA-256.
2. Update the managed runtime package/integrity pin through the normal packaging process.
3. Review all declared function pointer signatures against the selected headers.
4. Recheck event structure sizes/alignment, event type constants, sensor timestamps, touchpad access and VID/PID calls.
5. Recheck HIDAPI path/handle behavior and report writes on each supported transport.
6. Run software tests and the complete Windows CI workflow.
7. The Proteus Puck has a user-reported end-to-end functional pass. Perform separate physical input/output tests on USB before claiming it is verified; record actual actuator response. Nereid is the Steam Machine Linux receiver and cannot currently be tested because no Steam Machine is available.

Do not weaken the version gate or integrity checks as a workaround for a mismatched runtime.

## 9. Final runtime smoke test

Run this against the extracted release ZIP or installed package, not only from the development checkout:

1. Confirm the bundled SDL3.dll reports exactly 3.4.20 and record its SHA-256.
2. Launch with the normal packaged configuration; verify discovery, buttons, axes, both touchpads, gyro and paddles.
3. Verify general rumble and discrete trackpad output separately.
4. Unplug and reconnect the controller; verify that input and haptics recover without restarting VODKA and without stale output.
5. Close the application while rumble/haptics have recently been active; confirm no output remains stuck.
6. Repeat with trackpad HIDAPI output unavailable, where practical, and confirm ordinary input and general rumble continue.

Do not change the SDL version gate or runtime integrity checks to make a local DLL load. Record the exact package, commit, SDL hash and test result in the release record.
