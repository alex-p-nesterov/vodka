# Steam Controller haptics: implementation changes and code review

**Status snapshot:** 2026-12-17  
**Branch:** release-candidate/dualsense-trigger-only  
**Base code revision:** b5234b1e8a2c92e8ba9251672960e74b6979e570  
**Scope:** implementation walkthrough, source-level analysis and remaining risks.
No physical-device acceptance result is claimed.

This document supersedes the earlier proposal-only diagnosis. It describes what
the RC code now does, where the data moves, which cases are intentionally
unsupported, and what still needs tests or hardware measurements.

## Executive summary

| Area | Implemented in RC | Still open |
|---|---|---|
| Trigger source | Steam consumes GameInput L2/R2 and the active PlayStation trigger state | Source frequency is not preserved; resistance/weapon modes are not emulated |
| Trigger output | Per-side 0x83 grip tones with finite duration and renewal | The 185 Hz carrier and side mapping remain hardware-unverified; diagnostics are limited |
| PCM output | Deliberately disabled: SteamPad.pcm is always None; no Triton PCM sink is created | PCM tests remain in source but this branch does not exercise or send PCM |
| PCM DSP | Not active in this branch | DSP implementation remains on the PCM-enabled RC |
| PCM delivery | No `0x86`/`0x88` reports are produced by this branch | Use the PCM-enabled RC for PCM validation |

## 1. Trigger haptics: source and translation

### 1.1 Runtime gates

The Steam tone route is available only when all required conditions are met:

1. LARP_STEAM_CONTROLLER enables the mapper.
2. LARP_STEAM_TRIGGER_HAPTICS enables the trigger-to-grip route.
3. The SDL device is one of the supported Triton IDs: VID 0x28DE, PID
   0x1302 (USB), 0x1304 (Puck) or 0x1305 (Nereid).
4. The per-device secondary HIDAPI output handle opens.
5. The global feedback gate is enabled.

Settings are read during startup/device-state construction. Restart the process
after changing the launcher options or their environment equivalents.

GameInput builds the pad DeviceInfo once when the Hub creates its virtual
device. The rumble_motors mask is 0xF (low/high/L2/R2) when
playstation::hooks_enabled() or the Steam trigger route is configured; it is
0x3 (low/high only) otherwise. Changing a setting after the Hub exists does
not rewrite this advertised capability. A process restart is required.

### 1.2 Data flow through the code

The two producer paths converge at the SDL owner thread:

**Scalar GameInput source**

gameinput.rs::set_rumble
→ steam::set_trigger_rumble_levels(left, right)
→ two atomic float bit patterns
→ steam::trigger_rumble_levels()
→ SDL trigger-output translation.

The callback stores L2/R2 independently of whether a PlayStation controller is
connected. If feedback is muted, it clears the Steam trigger levels and returns.
When the PlayStation route itself is active, the callback also calls
playstation::set_levels so the Sony backend can consume the same scalar input.

**Native PlayStation source**

The PlayStation Pad::Apply hook uses playstation::capture to retain the
latest native program per trigger. The title generally sends these programs
when an effect changes rather than every frame, so the latest program remains
active until a later program or release replaces it.

playstation::triggers() combines the stored native HOOKED program and the
scalar LEVELS program independently for left and right. A native program wins
for its own side; scalar trigger rumble is used on the other side when no native
program exists. The accessor is gated by release state, the global feedback
gate and playstation::enabled().

In Auto, PlayStation trigger effects are active only when the PlayStation
route is not disabled and a PlayStation pad is currently connected. The hook
may be installed in standby, but an inactive PlayStation source yields an empty
native state. The independent GameInput scalar levels remain available to the
Steam backend as fallback.

**Steam consumer**

On each SDL polling tick, Thread::trigger_haptics obtains:

- the latest scalar Steam fallback from steam::trigger_rumble_levels();
- the resolved per-side PlayStation state from playstation::triggers().

It passes both sides through steam_trigger_level and then sends 0x83
reports to every connected Steam pad that has its trigger route and HID output
handle enabled.

### 1.3 Native program mapping

The adapter in sdl.rs::steam_trigger_level is intentionally not a general
DualSense-to-Triton trigger translator:

| Encoded mode | Meaning in the PlayStation state | Triton adapter behavior |
|---|---|---|
| 0x00 | No encoded program | Use scalar GameInput fallback |
| 0x05 | Explicit release | Return zero; stop renewing the tone |
| 0x26 | Adaptive-trigger vibration | Decode active-zone mask and packed 3-bit amplitudes; choose the maximum active zone and normalize its strength by 8 |
| 0x21 | Feedback/resistance | Do not emulate; log once and return zero |
| 0x25 | Weapon/resistance | Do not emulate; log once and return zero |
| Other | Unknown or unsupported mode | Use scalar fallback |

This is a defensible first adapter: it carries vibration intensity without
claiming that a grip actuator can reproduce adaptive-trigger resistance. It
also means that a native resistance program takes precedence over scalar
fallback for that side and therefore produces no Steam tone while active.

