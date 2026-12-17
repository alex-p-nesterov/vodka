# Steam Controller haptics: implementation changes and code review

**Status snapshot:** 2026-12-17  
**Branch:** `release-candidate/dualsense-trigger-only`  
**Scope:** trigger-source walkthrough, source-level analysis and remaining risks.  
No physical-device acceptance result is claimed.

This document describes the trigger-only Steam Controller output path: where
GameInput and native PlayStation trigger state enter the system, how the
adapter translates those states, and which hardware assumptions remain open.

## Executive summary

| Area | Implemented in this RC | Still open |
|---|---|---|
| Trigger source | GameInput L2/R2 scalar values plus the active native PlayStation trigger program | Native vibration frequency is not preserved; resistance/weapon modes are not emulated |
| Trigger output | Per-side Triton `0x83` finite grip tones with renewal and retry | Fixed carrier and grip-side mapping remain unverified on physical USB/Puck devices |
| Capability advertisement | GameInput exposes L2/R2 when the PlayStation hook or Steam trigger route is configured | DeviceInfo is created with the Hub; settings changed after creation require restart |

## 1. Trigger haptics: source and translation

### 1.1 Runtime gates

The Steam tone route is available only when all required conditions are met:

1. `LARP_STEAM_CONTROLLER` enables the mapper.
2. `LARP_STEAM_TRIGGER_HAPTICS` enables the trigger-to-grip route.
3. SDL identifies a supported Triton device: VID `0x28DE`, PID
   `0x1302` (USB), `0x1304` (Puck) or `0x1305` (Nereid).
4. The per-device HIDAPI output handle opens.
5. The global feedback gate is enabled.

Settings are read during startup/device-state construction. Restart the
process after changing launcher options or their environment equivalents.

GameInput builds the pad `DeviceInfo` once when the Hub creates its virtual
device. The `rumble_motors` mask is `0xF` (low/high/L2/R2) when
`playstation::hooks_enabled()` or the Steam trigger route is configured; it
is `0x3` (low/high only) otherwise. Changing a setting after the Hub exists
does not rewrite this capability snapshot.

### 1.2 Data flow through the code

The two producer paths converge at the SDL owner thread.

**Scalar GameInput source**

`gameinput.rs::set_rumble`  
→ `steam::set_trigger_rumble_levels(left, right)`  
→ two atomic float bit patterns  
→ `steam::trigger_rumble_levels()`  
→ SDL trigger-output translation.

The callback stores L2/R2 independently of whether a PlayStation controller is
connected. If feedback is muted, it clears the Steam trigger levels and
returns. When the PlayStation route itself is active, it also calls
`playstation::set_levels` so the Sony backend can consume the same scalar input.

**Native PlayStation source**

The PlayStation `Pad::Apply` hook uses `playstation::capture` to retain the
latest native program per trigger. The title generally sends these programs
when an effect changes rather than every frame, so the latest program remains
active until a later program or release replaces it.

`playstation::triggers()` combines the stored native `HOOKED` program and
the scalar `LEVELS` program independently for left and right. A native
program wins for its own side; scalar trigger rumble is used on the other side
when no native program exists. The accessor is gated by release state, the
global feedback gate and `playstation::enabled()`.

In Auto mode, PlayStation trigger effects are active only when the PlayStation
route is not disabled and a PlayStation pad is currently connected. The hook
may be installed in standby, but an inactive PlayStation source yields an
empty native state. Independent GameInput scalar levels remain available to
Steam as fallback.

**Steam consumer**

On each SDL polling tick, `Thread::trigger_haptics` obtains the latest scalar
Steam fallback and the resolved per-side PlayStation state. It passes both
sides through `steam_trigger_level`, then sends `0x83` reports to every
connected Steam pad that has its trigger route and HID output handle enabled.

### 1.3 Native program mapping

The adapter in `sdl.rs::steam_trigger_level` is intentionally not a general
DualSense-to-Triton trigger translator:

| Encoded mode | Meaning in the PlayStation state | Triton adapter behavior |
|---|---|---|
| `0x00` | No encoded program | Use scalar GameInput fallback |
| `0x05` | Explicit release | Return zero; stop renewing the tone |
| `0x26` | Adaptive-trigger vibration | Decode active-zone mask and packed 3-bit amplitudes; use the maximum active-zone amplitude normalized by 8 |
| `0x21` | Feedback/resistance | Do not emulate; log once and return zero |
| `0x25` | Weapon/resistance | Do not emulate; log once and return zero |
| Other | Unknown or unsupported mode | Use scalar fallback |

