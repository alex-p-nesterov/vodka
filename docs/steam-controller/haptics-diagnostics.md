# Steam Controller haptics: unresolved issues and remediation plan

**Status snapshot:** 2026-12-17  
**Analyzed branch:** `release-candidate/dualsense-steam-pcm-bridge`  
**Analyzed HEAD:** `91bb10cc3f11130eef8567c7059ba4214d071973`  
**Scope:** diagnosis and proposed engineering work only. No runtime code was changed by this document.

This page records two reported hardware symptoms and separates facts visible
in the current source from hypotheses that still require runtime traces or
physical measurements. Neither output path has an acceptance test on the
target USB/Puck hardware in this branch.

## Executive summary

| Symptom | Confirmed source-level finding | Most likely explanation | Proposed direction |
|---|---|---|---|
| Steam Controller trigger/grip haptics do not respond | Steam consumes only the two scalar channels from GameInput `SetRumble`; it does not consume the native trigger programs captured by the PlayStation `Pad::Apply` hook | The game may be sending trigger effects through `Pad::Apply` while the GameInput L2/R2 channels stay at zero; alternatively the opt-in route or HID output may not be active | Trace both sources, then route a shared semantic trigger effect to the Steam backend |
| DualSense PadHaptics bridge sounds/feels dull on Steam | DualSense gain is applied in the WASAPI player, after the Steam PCM fan-out; Steam gets unamplified samples and reduces 48 kHz to 8 kHz using a six-sample arithmetic average | The Steam sink is receiving a raw DualSense-oriented mix with no Steam-specific gain or actuator-aware DSP; the current decimator also does not provide a designed anti-alias response | Add a separately calibrated Steam DSP chain: gain/limiter, proper low-pass and resampling, diagnostics and per-transport validation |

## 1. Trigger haptics do not respond

### 1.1 What the current implementation actually consumes

The current data path is:

`GameInput::SetRumble([low, high, leftTrigger, rightTrigger])`
→ `steam::set_trigger_rumble_levels`
→ atomic L2/R2 values
→ SDL polling thread
→ Triton output report `0x83`
→ grip-side actuators.

The Steam SDL thread runs `trigger_haptics()` every poll tick. It sends a
report only if all of these conditions hold:

1. `LARP_STEAM_CONTROLLER` enables the Steam mapper.
2. `LARP_STEAM_TRIGGER_HAPTICS` enables the trigger route.
3. The connected device matches one of the supported USB/Puck/Nereid PIDs:
   `0x1302`, `0x1304` or `0x1305`.
4. The per-device secondary raw HIDAPI output handle opens successfully.
5. The global feedback gate is enabled.
6. At least one of the L2/R2 values supplied to `SetRumble` is nonzero.

The setting is read into the SDL thread's settings at startup; restart after
changing the launcher option or environment is required.

The report encoder currently uses a fixed 185 Hz tone, 250 ms duration,
and side 3/4 for left/right grip. It renews an active tone every 150 ms.
A zero level stops renewal and lets the finite tone expire.

The side values are not an obvious encoding mistake: community protocol
references map 0x83 side 3 to the left internal actuator and side 4 to the
right internal actuator. The same side numbers mean something different in
other report families, so do not substitute the 0x82 trackpad selectors or
the 0x86 PCM target values. These mappings remain reverse-engineered and
must still be confirmed on each supported transport. The fixed 185 Hz tone
and 250 ms duration are current implementation choices, not proven optimal
values for trigger-derived effects.

### 1.2 The important missing source path

DualSense has another trigger-effect source. The PlayStation integration
captures the title's native `Pad::Apply` trigger programs in its
`HOOKED` state. Those programs can represent different effect modes,
including vibration and resistance/feedback zones.

The PlayStation output combines:
- native per-trigger effects captured from `Pad::Apply`; and
- scalar trigger-rumble levels supplied by GameInput `SetRumble`.

The Steam backend currently reads only the scalar GameInput atomics. It does
not read the effective result of the PlayStation trigger path and does not
subscribe to the `Pad::Apply` hook's semantic events.

Consequently, a game can produce visible DualSense trigger effects while
Steam receives no trigger request if the title uses native `Pad::Apply`
programs and leaves GameInput's independent L2/R2 rumble channels at zero.
This is the leading architectural explanation for the reported symptom, but
it must be confirmed by tracing actual calls and values in the affected game.

### 1.3 Other failure points to rule out

- **Option/configuration:** both the Steam mapper and Trigger Haptics option
  must be active before the SDL thread starts.
- **Device recognition:** the mapper intentionally excludes Bluetooth PID
  `0x1303`; the current path is USB/Puck/Nereid only.
