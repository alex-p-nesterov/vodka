# Steam Controller 1.0 — remaining work

**Baseline:** `Steam Controller 1.0`  
**Reviewed branch:** `release-candidate/steamcontroller-3`  
**Review date:** 2026-12-17

The 1.0 software feature set is defined by [README.md](README.md). This
backlog does not mean the existing mapper is incomplete: it separates missing
1.0 acceptance evidence from optional post-1.0 extensions.

No DualSense implementation work is tracked here. The existing native
PlayStation trigger-state accessor is only an optional input source consumed
by Steam's `0x83` grip-tone adapter; it is not a request to change the
DualSense backend.

## 1.0 acceptance evidence still to collect

These are validation tasks, not new feature requirements. No physical
Steam-controller output acceptance run is recorded in this documentation
snapshot.

### A. Verify device input on each supported transport

- [ ] USB controller: VID/PID `28DE:1302`.
- [ ] Proteus Puck: VID/PID `28DE:1304`.
- [ ] Nereid receiver: VID/PID `28DE:1305`.
- [ ] Check both touchpads, physical clicks, sticks, analog triggers, all four
      paddles, MISC3–MISC6 contacts, gyro and accelerometer.
- [ ] Check reconnect/removal and confirm per-device mapper state is cleared.

**Needed:** each physical transport, firmware version, Windows x64 host,
the pinned SDL 3.4.20 runtime and its SHA-256, a clean VODKA profile, and
logs identifying the actual VID/PID. Record pass/fail separately for each
transport; one transport does not validate another.

### B. Verify trackpad effects (`0x82`)

- [ ] Confirm the output-capable HID collection and raw HIDAPI handle open.
- [ ] Verify left and right click/tick output independently.
- [ ] Verify the zero-based trackpad selector, command, gain clamp and stop
      behavior.
- [ ] Exercise quick click/release, repeated movement, cooldown and stationary
      touch.
- [ ] Confirm output failure does not interrupt input and that a later write
      can recover.

**Needed:** USB, Puck and Nereid devices in turn; an isolated left/right
stimulus; host logs/report bytes; and direct observation of the physical
surface response. A successful HID write is not actuator evidence.

### C. Verify general rumble (`0x80`)

- [ ] Send low-only, high-only, low+high and stop through SDL.
- [ ] Identify which physical actuators respond to each SDL lane.
- [ ] Verify the Grip Rumble Intensity scale, stop latency and reconnect.
- [ ] Check coexistence with trackpad and trigger-to-grip effects.

**Needed:** each supported transport and a repeatable test stimulus that can
drive the low and high channels independently. Record the physical actuator
mapping rather than assuming that the two channels correspond to left/right
grips.

### D. Verify trigger-to-grip tones (`0x83`)

- [ ] Drive left and right GameInput trigger-rumble channels independently.
- [ ] Confirm report side 3 and side 4 operate the intended left/right grip.
- [ ] Check gain updates, 150 ms renewal, zero/release tail and rapid retrigger.
- [ ] Check mute, disconnect and shutdown while a tone is active.
- [ ] Check interaction with general rumble and trackpad effects.

**Needed:** a supported Steam device on each transport, an independent
left/right L2/R2 stimulus, report capture and physical observation. The
native PlayStation vibration mode `0x26` translation already has source-level
coverage; testing that producer is not a DualSense roadmap item.

### E. Release verification

- [ ] Run the complete Windows CI workflow against the final 1.0 candidate.
- [ ] Run focused Steam mapper, encoder and cadence tests.
- [ ] Attach the exact commit, test commands/results, SDL version/hash,
      controller firmware, VID/PID, transport, report bytes and physical
      observations to the release record.

**Needed:** an available Windows runner with the pinned toolchain and a
hardware test record for each transport. Do not mark the release hardware
validated from unit tests or CI alone.

## Post-1.0 enhancements

