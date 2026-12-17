# Steam Controller (2026): haptics and output transport

**Status snapshot:** 2026-12-17  
**Release candidate:** `release-candidate/dualsense-trigger-only`

This is the canonical reference for all Steam Controller output paths. It
separates software implementation, protocol assumptions, automated tests and
physical-device evidence. The reports described here are partly reverse-
engineered/community documented; they are not an official Valve application
specification.

See the [documentation home](README.md) for the feature overview, the
[mapper guide](mapper.md) for input/setup and
[runtime compatibility](runtime.md) for SDL API routing and runtime integrity.

## Current implementation status

| Area | Software implementation | Automated evidence | Physical-device status |
|---|---|---|---|
| Steam Controller input | VID/PID matching, touchpads, D-pad/analog mapping, gyro gates and four paddles | Mapper unit tests | Input operation on USB/Puck was reported in earlier project testing; not re-run during this documentation pass |
| General rumble (`0x80`) | Existing `SDL_RumbleGamepad` low/high path; Steam-specific scaling | Software path and settings/conversion tests | Exact physical actuator routing is unverified |
| Trackpad effects (`0x82`) | Semantic click/tick generation, typed report encoding, optional output transport and intensity | Event and report tests | Not verified on USB/Puck |
| Trigger rumble emulation (`0x83`) | GameInput L2/R2 plus native PlayStation vibration program (`0x26`) translated to grip tone; native resistance modes (`0x21`/`0x25`) are explicitly not emulated | Channel sanitization, effect-to-amplitude mapping, encoder and renewal tests | Experimental; not verified on USB/Puck |
| Alternate trackpad reports (`0x81`, `0x84`, `0x85`) | Typed diagnostic encoders; `0x82` remains normal default; `0x83` is used by the separate grip-tone route | Encoder tests | No physical confirmation |
| SDL 3.6.0+ compatibility | Optional short-effect and Capsense API bindings | Unit/compile coverage | No managed or bundled 3.6.0 runtime is selected by this branch |

## Shared rules and output ownership

The regular SDL rumble path, trackpad reports and trigger tones are independent
output paths. Steam Controller output calls and raw HIDAPI writes remain on
the SDL polling thread that owns the device handles.

The global feedback gate can clear pending trigger levels.
Disconnect, stop and teardown must not leave trigger tones active. The exact
physical actuator corresponding to a software output lane must be established
on hardware before claiming support.

## Trackpad haptics

Trackpad haptics are **implemented in software but not physically validated**.
The feature remains experimental and is off by default. A unit test passing or
a successful host-side HID/SDL call is not proof that the controller executed
the effect.

The mapper emits sparse semantic events, not continuous rumble:

| Input transition | Effect | Baseline gain |
|---|---|---:|
| Left-pad physical click pressed | Click | -14 dB |
| Left-pad physical click released | Click | -14 dB |
| D-pad sector changes while clicked | Tick | -3 dB |
| Left analog pad moves | None | — |
| Right camera pad moves | None | — |
| Initial contact without movement | None | — |
| Stationary finger | None | — |

The left pad emits haptics only on physical click/release; left-pad movement
and D-pad sector changes are silent. The right pad emits sparse movement ticks
during camera control, rate-limited to one per 16 input updates. Movements
inside the cooldown are discarded, not queued.

The **Steam Controller Trackpad Haptics** switch controls the global path;
the diagnostic `LARP_STEAM_LEFT_HAPTICS=0` flag can disable left click/release
feedback, while `LARP_STEAM_RIGHT_HAPTICS=0` disables right-pad movement ticks.
**Trackpad Haptic Intensity** uses +50% as its neutral point: the selectable
range remains -10% to +100% in 10% steps (0.4x to 1.5x baseline amplitude).
It is separate from SDL grip rumble and trigger-tone output.

### Trackpad output transport

For a runtime at SDL 3.6.0 or newer, when `SDL_SendGamepadEffect` is present,
the code sends short Triton reports through SDL's opened gamepad handle.
Otherwise, the SDL 3.4.x fallback opens a separate HIDAPI output handle for
the joystick path and writes the typed report.

The default command report is `0x82`:

| Field | Value |
|---|---|
| Report ID | `0x82` |
| Trackpad selector | `0x00` left, `0x01` right |
| Command | `0x01` tick, `0x02` click |
| Gain | Signed dB value, clamped to the protocol range used by the mapper |

Do not reuse the side table from other Triton report families. The `0x82`
selector is zero-based. The `0x83` tone report is also used by the optional
trigger-to-grip route, where its side table is 3/4 rather than the trackpad
selectors. Diagnostic encoders for `0x81`, `0x84` and `0x85` remain
available through environment settings, but are not launcher controls and
have no physical acceptance evidence in this branch. The normal trackpad
report selection remains `command` (`0x82`).

A failed HID write retains the optional handle and retries on a later haptic
event. Repeated warnings are suppressed until a write succeeds. Failure to
open or write the optional output handle must not disable ordinary controller
input.

## General rumble and grip motors

The game's normal low/high rumble request still goes through
`SDL_RumbleGamepad`. The SDL Triton driver maps those channels to its
`0x80` rumble report lanes. VODKA applies Steam-specific rumble scaling before
calling SDL.

This is a distinct path from the explicit `0x82` trackpad effects. The exact physical actuator routing of the `0x80` low/high
channels has not been confirmed on USB/Puck hardware. Treat them as the
general rumble/grip candidate path, not as verified independent left/right
grip control.

