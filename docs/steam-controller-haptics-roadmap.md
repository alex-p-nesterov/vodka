# Steam Controller (2026): haptics and motor-output status

**Status updated: 2026-12-17**  
Working branch: `feature/dualsense-steam-pcm-bridge`

This document is the current status and hardware-validation plan for Triton
haptics. It separates the software implementation from confirmed physical
actuator behavior. Protocol details for reports `0x81`–`0x88` are partly
reverse-engineered and must not be presented as an official Valve specification.

For setup and user-facing behavior, see
[Steam Controller (2026 / Triton)](steam-controller-2026.md).

## Current implementation status

| Area | Software implementation | Automated evidence | Physical-device status |
|---|---|---|---|
| Steam Controller input | VID/PID matching, touchpads, D-pad/analog mapping, gyro gates and four paddles | Mapper unit tests | Input operation on USB/Puck was reported in earlier project testing; not re-run during this documentation pass |
| General rumble (`0x80`) | Existing `SDL_RumbleGamepad` low/high path; Steam-specific scaling | Software path and settings/conversion tests | Exact physical actuator routing is unverified |
| Trackpad effects (`0x82`) | Semantic click/tick generation, typed report encoding, optional output transport and intensity | Event and report tests | Not verified on USB/Puck |
| Trigger rumble emulation (`0x83`) | Independent GameInput L2/R2 capture, left/right grip-tone routing, bounded renewal and finite release | Channel sanitization, encoder and renewal-cadence tests | Experimental; not verified on USB/Puck |
| Alternate trackpad reports (`0x81`, `0x84`, `0x85`) | Typed diagnostic encoders; `0x82` remains normal default; `0x83` is used by the separate grip-tone route | Encoder tests | No physical confirmation |
| PCM bridge (`0x86`/`0x88`) | Opt-in PadHaptics capture, bounded queues, USB s16/Puck μ-law encoding, arm/disarm state machine and monotonic pacing | Configuration, packet, downsampling and μ-law tests | Experimental; not verified on USB/Puck |
| SDL 3.6.0+ compatibility | Optional short-effect and Capsense API bindings | Unit/compile coverage | No managed or bundled 3.6.0 runtime is selected by this branch |

## The output paths are different

### 1. General rumble: SDL `0x80`

The game's standard low/high rumble levels are forwarded through
`SDL_RumbleGamepad`. The Triton SDL driver maps them to the two speed lanes of
report `0x80`. This is a general rumble path; the code does not prove which
physical motors respond to each lane.

Treat the mapping as a grip-rumble candidate, not confirmed independent
left/right grip control. There is no physical USB/Puck result documenting the
low-only, high-only and combined actuator routing.

### 2. Trackpad feedback: short Triton reports

The Steam mapper creates discrete left/right trackpad events. The default
encoder is report `0x82` with its own zero-based side selector:
`0x00` left and `0x01` right. The mapper uses tick/click commands and
bounded gain values.

The launcher exposes a global Trackpad Haptics switch and relative intensity
selector. Haptics default to **off** for new configurations and for older
configurations missing the setting. A previously stored explicit value is
preserved. Alternate report encoders (`0x81`, `0x84`, `0x85`)
are diagnostic environment options, not normal launcher controls. Report
`0x83` is used separately for the optional trigger-to-grip tone route.

At SDL 3.6.0+ with `SDL_SendGamepadEffect` available, short reports are sent
through SDL's gamepad handle. With the bundled SDL 3.4.20 path, the code uses
an optional second HIDAPI output handle. Failures are isolated from input;
the raw handle is retained after a write error and later events retry.

### 3. Trigger rumble emulation: `0x83`

GameInput's SetRumble vtable slot carries four scalar levels. VODKA keeps
`low/high` on the existing SDL rumble path and now stores `left_trigger` and
`right_trigger` separately, regardless of PlayStation-controller presence.
When **Steam Controller Trigger Haptics** is enabled, those trigger channels
map to tone reports addressed to the left/right grip actuators.

