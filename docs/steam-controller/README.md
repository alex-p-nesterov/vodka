# Steam Controller (2026 / Triton) — 1.0

**Documentation snapshot:** 2026-12-17  
**Release baseline:** `Steam Controller 1.0`  
**Branch reviewed:** `release-candidate/steamcontroller-3`

This folder documents the Steam Controller 1.0 feature set in VODKA. Version
1.0 describes the implemented software scope and its supported runtime
envelope. It does **not** claim that every haptic output has been physically
validated on every supported transport.

## Documentation map

1. [Mapper and input behavior](mapper.md) — setup, supported transports,
   launcher settings, touchpads, gyro, paddles and troubleshooting.
2. [Haptics and output transport](haptics.md) — rumble, trackpad effects,
   trigger-to-grip tones, output ownership and evidence boundaries.
3. [Haptics implementation notes](haptics-diagnostics.md) — source routing,
   report translation and current implementation constraints.
4. [SDL runtime compatibility](runtime.md) — exact SDL 3.4.20 requirement,
   input mapping and raw-HID output transport.
5. [Runtime architecture](shared-haptics-architecture.md) — Steam-specific
   data paths, thread ownership and invariants.
6. [Remaining work](todo.md) — 1.0 hardware acceptance evidence and optional
   post-1.0 extensions.

## 1.0 compatibility envelope

The mapper runs inside VODKA's existing SDL3 gamepad polling service. It does
not use Steamworks or Steam Input as a runtime dependency and does not create
a second gamepad-input backend.

The supported configuration is Windows x64, USB or the supported Puck/Nereid
receiver IDs, and **exactly SDL 3.4.20**.

| VID | PID | Connection |
|---|---|---|
| `0x28DE` | `0x1302` | USB controller |
| `0x28DE` | `0x1304` | Proteus Puck receiver |
| `0x28DE` | `0x1305` | Nereid receiver |

Native Steam Controller Bluetooth PID `0x1303` is not enabled. Linux support
is not claimed. This does not disable ordinary Bluetooth XInput-compatible
controllers.

The SDL loader rejects any reported version other than 3.4.20 before starting
the gamepad service. The managed package and SHA-256 pin are unchanged. See
[runtime compatibility](runtime.md).

## 1.0 feature status

| Area | Software implementation | Physical evidence |
|---|---|---|
| Input mapping | Touchpads, left-pad D-pad/analog modes, right-pad camera, gyro gates, sticks, four paddles and shake action | USB/Puck input operation was reported in earlier project testing; this documentation pass did not repeat it |
| General rumble `0x80` | SDL low/high rumble path with Steam-specific scaling | Physical actuator mapping not recorded |
| Trackpad effects `0x82` | Semantic click/tick events, typed report encoding and HIDAPI output | Not physically validated on USB/Puck/Nereid |
| Trigger haptics `0x83` | Generic GameInput L2/R2 rumble channels translated to finite grip-side tones | Not physically validated on USB/Puck/Nereid |
| SDL runtime | Exact 3.4.20 gate; MISC3–MISC6 contacts; raw HIDAPI output for short haptic reports | Requires the pinned 3.4.20 runtime |

A passing unit test or successful SDL/HID write is not proof that a physical
actuator responded. Input and output evidence must be recorded separately.
See the [remaining work](todo.md) for the outstanding 1.0 acceptance record.

## 1.0 runtime model

- The SDL polling thread owns SDL initialization, enumeration, sampling,
  SDL rumble calls and Triton HIDAPI output handles.
- The Steam mapper translates SDL samples into VODKA's existing virtual pad
  state, camera deltas and typed haptic events.
- Input continues through VODKA's existing GameInput/pad path. Relative camera
  movement is accumulated by VODKA, not sent as OS cursor motion.
- General rumble, discrete trackpad effects and L2/R2-to-grip tones are
  separate output paths with distinct report semantics.
- L2/R2-to-grip tones consume generic GameInput rumble channels. They are an
  emulation through grip-side actuators, not adaptive trigger resistance, and
  do not inspect DualSense or other controller-specific trigger programs.

## Launcher settings

All Steam Controller mapper and haptic features are opt-in, except that
**Grip Rumble** defaults to enabled when the mapper is enabled. Each route
has an independent switch.

| Setting | Purpose | Default |
|---|---|---:|
| Steam Controller 2026 | Enables the Triton mapper | Off |
| Steam Controller Trackpad Haptics | Discrete trackpad click/tick feedback | Off |
| Steam Controller Trigger Haptics | L2/R2-to-grip tone route | Off |
| Grip Rumble | Normal SDL low/high rumble path | On (effective only with mapper enabled) |
| Grip Rumble Intensity | Scales low/high rumble channels | 100% |
| Trackpad Haptic Intensity | Scales click/tick effects; +50% is neutral | +50% |
| Accelerometer Shake Action | Maps a deliberate shake to an action or temporary gyro gate | Off |

The Trackpad Haptic Intensity range is -10% to +100% in 10% steps. Detailed
settings and mapping behavior are documented in [mapper.md](mapper.md) and
[haptics.md](haptics.md).

## 1.0 exclusions

Bluetooth PID `0x1303`, Linux, SDL versions other than 3.4.20, adaptive
trigger resistance and PCM streaming are outside the 1.0 feature set.
Optional enhancements are tracked in [todo.md](todo.md), not represented as
current support.
