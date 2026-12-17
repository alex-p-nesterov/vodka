# Steam Controller (2026): haptics and output transport

**Status snapshot:** 2026-12-17  
**Release candidate:** `release-candidate/dualsense-steam-pcm-bridge`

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
| PCM bridge (`0x86`/`0x88`) | Opt-in PadHaptics capture, Steam-only gain/soft-knee limiter, persistent 48-tap FIR before 6:1 decimation, USB s16/Puck μ-law packetization | FIR, limiter, downsampling, configuration, packet and μ-law tests | Experimental; not verified on USB/Puck; packet-rate risk remains |
| SDL 3.6.0+ compatibility | Optional short-effect and Capsense API bindings | Unit/compile coverage | No managed or bundled 3.6.0 runtime is selected by this branch |

## Shared rules and output ownership

The regular SDL rumble path, trackpad reports, trigger tones and PCM stream
are independent output paths with separate enable switches/capabilities.
Steam Controller output calls and raw HIDAPI writes remain on the SDL polling
thread that owns the device handles. The game's mixer callback only submits
samples to a bounded, non-blocking queue; it never performs HID I/O.

The global feedback gate can clear pending trigger levels and audio state.
Disconnect, stop and teardown must not leave a stream armed or replay stale
samples after reconnect. The exact physical actuator corresponding to a
software output lane must be established on hardware before claiming support.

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
| Right camera pad moves | Tick | -3 dB |
| Initial contact without movement | None | — |
| Stationary finger | None | — |

A slide tick requires at least 0.006 normalized pad-coordinate displacement.
Right-camera slide ticks and left D-pad sector ticks share a 16-input-update per-pad cooldown.
Events inside the cooldown are discarded, not queued for a later burst.

The **Steam Controller Trackpad Haptics** switch controls the global path.
Left/right diagnostic environment flags can disable one side independently.
**Trackpad Haptic Intensity** converts a relative multiplier into an integer
dB offset; it is separate from SDL grip rumble and PCM sample amplitude.

### Trackpad output transport

For a runtime at SDL 3.6.0 or newer, when `SDL_SendGamepadEffect` is present,
the code sends short Triton reports through SDL's opened gamepad handle.
Otherwise, the SDL 3.4.x fallback opens a separate HIDAPI output handle for
the joystick path and writes the typed report. PCM always uses the raw HIDAPI
output handle because SDL's short-effect support does not include PCM reports.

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

This is a distinct path from the explicit `0x82` trackpad effects and from
the PCM bridge. The exact physical actuator routing of the `0x80` low/high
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
separate from trackpad haptics, general low/high rumble and the PadHaptics PCM
bridge.

## DualSense PadHaptics PCM bridge

The **DualSense PadHaptics to Steam Controller** launcher switch enables an
experimental path from the game's software PadHaptics stereo submix to
Triton's two internal grip actuators. It copies source mix buffers; it does
not read samples back from a physical DualSense. The capture hook fans the
same source frames to the existing DualSense ring/WASAPI player and, when a
Steam PCM sink is active, to a separate Steam queue.

The current Steam DSP and output path is:

PadHaptics stereo float (48 kHz)
→ bounded source queue
→ persistent 48-tap low-pass FIR
→ 6:1 decimation to 8 kHz
→ Steam-only gain
→ soft-knee limiter
→ signed 16-bit samples
→ USB s16 or Puck/Nereid μ-law conversion
→ 0x88 packets.

The source queue is capped at 4,800 stereo frames (about 100 ms at 48 kHz).
The producer executes in the mixer callback and uses try_lock; it never
performs HID I/O or waits for the SDL output handle. Non-finite samples become
silence and source samples are clamped to [-1, 1]. If the queue is full, the
oldest frame is removed. If try_lock fails, the submitted callback block is
dropped. Neither loss path currently increments a visible counter.

The SDL-owned TritonPcmState keeps a 48-frame per-channel FIR history across
mixer callbacks. Filtering precedes every-sixth-frame decimation, so this is
no longer the old six-sample arithmetic average. Stream teardown, idle
disarm and output failure reset filter history. The FIR is a software
anti-aliasing stage, not a hardware-measured actuator equalizer; its response
and its suitability for each transport/controller still need measurement.

Steam gain is independent of the DualSense WASAPI gain:

| Parameter | Value |
|---|---|
| Environment setting | LARP_STEAM_PCM_GAIN_DB |
| Default | +6 dB |
| Accepted range | -12 dB to +18 dB (values are clamped) |
| Limiter | Linear below 0.85; soft-knee tanh shaping above 0.85, bounded to 1.0 |

The setting is read when the per-device Triton PCM state is constructed.
Reconnect the pad or restart the process after changing it. It does not alter
LARP_HAPTICS_GAIN_DB or the DualSense WASAPI path.

The PCM configuration uses report 0x86, target value 2 (INT_BOTH), then
fixed-size 64-byte 0x88 packets:

| Connection | Mode | Encoding | Frames per packet | Nominal packet period |
|---|---:|---|---:|---:|
| USB (0x1302) | 0 | 8 kHz stereo signed 16-bit little-endian | 15 | 1.875 ms |
| Puck / Nereid (0x1304 / 0x1305) | 8 | 8 kHz stereo G.711 μ-law | 31 | 3.875 ms |

The left and right channel regions are stored separately in each report.
The stream is disarmed before arming, waits 10 ms before the enable report,
and disarms after a two-second content hangover. An output failure requests
stop, clears pending/filter state and enters a 250 ms retry backoff. The
implementation does not read status report 0x44 through the secondary HID
handle because that could consume reports intended for SDL's input reader.

**Known packet-clock limitation:** the SDL owner thread polls at 1 ms and
sends at most one PCM packet per poll tick. With ideal 1 ms ticks, a 1.875 ms
USB deadline is serviced at roughly 2 ms intervals (15 frames / 2 ms =
7.5 kHz), and a 3.875 ms Puck deadline at roughly 4 ms intervals
(31 frames / 4 ms = 7.75 kHz). Both are below the 8 kHz producer rate.
Actual scheduling jitter can make the intervals longer. This is a source-level
throughput risk, not a measured hardware result. The pending queue is capped
at 320 output frames; when full, old frames are dropped. Packet construction
fills missing frames with silence, so an underrun can also produce a silent
segment. A high-resolution scheduler and queue/drop telemetry remain open work.

**PCM is opt-in and experimental.** It requires **Steam Controller 2026**, the
PCM Bridge switch, a recognized USB/Puck device and an open raw HIDAPI output
handle. It is independent of trackpad and trigger haptics. The source is the
game's PadHaptics software mix; it is not a validated DualSense-to-Valve
hardware protocol conversion.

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
- **PCM does not start:** enable **Steam Controller 2026** and the PCM Bridge
  switch; use USB/Puck; check that the raw HIDAPI output handle opened. PCM
  output failures are logged and cause the stream to stop and retry.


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
