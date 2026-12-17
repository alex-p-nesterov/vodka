# Steam Controller 1.0: runtime architecture and ownership

**Status snapshot:** 2026-12-17  
**Branch reviewed:** `release-candidate/steamcontroller-3`

This document describes the current Steam Controller 1.0 architecture. It is
not a proposal for a universal haptics router and does not add work to the
separate native PlayStation controller implementation.

## 1. Input path

The Steam Controller mapper runs inside the existing SDL3 gamepad polling
service:

1. SDL enumerates and opens a supported Triton controller.
2. VODKA matches VID/PID `28DE:1302`, `28DE:1304` or `28DE:1305`.
3. SDL provides buttons, axes, touchpads and enabled sensor data.
4. `gameinput/steam.rs` translates those samples into VODKA's existing pad
   state, relative camera movement and semantic haptic events.
5. The existing GameInput/pad path consumes the resulting virtual state.

The mapper is a translator, not a second gamepad-input backend. It does not
send right-pad camera movement to the Windows cursor.

## 2. Output paths

| Effect | Producer/translation | Transport and owner |
|---|---|---|
| General rumble `0x80` | GameInput low/high values and Steam-specific scaling | SDL rumble API on the SDL polling thread |
| Trackpad click/tick `0x82` | Semantic events from physical click and right-pad movement | Typed HID report through the SDL-owned HIDAPI output handle |
| Trigger-to-grip tone `0x83` | GameInput L2/R2 scalar values or supported native vibration state | Finite Triton tone report through the SDL-owned HIDAPI output handle |

The three output paths remain independent. They have different report
semantics, controls and stop behavior. The diagnostic encoders for other
short-report families are not launcher effects.

## 3. Trigger-state integration

The Steam trigger-tone consumer can read two existing sources:

- GameInput's independent left/right trigger-rumble channels.
- The current native PlayStation trigger-state accessor when its source is
  active. Steam maps vibration mode `0x26` to a grip-tone amplitude; unsupported
  resistance/weapon modes are not converted to vibration.

This is a one-way source integration for the Steam output path. It does not
merge the PlayStation and Triton encoders, transports, device lifecycles or
thread ownership. Changes to the native PlayStation source are outside the
Steam Controller 1.0 backlog.

## 4. Thread and lifecycle invariants

- The SDL polling thread owns SDL initialization, enumeration, sampling,
  SDL rumble calls and Triton HIDAPI output handles.
- GameInput callbacks update shared scalar state; they do not perform SDL or
  HIDAPI writes and do not wait for device I/O.
- A native handle is never moved to a new worker thread.
- Mute clears pending Steam trigger levels. Disconnect and teardown must stop
  future renewals and must not leave the output path active.
- Failed output writes must not disable ordinary input; eligible later
  opportunities may retry.
- A host-side write success is not evidence that the physical actuator
  responded.

## 5. 1.0 boundaries

- Supported runtime: Windows x64 and exactly SDL 3.4.20.
- Supported Steam IDs: USB `0x1302`, Puck `0x1304`, Nereid `0x1305`.
- Native Bluetooth PID `0x1303` and Linux are not claimed.
- Triton `0x83` provides grip-side haptic emulation, not adaptive trigger
  resistance.
- PCM streaming `0x86`/`0x88` is not implemented in this scope.
- No universal cross-controller haptics router is required for 1.0.

See [todo.md](todo.md) for physical acceptance evidence and optional
post-1.0 enhancements.