- **Output handle:** the code logs if the raw HIDAPI output handle cannot be
  opened. A missing handle makes `TritonTriggerHaptics::tick` return without
  sending anything.
- **Zero source values:** the current code has no transition log showing
  whether `SetRumble` was called with nonzero L2/R2 values. Unit tests cover
  the encoder and cadence, not the game's runtime behavior.
- **Protocol/hardware mismatch:** the `0x83` report layout is based on
  community reverse engineering. A successful HID write proves only that
  Windows accepted the write, not that the firmware drove the expected
  actuator.
- **Retry cadence:** the current implementation records the attempted gain
  timestamp even when a write fails. A failed write is therefore retried at
  the next eligible renewal/update interval, not immediately.

### 1.4 GameInput capability advertisement is a startup snapshot

There is a second, independent source-side gate. When the GameInput Hub is
created, each virtual Device builds its DeviceInfo once. The pad's
rumble_motors mask is 0xF (four channels) only when PlayStation trigger hooks
are configured or the Steam trigger route is requested; otherwise it is 0x3
(two general rumble channels). The Hub does not recalculate this mask when a
launcher setting changes later.

This means a process that starts with both DualSense trigger hooks and the
Steam Trigger Haptics option disabled can advertise only the two ordinary
rumble channels. Enabling Steam Trigger Haptics after that point cannot
retroactively change what the game already discovered. The Steam route also
requires both LARP_STEAM_CONTROLLER and LARP_STEAM_TRIGGER_HAPTICS at startup.
Treat these as launch-time settings and restart the game/process after
changing them.

This is not proof that the capability snapshot is the cause on every setup:
in the usual Auto PlayStation configuration, the PlayStation hook may already
cause the four-channel mask to be advertised. Log the actual mask at Hub
creation rather than inferring it from the visible launcher toggle.

### 1.5 Proposed fix

**A. Instrument before changing behavior**

Add edge-triggered or rate-limited diagnostics at the producer and consumer:

- count `SetRumble` calls and log transitions of left/right trigger values;
- log the effective values after normalization and global feedback gating;
- count native `Pad::Apply` calls and log decoded trigger mode, side, zone
  mask, amplitude/strength and frequency;
- log Steam route state: mapper enabled, trigger option enabled, recognized
  PID, HID handle opened, nonzero channel observed, report attempted and
  bytes written;
- include a reason counter for every skipped output: disabled, zero input,
  no device, no handle, feedback muted.

This first step distinguishes "the game never supplied an effect" from
"the host failed to send it" and "the controller did not render it".

**B. Introduce a shared semantic trigger source**

Do not make Steam depend only on `SetRumble`. Publish a per-side semantic
effect from both existing sources:

- scalar `SetRumble` L2/R2 levels;
- native PlayStation `Pad::Apply` trigger programs.

The common representation should preserve source kind and useful parameters,
for example `Off`, `Vibration { amplitude, frequency, position/zones }`
and `Resistance { mode, zones, strength }`. Keep per-device output
translation in the backend.

For Steam:
- translate native vibration modes into a per-side Triton tone/pulse;
- derive tone frequency and gain from the source effect instead of forcing
  every effect to 185 Hz;
- use the left/right grip actuator mapping only after confirming it on the
  actual USB/Puck device;
- do not silently pretend that DualSense resistance/weapon-wall effects are
  supported by Steam. Either leave them unsupported with a diagnostic or
  define an explicitly documented haptic approximation.

For DualSense, retain the native Sony effect unchanged. The shared layer is
the source/router, not a shared low-level report encoder.

**C. Validate the output independently of the game**

Run a deterministic hardware probe that sends known `0x83` tones to each
side with a small frequency/gain sweep. Confirm each actuator separately.
Then record a real game session and compare:
- GameInput L2/R2 values;
- native `Pad::Apply` effects;
- semantic effects emitted by the common layer;
- Steam HID reports and write results.

Do not declare this fixed based on an encoder unit test alone.

## 2. DualSense PadHaptics PCM bridge sounds/feels dull

### 2.1 Current signal path

The hook captures the game's `PadHaptics` stereo float submix at 48 kHz.
The same raw samples are fanned out to two consumers:

- DualSense: the ring/WASAPI player applies `LARP_HAPTICS_GAIN_DB`
  (default +8 dB) before writing to the DualSense USB audio endpoint.
- Steam Controller: `steam::push_pcm_samples` receives the original samples
  directly. It does not receive the gain already applied by the DualSense
  player.

