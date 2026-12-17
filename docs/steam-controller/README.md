# Steam Controller (2026 / Triton)

**Canonical documentation set**  
**Status snapshot:** 2026-12-17  
**Release candidate:** `release-candidate/steamcontroller-3`

This folder is the single documentation home for VODKA's experimental
Windows-first mapper for Valve's 2026 Steam Controller (Triton). Use this
page as the entry point; topic pages below contain the detailed reference.
The status distinguishes implemented software paths from behavior confirmed
on physical hardware.

## Contents

1. [Mapper, setup and input behavior](mapper.md) — supported transports,
   launcher settings, SDL input architecture, touchpads, gyro, paddles and
   mapper troubleshooting.
2. [Haptics and output transport](haptics.md) — current feature matrix,
   general rumble, trackpad effects, trigger-to-grip emulation,
   software evidence and physical validation checklist.
3. [Haptics implementation and code review](haptics-diagnostics.md) — trigger-source routing, code-level limitations and remaining validation work.
4. [SDL runtime compatibility](runtime.md) — exact SDL 3.4.20 runtime
   requirement, input mapping, raw-HID output transport and runtime integrity.
5. [Shared controller haptics architecture](shared-haptics-architecture.md) —
   common effect routing across DualSense and Steam Controller, per-device
   backends and migration invariants.

## Scope and compatibility

The mapper runs inside VODKA's existing SDL3 gamepad polling service. It does
not use Steamworks or Steam Input as a runtime dependency and does not create
a second gamepad-input backend. Standard XInput, DualSense and non-Triton SDL
paths remain separate.

The currently matched Triton hardware IDs are:

| VID | PID | Connection |
|---|---|---|
| `0x28DE` | `0x1302` | USB controller |
| `0x28DE` | `0x1304` | Proteus Puck receiver |
| `0x28DE` | `0x1305` | Nereid receiver |

Native Steam Controller Bluetooth PID `0x1303` is not enabled. Linux support
is not claimed. This does not disable ordinary Bluetooth XInput-compatible
controllers.

The supported SDL runtime is **exactly 3.4.20**. The SDL loader rejects any
other reported version, including 3.6.0+, before starting the gamepad service.
The managed package and SHA-256 pin remain unchanged. See
[runtime compatibility](runtime.md).

## Current feature status

| Area | Software state | Physical evidence |
|---|---|---|
| Input mapping | Implemented: touchpads, gyro gates, sticks and four paddles | USB/Puck input operation was reported in earlier project testing; not repeated in this documentation pass |
| General rumble `0x80` | Existing SDL low/high rumble path | Exact physical actuator mapping unverified |
| Trackpad effects `0x82` | Semantic click/tick events and typed report path | Not validated on USB/Puck |
| Trigger haptics `0x83` | GameInput L2/R2 plus native DualSense vibration programs (`0x26`) mapped to finite grip-side tones; resistance modes are not emulated | Translation and report tests added; not validated on USB/Puck |
| SDL runtime | Exact 3.4.20 version gate; MISC3–MISC6 contact mapping and raw HIDAPI haptics | Requires the pinned 3.4.20 runtime |

Do not treat a successful SDL/HID write, encoder test or CI unit test as proof
that a physical actuator responded. Output support remains experimental until
the corresponding USB and Puck tests are recorded separately.

## Shared runtime model

- The SDL polling thread owns SDL initialization, enumeration, sampling,
  SDL rumble calls and Triton HIDAPI output handles.
- The Steam mapper is a state translator: it converts SDL samples into
  VODKA's existing virtual pad state, camera deltas and typed haptic events.
- Input continues through VODKA's existing GameInput/pad path. Relative camera
  movement is accumulated by VODKA, not sent as OS cursor motion.
- Continuous game rumble, discrete trackpad events and trigger-tone emulation
  use separate output paths. Steam trigger output can consume both scalar
  GameInput trigger rumble and native PlayStation vibration state; the
  translation remains backend-specific.

## Launcher settings

All Steam Controller features are opt-in. The mapper and each haptics route
have independent switches; enabling one does not enable the others.

| Setting | Purpose | Default |
|---|---|---:|
| Steam Controller 2026 | Enables the Triton mapper | Off |
| Steam Controller Trackpad Haptics | Discrete trackpad click/tick feedback | Off |
| Steam Controller Trigger Haptics | Routes GameInput L2/R2 values and supported native PlayStation vibration effects to corresponding grip actuators | Off |
| Grip Rumble | Enables the normal SDL low/high rumble path for Triton | On (effective only with mapper enabled) |
| Grip Rumble Intensity | Scales the low/high rumble channels | 100% |
| Accelerometer Shake Action | Maps a deliberate shake to a gamepad action or temporary gyro gate | Off |

Trackpad Haptic Intensity defaults to +50% (neutral). The selectable range
remains -10% to +100% in 10% steps. Detailed mapping behavior, gyro activation
gates and diagnostic runtime options are documented in [mapper.md](mapper.md)
and [haptics.md](haptics.md).

## Evidence and update policy

The [haptics page](haptics.md) is the source of truth for output parameters,
current physical-validation status, CI evidence and release gates. The
[runtime page](runtime.md) is the source of truth for SDL compatibility.
Avoid repeating detailed report layouts or test snapshots in this overview;
link to the canonical topic page instead.

When implementation or settings change, update this overview's feature table
and the relevant topic page in the same change. Record software tests and
physical observations separately, including controller PID, transport,
firmware, SDL version/hash and the actual actuator observed.