These are optional extensions. They are not required to describe the current
implementation as Steam Controller 1.0.

### 1. Per-device trigger haptic routing — optional

At present, the resolved left/right trigger levels are shared state and are
sent to every eligible Steam Controller with trigger haptics enabled.

To support independent simultaneous controllers:

1. Associate trigger requests with a stable Steam device identity.
2. Add a connection generation so stale requests cannot affect a replacement
   device.
3. Keep SDL/HIDAPI writes on the existing SDL owner thread; pass requests to
   that thread without moving native handles.
4. Define what happens when the source has no matching Steam device.
5. Add multi-device tests for connect, disconnect, replacement, mute and stop.

### 2. Bluetooth controller support (`28DE:1303`) — optional

Bluetooth is not part of 1.0.

Required work:

1. Confirm how the controller enumerates on supported Windows versions and
   whether SDL 3.4.20 exposes all required axes, buttons, touchpads and sensors.
2. Determine whether the output report path and HIDAPI collection are
   available over Bluetooth; do not assume USB report layouts are identical.
3. Add transport-specific discovery and output handling only where required.
4. Test reconnect, sleep/wake, simultaneous devices and haptic stop behavior.
5. Add automated coverage and physical Bluetooth evidence before claiming
   support.

### 3. Linux support — optional

Linux is not part of 1.0.

Required work:

1. Audit SDL loading/packaging and the platform-specific device discovery path.
2. Verify HIDAPI access, udev rules/permissions and output collection ownership.
3. Verify touchpad, sensor, rumble and raw-HID output behavior on supported
   distributions.
4. Add Linux CI and hardware tests, including disconnect/reconnect and
   permissions-denied behavior.

### 4. Frequency-aware trigger-tone mapping — optional

The current native vibration adapter uses a fixed 185 Hz Triton carrier and
does not preserve the source frequency field.

Before changing this:

1. Establish the meaning/range of the Triton `0x83` frequency field from
   protocol evidence and hardware experiments.
2. Define a bounded, deterministic source-to-carrier mapping.
3. Verify that changing carrier frequency produces a useful physical result
   on each supported transport.
4. Add encoder and conversion tests for boundaries, invalid values and
   fallback behavior.

### 5. Per-device output diagnostics — optional

Current failure reporting is intentionally small and rate-limited.

If field debugging requires more detail:

1. Add per-device send, retry and failure counters for `0x80`, `0x82`
   and `0x83`.
2. Expose last error/status and device identity without logging every poll.
3. Keep diagnostics non-blocking and owned by the SDL polling thread.
4. Test counter reset and device replacement behavior.

### 6. Broader SDL version support — optional

The supported runtime remains exactly SDL 3.4.20. Supporting a newer release
requires an explicit compatibility change:

1. Audit the selected SDL release's ABI and all bound FFI structures/functions.
2. Recheck gamepad sensor events, touchpad APIs, rumble and HIDAPI output.
3. Update the managed package, provenance and SHA-256 pin together with the
   version gate.
4. Run the full Windows workflow and physical regression matrix before
   widening the accepted version range.

## Explicit non-goals

- **Adaptive trigger resistance:** not a Steam Controller feature in this
  implementation. Grip-side haptic motors cannot change trigger travel,
  force or breakpoints. Native resistance/weapon programs (`0x21`/`0x25`)
  are intentionally not translated to vibration and are not a TODO.
- **PCM streaming (`0x86`/`0x88`):** not implemented as part of this 1.0
  scope. The 1.0 output paths are SDL rumble and the short HID haptic reports
  documented in [haptics.md](haptics.md).
- **Diagnostic report families:** alternate encoders `0x81`, `0x84` and
  `0x85` are not launcher features. Do not promote them without a defined
  user-facing effect and protocol validation.
- **Cross-controller universal haptics router:** not required for Steam
  Controller 1.0. Steam keeps its SDL/HIDAPI output ownership and
  controller-specific encoders.
