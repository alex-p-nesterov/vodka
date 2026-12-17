# Steam Controller 1.0: SDL runtime and compatibility

**Status snapshot:** 2026-12-17  
**Branch reviewed:** `release-candidate/steamcontroller-3`

This page documents the SDL runtime required by the Steam Controller 1.0 path,
its input mapping and its output transport.

See the [documentation home](README.md), [mapper and input guide](mapper.md),
[haptics/output reference](haptics.md) and [remaining work](todo.md).

## Runtime requirement

- The Steam Controller SDL path accepts **exactly SDL 3.4.20**.
- The loader reads the version from `SDL_GetVersion` and rejects any other
  version before initializing the gamepad service. This includes SDL 3.6.0+
  and other 3.4.x patch releases.
- The managed runtime remains the pinned SDL 3.4.20 package. Its binary and
  SHA-256 pin are not changed by this branch.
- `LARP_SDL_PATH` selects a directory containing `SDL3.dll`; it does not
  bypass the exact-version check or the normal runtime integrity policy.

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
| Trackpad effects `0x82` | Separate raw HIDAPI output handle |
| Trigger-to-grip tone `0x83` | Separate raw HIDAPI output handle |

MISC3–MISC6 are used for the four stick/grip capacitive contacts. The
Steam Controller mapper does not reinterpret MISC3/MISC4 as digital trigger
clicks. The regular physical trackpad-click button is handled independently.

## Output transport

Trackpad and trigger haptics use a separate output-only HIDAPI handle opened
from the SDL joystick path:

- Trackpad report `0x82` is encoded by VODKA and written through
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

There is no PCM streaming path (`0x86`/`0x88`) in the Steam Controller 1.0
implementation. Do not treat old PCM references as supported functionality.

## Launcher and runtime integrity

The launcher exposes controller features under **Settings → Controller →
Steam Controller (2026)**. The Steam Controller mapper, trackpad haptics and
trigger haptics are independent switches. They default off for new/missing
settings. Grip Rumble defaults on but is effective only when the mapper is
enabled.

The launcher does not provide an SDL version selector. The managed runtime
remains the pinned 3.4.20 package. `LARP_SDL_PATH` can select a different
directory, but the code still rejects a DLL whose reported version is not
exactly 3.4.20. Do not weaken the runtime integrity mechanism or substitute a
custom DLL without updating its provenance and hash.

## Requirements before changing the SDL runtime

1. Confirm the exact SDL source commit/release and Windows x64 build
   provenance.
2. Record the DLL's SHA-256 and add it through the normal runtime integrity
   mechanism; do not weaken hash verification.
3. Update the version gate and review all SDL ABI bindings against the
   selected release.
4. Test gamepad enumeration, touchpads, MISC3–MISC6 contacts, gyro and rumble.
5. Test trackpad and trigger raw-HID output separately on USB and Puck/Nereid.
6. Run the full Windows CI workflow and the Steam Controller hardware
   regression matrix.

## References

- [SDL 3.4.20 release](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.20)
- [SDL Gamepad API](https://wiki.libsdl.org/SDL3/CategoryGamepad)
- [SDL HIDAPI](https://wiki.libsdl.org/SDL3/CategoryHIDAPI)
