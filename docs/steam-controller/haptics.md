# Steam Controller (2026 / Triton): haptics and output — 1.0

**Status snapshot:** 2026-12-17  
**Release baseline:** `Steam Controller 1.0`  
**Branch reviewed:** `release-candidate/steamcontroller-3`

This is the canonical reference for Steam Controller output paths. It
separates software implementation, protocol assumptions, automated test
coverage and physical-device evidence. Report layouts described here are
based partly on community reverse engineering; they are not an official Valve
application specification.

## 1.0 implementation status

| Output | Software implementation | Physical-device evidence |
|---|---|---|
| General rumble (`0x80`) | SDL low/high rumble with Steam-specific scaling | Exact physical actuator mapping not recorded |
| Trackpad effects (`0x82`) | Semantic click/tick events, typed report encoding, optional HIDAPI output and intensity | Not validated on USB/Puck/Nereid |
| L2/R2-to-grip tone (`0x83`) | Generic GameInput L2/R2 rumble channels translated to finite grip-side tones | Not validated on USB/Puck/Nereid |
| Diagnostic report encoders (`0x81`, `0x84`, `0x85`) | Typed diagnostic encoders; not exposed as ordinary launcher effects | No physical acceptance claimed |

The 1.0 software paths exist, but no physical output acceptance run is
recorded in this documentation snapshot. Do not infer actuator behavior from
a passing encoder test or a successful host-side HID/SDL call.

## Shared rules and output ownership

The regular SDL rumble path, trackpad reports and trigger tones are independent
output paths. Steam Controller output calls and raw HIDAPI writes remain on
the SDL polling thread that owns the device handles.

The global feedback gate can clear pending trigger levels. Disconnect, stop
and teardown must not leave renewed trigger tones active. A failed write must
not interrupt ordinary input. The exact physical actuator corresponding to a
software output lane must be established on hardware before claiming
independent motor support.

## Trackpad haptics

Trackpad haptics generate sparse semantic events, not continuous rumble:

| Input transition | Effect | Baseline gain |
|---|---|---:|
| Left-pad physical click pressed | Click | -14 dB |
| Left-pad physical click released | Click | -14 dB |
| D-pad sector changes while clicked | None | — |
| Left analog pad moves | None | — |
| Right camera pad moves | Sparse tick | Rate-limited |
| Initial contact without movement | None | — |
| Stationary finger | None | — |

The left pad emits haptics only on physical click/release; left-pad movement
and D-pad sector changes are silent. The right pad emits sparse movement ticks
during camera control, rate-limited to one per 16 input updates. Movements
inside the cooldown are discarded, not queued.

The **Steam Controller Trackpad Haptics** switch controls the global path.
The diagnostic `LARP_STEAM_LEFT_HAPTICS=0` flag can disable left click/release
feedback, while `LARP_STEAM_RIGHT_HAPTICS=0` disables right-pad movement
ticks.

**Trackpad Haptic Intensity** uses +50% as its neutral point. The selectable
range is -10% to +100% in 10% steps (0.4x to 1.5x baseline amplitude). It is
separate from SDL grip rumble and trigger-tone output.

### Trackpad output transport

Trackpad effects are written through a separate output-only HIDAPI handle
opened from the SDL joystick path. The default command report is `0x82`:

| Field | Value |
|---|---|
| Report ID | `0x82` |
| Trackpad selector | `0x00` left, `0x01` right |
| Command | `0x01` tick, `0x02` click |
| Gain | Signed dB value, clamped to the mapper's protocol range |

The `0x82` trackpad selector is zero-based. Do not reuse the side table from
other Triton report families. The `0x83` tone report uses grip-side values
3/4, not the trackpad selectors.

## General rumble and grip motors

General rumble uses SDL's `SDL_RumbleGamepad` low/high channels. VODKA applies
the configured Steam-specific scale before calling SDL.

The **Grip Rumble** switch and **Grip Rumble Intensity** control this path
independently of trackpad haptics and trigger-to-grip tones. Grip Rumble
defaults to enabled and 100% scaling (effective only when the Steam mapper is
enabled). Turning it off sends zero low/high values for Steam Controller
devices.

