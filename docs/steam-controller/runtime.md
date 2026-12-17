# Steam Controller (2026): SDL runtime and compatibility

**Status snapshot:** 2026-12-17  
**Development branch:** `release-candidate/steamcontroller-3`

This page documents the only SDL runtime supported by the Steam Controller
path in this branch, its input mapping and its output transport.

See the [documentation home](README.md), [mapper and input guide](mapper.md)
and [haptics/output reference](haptics.md).

## Runtime requirement

- The Steam Controller SDL path accepts **exactly SDL 3.4.20**.
- The loader reads the version from `SDL_GetVersion` and rejects any other
  version before initializing the gamepad service. This includes SDL 3.6.0+
  and other 3.4.x patch releases.
- The managed runtime remains the pinned SDL 3.4.20 package. Its binary and
  SHA-256 pin are not changed by this branch.
- `LARP_SDL_PATH` still selects a directory containing `SDL3.dll`; it does
  not bypass the exact-version check or the normal runtime integrity policy.

The exact version gate is intentional. Do not replace the managed DLL with
another SDL build unless the code, package pin, provenance and regression
coverage are updated together.

## SDL 3.4.20 input mapping

| Capability | SDL 3.4.20 implementation |
|---|---|
| Gamepad enumeration, axes/buttons and touchpads | SDL Gamepad API |
| Left-stick capacitive contact | MISC3 button |
| Right-stick capacitive contact | MISC4 button |
| Left-grip capacitive contact | MISC6 button |
| Right-grip capacitive contact | MISC5 button |
| Digital trigger clicks | Not exposed separately; analog trigger axes are forwarded unchanged |
| Gyro and accelerometer | SDL sensor API and timestamped sensor events |
| General rumble `0x80` | `SDL_RumbleGamepad` |
| Short trackpad reports `0x81`–`0x85` | Separate raw HIDAPI output handle |
| Trigger tone report `0x83` (grip sides 3/4) | Separate raw HIDAPI output handle |
| PCM `0x86`/`0x88` | Raw HIDAPI output handle where the PCM bridge is enabled |

MISC3–MISC6 are used for the four stick/grip capacitive contacts. The
Steam Controller mapper does not reinterpret MISC3/MISC4 as digital trigger
clicks. The regular physical trackpad-click button is handled independently.

## Output transport

Trackpad and trigger haptics use a separate output-only HIDAPI handle opened
from the SDL joystick path:

- Trackpad reports `0x81`–`0x85` are encoded by VODKA and written through
  `SDL_hid_write`.
- Trigger tone report `0x83` is also written through HIDAPI, but uses its
  own grip-side values 3 (left) and 4 (right). It does not share the trackpad
  selector table.
- General low/high rumble continues through `SDL_RumbleGamepad`.
- The optional HIDAPI handle is output-only. VODKA does not read report
  `0x44` from it, avoiding competition with SDL's input reader.

A failed trackpad or trigger write is retried on a later eligible event or
renewal. Failure to open or write the optional output handle must not disable
ordinary controller input.

## PCM compatibility boundary

The PCM bridge is independent of SDL's short-effect APIs; this branch does
not bind `SDL_SendGamepadEffect`. Where PCM output is enabled, it submits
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

The launcher does not provide an SDL version selector. The managed runtime
remains the pinned 3.4.20 package. `LARP_SDL_PATH` can select a different
directory, but the code still rejects a DLL whose reported version is not
exactly 3.4.20. Do not weaken the runtime integrity mechanism or substitute a
custom DLL without updating its provenance and hash.

## Requirements before changing the SDL runtime

1. Confirm the exact SDL source commit/release and Windows x64 build provenance.
2. Record the DLL's SHA-256 and add it through the normal runtime integrity
   mechanism; do not weaken hash verification.
3. Update the version gate and review all SDL ABI bindings against the selected
   release.
4. Test gamepad enumeration, touchpads, MISC3–MISC6 contacts, gyro and rumble.
5. Test trackpad and trigger raw-HID output separately on USB and Puck/Nereid.
6. Run the full Windows CI workflow and existing XInput/DualSense regressions.

## References

- [SDL 3.4.20 release](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.20)
- [SDL Gamepad API](https://wiki.libsdl.org/SDL3/CategoryGamepad)
- [SDL HIDAPI](https://wiki.libsdl.org/SDL3/CategoryHIDAPI)