## Trigger rumble / grip-side haptics

The **Steam Controller Trigger Haptics** switch enables a Triton grip-tone
route with two possible sources:

1. GameInput's independent left/right trigger-rumble channels from
   SetRumble(low, high, leftTrigger, rightTrigger).
2. Native PlayStation trigger programs captured from the title's Pad::Apply
   list and exposed by playstation::triggers().

The current data flow is:

- gameinput.rs::set_rumble stores L2/R2 values in the Steam atomics regardless
  of whether a PlayStation controller is connected. When the PlayStation route
  is active, the same values also update its scalar trigger state.
- playstation.rs::capture keeps the latest native program per trigger.
  playstation::triggers() resolves each side independently: a native program
  takes precedence on that side; otherwise it uses the scalar GameInput level.
- sdl.rs::Thread::trigger_haptics reads that resolved PlayStation state plus
  the raw Steam scalar fallback, translates the result per side and sends
  Triton 0x83 tone reports on the SDL polling thread.

The current source-to-Triton translation is deliberately narrow:

| PlayStation trigger state | Steam result |
|---|---|
| No encoded program (mode 0) | Use the scalar GameInput L2/R2 fallback |
| Release (0x05) | Stop renewing the grip tone |
| Vibration (0x26) | Decode the active-zone bitmask and packed amplitudes; use the strongest active zone as the tone gain |
| Resistance / feedback (0x21) or weapon (0x25) | Do not pretend resistance is vibration; emit a once-per-process warning and stop that side's tone |
| Other/unrecognized mode | Use the scalar fallback |

For native vibration, the strongest active zone is decoded from the ten-zone
mask and the packed 3-bit amplitudes, then normalized to 0..1. The source
frequency byte is **not** translated yet. Triton still receives the fixed
185 Hz carrier, 250 ms finite duration and the existing per-side report
mapping:

| Field | Value |
|---|---|
| Report ID | 0x83 (tone) |
| Side | 3 left grip, 4 right grip |
| Gain | Scalar level or decoded native amplitude mapped to -23..0 dB |
| Carrier | 185 Hz (fixed; not sourced from the PlayStation effect) |
| Duration | 250 ms |

Active tones are renewed every 150 ms. A changed gain can be sent after a
30 ms minimum gap. Once a channel reaches zero, VODKA stops renewing it and
the finite firmware tone expires naturally (up to a 250 ms release tail).
A failed write is retried on a later eligible renewal/update opportunity.
Writes remain on the SDL owner thread.

**Important source gates:**

- Steam output requires both **Steam Controller 2026** and
  **Steam Controller Trigger Haptics**, plus a supported USB/Puck/Nereid PID
  (0x1302, 0x1304, 0x1305) and an opened raw HIDAPI output handle.
- Native Pad::Apply programs are available only while the PlayStation
  trigger hook is enabled and its runtime source is active. In Auto, the
  PlayStation effect accessor requires a connected PlayStation pad; when that
  source is inactive, the Steam route can still use GameInput L2/R2 fallback.
- The GameInput DeviceInfo rumble-channel mask is created with the Hub:
  0xF advertises low/high/L2/R2 if PlayStation hooks or the Steam trigger
  route are configured, otherwise 0x3 exposes only low/high. Changing the
  relevant launch settings after Hub creation does not rebuild this snapshot;
  restart the process after changing them.
- The native PlayStation source is shared state, not a per-Steam-device
  association. If several supported Steam pads have the trigger route active,
  the same resolved left/right values are sent to each of them.

This remains **trigger-to-grip haptic emulation**, not adaptive-trigger
resistance and not a motor physically mounted inside either trigger. Steam
does not reproduce trigger travel, breakpoints or resistance curves. The
0x83 report layout and grip side values are based on community reverse
engineering, not an official Valve application specification.

A successful HID write only confirms that the host accepted the report; the
physical effect still requires USB/Puck hardware validation. This switch is
separate from trackpad haptics and general low/high rumble.

### Trigger write retry behavior

Trigger tones are finite and renewed by the SDL owner thread. A failed
`0x83` write is retried on the next bounded renewal/update opportunity; it
does not transfer handle ownership or block the GameInput callback.

For the implementation walkthrough, source-level code review and remaining risks, see [Haptics implementation and code review](haptics-diagnostics.md).

## Troubleshooting haptics

- **Trackpad haptics do nothing:** enable both **Steam Controller 2026** and
  **Steam Controller Trackpad Haptics**, then restart. Check whether the log
  reports an unavailable output handle or a failed write. A successful write
  does not prove a physical effect.
- **No trigger haptics:** enable **Steam Controller 2026** and
  **Steam Controller Trigger Haptics**, then restart the process. The Steam
  route needs the launch-time GameInput L2/R2 capability advertisement and an
  open raw HID output handle. Native Pad Apply vibration also needs the
  PlayStation trigger hook to be active; otherwise only scalar L2/R2 fallback
  can drive Steam. Resistance/weapon programs are not emulated.


## CI and verification evidence

> Historical snapshot dated 2026-12-17. This is not a live CI status and does not establish that the current branch is green.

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
- [ ] Check interaction with general rumble and trackpad haptics.
- [ ] Repeat separately on USB and Puck/Nereid; record firmware and report bytes.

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
