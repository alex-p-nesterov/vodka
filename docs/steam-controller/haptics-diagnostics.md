# Steam Controller 1.0: haptics implementation notes

**Status snapshot:** 2026-12-17  
**Branch reviewed:** `release-candidate/steamcontroller-3`  
**Scope:** generic GameInput L2/R2-to-grip translation and output constraints.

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

## 2. Generic trigger source and data flow

The Steam consumer has one source: GameInput's controller-agnostic
`SetRumble(low, high, leftTrigger, rightTrigger)` callback.

`gameinput.rs::set_rumble`  
→ `steam::set_trigger_rumble_levels(left, right)`  
→ two atomic float bit patterns  
→ `steam::trigger_rumble_levels()`  
→ SDL trigger-output translation.

The callback stores L2/R2 scalar channels independently of any connected
physical controller. When feedback is muted, Steam trigger levels are cleared.
The GameInput callback never performs SDL or HIDAPI I/O.

## 3. Scalar translation

Each scalar is sanitized to a finite value in 0..1. Zero or invalid values
stop renewal for that grip. Positive values are clamped to 1 and mapped to
-23..0 dB. The left and right channels are independent and map to Triton grip
sides 3 and 4 respectively.

The Steam adapter does not inspect PlayStation trigger state, DualSense
payloads, resistance/weapon modes, per-zone vibration amplitudes or source
frequency. This deliberately preserves the useful generic L2/R2 rumble
channels without importing another controller's trigger semantics.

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
- Software tests cover scalar sanitization/clamping, generic L2/R2 gain mapping,
  per-side report encoding, invalid-side/zero-level rejection and renewal
  cadence. Test presence does not establish that the current branch's complete
  test suite passed.

Optional post-1.0 changes and the hardware acceptance plan are documented in
[todo.md](todo.md).

## 6. Source references

- [GameInput entry points](../../crates/larp-hle/src/modules/gameinput.rs) —
  trigger channel capability and `SetRumble` producer.
- [Steam Controller source](../../crates/larp-hle/src/modules/gameinput/steam.rs) —
  generic scalar trigger state and Steam mapper.
- [Steam/Triton output implementation](../../crates/larp-hle/src/modules/gameinput/sdl.rs) —
  generic L2/R2 translation, `0x83` encoder and output lifecycle.