The exact physical actuator routing of the low/high channels has not been
confirmed on USB/Puck/Nereid hardware. Treat the channels as the general
rumble path, not as verified independent left/right grip control.

## L2/R2-to-grip haptics

The **Steam Controller Trigger Haptics** switch enables a controller-agnostic
Triton grip-tone route. It consumes only GameInput's independent left/right
trigger-rumble channels from
`SetRumble(low, high, leftTrigger, rightTrigger)`.

The data flow is intentionally simple:

- `gameinput.rs::set_rumble` stores the L2/R2 scalar values in shared Steam
  state, regardless of which physical controller is connected.
- `steam.rs::trigger_rumble_levels` returns the latest finite, clamped values
  (or zero when feedback is muted).
- `sdl.rs::Thread::trigger_haptics` sends the values as Triton `0x83` tone
  reports on the SDL polling thread.

No PlayStation trigger accessor, DualSense payload decoder, or controller-
specific trigger mode is part of this path. Resistance, weapon, vibration
frequency and per-zone semantics are not interpreted; the generic GameInput
scalar values are used as-is.

Triton receives a fixed 185 Hz carrier, 250 ms finite duration and the
following side mapping:

| Field | Value |
|---|---|
| Report ID | `0x83` |
| Side | 3 left grip, 4 right grip |
| Gain | Generic L2/R2 scalar level mapped to -23..0 dB |
| Carrier | 185 Hz fixed |
| Duration | 250 ms |

Active tones are renewed every 150 ms. A changed gain can be sent after a
30 ms minimum gap. Once a channel reaches zero, VODKA stops renewing it and
the finite firmware tone expires naturally (up to a 250 ms release tail).
A failed write is retried on a later eligible renewal/update opportunity.
Writes remain on the SDL owner thread.

This is generic L2/R2-to-grip haptic emulation, not adaptive-trigger
resistance and not a motor physically mounted inside either trigger. It does
not reproduce trigger travel, breakpoints or resistance curves. A successful
HID write only confirms host-side acceptance; the physical effect still
requires hardware validation.

## Troubleshooting

- **Trackpad haptics do nothing:** enable both **Steam Controller 2026** and
  **Steam Controller Trackpad Haptics**, then restart. Check for an unavailable
  output handle or a failed write. A successful write does not prove a
  physical effect.
- **No trigger tones:** enable **Steam Controller 2026** and
  **Steam Controller Trigger Haptics**, then restart. Confirm the launch-time
  GameInput L2/R2 capability is available and the raw HID output handle opened.
  The route uses the generic GameInput L2/R2 channels and has no dependency on
  a PlayStation or DualSense trigger hook.
- **General rumble is too strong or inactive:** check **Grip Rumble** and
  **Grip Rumble Intensity** independently of the trackpad/trigger switches.

## Evidence and release validation

Software tests cover event selection, intensity conversion, generic L2/R2
scalar gain mapping, per-side report encoding, invalid-side/zero-level rejection,
renewal cadence, gain-change minimum gap and fixed report bytes. These are
source-level test cases; this page does not claim that the complete suite has
passed.

No physical output test is recorded for this branch in this documentation
snapshot. The Actions API query for this branch returned no workflow runs on
2026-12-17; check the current Actions page before release. The detailed
hardware acceptance work is in [todo.md](todo.md).

## Protocol references

The report layouts and side mapping are community reverse-engineering
material, not official Valve specifications:

- [SDL 3.4.20 release](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.20)
- [SDL Gamepad API](https://wiki.libsdl.org/SDL3/CategoryGamepad)
- [SDL HIDAPI](https://wiki.libsdl.org/SDL3/CategoryHIDAPI)
- [PadForge: Steam Controller haptics internals](https://padforge.org/docs/reference/steam-controller-haptics-internals/)
- [OpenPuck protocol](https://github.com/safijari/openpuck/blob/main/docs/PROTOCOL.md)
- [SC2 research haptics protocol](https://github.com/CouchTurtle/sc2-research/blob/main/docs/HAPTICS.md)