The 10-byte `0x83` tone report uses side 3 for the left grip and side 4 for
the right grip, a gain derived from the scalar level (-23..0 dB), a 185 Hz
carrier and a 250 ms duration. The SDL thread renews active tones every 150 ms
and may update a changed level after a 30 ms minimum gap. A zero channel stops
renewal; because the command is finite, the release tail is at most 250 ms.
A failed write is retried at the same bounded cadence. The two sides are
independent.

This does not create adaptive resistance, does not move trigger travel and
does not use a dedicated motor inside each trigger. It emulates game trigger
feedback through the matching grip-side haptic actuator. The side values and
tone report shape follow community reverse-engineered implementation
[FlexInput](https://github.com/x-iso/FlexInput/blob/main/crates/devices/src/steam_haptics.rs),
not an official Valve application specification.

The launcher switch is opt-in and defaults off. No physical USB/Puck validation
has been recorded, so this path remains experimental.

### 4. Game PadHaptics PCM: `0x86`/`0x88`

The PCM bridge copies the game's software `PadHaptics` mixer submix. It does
not read samples from a physical DualSense device. The opt-in bridge sends
stereo PCM to the Triton's two internal grip actuators using the reverse-
engineered report family.

The capture path is:

`48 kHz stereo float → average each six-frame group → 8 kHz stereo → encode → 0x88`

The mix callback submits to a bounded, non-blocking queue. Non-finite values
are replaced with silence; samples are clamped. The producer queue holds at
most 4,800 frames (about 100 ms at 48 kHz). The output thread maintains a
separate bounded pending queue and performs synchronous HID writes on the SDL
polling thread.

`0x86` is encoded as a four-byte output report with operation 1 to disable
and operation 2 to enable. Target value 2 selects both internal/grip
actuators. The selected mode is 0 for USB and 8 for Puck/Nereid.

| Connection | Mode | PCM encoding | Frames per `0x88` packet | Nominal period |
|---|---:|---|---:|---:|
| USB PID `0x1302` | 0 | 8 kHz stereo signed 16-bit little-endian | 15 | 1.875 ms |
| Puck/Nereid PID `0x1304`/`0x1305` | 8 | 8 kHz stereo G.711 μ-law | 31 | 3.875 ms |

Each `0x88` report is 64 bytes, with separate left and right channel regions.
The pacer uses monotonic elapsed time, sends at most one packet per 1 ms poll
and never attempts catch-up bursts. The nominal packet periods are minimum
intervals; actual spacing can be longer after thread or HID delays.

The state machine disables before arming, waits 10 ms before enabling,
disarms after a two-second non-silent-content hangover and retries after a
250 ms backoff when a write fails. Stop/idle/failure paths clear pending
samples and decimator state. It deliberately does not read `0x44` on the
secondary HID handle because that could compete with SDL's input reader.

**None of these transport details has physical acceptance evidence yet.**
The report IDs, targets, mode values and packet formats come from
reverse-engineered/community material, not an official Valve application
specification.

## SDL runtime boundary

The current managed runtime remains SDL 3.4.20; the package and SHA-256 pin
were not changed. The code detects SDL 3.6.0+ at runtime:

- `SDL_SendGamepadEffect` is used for short Triton reports only when the SDL
  version is at least 3.6.0 and the export is present.
- The newer mapping uses public Capsense APIs; MISC3/MISC4 are trigger-click
  buttons in that mapping.
- PCM reports `0x86` and `0x88` remain a raw HIDAPI path even when newer SDL
  short-effect support is available.
- On SDL 3.4.x, stick/grip contact uses MISC3–MISC6 fallback buttons.

The SDL 3.6.0 path is not a promise that an arbitrary custom DLL is safe.
Runtime provenance, exact version, ABI compatibility and SHA-256 must be
checked independently. The launcher does not add a side-by-side experimental
SDL 3.6.0 package or selector in this feature branch.

## Verification snapshot

- The independent HLE mapper test step passed in Windows workflow
  [#49999373717](https://github.com/alex-p-nesterov/vodka/actions/runs/49999373717).
- The same full workflow failed later in the unrelated `larp-gpu` test suite:
  two DLSS-NR runtime tests failed,
  `missing_or_tampered_compatibility_gives_f10_guidance` and
  `ordinary_local_model_is_pinned_and_still_requires_a_signature`.
  The failure was in the NGX model-folder/hash compatibility tests, not in
  the HLE mapper test.
- A later run for commit `84676f0d111318267caa4d164dfc7751952a8a61`,
  workflow [#50001012150](https://github.com/alex-p-nesterov/vodka/actions/runs/50001012150),
  was in progress when this document was prepared. Do not call the branch's
  full CI green based on the earlier HLE step.

This is a point-in-time snapshot. Check the latest Actions run before merging.

## Hardware validation plan

No physical output test is recorded for this branch. Run USB and Puck tests
separately; success on one transport is not evidence for the other.

### Trackpad effects

- [ ] Confirm the output-capable HID collection or SDL effect route.
- [ ] Verify left and right `0x82` click/tick effects independently.
- [ ] Confirm selector, command, gain and stop/release behavior.
- [ ] Test quick contact/release, fast slides, cooldown and stationary touch.
- [ ] Check that failed writes do not break input and that retries recover.
- [ ] Test the SDL 3.6.0+ SDL-owned path separately from the 3.4.20 raw-HID path.

### General rumble / grips

- [ ] Send low-only, high-only, both and stop through `SDL_RumbleGamepad`.
- [ ] Record which of the four physical motors respond to each lane.
- [ ] Test intensity scaling and concurrent trackpad effects.
- [ ] Confirm stop latency and reconnect behavior.

### Trigger rumble

- [ ] Test left-trigger-only and right-trigger-only reports independently.
- [ ] Confirm side 3 and side 4 drive the intended left/right grip actuators.
- [ ] Test level changes, sustained renewal, zero/release tail and rapid retrigger.
- [ ] Check interaction with general rumble, trackpad haptics and the PCM bridge.
- [ ] Repeat separately on USB and Puck/Nereid; record firmware and report bytes.

### PCM

- [ ] Confirm output report `0x86` disables the target, waits and then arms
      target 2 in mode 0 (USB) or mode 8 (Puck).
- [ ] Verify `0x88` packet length, sample ordering, silence padding and cadence.
- [ ] Measure end-to-end latency and stale-sample behavior under load.
- [ ] Confirm that only the internal grip pair responds.
- [ ] Test idle disarm, mute, HID write failure, backoff/retry, hot-plug and
      process exit.
- [ ] Confirm that the PCM output does not compete with SDL input reports.

### Regression and release gates

- [ ] Confirm existing XInput and DualSense behavior remains unchanged.
- [ ] Verify touchpads, paddles, stick/grip contacts, trigger clicks and gyro.
- [ ] Run the complete Windows CI workflow successfully.
- [ ] Record controller firmware, VID/PID, transport, SDL version/hash, report
      bytes, API return status and the physical actuator observed.
- [ ] Only then revise support claims or consider enabling any output by default.

## References

SDL:
- [SDL PR #16398](https://github.com/libsdl-org/SDL/pull/16398)
- [SDL 3.4.20 release](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.20)
- [SDL SendGamepadEffect](https://wiki.libsdl.org/SDL3/SDL_SendGamepadEffect)
- [SDL Gamepad Capsense types](https://wiki.libsdl.org/SDL3/SDL_GamepadCapSenseType)

Community protocol research (not official Valve specifications):
- [PadForge: Steam Controller haptics internals](https://padforge.org/docs/reference/steam-controller-haptics-internals/)
- [OpenPuck protocol](https://github.com/safijari/openpuck/blob/main/docs/PROTOCOL.md)
- [SC2 research haptics protocol](https://github.com/CouchTurtle/sc2-research/blob/main/docs/HAPTICS.md)
