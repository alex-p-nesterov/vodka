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
| Alternate trackpad report encoders (`0x81`, `0x83`–`0x85`) | Optional pulse, LFO-tone, sweep and script reports | Not validated on USB/Puck/Nereid |

The 1.0 software paths exist, but no physical output acceptance run is
recorded in this documentation snapshot. Do not infer actuator behavior from
a passing encoder test or a successful host-side HID/SDL call.

## Shared rules and output ownership

The regular SDL rumble path and trackpad reports are independent output paths.
Steam Controller output calls and raw HIDAPI writes remain on the SDL polling
thread that owns the device handles.

Disconnect and teardown must not interrupt ordinary input. The exact physical
actuator corresponding to a software output lane must be established on
hardware before claiming independent motor support.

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
separate from SDL grip rumble.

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
other Triton report families. Optional alternate trackpad modes use `0x81`
pulse, `0x83` LFO tone, `0x84` sweep or `0x85` script reports. For trackpad
`0x83`, selectors remain 0 (left) and 1 (right); clicks use a 135 Hz, 90 ms
tone and ticks use a 190 Hz, 45 ms tone.

## General rumble and grip motors

General rumble uses SDL's `SDL_RumbleGamepad` low/high channels. VODKA applies
the configured Steam-specific scale before calling SDL.

The **Grip Rumble** switch and **Grip Rumble Intensity** control this path
independently of trackpad haptics. Grip Rumble
defaults to enabled and 100% scaling (effective only when the Steam mapper is
enabled). Turning it off sends zero low/high values for Steam Controller
devices.

The exact physical actuator routing of the low/high channels has not been
confirmed on USB/Puck/Nereid hardware. Treat the channels as the general
rumble path, not as verified independent left/right grip control.

## Troubleshooting

- **Trackpad haptics do nothing:** enable both **Steam Controller 2026** and
  **Steam Controller Trackpad Haptics**, then restart. Check for an unavailable
  output handle or a failed write. A successful write does not prove a
  physical effect.
- **General rumble is too strong or inactive:** check **Grip Rumble** and
  **Grip Rumble Intensity** independently of trackpad haptics.

## Evidence and release validation

Software tests cover trackpad event selection, intensity conversion and
report encoding. These are source-level test cases; this page does not claim
that the complete suite has passed.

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
