# Steam Controller (2026 / Triton) — RC implementation reference

**Branch:** `release-candidate/steamcontroller`  
**Scope:** the Steam Controller input mapper and the output paths that are present in this RC branch.

This documentation is tied to the code in this branch, not to experimental work in other branches. In particular, **RC does not implement GameInput L2/R2 trigger-rumble emulation to grip motors or trackpads**. The old `LARP_STEAM_TRIGGER_HAPTICS` setting and its GameInput/SDL consumer were removed. The ordinary low/high rumble path and discrete trackpad haptics remain.

The supported software envelope is Windows x64, the Triton USB controller / supported receiver IDs below, and exactly SDL 3.4.20. A software encoder test or a successful host-side HID write is not evidence that a physical actuator responded.

## Documentation map

1. [Mapper and input behavior](mapper.md) — device identification, settings, input sampling, touchpads, gyro, accelerometer and paddles.
2. [Haptics and output transport](haptics.md) — what RC sends, report layouts, scaling, and explicit exclusions.
3. [Device and protocol specification](protocol.md) — hardware IDs, exposed signals, SDL/HIDAPI calls and the subset of Triton reports used here.
4. [Code walkthrough](implementation.md) — detailed source ownership, call flow, state transitions and common GameInput integration.
5. [SDL runtime compatibility](runtime.md) — runtime loading, ABI/API inventory, sensor-event handling and thread constraints.
6. [Shared controller wrapper](shared-haptics-architecture.md) — how host pads, native PlayStation pads and rumble requests are joined and routed.
7. [Remaining validation](todo.md) — outstanding software/hardware evidence and optional follow-up work.

## What is implemented

| Area | RC implementation | Boundary |
|---|---|---|
| Device discovery | VID/PID match for `28DE:1302`, `28DE:1304`, `28DE:1305` | Native Bluetooth PID `28DE:1303` is excluded |
| Input | SDL buttons, six axes, two touchpads, capacitive contacts, gyro, accelerometer and four paddles | Requires exact SDL 3.4.20 |
| Left touchpad | Click-gated 8-way D-pad or analog-stick emulation (hybrid/absolute) | Pad movement itself does not emit haptics |
| Right touchpad | Relative camera input accumulated by VODKA | Does not move the OS cursor |
| Motion | Gyro camera gates; optional accelerometer shake action | Sensor availability is device/runtime dependent |
| General rumble | GameInput low/high → common rumble path → SDL `SDL_RumbleGamepad`; Steam-specific scale and enable gate | Physical actuator mapping of low/high is not confirmed |
| Trackpad haptics | Discrete left click/release and sparse right movement tick events via Triton HIDAPI reports | Opt-in; physical output not accepted on all transports |
| Trigger rumble | Not present in this branch | No L2/R2→grip or L2/R2→trackpad emulation |
| Native PlayStation effects | Kept in their own HID/PadHaptics implementation | Not merged with the Steam transport |

## Device and runtime support

| VID | PID | Device / transport |
|---|---|---|
| `0x28DE` | `0x1302` | Steam Controller over USB |
| `0x28DE` | `0x1304` | Proteus Puck receiver |
| `0x28DE` | `0x1305` | Nereid receiver |

Bluetooth PID `0x1303` is not matched. Linux support is not claimed. SDL is loaded from `LARP_SDL_PATH` (a directory containing `SDL3.dll`) or beside the executable and is rejected unless `SDL_GetVersion` reports exactly 3.4.20. See [runtime.md](runtime.md).

## Output model at a glance

There are two Steam output paths and they are independent:

- **General rumble:** the title's GameInput low/high motor values flow through the common VODKA rumble worker to the SDL source. For a Steam pad, the mapper gates and scales the values before `SDL_RumbleGamepad`.
- **Trackpad effects:** the mapper emits finite semantic events (left physical click/release, right-pad movement tick). The SDL polling thread encodes one of the supported short Triton report families and writes it through a separate HIDAPI output handle.

The Steam code does not advertise or consume GameInput's independent L2/R2 rumble channels. RC does not implement adaptive-trigger resistance, controller-specific trigger programs, continuous PCM streaming (`0x86`/`0x88`) or any trigger-rumble substitution path.

## Verification boundary

Unit tests in the source cover mapper math, event selection, gain conversion, report layouts and transport helper behavior. This documentation update does not claim that the full suite was run or that USB/Puck/Nereid output was physically validated. Record the exact device, transport, firmware, SDL DLL/hash, report bytes and actuator observation before describing haptic hardware support as verified.

For the report field reference and code-level call sequence, start with [protocol.md](protocol.md) and [implementation.md](implementation.md).
