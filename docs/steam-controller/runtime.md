# Steam Controller (2026): SDL runtime and compatibility

**Status snapshot:** 2026-12-17  
**Development branch:** `feature/dualsense-steam-pcm-bridge`

This page is the single reference for SDL-version-dependent input mapping,
short-effect transport and runtime integrity. It consolidates the earlier SDL
runtime options note and SDL 3.6.0 validation note.

See the [documentation home](README.md), [mapper and input guide](mapper.md)
and [haptics/output reference](haptics.md).

## Decision summary

- Keep the managed/default SDL package at **3.4.20**. Its DLL and SHA-256 pin
  are unchanged by this feature branch.
- Do not silently substitute SDL 3.4.22, an SDL development build or a
  locally compiled DLL. A runtime change requires provenance, ABI checks,
  an exact hash and regression tests.
- The code has optional runtime bindings for SDL 3.6.0+ capabilities. It uses
  them only when the reported version and required exports are present.
- SDL 3.6.0+ can carry supported short Triton effects `0x81`–`0x85`
  through `SDL_SendGamepadEffect`; it does not add Triton PCM reports
  `0x86`/`0x88`.
- Trigger tones `0x83` and PCM remain VODKA-owned raw-HIDAPI paths on both
  runtime paths.

## Runtime capability matrix

| Capability | Bundled SDL 3.4.20 path | Optional SDL 3.6.0+ path |
|---|---|---|
| Gamepad enumeration, axes/buttons and touchpads | SDL Gamepad API | SDL Gamepad API |
| Stick/grip capacitive contacts | MISC3–MISC6 fallback | Public Capsense API |
| Digital trigger clicks | Not split out by the newer mapping | MISC3/MISC4 |
| Gyro and accelerometer sensor events | SDL sensor API | SDL sensor API |
| General rumble `0x80` | `SDL_RumbleGamepad` | `SDL_RumbleGamepad` |
| Short trackpad reports `0x81`–`0x85` | Raw HIDAPI output handle | `SDL_SendGamepadEffect` when version/export checks pass |
| Trigger tone report `0x83` (grip sides 3/4) | Raw HIDAPI output handle | Raw HIDAPI output handle |
| PCM `0x86`/`0x88` | Raw HIDAPI output handle | Raw HIDAPI output handle |

The `SDL_SendGamepadEffect` symbol exists in older SDL versions too.
VODKA therefore does not select the short-report path by symbol presence
alone: it also checks that the reported runtime version is at least 3.6.0.
The optional Capsense exports are checked separately.

## Input mapping differences

| Signal | SDL 3.4.x fallback | SDL 3.6.0+ path |
|---|---|---|
| Left-stick touch | MISC3 | Capsense left stick |
| Right-stick touch | MISC4 | Capsense right stick |
| Left-grip touch | MISC6 | Capsense left grip |
| Right-grip touch | MISC5 | Capsense right grip |
| Left trigger click | Not exposed through this mapping | MISC3 |
| Right trigger click | Not exposed through this mapping | MISC4 |

With the newer mapping, MISC3/MISC4 are digital left/right trigger-click
buttons and the stick/grip touch signals move to the public Capsense API.
When the newer mapping is selected but the required Capsense exports are
missing, contact reads fail closed rather than treating a trigger click as a
stick-touch gyro gate. The regular touchpad-click button is handled
independently.

## Short Triton effect transport

The normal trackpad effect is report `0x82` (tick/click); the trackpad side
selector is zero-based (`0x00` left, `0x01` right). The diagnostic encoders
for `0x81`, `0x84` and `0x85` are not normal launcher selections and have
no physical acceptance evidence.

- **SDL 3.4.x:** VODKA opens a separate output-only HIDAPI handle for the
  joystick path and writes typed short reports through it.
- **SDL 3.6.0+:** when the runtime version is at least 3.6.0 and
  `SDL_SendGamepadEffect` is exported, supported short reports are sent
  through SDL's already-open gamepad handle.
- **Trigger `0x83`:** remains raw HIDAPI on both paths. It addresses grip
  actuators with its own side values 3 (left) and 4 (right), so it must not
  reuse the trackpad selector table.
- **PCM `0x86`/`0x88`:** remains raw HIDAPI on both paths; these reports are
  not part of SDL's short-effect whitelist.

The extra HIDAPI handle is output-only. VODKA does not read report `0x44`
from it, avoiding competition with SDL's input reader. A failed trackpad
write retains the optional handle and retries on a later semantic event.
Output-handle failure must not disable normal controller input.

## PCM compatibility boundary

The PCM bridge is independent of `SDL_SendGamepadEffect`. It submits
`0x86` stream configuration and fixed-size `0x88` sample packets through
the raw HIDAPI output handle:

- target 2 selects both internal/grip actuators;
- mode 0 is used for USB and mode 8 for Puck/Nereid;
- USB sends 8 kHz stereo signed 16-bit little-endian samples;
- Puck/Nereid sends 8 kHz stereo G.711 μ-law samples.

The sample queue, conversion, packet cadence and stream arm/disarm behavior
are documented in [Haptics and output transport](haptics.md#dualsense-padhaptics-pcm-bridge).
No SDL short-effect API is used for PCM.

## Launcher and runtime integrity

The launcher exposes controller features under **Settings → Controller →
Steam Controller (2026)**. The Steam Controller mapper, trackpad haptics,
trigger haptics and PCM bridge are independent switches. They default off for
new/missing settings.

The launcher does **not** currently provide an SDL version selector or a
side-by-side experimental SDL 3.6.0 package for this feature. The bundled
runtime remains the pinned 3.4.20 package. `LARP_SDL_PATH` is an existing
runtime override that names a directory, not a DLL filename. Setting it does
not make an arbitrary DLL verified or supported.

Do not overwrite the managed SDL package, change its hash pin or weaken the
runtime integrity mechanism as part of testing a custom SDL build. Record the
custom runtime's exact source revision, build provenance, reported version
and SHA-256.

## Requirements before changing the bundled SDL version

1. Confirm the exact SDL source commit/release and Windows x64 build provenance.
2. Record the DLL's SHA-256 and add it through the normal runtime integrity
   mechanism; do not weaken hash verification.
3. Verify that optional function signatures and struct layouts match the
   selected binary.
4. Run both SDL 3.4.20 fallback tests and SDL 3.6.0+ Capsense/trigger-click
   tests.
5. Test short-report routing and PCM raw-HID output separately on USB and Puck.
6. Run the full Windows CI workflow and existing XInput/DualSense regressions.

## References

- [SDL PR #16398](https://github.com/libsdl-org/SDL/pull/16398)
- [SDL 3.4.20 release](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.20)
- [SDL SendGamepadEffect](https://wiki.libsdl.org/SDL3/SDL_SendGamepadEffect)
- [SDL Gamepad Capsense types](https://wiki.libsdl.org/SDL3/SDL_GamepadCapSenseType)
- [SDL 3.6.0 implementation/validation notes](https://github.com/alex-p-nesterov/vodka/commit/83af3e4222b1274b2b78808120844a463b1457c5)