The Steam consumer then:
1. averages each group of six 48 kHz samples;
2. clamps the result to [-1, 1] and converts it to signed 16-bit;
3. sends 8 kHz stereo data in `0x88` packets;
4. uses mode 0 (USB, s16) or mode 8 (Puck/Nereid, G.711 μ-law).

The PCM configuration targets `INT_BOTH` through report `0x86`.
The current six-sample average is a simple box/decimation filter. It is not a
designed multi-stage anti-alias filter or a device-specific haptic equalizer.

### 2.2 Confirmed shortcomings and likely perceptual effects

**Steam receives no Steam-specific gain.** The +8 dB default is applied only
inside the DualSense WASAPI player. The Steam fan-out happens before that
stage, so the Steam PCM path remains at the mixer's original level. This can
make the effect feel weak or lacking body even though the DualSense output
sounds correct.

**The source mix is not adapted to the Steam actuator response.** The game
mix is designed as a PadHaptics submix and is tuned in the current code for
DualSense output. The Steam grip actuators have a different mechanical and
frequency response. Copying the samples does not make the two devices
perceptually equivalent.

**The rate conversion is rudimentary.** A six-sample arithmetic mean reduces
48 kHz to 8 kHz, but its frequency response and stop-band rejection are not
controlled. It can smear short transients and allow unwanted content to fold
into the output band. It is not equivalent to a proper low-pass plus
band-limited resampler.

**Puck and USB are not equivalent paths.** Puck/Nereid uses G.711 μ-law,
which has a different quantization/noise profile from wired signed 16-bit
PCM. Tuning only against the Puck can hide whether the source DSP is correct.

The current bridge also does not expose a per-sink peak/RMS meter, clipped
sample count, dropped-frame count or stream-buffer status. That makes
subjective tuning difficult to reproduce.

There is also a source-visible packet-rate risk. The SDL owner thread ticks
every 1 ms, and the PCM state sends at most one packet per tick. With the
current minimum periods, an ideal 1 ms polling clock can service USB's
1.875 ms deadline only at 2 ms intervals, and the Puck's 3.875 ms deadline
only at 4 ms intervals. That corresponds to approximately 7.5 kHz for USB
(15 frames / 2 ms) and 7.75 kHz for Puck (31 frames / 4 ms), below the
8 kHz producer rate. Real thread-scheduling jitter can make the intervals
longer. This is a calculated risk from the 1 ms tick and the current scheduler,
not a measured hardware trace; it should be confirmed by packet timestamps.

If sustained input is produced at 8 kHz while the sink drains at the lower
effective rate, the pending queue can grow until its 320-frame limit is
reached, after which the oldest samples are discarded. Conversely,
packetization fills missing frames with silence rather than waiting for a
complete packet, so an underrun can be rendered as an abrupt silent segment.
Both cases can disturb attack timing and tactile continuity.

There are two bounded producer-side loss points as well: the 48 kHz source
queue drops its oldest frame when it reaches 4,800 frames, and the mixer
callback drops a submitted block if its non-blocking try_lock fails. Neither
loss path currently contributes to a user-visible aggregate counter.

### 2.3 Proposed fix: a dedicated Steam DSP chain

Do not change the DualSense gain or its existing WASAPI path to compensate
for Steam. Add a separate processing stage between the shared source capture
and the Steam PCM queue:

`PadHaptics 48 kHz stereo`
→ Steam gain
→ DC/low-frequency cleanup if measurement requires it
→ actuator-aware low-pass
→ band-limited 48-to-8 kHz resampler
→ soft limiter / format conversion
→ bounded PCM queue
→ USB or Puck packetizer.

Recommended implementation:

1. **Independent gain control.** Add a Steam-only PCM gain setting, for
   example `LARP_STEAM_PCM_GAIN_DB`. Apply it before conversion, clamp the
   allowed range and use a soft limiter rather than hard clipping. Do not
   automatically copy the DualSense +8 dB default: calibrate the Steam
   setting on hardware.
2. **Proper resampling.** Replace six-sample averaging with a tested
   low-pass FIR/polyphase or windowed-sinc resampler. Keep the filter state
   across mixer callbacks so block boundaries do not reset the waveform.
3. **Actuator-aware spectral shaping.** Add a configurable low-pass cutoff
   and only add further EQ after measuring the actual controller. A
   community implementation documents a fourth-order Butterworth before
   sinc resampling and a hardware-measured 250 Hz starting cutoff; treat
   that as a useful test reference, not a universal value or specification.
4. **Correct the packet clock.** Replace the 1 ms polling-quantized deadline
   with a high-resolution monotonic/QPC scheduler that can sustain the true
   1.875 ms USB and 3.875 ms Puck intervals without drift. Keep the existing
   SDL/HID ownership boundary; do not solve pacing by blocking the mixer
   callback. Add a bounded sample-debt/queue-watermark policy and count every
   zero-padded packet and dropped frame.
