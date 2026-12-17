# Controller haptics: shared routing and device-specific backends

**Assessment date:** 2026-12-17  
**Inspected branch:** \`feature/dualsense-steam-pcm-bridge\`  
**Inspected source revision:** \`4b7331ac60ec6be64b0a53ab58a6c27171c8c8a8\`

## Executive assessment

A shared haptics abstraction for DualSense and Steam Controller is feasible and is
worth doing incrementally. The right boundary is a **common semantic effect
router with per-device output backends**, not one universal HID/audio driver and
not one thread that performs every controller write.

The project already has two useful pieces of the future design:

1. GameInput's \`SetRumble\` callback is a shared producer for low/high rumble and
   independent left/right trigger-rumble levels. \`Hub::rumble\`, \`MotorTarget\`
   and \`motor_updates\` already provide a small routing abstraction for ordinary
   rumble.
2. The title's \`PadHaptics\` mixer hook already fans the same stereo PCM source
   out to a DualSense ring buffer and an optional Steam PCM queue.

The rest is split across device-specific modules and threads. A common layer can
centralize effect ownership, target selection, enable/mute generation, bounded
submission, lifecycle and telemetry while leaving report encoding, timing and
hardware I/O with the backend that owns the device.

**Recommendation:** introduce a common router/control plane in stages. Keep
DualSense HID, DualSense WASAPI, Steam SDL/HIDAPI and ordinary host rumble as
separate sinks. Do not try to translate every effect type to every controller:
the capability model must allow an effect to be unsupported or deliberately
mapped to a documented fallback.

## What exists today

### Producers and paths

| Effect source | Current producer | Current delivery | Scope |
|---|---|---|---|
| GameInput low/high rumble | \`gameinput.rs::set_rumble\` | \`Feedback::motors\` → \`Hub::rumble\` → \`MotorTarget\` → host rumbler or PlayStation HID | Shared input; selected targets depend on DualSense mode |
| GameInput L2/R2 trigger rumble | Same \`SetRumble\` callback | DualSense: \`playstation::set_levels\`; Steam: atomics in \`steam.rs\` → SDL thread → Triton tone report \`0x83\` | Same source values, two device-specific interpretations |
| Explicit DualSense trigger programs | \`playstation::capture\` observes the title's Pad Apply effect list | DualSense trigger encoder and per-pad HID report writer | DualSense-only; resistance/trigger-position semantics |
| Game \`PadHaptics\` stereo submix | \`haptics.rs::output_step\` copies the mixer's 48 kHz stereo frames | DualSense ring → WASAPI 4-channel USB audio endpoint; optional Steam queue → SDL thread → HID PCM \`0x86\`/\`0x88\` | One source already fans out to both backends |
| Steam touchpad click/tick | \`steam.rs::Processor\` emits semantic left/right events | SDL owner thread → report \`0x82\` (or optional SDL short-effect path) | Steam-specific input semantics and actuator selection |
| Steam ordinary low/high rumble | Shared low/high request reaches the SDL source's rumble callback | SDL owner thread → \`SDL_RumbleGamepad\` | Host/SDL path, separate from Steam raw-HID effects |

### Current trigger-rumble contract (GameInput L2/R2)

The trigger-rumble path is shared at the producer boundary, but the output
translation is deliberately device-specific:

1. The game's `GameInput::SetRumble` supplies four scalar values in one call:
   low-frequency motor, high-frequency motor, left trigger and right trigger.
   The two trigger values are captured independently by
   `steam::set_trigger_rumble_levels`; this capture does not depend on a
   DualSense being connected.
2. When the PlayStation route is enabled,
   `playstation::set_levels` consumes the same left/right levels and converts
   them to Sony trigger-rumble effects for the DualSense HID report path.
   Explicit DualSense adaptive-trigger programs observed through Pad Apply
   remain a separate effect type and code path.
3. When Steam Controller support and the **Steam Controller Trigger Haptics**
   option are enabled, the SDL polling thread consumes the stored levels and
   emits independent Triton tone reports (`0x83`) to the corresponding grip
   actuators: side `3` for left and side `4` for right. The current mapping
   uses a 185 Hz carrier, gain mapped from the scalar level to -23..0 dB, and
   a finite 250 ms tone. Active channels are renewed every 150 ms; a changed
   level can be sent after a 30 ms minimum gap. A zero value stops renewal and
   the finite tone expires naturally (up to 250 ms release tail).
4. The GameInput device advertises the independent trigger channels when the
   PlayStation hooks or the opt-in Steam trigger route can consume them. Steam
   trigger haptics default to off; this is not enabled merely by activating
   the mapper, trackpad haptics or PCM bridge.

This is **trigger-rumble emulation**, not adaptive-trigger resistance. On
Steam Controller the two trigger values are represented by tones on the
matching left/right grip-side actuators; there is no dedicated motor inside
the triggers and no change to trigger travel or resistance. The Triton
`0x83` report shape and side values are based on community reverse
engineering, not an official Valve application specification.

The two outputs are requested from the same game-provided values, but they
are not necessarily active simultaneously: each backend still requires its
own device, route and settings. A successful HID write is not evidence that
the expected physical actuator responded. USB and Puck hardware validation
remains outstanding; see
[`steam-controller-haptics-roadmap.md`](steam-controller-haptics-roadmap.md)
for the current validation checklist and evidence boundary.

The shared GameInput entry points and routing are in
[\`gameinput.rs\`](../crates/larp-hle/src/modules/gameinput.rs). The global mute
and generation token are in
[\`feedback.rs\`](../crates/larp-hle/src/modules/gameinput/feedback.rs).

DualSense capture, trigger state and HID output are in
[\`playstation.rs\`](../crates/larp-hle/src/modules/gameinput/playstation.rs)
and [\`ps5_trigger.rs\`](../crates/larp-hle/src/modules/gameinput/ps5_trigger.rs).
The DualSense PadHaptics hook and WASAPI player are in
[\`haptics.rs\`](../crates/larp-hle/src/modules/gameinput/haptics.rs).

Steam semantic events, trigger levels and its PCM producer queue are in
[\`steam.rs\`](../crates/larp-hle/src/modules/gameinput/steam.rs). SDL device
ownership, report encoders, per-pad state, rumble, trigger tone and PCM output
are in [\`sdl.rs\`](../crates/larp-hle/src/modules/gameinput/sdl.rs).

### Existing shared behaviour

- \`Feedback\` provides a generation-based global feedback gate. Muting invalidates
  previously queued motor requests and clears trigger/PCM state.
- \`MotorTarget\` and \`motor_updates\` already model target changes and send a
  zero request to a departed target before starting a replacement.
- \`SetRumble\` stores left/right trigger levels even when a PlayStation pad is not
  present, so the Steam backend can consume the same game-provided values.
- The PadHaptics mixer hook captures the source once and calls both the DualSense
  ring path and the optional Steam PCM producer. The Steam consumer is activated
  only while a matching pad/output handle is available.
- DualSense and Steam outputs are therefore not completely isolated today:
  selected source signals are already shared. What is missing is a single
  explicit registry/router and a stable effect contract between producers and
  output sinks.

## Why the low-level output cannot be unified

The two controllers do not expose one interchangeable output protocol.

| Concern | DualSense | Steam Controller (Triton) |
|---|---|---|
| Standard motor rumble | Sony HID output report; USB/Bluetooth layouts and Bluetooth CRC | SDL gamepad rumble path; Triton-specific HID report behaviour is below SDL |
| Trigger-specific scalar rumble | Converted to DualSense trigger effects through the Sony trigger encoder | Emulated as finite tones on grip actuators using Triton \`0x83\`, sides 3/4 |
| Explicit trigger effect | Adaptive-trigger modes, per-trigger parameter arrays and release mode | No equivalent adaptive resistance API in this implementation |
| Game PCM haptics | 48 kHz stereo software mix rendered to channels 3/4 of a 4-channel DualSense USB audio endpoint | 48 kHz source is downsampled to 8 kHz, converted to USB S16 or Puck μ-law, then sent as fixed \`0x88\` reports after \`0x86\` setup |
| Discrete surface feedback | No matching Steam-style trackpad tick/click contract in the current path | Left/right touchpad click/tick semantic effects, usually report \`0x82\` |
| Connection identity/lifecycle | Windows HID path, per-pad connection ID, per-pad reader thread and overlapped I/O | SDL joystick ID, SDL-owned polling thread and a separate HIDAPI output handle |
| Stop/release | Zero rumble plus explicit adaptive-trigger release; pending reads are cancelled and reader threads are joined/waited | SDL rumble stop; finite \`0x83\` tone expires if not renewed; PCM stream is explicitly disarmed |

Consequences:

- A shared function that writes bytes cannot be safe: report IDs, lengths,
  payloads, transport requirements and stop semantics differ.
- A single universal "trigger effect" must not imply adaptive resistance on Steam.
  The Steam implementation only emulates the game's trigger-rumble strength
  through a grip-side haptic actuator.
- A common PCM type is useful, but a common PCM packetizer is not. Sample rate,
  channel layout, conversion, packet cadence, buffering and output transport are
  backend responsibilities.
- A central output thread would violate current ownership constraints. SDL calls
  and Steam HIDAPI handles belong to the SDL thread; a Sony HID handle is read and
  written by its pad reader; the DualSense audio endpoint is initialized and
  rendered by its COM/WASAPI player thread.

## Proposed architecture

### 1. Common semantic effect model

Add a small device-independent model for effects as the game or mapper expresses
them. It should preserve semantics rather than prematurely convert everything
to a generic amplitude:

- \`Rumble { low, high }\` — GameInput's ordinary motor request.
- \`TriggerRumble { left, right }\` — scalar L2/R2 feedback from GameInput.
- \`TriggerProgram { left, right }\` — explicit trigger-mode/program effects
  observed from Pad Apply. Keep this typed as a trigger program, not as rumble.
- \`PadAudio { sample_rate, channels, frames }\` — the game's stereo PadHaptics
  submix. Treat this as a streaming data plane, not a series of control events.
- \`SurfaceHaptic { surface, gesture }\` — semantic click/tick events where a
  backend supports them. It is acceptable for only one backend to advertise this.

Use normalized, validated scalar values at the common boundary. NaN and
infinity become silence; levels are clamped. Preserve event ordering and use
connection generations so queued effects for a disconnected device cannot be
replayed on a newly connected device.

### 2. Common router and target policy

A \`HapticRouter\` (name illustrative) should be responsible for:

- receiving producer events without performing device I/O;
- applying the global feedback/mute generation once;
- resolving the target set using the existing Auto/Both/Native routing policy;
- checking each sink's declared capabilities;
- fan-out to the selected sinks, including simultaneous delivery when policy
  explicitly chooses both;
- invalidating stale events on mute, disconnect, replacement and shutdown;
- broadcasting stop/release requests and collecting per-sink diagnostics.

Do not change the existing target-selection semantics as part of the first
migration. In particular, ordinary rumble currently has explicit logic to avoid
vibrating an unintended host pad or a duplicate HID representation in Auto mode.
Preserve that behaviour behind the router and add parallel fan-out only where the
current mode/policy already allows it or a later explicit option requests it.

A useful identity is a backend kind plus a monotonically increasing connection
generation, not a raw OS handle. The router should never own or move a native
handle between threads.

### 3. Device output backends

Keep separate sinks with their own owner threads and encoders:

- **DualSense HID sink:** owns per-pad Sony report state, rumble, adaptive-trigger
  programs, Bluetooth CRC and explicit trigger release. Continue to write from
  the existing per-pad reader/owner thread.
- **DualSense audio sink:** owns the WASAPI endpoint, channel negotiation, ring
  buffer and audio render loop. It is separate from the Sony HID sink even
  though both target the same physical controller.
- **Steam/Triton sink:** owns the SDL poll thread, SDL gamepad handle, HIDAPI
  output handle, trackpad reports, trigger-tone renewals, PCM arm/disarm and
  transport-specific encoding.
- **Host rumble sink:** keeps SDL/XInput rumble calls on the existing source
  owner thread. Do not force this into either controller's raw-HID backend.

The router talks to a sink through a bounded mailbox/queue or a non-blocking
submission method. The sink consumes requests on its existing owner thread.
No producer callback should synchronously wait for a HID, SDL or WASAPI write.

### 4. Separate control and streaming data planes

Control effects (rumble levels, trigger programs, clicks/ticks, stop) can use a
typed event queue with latest-value coalescing for continuous levels. PCM needs
a separate bounded audio queue per sink:

- bounded latency, explicit overflow/drop policy and per-sink accounting;
- no device I/O on the mixer's callback;
- independent resampling/encoding/packetization per backend;
- a stream generation so old samples are discarded after mute, disconnect or
  re-arm.

The current DualSense ring and Steam try-lock queue already demonstrate why one
shared unbounded queue or one lock is inappropriate. The common layer may own
the fan-out decision and source-frame contract, but each sink should retain its
own buffer and clock.

## Recommended migration plan

### Phase 1 — Extract routing, leave transports untouched

Move or wrap the common pieces first:

- effect types and common level validation;
- global feedback generation/mute gate;
- target identity and target-selection policy;
- stop/release fan-out and stale-generation handling;
- small router tests for Auto/Both target selection and disconnected targets.

Keep existing calls and output code behind adapters. This phase should not
change report bytes, timing, device discovery, SDL version checks, WASAPI setup
or launcher behaviour.

### Phase 2 — Adapt the existing rumble paths

Implement adapters for host rumble, Sony HID rumble and Triton SDL/HID rumble.
Move \`MotorTarget\` dispatch through the router while preserving
\`motor_updates\` behaviour. Route \`TriggerRumble\` as a typed event to the
DualSense trigger-rumble encoder and the opt-in Triton grip-tone encoder.
Retain per-backend intensity and capability rules.

This is the most direct shared contract because the game already sends both
channels through one GameInput callback.

### Phase 3 — Register and fan out PCM sinks

Represent the mixer output as one common stereo-frame source, then register
DualSense audio and Steam PCM consumers independently. Keep their buffers,
clocking and conversions backend-local. Ensure that enabling a Steam PCM sink
does not accidentally start or require a DualSense WASAPI endpoint.

This phase mostly formalizes the existing fan-out in \`haptics.rs\`; it should
not rewrite either packetizer/player.

### Phase 4 — Add capability-specific effects and lifecycle

Add explicit capability declarations and per-sink release behaviour for
DualSense trigger programs and Steam surface haptics. A sink must be allowed to
decline an unsupported effect rather than silently translate it. Test
disconnect/reconnect, mute/unmute, process exit, failed writes and queue
overflow independently for each backend.

## Non-goals and invariants

- Do not replace Sony or Triton report encoders with a generic byte writer.
- Do not claim Steam has adaptive trigger resistance; \`0x83\` remains grip-side
  haptic emulation.
- Do not turn DualSense PadHaptics into raw HID PCM; its current USB audio
  endpoint is a distinct transport.
- Do not run SDL APIs or use the SDL-owned HIDAPI handle from a new worker.
- Do not move Sony overlapped HID I/O away from its reader/owner thread.
- Do not block the title's mixer callback or GameInput \`SetRumble\` callback on
  output-device I/O.
- Do not change Auto/Both/Native target policy, default settings or haptics
  intensity curves as an incidental part of the extraction.
- Do not call a host write success proof of physical actuator behaviour.
  Hardware validation remains a separate release gate.

## Test and validation requirements

Before any runtime refactor is merged, cover at least:

1. Router unit tests for Auto/Both/Native target sets, target replacement,
   stop-before-replacement and disconnect generation invalidation.
2. Shared gate tests for mute, unmute, stale events, NaN/infinity and clamping.
3. Per-backend golden report tests: Sony USB and Bluetooth (including CRC and
   trigger release), Triton \`0x82\`, \`0x83\`, \`0x86\` and \`0x88\`.
4. PCM queue tests for bounded latency, overflow policy, independent consumer
   state and no stale audio after stop/reconnect.
5. Concurrency tests showing that each backend is called only from its owner
   thread and that a slow or failed sink does not block the other sink.
6. Windows CI plus physical tests on DualSense USB/Bluetooth and Steam USB/Puck.
   Record the actual actuator, firmware, transport and report/API result.

## Final recommendation

**Proceed with a shared router, not a shared driver.** The current code has enough
common semantics to justify a router, and the existing rumble dispatcher and
PadHaptics fan-out provide safe migration points. Keep all transport, encoders,
device-specific effect translation and worker ownership separate. This yields
parallel delivery and one place for global policy without sacrificing the
protocol-specific behaviour each controller requires.
