# Device and protocol reference

This page records the SDL-facing device mapping and the subset of Triton output protocol implemented by VODKA. The report layouts are based on implementation and community reverse-engineering references; they are not an official Valve application specification.

## Device identifiers

Matching uses SDL-reported vendor/product identifiers:

| VID | PID | Classification |
|---|---|---|
| `0x28DE` | `0x1302` | Steam Controller over USB |
| `0x28DE` | `0x1304` | Proteus Puck receiver |
| `0x28DE` | `0x1305` | Nereid receiver |
| `0x28DE` | `0x1303` | Native Bluetooth; deliberately excluded |

The first three identifiers are recognized by the Steam mapper. Recognition of Nereid is not equivalent to hardware validation. Linux support is not claimed. The Steam-specific extension requires SDL 3.4.20 or newer.

## Input mapping

Six SDL axes are read in this order:

| Axis | Signal | Conversion |
|---:|---|---|
| 0 | Left stick X | `raw / 32767`, clamped to -1..1 |
| 1 | Left stick Y | Negated, then normalized to -1..1 |
| 2 | Right stick X | `raw / 32767`, clamped to -1..1 |
| 3 | Right stick Y | Negated, then normalized to -1..1 |
| 4 | Additional analog input A | `raw / 32767`, clamped to 0..1 |
| 5 | Additional analog input B | `raw / 32767`, clamped to 0..1 |

Buttons 16–19 are the four rear paddles. Button 20 is the physical left touchpad click and remains the ordinary View mapping when the mapper does not own it. MISC3–MISC6 (22–25) represent left/right stick and left/right grip capacitive touch. Touchpad indices 0 and 1 are left and right; finger zero provides contact and normalized coordinates.

## Sensors and event ABI

Gyroscope and accelerometer use `SDL_GamepadHasSensor` and `SDL_SetGamepadSensorEnabled`. The adapter observes `SDL_EVENT_GAMEPAD_SENSOR_UPDATE` through an SDL event watch. It does not drain the host event queue or change process-wide event enablement. The host must already have enabled the sensor-update event for samples to be delivered.

Sensor samples are accepted only when the timestamp is nonzero and all three values are finite. The last-arriving valid sample per joystick ID and sensor is retained; arrival order is authoritative because a sensor clock may reset. The mapper validates timestamp progression.

The local SDL ABI declarations assert a 48-byte gamepad sensor event and a 128-byte event union with 8-byte alignment. These declarations must be rechecked when changing the SDL ABI/runtime.

## SDL API surface

The adapter dynamically loads SDL exports from the selected `SDL3.dll`.

| API family | Functions used |
|---|---|
| Runtime | `SDL_SetMainReady`, `SDL_SetHint`, `SDL_Init`, `SDL_Quit`, `SDL_GetError`, `SDL_free`, `SDL_GetVersion` |
| Event observation | `SDL_AddEventWatch`, `SDL_RemoveEventWatch`, `SDL_EventEnabled` |
| Discovery/lifecycle | `SDL_GetGamepads`, `SDL_OpenGamepad`, `SDL_CloseGamepad`, `SDL_GamepadConnected`, `SDL_GetGamepadName`, `SDL_GetGamepadVendorForID`, `SDL_GetGamepadProductForID` |
| Input | `SDL_GetGamepadButton`, `SDL_GetGamepadAxis`, `SDL_GetNumGamepadTouchpads`, `SDL_GetGamepadTouchpadFinger` |
| Sensors | `SDL_GamepadHasSensor`, `SDL_SetGamepadSensorEnabled` |
| General rumble | `SDL_RumbleGamepad` |
| Optional HIDAPI output | `SDL_GetJoystickPathForID`, `SDL_hid_open_path`, `SDL_hid_write`, `SDL_hid_close` |

The ordinary SDL gamepad path is not gated on an exact release. The Steam-specific extension requires version 3.4.20 or newer. HIDAPI exports are optional and their absence disables trackpad output only.

## Triton trackpad report 0x82

The default report is four bytes:

| Byte | Meaning |
|---:|---|
| 0 | Report ID `0x82` |
| 1 | Trackpad selector: left `0`, right `1` |
| 2 | Command: tick `1`, click `2` |
| 3 | Signed gain in dB encoded in one byte |

This is the default output path. The selector is zero-based.

## Experimental report families

The implementation also contains alternate encoders for report IDs `0x81`, `0x83`, `0x84` and `0x85`. These formats are experimental and require `LARP_STEAM_HAPTICS_EXPERIMENTAL=1` in addition to the normal haptics opt-in. They are not a stable public API and must not be enabled by default.

Each report family has its own field layout and side-selector table. In particular, do not infer that selector values used by one report ID apply to another. Experimental encoding tests establish byte construction only, not hardware acceptance.

## References

- [SDL Gamepad API](https://wiki.libsdl.org/SDL3/CategoryGamepad)
- [SDL HIDAPI](https://wiki.libsdl.org/SDL3/CategoryHIDAPI)
- [PadForge: Steam Controller haptics internals](https://padforge.org/docs/reference/steam-controller-haptics-internals/)
- [OpenPuck protocol](https://github.com/safijari/openpuck/blob/main/docs/PROTOCOL.md)
- [SC2 research haptics protocol](https://github.com/CouchTurtle/sc2-research/blob/main/docs/HAPTICS.md)