A native resistance program takes precedence over scalar fallback for that
side and therefore produces no Steam tone while active. This avoids
misrepresenting resistance as vibration.

The native vibration source includes a frequency parameter, but the adapter
currently discards it. Triton output uses a fixed 185 Hz carrier, 250 ms tone
duration, left/right grip sides 3/4, 150 ms renewal and 30 ms minimum
gain-update gap. Frequency-aware mapping remains unimplemented.

The same computed left/right levels are sent to every eligible Steam pad.
There is no source-to-specific-Steam-device association in this bridge.

### 1.4 Output report and retry behavior

The trigger report is ten bytes:

| Field | Value |
|---|---|
| Report ID | `0x83` |
| Side | 3 left grip, 4 right grip |
| Gain | Scalar or decoded native amplitude mapped to -23..0 dB |
| Carrier | 185 Hz fixed |
| Duration | 250 ms |

A zero channel stops renewal and lets the finite firmware tone expire. A
failed output write is retried on the next bounded renewal/update opportunity.
Writes stay on the SDL owner thread; the GameInput callback never performs
device I/O.

The report layout and side table are based on community reverse engineering,
not an official Valve application specification. A successful write proves
only host-side acceptance, not physical actuator response.

## 2. Code-review findings and remaining work

| Priority | Finding | Consequence / next step |
|---|---|---|
| High | Native vibration frequency is ignored | Map the PlayStation frequency field only after confirming Triton tone semantics and hardware response |
| Medium | Resistance/weapon programs deliberately return zero | Document unsupported capability or add a separately approved, explicitly approximate mapping |
| Medium | Trigger source is global and not tied to a Steam device identity | Add target selection/generation if multiple simultaneous Steam pads must be supported independently |
| Medium | Fixed 185 Hz carrier and side mapping have no physical acceptance evidence | Verify left/right mapping and audible/tactile quality separately on USB, Puck and Nereid |
| Low | Diagnostics expose only a single write-failure warning state | Add per-device send/retry counters if field debugging requires them |

## 3. Software tests and evidence boundary

The source contains tests for:

- native vibration amplitude extraction, scalar fallback, release and refusal
  to misrepresent resistance as vibration;
- per-side `0x83` report encoding and invalid-side/zero-level rejection;
- trigger renewal cadence, gain-change minimum gap and fixed report bytes.

These are source-level test cases, not a claim that the suite has passed.
No physical USB/Puck/Nereid output test is recorded for this branch. Keep
these evidence levels separate:

1. code review and unit-test presence;
2. successful local/CI test execution;
3. successful HID writes;
4. physical left/right actuator response and tactile quality.

## 4. Hardware acceptance checklist

- [ ] Verify left and right grip actuators independently on USB.
- [ ] Repeat on Puck and Nereid.
- [ ] Test scalar L2/R2 fallback with the PlayStation route disabled.
- [ ] Test native `0x26` vibration with the PlayStation trigger hook active.
- [ ] Confirm `0x21`/`0x25` are skipped with the expected warning.
- [ ] Measure release tail after a native `0x05` release, mute and disconnect.
- [ ] Compare source frequency/amplitude with the fixed 185 Hz Triton result.

## References

The following protocol references are community reverse-engineering material,
not official Valve specifications:

- [FlexInput Steam haptics implementation](https://github.com/x-iso/FlexInput/blob/main/crates/devices/src/steam_haptics.rs) — community Triton tone-report reference.
- [PadForge: Steam Controller haptics internals](https://padforge.org/docs/reference/steam-controller-haptics-internals/) — background on Triton haptic report families.
- [GameInput entry points](../../crates/larp-hle/src/modules/gameinput.rs) — trigger channel capability and `SetRumble` producer.
- [PlayStation trigger integration](../../crates/larp-hle/src/modules/gameinput/playstation.rs) — native trigger capture and effective per-side state.
- [PlayStation trigger encoder](../../crates/larp-hle/src/modules/gameinput/ps5_trigger.rs) — encoded mode definitions and Sony-side effect conversion.
- [Steam Controller source](../../crates/larp-hle/src/modules/gameinput/steam.rs) — scalar trigger state and Steam mapper.
- [Steam/Triton output implementation](../../crates/larp-hle/src/modules/gameinput/sdl.rs) — trigger translation, `0x83` encoder and output lifecycle.
