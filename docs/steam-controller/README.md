# Steam Controller (2026 / Triton) — RC implementation reference

**Branch:** `0.7.7/steamcontroller/refactor`  
**Status:** end-to-end Steam Controller functionality is user-confirmed working through direct USB and the Proteus Puck receiver on Windows x64.

This documentation covers the Steam Controller input mapper and output paths implemented in this branch. The user has confirmed that the controller starts and all implemented functions work through direct USB (28DE:1302) and the Proteus Puck receiver (28DE:1304) on Windows x64. The reported working set includes ordinary controls, both touchpads, gyro, rear paddles, general rumble and trackpad haptics. These are user-reported manual results, not independently reproduced validation. They do not establish Nereid-receiver acceptance: Nereid (28DE:1305) remains unverified.

The supported software envelope currently claimed by this project is Windows x64 with the tested USB and Proteus Puck transports. The Steam-specific Triton extension requires SDL **3.4.20 or newer**. Ordinary SDL gamepad input is not restricted to that minimum-version gate. Native Bluetooth PID 28DE:1303 is deliberately excluded. Linux support is not claimed.

## Documentation map

1. [Mapper and input behavior](mapper.md) — device identification, settings, input sampling, touchpads, gyro, accelerometer and paddles.
2. [Haptics and output transport](haptics.md) — general rumble, discrete trackpad effects, report layouts and acceptance checks.
3. [Device and protocol specification](protocol.md) — hardware IDs, exposed signals, SDL/HIDAPI calls and the subset of Triton reports used here.
4. [Code walkthrough](implementation.md) — source ownership, call flow, state transitions and common GameInput integration.
5. [SDL runtime compatibility](runtime.md) — runtime loading, minimum-version boundary, passive sensor-event observation, lifecycle and thread constraints.
6. [Shared controller wrapper](shared-haptics-architecture.md) — how host pads, native PlayStation pads and rumble requests are joined and routed.
7. [Release validation](todo.md) — confirmed functionality and remaining release checks.
8. [Refactor and regression status](refactor-todo.md) — implementation coverage and remaining engineering validation.

## Implemented functionality

| Area | RC implementation | Release note |
|---|---|---|
| Device discovery | VID/PID match for 28DE:1302, 28DE:1304 and 28DE:1305 | Native Bluetooth PID 28DE:1303 is excluded |
| Input | SDL buttons, six axes, two touchpads, capacitive contacts, gyro, accelerometer and four paddles | Steam extension requires SDL 3.4.20 or newer |
| Left touchpad | Click-gated 8-way D-pad or analog-stick emulation (hybrid/absolute) | Pad movement itself does not emit haptics |
| Right touchpad | Relative camera input accumulated by VODKA | Does not move the OS cursor |
| Motion | Gyro camera gates; optional accelerometer shake action | Sensor availability is device/runtime dependent |
| Rear paddles | Four independent button or gyro actions | Each slot can be configured independently |
| General rumble | GameInput low/high → common rumble path → SDL rumble API | Physical actuator mapping of low/high is not specified as left/right |
| Trackpad haptics | Left click/release and right movement ticks through Triton HIDAPI reports | Separate from general rumble; opt-in |

## Device and runtime support

| VID | PID | Device / transport | Status |
|---|---|---|---|
| 0x28DE | 0x1302 | Steam Controller over USB | User-reported working on Windows x64 |
| 0x28DE | 0x1304 | Proteus Puck receiver | User-reported working on Windows x64 |
| 0x28DE | 0x1305 | Nereid receiver (Steam Machine) | Unverified |
| 0x28DE | 0x1303 | Native Bluetooth | Deliberately excluded |

Linux support is not claimed. SDL is loaded from `LARP_SDL_PATH` (a directory containing `SDL3.dll`) or beside the executable. SDL 3.4.20 or newer is required only for the Steam-specific Triton extension; older SDL3 versions may still provide ordinary gamepad input. See [runtime.md](runtime.md).

## Output model at a glance

There are two independent Steam output paths:

- **General rumble:** the title's GameInput low/high motor values flow through the common VODKA rumble worker to the SDL source. For a Steam pad, the mapper gates and scales the values before the SDL rumble call.
- **Trackpad effects:** the mapper emits finite semantic events (left physical click/release and right-pad movement tick). The SDL polling thread encodes a supported Triton report and writes it through a separate HIDAPI output handle.

The USB and Proteus Puck hardware results above are user-reported. Keep the two paths distinct in diagnostics: ordinary GameInput rumble and discrete trackpad effects use separate output paths. The low/high channel names do not establish which physical actuator responds.

Experimental HID haptic report formats are not part of the stable/default path. They require the explicit `LARP_STEAM_HAPTICS_EXPERIMENTAL=1` opt-in in addition to the normal haptics opt-in; see [haptics.md](haptics.md).

## Verification status

- **Manual functional check:** USB (28DE:1302) and Proteus Puck (28DE:1304) are user-reported working on Windows x64 for the implemented input and output functions.
- **Unverified hardware:** Nereid (28DE:1305) has not been tested. Native Bluetooth (28DE:1303) is deliberately excluded. Linux support is not claimed.
- **Automated checks:** CI and fake-backend tests cover mapper behavior, event observation, transport helpers and simulated lifecycle transitions. They do not establish physical-device behavior or replace real-SDL/hardware integration.
- **Packaging:** hardware testing is reported to use a build assembled from a release artifact. Record exact artifact provenance and SDL runtime hash when available; do not describe an unrecorded build identity as verified.

Use [todo.md](todo.md) as the release gate. For the runtime contract and code-level call sequence, start with [runtime.md](runtime.md), [protocol.md](protocol.md) and [implementation.md](implementation.md).