The native vibration source includes a frequency parameter, but the adapter
currently discards it. Triton output still uses the fixed 185 Hz carrier,
250 ms tone duration, left/right grip sides 3/4, 150 ms renewal and 30 ms
minimum gain-update gap. Frequency-aware mapping remains unimplemented.

The same computed left/right levels are iterated over all Steam pads with the
route enabled. There is no source-to-specific-Steam-device association in this
bridge. With more than one eligible Steam controller connected, each receives
the same trigger effect.

The 0x83 report layout and side table are based on community reverse
engineering, not an official Valve application specification. A successful
write confirms only host-side acceptance, not physical actuator response.

## 2. PCM bridge: retained source reference, disabled in this branch

The trigger-only RC intentionally sets each SteamPad PCM state to `None` and
removes PCM as a reason to open the raw HIDAPI output handle. The SDL polling
method therefore finds no PCM sink, keeps the Steam PCM consumer inactive and
never arms or sends `0x86`/`0x88` reports. The shared DualSense PadHaptics
producer and DualSense output path are not modified. The technical notes below
are retained as reference for the separate PCM-enabled RC, not as active
behavior or acceptance evidence for this branch.

### 2.1 Capture and producer queue

The mixer hook in haptics.rs::output_step captures the game's 48 kHz stereo
float PadHaptics submix. When the global feedback gate allows output, the
same source frames are submitted to the existing DualSense ring and to
steam::push_pcm_samples. This is a software mix tap; no audio is read from
the physical DualSense.

The Steam producer queue is a separate 4,800-frame stereo queue (about 100 ms
at 48 kHz). The mixer callback uses try_lock:

- non-finite samples become zero and finite samples are clamped to [-1, 1];
- when the queue is full, the oldest frame is removed before adding a new one;
- when try_lock fails, the callback block is dropped rather than waiting.

Neither queue overflow nor try_lock failure increments a public diagnostic
counter today. The callback never performs HID I/O.

### 2.2 FIR, gain and limiter

TritonPcmState::ingest in sdl.rs processes the frames on the SDL owner
thread:

1. Samples are sanitized and written into a persistent 48-frame circular
   history for left and right channels.
2. The 48-tap low-pass FIR is applied before decimation.
3. One output frame is produced for every six input frames (48 kHz → 8 kHz).
4. The Steam-only gain is applied.
5. soft_clip_pcm leaves values linear up to 0.85 and applies a bounded
   tanh soft knee above that level.
6. The result is converted to signed 16-bit and appended to the pending queue.

The filter state survives mixer callback boundaries and is reset on stream
disarm, output failure and teardown. This removes the old six-sample
arithmetic-average decimator and avoids resetting the FIR waveform at every
callback. The fixed FIR coefficients have not yet been measured for pass-band,
stop-band or controller-specific response; do not describe them as a final
haptic equalizer.

Steam gain is controlled by LARP_STEAM_PCM_GAIN_DB:

| Property | Value |
|---|---|
| Default | +6 dB |
| Range | -12 dB to +18 dB |
| Invalid/missing value | +6 dB fallback |
| Application | When TritonPcmState is constructed |
| Limiter knee | 0.85 |

This gain is applied only in the Steam PCM sink. It does not change the
DualSense LARP_HAPTICS_GAIN_DB or the WASAPI player.

The pending 8 kHz queue is capped at 320 frames. On overflow, the oldest
output frame is dropped. No queue-watermark, RMS, clipping or drop counter is
currently exposed.

### 2.3 Packetizer, clock and lifecycle

The stream uses 0x86 to configure the internal output target and 0x88 for
fixed 64-byte PCM packets:

| Transport | Mode | Format | Frames per packet | Nominal period |
|---|---:|---|---:|---:|
| USB 0x1302 | 0 | Stereo signed 16-bit | 15 | 1.875 ms |
| Puck/Nereid 0x1304/0x1305 | 8 | Stereo G.711 μ-law | 31 | 3.875 ms |

The output target is INT_BOTH. Packet construction keeps left and right data
in separate report regions. If fewer frames are available than a packet
requires, the remaining packet slots are filled with silence.

The SDL thread ticks at a 1 ms cadence and sends at most one packet per tick.
Therefore the nominal 1.875 ms USB and 3.875 ms Puck intervals are quantized
by the polling loop: under an ideal 1 ms tick they are serviced at roughly
2 ms and 4 ms respectively. That gives about 7.5 kHz for USB and 7.75 kHz for
Puck, below the 8 kHz production rate. Real scheduling jitter can reduce the
rate further. This is a code-derived throughput risk, not a physical
measurement. It can cause the pending queue to grow and discard old frames;
packet underflow can instead insert silence.

The stream is disarmed before arming, waits 10 ms before enabling, and has a
two-second content hangover before idle disarm. HID output failure stops the
stream, clears pending/filter state and enters a 250 ms retry backoff. The
code intentionally does not read report 0x44 from the secondary HID handle
because that could compete with SDL's own input-report reader.

