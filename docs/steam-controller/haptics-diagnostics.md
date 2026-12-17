# Steam Controller 1.0: haptics implementation notes

**Status snapshot:** 2026-12-17  
**Branch reviewed:** `release-candidate/steamcontroller-3`  
**Scope:** current Steam trigger-to-grip translation and output constraints.

This page explains the implemented Steam `0x83` output path. The current
software behavior is part of the 1.0 baseline; optional enhancements are
tracked in [todo.md](todo.md). No physical actuator acceptance result is
claimed here.

## 1. Runtime gates

The Steam tone route is available only when all required conditions are met:

1. `LARP_STEAM_CONTROLLER` enables the mapper.
2. `LARP_STEAM_TRIGGER_HAPTICS` enables the trigger-to-grip route.
3. SDL identifies a supported Triton device: VID `0x28DE`, PID
   `0x1302` (USB), `0x1304` (Puck) or `0x1305` (Nereid).
4. The per-device HIDAPI output handle opens.
5. The global feedback gate is enabled.

Settings are read during startup/device-state construction. Restart the
process after changing launcher options or their environment equivalents.

GameInput creates the pad `DeviceInfo` once when the Hub creates its virtual
device. The `rumble_motors` mask is `0xF` (low/high/L2/R2) when the native
PlayStation trigger hook or Steam trigger route is configured; otherwise it is
`0x3` (low/high only). Changing a setting after the Hub exists does not
rewrite this capability snapshot.

## 2. Trigger source and data flow

The Steam consumer accepts two current sources.

### Scalar GameInput source

`gameinput.rs::set_rumble`  
→ `steam::set_trigger_rumble_levels(left, right)`  
→ two atomic float bit patterns  
→ `steam::trigger_rumble_levels()`  
→ SDL trigger-output translation.

The callback stores L2/R2 independently of whether a PlayStation controller
is connected. If feedback is muted, Steam trigger levels are cleared. When
the native PlayStation route itself is active, the same scalar values also
update its trigger state.

### Native trigger-state source

The existing `Pad::Apply` hook calls `playstation::capture` to retain the
latest native program per trigger. The title generally sends these programs
when an effect changes rather than every frame, so the latest program remains
active until a later program or release replaces it.

`playstation::triggers()` resolves the stored native program and scalar
fallback independently for left and right. A native program wins for its own
side; scalar trigger rumble can be used on the other side when no native
program exists. The accessor is gated by release state, the global feedback
gate and the source's runtime enabled/connected state.

This is an existing source consumed by Steam. The Steam backlog does not
include changes to that source implementation.

### Steam consumer

On each SDL polling tick, `Thread::trigger_haptics` obtains the latest Steam
scalar fallback and resolved trigger state. It translates each side and sends
`0x83` reports to connected Steam pads whose trigger route and HID output
handle are enabled.

## 3. Native program translation used by the Steam adapter

The adapter deliberately supports only a narrow subset:

| Encoded mode | Meaning in the source state | Steam adapter behavior |
|---|---|---|
| `0x00` | No encoded program | Use scalar GameInput fallback |
| `0x05` | Explicit release | Return zero; stop renewing the tone |
| `0x26` | Vibration | Decode active-zone mask and packed 3-bit amplitudes; use the maximum active-zone amplitude |
| `0x21` | Feedback/resistance | Do not emulate; warn once and return zero |
| `0x25` | Weapon/resistance | Do not emulate; warn once and return zero |
| Other | Unknown or unsupported mode | Use scalar fallback |

A native resistance program takes precedence over scalar fallback on that
side and therefore produces no Steam tone while active. This avoids
misrepresenting resistance as vibration.

The source vibration frequency is not used by the current Steam adapter.
Triton output uses a fixed 185 Hz carrier, 250 ms tone duration, left/right
grip sides 3/4, 150 ms renewal and a 30 ms minimum gap for gain changes.

## 4. Output report and retry behavior

The grip-tone report uses:

| Field | Value |
|---|---|
| Report ID | `0x83` |
| Side | 3 left grip, 4 right grip |
| Gain | Scalar or decoded amplitude mapped to -23..0 dB |
| Carrier | 185 Hz fixed |
| Duration | 250 ms |

A zero channel stops renewal and lets the finite firmware tone expire. A
failed output write is retried on the next bounded renewal/update opportunity.
Writes stay on the SDL owner thread; the GameInput callback never performs
device I/O.

The report layout and side table are based on community reverse engineering,
not an official Valve application specification. A successful write proves
only host-side acceptance, not physical actuator response.

## 5. Current implementation constraints

- Trigger levels are global, not associated with a specific Steam device.
  Multiple eligible Steam controllers receive the same resolved left/right
  values.
- The source vibration frequency is not mapped; the Triton carrier is fixed.
- Resistance/weapon programs `0x21` and `0x25` are intentionally not
  translated to vibration.
- Diagnostics currently expose a rate-limited write-failure warning rather
  than a per-device counter set.
- SDL/HIDAPI handles remain owned by the SDL polling thread. The GameInput
  callback does not synchronously wait for a device write.
- Software tests cover source translation, scalar fallback, release handling,
  per-side report encoding, invalid-side/zero-level rejection and renewal
  cadence. Test presence does not establish that the current branch's complete
  test suite passed.

Optional post-1.0 changes and the hardware acceptance plan are documented in
[todo.md](todo.md).

## 6. Source references

- [GameInput entry points](../../crates/larp-hle/src/modules/gameinput.rs) —
  trigger channel capability and `SetRumble` producer.
- [Native trigger-state integration](../../crates/larp-hle/src/modules/gameinput/playstation.rs) —
  capture and effective per-side trigger state.
- [Trigger program encoder/state](../../crates/larp-hle/src/modules/gameinput/ps5_trigger.rs) —
  encoded mode definitions and source-side effect conversion.
- [Steam Controller source](../../crates/larp-hle/src/modules/gameinput/steam.rs) —
  scalar trigger state and Steam mapper.
- [Steam/Triton output implementation](../../crates/larp-hle/src/modules/gameinput/sdl.rs) —
  trigger translation, `0x83` encoder and output lifecycle.
