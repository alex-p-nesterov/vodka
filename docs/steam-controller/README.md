# Steam Controller support

This section documents VODKA's Steam Controller (Triton) integration: supported device identifiers, input mapping, SDL runtime behavior, haptics and the boundary with the shared GameInput implementation.

The documentation is organized by responsibility. It describes the implementation and its compatibility constraints; it is not a release checklist or a record of a particular branch, commit or CI run.

## Start here

| If you need to understand… | Read |
|---|---|
| Supported devices, settings and input behavior | [Mapper and configuration](mapper.md) |
| SDL loading, event observation and device lifecycle | [SDL runtime](runtime.md) |
| General rumble and trackpad effects | [Haptics](haptics.md) |
| Device identifiers, SDL calls and report layouts | [Protocol reference](protocol.md) |
| How the mapper fits into GameInput and output routing | [Shared architecture](shared-haptics-architecture.md) |
| Which source files own each responsibility | [Source map](implementation.md) |

## Scope and compatibility

The Steam-specific Triton extension matches these SDL-reported device identifiers:

| VID | PID | Device / transport | Current evidence |
|---|---|---|---|
| `0x28DE` | `0x1302` | Steam Controller over USB | User-reported working on Windows x64 |
| `0x28DE` | `0x1304` | Proteus Puck receiver | User-reported working on Windows x64 |
| `0x28DE` | `0x1305` | Nereid receiver | Unverified |
| `0x28DE` | `0x1303` | Native Bluetooth | Deliberately excluded |

The USB and Proteus Puck results are user-reported manual observations, not independently reproduced hardware validation. Nereid has not been tested. Linux support is not claimed.

The Steam-specific extension requires SDL **3.4.20 or newer**. The ordinary SDL gamepad path is not gated on that Steam-specific minimum. When the runtime is too old for the extension, ordinary SDL gamepad input can remain available while Steam-specific mapping and Triton output are unavailable. See [SDL runtime](runtime.md).

## Design overview

The mapper is part of VODKA's existing SDL gamepad source. It translates supported controller input into the existing GameInput pad state and camera-look deltas. It does not create a second gamepad backend.

There are two independent output paths:

- **General rumble** uses the ordinary SDL gamepad rumble API and the common GameInput low/high motor request.
- **Trackpad effects** are semantic events produced by the mapper and encoded as Triton reports by the SDL owner thread through an optional HIDAPI output handle.

Trackpad haptics are opt-in. Experimental report formats require the additional `LARP_STEAM_HAPTICS_EXPERIMENTAL=1` opt-in and are not a stable public interface.

## Evidence terminology

“User-reported working” describes manual results reported for a physical device. It is not interchangeable with CI success, fake-backend tests or a real-SDL integration test. Synthetic tests validate software behavior; they do not prove that a physical actuator responded.