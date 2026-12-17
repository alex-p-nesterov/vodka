# Controller haptics: shared routing and device-specific backends

**Assessment date:** 2026-12-17  
**Inspected branch:** `release-candidate/dualsense-trigger-only`

## Executive assessment

A shared haptics abstraction for DualSense and Steam Controller is feasible
and is worth doing incrementally. The useful boundary is a **common semantic
effect router with per-device output backends**, not one universal HID driver
and not one thread that performs every controller write.

The current shared contract is strongest around GameInput rumble and trigger
state. Each device must retain its own report encoder, timing, capability
checks and hardware-I/O owner.

**Recommendation:** introduce a common router/control plane in stages. Keep
DualSense HID, Steam SDL/HIDAPI and ordinary host rumble as separate sinks.
Do not translate every effect type to every controller: a backend must be
able to decline an unsupported effect or use a clearly documented fallback.

## What exists today

### Producers and paths

| Effect source | Current producer | Current delivery | Scope |
|---|---|---|---|
| GameInput low/high rumble | `gameinput.rs::set_rumble` | `Feedback::motors` → `Hub::rumble` → `MotorTarget` → host rumbler or PlayStation HID | Shared input; selected targets depend on DualSense mode |
| GameInput L2/R2 trigger rumble | Same `SetRumble` callback | DualSense: `playstation::set_levels`; Steam: atomics in `steam.rs` → SDL thread → Triton tone report `0x83` | Shared source values, device-specific translation |
| Explicit DualSense trigger programs | `playstation::capture` observes the title's Pad Apply effect list | DualSense: Sony trigger encoder; Steam: `playstation::triggers()` → `steam_trigger_level` → Triton `0x83` for vibration mode `0x26` | Native vibration is bridged; resistance/weapon modes remain unsupported on Steam |
| Steam touchpad click/tick | `steam.rs::Processor` emits semantic left/right events | SDL owner thread → report `0x82` (or optional SDL short-effect path) | Steam-specific input semantics and actuator selection |
| Steam ordinary low/high rumble | Shared low/high request reaches the SDL source's rumble callback | SDL owner thread → `SDL_RumbleGamepad` | Host/SDL path, separate from Steam raw-HID effects |

### Current trigger-rumble and native-program contract

The trigger source is shared, but the outputs retain different semantics and
encoders:

1. GameInput `SetRumble` supplies low/high general rumble plus independent
   left/right trigger channels. `gameinput.rs::set_rumble` stores the two
   trigger values in Steam atomics regardless of PlayStation device presence.
   If the PlayStation route is active, it also updates
   `playstation::set_levels`.
2. The PlayStation hook captures native per-trigger programs from the title's
   Pad Apply effect list. `playstation::triggers()` resolves each side
   independently: a captured native program takes precedence on that side;
   otherwise the GameInput scalar trigger level is used. Its output is gated
   by the PlayStation trigger configuration, runtime connected state in Auto,
   the global feedback gate and release state.
3. The Steam SDL thread reads both the resolved PlayStation trigger state and
   the raw scalar Steam fallback. The adapter maps native vibration mode
   `0x26` to a grip tone using the strongest active-zone amplitude. Release
   `0x05` stops renewal. Resistance/feedback `0x21` and weapon `0x25` are
   deliberately not translated into vibration and produce a warning.
4. The Triton `0x83` report uses a fixed 185 Hz carrier, finite 250 ms
   duration, gain -23..0 dB, side 3 left and side 4 right, with 150 ms renewal
   and a 30 ms minimum gain-update gap. The source vibration frequency is not
   preserved yet.
5. GameInput advertises L2/R2 channels (`rumble_motors = 0xF`) when
   PlayStation hooks or the opt-in Steam trigger route are configured;
   otherwise it advertises only low/high (`0x3`). This capability is created
   with the GameInput DeviceInfo and does not change dynamically after Hub
   creation. Steam trigger haptics still default to off.