The PCM owner chooses the first eligible Steam sink found in the SDL pad
array. If multiple eligible Steam pads are connected, PCM is sent to that
first sink; unlike trigger haptics, it is not broadcast.

## 3. Code-review findings and remaining work

| Priority | Finding | Consequence / next step |
|---|---|---|
| High | PCM packet deadlines are finer than the 1 ms polling cadence | Move packet pacing to a high-resolution monotonic scheduler while retaining SDL/HID ownership; measure actual packet intervals |
| High | No counters for producer try_lock drops, source queue overflow, pending queue overflow or packet zero-padding | Add per-sink counters and queue watermarks; do not block the mixer callback |
| Medium | Native vibration frequency is ignored | Map the PlayStation frequency field only after confirming Triton tone semantics and hardware response |
| Medium | Resistance/weapon programs deliberately return zero | Document unsupported capability or add a separately approved, explicitly approximate mapping |
| Medium | Trigger source is global and not tied to a Steam device identity | Add target selection/generation if multiple simultaneous Steam pads must be supported independently |
| Medium | FIR coefficients and gain default are not hardware calibrated | Measure USB first, then Puck/Nereid separately; retain independent transport profiles if measurements justify them |
| Low | 0x44 stream status is not consumed | Preserve current single-owner input boundary; route status through SDL's reader if later required |

## 4. Software tests and evidence boundary

The RC source adds tests for:

- native vibration amplitude extraction, scalar fallback, release and refusal
  to misrepresent resistance as vibration;
- soft limiter finite/bounded output and linear region;
- FIR unity coefficient sum and state continuity across separate ingest
  calls;
- existing PCM packet layout, transport mode, downsampled frame count and
  μ-law conversion.

These are source-level test cases, not a claim that the suite has passed.
For code revision b5234b1e8a2c92e8ba9251672960e74b6979e570, GitHub returned no
commit status checks or workflow runs in the push query. No physical
USB/Puck/Nereid output test is recorded. Keep the following evidence separate:

1. code review and unit-test presence;
2. successful local/CI test execution;
3. successful HID writes;
4. physical left/right actuator response and tactile quality.

## 5. Hardware acceptance checklist

### Trigger output

- [ ] Verify left and right grip actuators independently on USB.
- [ ] Repeat on Puck and Nereid.
- [ ] Test scalar L2/R2 fallback with the PlayStation route disabled.
- [ ] Test native 0x26 vibration with the PlayStation trigger hook active.
- [ ] Confirm 0x21/0x25 are skipped with the expected warning.
- [ ] Measure release tail after a native 0x05 release, mute and disconnect.
- [ ] Compare source frequency/amplitude with the fixed 185 Hz Triton result.

### PCM output

- [ ] Play deterministic impulses, sweeps and left-only/right-only signals.
- [ ] Sweep LARP_STEAM_PCM_GAIN_DB while observing clipping.
- [ ] Measure FIR frequency response and transient delay.
- [ ] Timestamp 0x88 packets and check for sustained 8 kHz delivery.
- [ ] Record queue growth, drops and zero-padded packets.
- [ ] Repeat USB s16, Puck μ-law and Nereid μ-law independently.
- [ ] Record firmware, PID, transport, SDL version and observed actuators.

## References

The following are community reverse-engineering or implementation references,
not official Valve specifications:

- [SC2 research: haptic and audio output reports](https://github.com/CouchTurtle/sc2-research/blob/main/docs/HAPTICS.md) —
  report layouts, side tables, PCM formats and stream feedback report.
- [PadForge: Steam Controller haptics internals](https://padforge.org/docs/reference/steam-controller-haptics-internals/) —
  PCM low-pass/resampling architecture, transport-specific behavior and
  diagnostics. Its hardware-measured 250 Hz filter reference is not a universal
  cutoff recommendation.
- [FlexInput Steam haptics implementation](https://github.com/x-iso/FlexInput/blob/main/crates/devices/src/steam_haptics.rs) —
  community Triton tone-report reference.
- [GameInput entry points](../../crates/larp-hle/src/modules/gameinput.rs) —
  trigger channel capability and SetRumble producer.
- [PlayStation trigger integration](../../crates/larp-hle/src/modules/gameinput/playstation.rs) —
  native trigger capture and effective per-side state.
- [PlayStation trigger encoder](../../crates/larp-hle/src/modules/gameinput/ps5_trigger.rs) —
  encoded mode definitions and Sony-side effect conversion.
- [Steam Controller source and queues](../../crates/larp-hle/src/modules/gameinput/steam.rs) —
  scalar trigger state and PCM producer queue.
- [Steam/Triton output implementation](../../crates/larp-hle/src/modules/gameinput/sdl.rs) —
  effect translation, FIR, limiter, packetizer and output lifecycle.
- [PadHaptics capture](../../crates/larp-hle/src/modules/gameinput/haptics.rs) —
  48 kHz source capture and DualSense/Steam fan-out.