5. **Preserve transients.** Measure attack and decay before adding compression.
   Use a short, controlled envelope/limiter if peaks need protection; avoid
   smoothing that makes impacts even softer.
6. **Per-transport calibration.** Calibrate USB s16 first, then Puck/Nereid
   μ-law separately. Keep the same semantic input but allow transport-specific
   gain/limiter profiles if measurements justify them.
7. **Expose diagnostics.** Record source and post-DSP peak, RMS, crest factor,
   clipping, queue drops, packet send cadence and stream arm/disarm events.
   Keep the audio callback non-blocking and do not move HID writes out of the
   SDL owner thread.
8. **Check stream flow control safely.** The Triton protocol has a stream
   status report `0x44`. Do not read it from the second HID handle if that
   competes with SDL's input reader; if needed, route status through the
   existing SDL-owned input path or leave it out until ownership is clear.

### 2.4 Calibration procedure

Use USB first because it avoids the Puck μ-law conversion:

1. Play a deterministic sweep and short impulses through the bridge.
2. Test independent left/right channels and confirm `INT_BOTH` routing.
3. Record the input and post-DSP peak/RMS and compare perceived strength.
4. Sweep Steam gain in small increments while monitoring clipping.
5. Sweep the low-pass cutoff and compare tactile clarity versus audible
   buzzing; do not assume the reference 250 Hz value is correct for every
   controller/firmware.
6. Repeat through Puck/Nereid and document any change caused by μ-law and
   packet cadence.
7. Compare against the same source played through DualSense, but do not use
   DualSense's gain as the Steam calibration target.

If accelerometer access and a safe fixture are available, measure controller
acceleration/RMS with the pad resting on a non-resonant surface. Record
firmware, PID, transport, gain and filter settings. Subjective hand feel alone
is not sufficient to tune the filter reproducibly.

## 3. Recommended implementation order

1. Add diagnostics for both issues before changing the output algorithms.
2. Confirm whether the game supplies nonzero GameInput trigger channels or
   only native `Pad::Apply` effects.
3. Implement the shared semantic trigger source and Steam translation.
4. Add a dedicated Steam PCM gain/limiter and proper 48-to-8 kHz DSP.
5. Validate direct `0x83` and PCM probes on USB; repeat on Puck/Nereid.
6. Update the main [haptics reference](haptics.md) with measured results and
   keep software tests, protocol assumptions and hardware evidence separate.

## 4. Acceptance criteria

### Trigger haptics

- Left and right trigger effects can be traced from the game's source call to
  a semantic event and to a corresponding Steam output report.
- Both sides have independent physical response on USB and Puck/Nereid.
- Native vibration effects are mapped with source-derived frequency/intensity.
- Unsupported resistance-only effects are reported as unsupported rather than
  silently dropped or misrepresented.
- Stop/release behavior is measured; no stale effect persists after release,
  mute, disconnect or reconnect.

### PCM bridge

- Steam has an independent gain control and never relies on the DualSense
  WASAPI gain stage.
- The resampler has measured pass-band and stop-band behavior and no block
  boundary discontinuities.
- No sustained clipping, unexplained queue growth or packet starvation occurs.
- USB and Puck/Nereid have separately recorded results.
- The same source effect has a clearly documented and repeatable tactile
  result, with logs sufficient to reproduce the selected DSP settings.

## References

The following are community reverse-engineering or implementation references,
not official Valve specifications:

- [SC2 research: haptic and audio output reports](https://github.com/CouchTurtle/sc2-research/blob/main/docs/HAPTICS.md) —
  report layouts, side tables, PCM formats and stream feedback report.
- [PadForge: Steam Controller haptics internals](https://padforge.org/docs/reference/steam-controller-haptics-internals/) —
  PCM low-pass/resampling architecture, transport-specific behavior and
  diagnostics. Its 250 Hz cutoff is hardware-measured on that implementation's
  unit and must not be copied as a universal default.
- [FlexInput Steam haptics implementation](https://github.com/x-iso/FlexInput/blob/main/crates/devices/src/steam_haptics.rs) —
  community Triton tone-report reference.
- [Current VODKA haptics implementation](../../crates/larp-hle/src/modules/gameinput/haptics.rs) —
  PadHaptics capture and DualSense WASAPI output.
- [Current VODKA Steam output implementation](../../crates/larp-hle/src/modules/gameinput/sdl.rs) —
  Triton trigger and PCM output paths.
