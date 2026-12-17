# Steam Controller (2026): haptics and output transport

**Status snapshot:** 2026-12-17  
**Development branch:** `feature/dualsense-steam-pcm-bridge`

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
| Trigger rumble emulation (`0x83`) | Independent GameInput L2/R2 capture, left/right grip-tone routing, bounded renewal and finite release | Channel sanitization, encoder and renewal-cadence tests | Experimental; not verified on USB/Puck |
| Alternate trackpad reports (`0x81`, `0x84`, `0x85`) | Typed diagnostic encoders; `0x82` remains normal default; `0x83` is used by the separate grip-tone route | Encoder tests | No physical confirmation |
| PCM bridge (`0x86`/`0x88`) | Opt-in PadHaptics capture, bounded queues, USB s16/Puck μ-law encoding, arm/disarm state machine and monotonic pacing | Configuration, packet, downsampling and μ-law tests | Experimental; not verified on USB/Puck |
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

The **Steam Controller Trigger Haptics** switch routes the two trigger-specific
levels from the game's GameInput `SetRumble` call to Triton's corresponding
grip-side haptic actuators. The call carries four floats: low/high general
rumble plus independent left/right trigger channels. VODKA now captures the
last two independently of whether a PlayStation controller is connected; the
DualSense path continues to consume them separately when enabled.

For each nonzero channel the SDL polling thread sends a typed `0x83` tone
report through the secondary raw HIDAPI output handle:

| Field | Value |
|---|---|
| Report ID | `0x83` (tone) |
| Side | `3` left grip, `4` right grip |
| Gain | The channel level mapped to -23..0 dB |
| Carrier | 185 Hz |
| Duration | 250 ms |

The report is renewed every 150 ms while the channel stays active. A changed
level can update after a 30 ms minimum gap. Once a channel reaches zero, VODKA
stops renewing it and the finite firmware tone expires naturally (up to
250 ms release tail). Left and right channels are encoded and scheduled
independently. Writes stay on the SDL polling thread; this path does not add
Steamworks or Steam Input as a runtime dependency.

This is **trigger-rumble emulation**, not adaptive-trigger resistance and not
a motor physically mounted inside either trigger. Each trigger channel drives
the corresponding grip-side haptic actuator. The controller does not provide
DualSense-style adaptive trigger travel/resistance through this path. The
report layout and grip side values follow the independently reverse-engineered
Triton tone implementation in
[FlexInput](https://github.com/x-iso/FlexInput/blob/main/crates/devices/src/steam_haptics.rs);
this is community protocol research, not an official Valve application API.

The switch requires **Steam Controller 2026** and defaults off for new
configurations and older configurations missing the field. A successful HID
write only confirms that the host accepted the report; the physical effect
still requires USB/Puck hardware validation. This switch is separate from
trackpad haptics, general low/high rumble and the PadHaptics PCM bridge.

## DualSense PadHaptics PCM bridge

The **DualSense PadHaptics to Steam Controller** launcher switch enables an
experimental path from the game's software `PadHaptics` mixer submix to the
Triton's two internal grip actuators. It copies the game's stereo mix buffers;
it does not read samples back from a physical DualSense controller. When the
bridge is enabled, it requests the mixer capture hook independently of
whether a PlayStation controller is present.

The path is:

`PadHaptics stereo float (48 kHz) → six-sample averaging/downsample to 8 kHz
→ signed 16-bit samples → USB/Puck format conversion → 0x88 HID packets`

The producer runs in the mixer's callback and uses a non-blocking queue.
Inputs are sanitized (non-finite samples become silence and values are
clamped), and the source queue is capped at 4,800 stereo frames (about 100 ms
at 48 kHz). The SDL polling thread owns the HID output and packet scheduler.
The pending 8 kHz output queue is also bounded.

The PCM configuration uses output report `0x86`, target value `2`
(`INT_BOTH`, both internal/grip actuators), followed by fixed-size 64-byte
`0x88` packets:

| Connection | Mode | Encoding | Frames per packet | Nominal packet period |
|---|---:|---|---:|---:|
| USB (`0x1302`) | 0 | 8 kHz stereo signed 16-bit little-endian | 15 | 1.875 ms |
| Puck / Nereid (`0x1304` / `0x1305`) | 8 | 8 kHz stereo G.711 μ-law | 31 | 3.875 ms |

The 64-byte packet stores left and right channel regions separately. The
pacer uses a monotonic clock, sends no more than one packet per 1 ms polling
tick and anchors the next interval to the send attempt. The nominal periods
are minimum intervals; scheduler or HID delays can make the actual period
longer. The implementation does not read report `0x44` through the secondary
HID handle, because doing so could consume reports intended for SDL's input
reader.

The stream is disarmed before arming, waits 10 ms before the enable report,
and disarms after a two-second content hangover. An output failure requests
stop, clears pending/decimator state and enters a 250 ms retry backoff. Stop,
idle and teardown clear buffered samples. These timing and protocol details
are based on reverse-engineered/community references and software behavior;
they have not been confirmed on physical USB/Puck hardware.

**PCM is opt-in and experimental.** It requires both **Steam Controller 2026**
and the PCM Bridge switch, a recognized USB/Puck device and an open raw HIDAPI
output handle. It is not enabled by the trackpad-haptics switch. The bridge
uses the game's PadHaptics mix hook; it is not a validated DualSense-to-Valve
hardware protocol conversion.

### Trigger write retry behavior

Trigger tones are finite and renewed by the SDL owner thread. A failed
`0x83` write is retried on the next bounded renewal/update opportunity; it
does not transfer handle ownership or block the GameInput callback.

For a source-level analysis and proposed remediation plan for missing trigger effects and dull PCM output, see [Haptics issue diagnosis and remediation](haptics-diagnostics.md).\n\n## Troubleshooting haptics

- **Trackpad haptics do nothing:** enable both **Steam Controller 2026** and
  **Steam Controller Trackpad Haptics**, then restart. Check whether the log
  reports an unavailable output handle or a failed write. A successful write
  does not prove a physical effect.
- **No trigger haptics:** enable **Steam Controller 2026** and
  **Steam Controller Trigger Haptics**, then restart. Trigger channels are
  converted to finite tones on the corresponding grip actuator; this is not
  adaptive-trigger resistance. Check the log for a raw HID output failure.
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