This is a narrow bridge from a shared PlayStation trigger-state accessor to
the Triton grip-tone backend, not a general-purpose semantic event bus. It
does not make Steam adaptive trigger resistance: the controller has no
supported equivalent in this path. The current trigger source is global
rather than associated with a specific Steam pad, so multiple eligible Steam
pads receive the same left/right levels.

The shared GameInput entry points and routing are in
[gameinput.rs](../../crates/larp-hle/src/modules/gameinput.rs). The global mute
and generation token are in
[feedback.rs](../../crates/larp-hle/src/modules/gameinput/feedback.rs).

DualSense capture, trigger state and HID output are in
[playstation.rs](../../crates/larp-hle/src/modules/gameinput/playstation.rs)
and [ps5_trigger.rs](../../crates/larp-hle/src/modules/gameinput/ps5_trigger.rs).

Steam semantic events and trigger levels are in
[steam.rs](../../crates/larp-hle/src/modules/gameinput/steam.rs). SDL device
ownership, report encoders, per-pad state, rumble and trigger tones are in
[sdl.rs](../../crates/larp-hle/src/modules/gameinput/sdl.rs).

## Why the low-level output cannot be unified

The two controllers do not expose one interchangeable output protocol.

| Concern | DualSense | Steam Controller (Triton) |
|---|---|---|
| Standard motor rumble | Sony HID output report; USB/Bluetooth layouts and Bluetooth CRC | SDL gamepad rumble path; Triton-specific HID report behaviour is below SDL |
| Trigger-specific scalar rumble | Converted to DualSense trigger effects through the Sony trigger encoder | Emulated as finite tones on grip actuators using Triton `0x83`, sides 3/4 |
| Explicit trigger effect | Adaptive-trigger modes, per-trigger parameter arrays and release mode | No equivalent adaptive resistance API in this implementation |
| Discrete surface feedback | No matching Steam-style trackpad tick/click contract in the current path | Left/right touchpad click/tick semantic effects, usually report `0x82` |
| Connection identity/lifecycle | Windows HID path, per-pad connection ID, per-pad reader thread and overlapped I/O | SDL joystick ID, SDL-owned polling thread and a separate HIDAPI output handle |
| Stop/release | Zero rumble plus explicit adaptive-trigger release; pending reads are cancelled and reader threads are joined/waited | SDL rumble stop; finite `0x83` tone expires if not renewed |

Consequences:

- A shared function that writes bytes cannot be safe: report IDs, lengths,
  payloads, transport requirements and stop semantics differ.
- A single universal "trigger effect" must not imply adaptive resistance on
  Steam. The Steam implementation only emulates the game's trigger-rumble
  strength through a grip-side haptic actuator.
- A central output thread would violate current ownership constraints. SDL
  calls and Steam HIDAPI handles belong to the SDL thread; a Sony HID handle is
  read and written by its pad reader.

## Proposed architecture

### 1. Common semantic effect model

Add a small device-independent model for effects as the game or mapper expresses
them. Preserve semantics rather than prematurely converting everything to a
generic amplitude:

- `Rumble { low, high }` — GameInput's ordinary motor request.
- `TriggerRumble { left, right }` — scalar L2/R2 feedback from GameInput.
- `TriggerProgram { left, right }` — explicit trigger-mode/program effects
  observed from Pad Apply. Keep this typed as a trigger program, not as rumble.
- `SurfaceHaptic { surface, gesture }` — semantic click/tick events where a
  backend supports them. It is acceptable for only one backend to advertise this.

Use normalized, validated scalar values at the common boundary. NaN and
infinity become silence; levels are clamped. Preserve event ordering and use
connection generations so queued effects for a disconnected device cannot be
replayed on a newly connected device.

### 2. Common router and target policy

A `HapticRouter` (name illustrative) should be responsible for:

- receiving producer events without performing device I/O;
- applying the global feedback/mute generation once;
- resolving the target set using the existing Auto/Both/Native routing policy;
- checking each sink's declared capabilities;
- fan-out to the selected sinks, including simultaneous delivery when policy
  explicitly chooses both;
- invalidating stale events on mute, disconnect, replacement and shutdown;
- broadcasting stop/release requests and collecting per-sink diagnostics.

Do not change existing target-selection semantics as part of the first
migration. Ordinary rumble currently has explicit logic to avoid vibrating an
unintended host pad or a duplicate HID representation in Auto mode. Preserve
that behaviour behind the router and add fan-out only where the current
mode/policy already allows it or a later explicit option requests it.

A useful identity is a backend kind plus a monotonically increasing connection
generation, not a raw OS handle. The router should never own or move a native
handle between threads.

### 3. Device output backends

Keep separate sinks with their own owner threads and encoders:

- **DualSense HID sink:** owns per-pad Sony report state, rumble,
  adaptive-trigger programs, Bluetooth CRC and explicit trigger release.
  Continue to write from the existing per-pad reader/owner thread.
- **Steam/Triton sink:** owns the SDL poll thread, SDL gamepad handle,
  HIDAPI output handle, trackpad reports and trigger-tone renewals.
- **Host rumble sink:** keeps SDL/XInput rumble calls on the existing source
  owner thread. Do not force this into either controller's raw-HID backend.

The router talks to a sink through a bounded mailbox/queue or a non-blocking
submission method. The sink consumes requests on its existing owner thread.
No producer callback should synchronously wait for a HID or SDL write.

## Recommended migration plan

### Phase 1 — Extract routing, leave transports untouched

Move or wrap the common pieces first:

- effect types and common level validation;
- global feedback generation/mute gate;
- target identity and target-selection policy;
- stop/release fan-out and stale-generation handling;
- small router tests for Auto/Both target selection and disconnected targets.

Keep existing calls and output code behind adapters. This phase should not
change report bytes, timing, device discovery, SDL version checks or
launcher behaviour.

### Phase 2 — Adapt the existing rumble paths

Implement adapters for host rumble, Sony HID rumble and Triton SDL/HID rumble.
Move `MotorTarget` dispatch through the router while preserving
`motor_updates` behaviour. Route `TriggerRumble` as a typed event to the
DualSense trigger-rumble encoder and the opt-in Triton grip-tone encoder.
Preserve per-backend intensity and capability rules.

This is the most direct shared contract because the game already sends both
channels through one GameInput callback.

### Phase 3 — Add capability-specific effects and lifecycle

Add explicit capability declarations and per-sink release behaviour for
DualSense trigger programs and Steam surface haptics. A sink must be allowed to
decline an unsupported effect rather than silently translate it. Test
disconnect/reconnect, mute/unmute, process exit, failed writes and queue
overflow independently for each backend.

## Non-goals and invariants

- Do not replace Sony or Triton report encoders with a generic byte writer.
- Do not claim Steam has adaptive trigger resistance; `0x83` remains grip-side
  haptic emulation.
- Do not run SDL APIs or use the SDL-owned HIDAPI handle from a new worker.
- Do not move Sony overlapped HID I/O away from its reader/owner thread.
- Do not block the title's GameInput `SetRumble` callback on output-device I/O.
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
   trigger release), Triton `0x82` and `0x83`.
4. Concurrency tests showing that each backend is called only from its owner
   thread and that a slow or failed sink does not block the other sink.
5. Windows CI plus physical tests on DualSense USB/Bluetooth and Steam USB/Puck.
   Record the actual actuator, firmware, transport and report/API result.

## Final recommendation

**Proceed with a shared router, not a shared driver.** The current code shares
trigger semantics across the two devices, but this remains a narrow state
adapter rather than a complete router. The existing rumble dispatcher and
trigger-state accessor provide safe migration points. Keep transport,
encoders, device-specific effect translation and worker ownership separate.
