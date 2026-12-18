# Steam Controller — RC validation and follow-up work

**Branch:** `release-candidate/steamcontroller`  
**Scope:** validation still needed for the code currently in this branch.

This backlog is intentionally separate from feature-branch proposals. The current RC implementation includes input mapping, normal low/high SDL rumble and discrete trackpad events. The experimental GameInput L2/R2 trigger-rumble substitution was removed and is not an RC release item.

## 1. Physical input acceptance

For each supported transport, record a separate pass/fail result:

- [ ] USB controller — VID/PID `28DE:1302`.
- [ ] Proteus Puck — VID/PID `28DE:1304`.
- [ ] Nereid receiver — VID/PID `28DE:1305`.
- [ ] Verify left/right touchpad coordinates and physical left-pad click.
- [ ] Verify six axes, including analog LT/RT forwarding.
- [ ] Verify left/right stick capacitive contact and left/right grip contact.
- [ ] Verify all four rear paddles.
- [ ] Verify gyro activation gates, inversion, sample gap handling and camera output.
- [ ] Verify accelerometer shake actions when the sensor is available.
- [ ] Verify disconnect/reconnect clears per-device state and handles.

Record device firmware, Windows version, SDL 3.4.20 DLL SHA-256, VODKA commit, transport and logs.

## 2. General rumble acceptance

- [ ] Send low-only, high-only, low+high and stop through GameInput.
- [ ] Confirm the Steam Grip Rumble gate zeros both lanes.
- [ ] Verify intensity values at 0%, 50%, 100% and 200%.
- [ ] Verify held-request refresh, stop latency and reconnect behavior.
- [ ] Identify which physical actuator(s) respond to the low and high SDL lanes.
- [ ] Confirm no output continues after target selection changes.

Do not assume the names low/high mean left/right grips. Record the observed physical mapping separately for USB, Puck and Nereid.

## 3. Discrete trackpad-output acceptance

- [ ] Confirm the optional SDL HIDAPI exports are present and an output handle opens for the exact SDL joystick path.
- [ ] Verify left physical click and release output independently.
- [ ] Verify right-pad movement ticks, initial-contact silence and stationary-touch silence.
- [ ] Exercise the 0.006 normalized movement threshold and 16-update cooldown.
- [ ] Verify the default `0x82` report bytes and selector values left=0/right=1.
- [ ] If alternate encoders are retained in a test configuration, validate `0x81`, trackpad `0x83`, `0x84` and `0x85` independently with their own side tables.
- [ ] Verify intensity adjustment, gain clamp, write failure, retry and recovery.
- [ ] Confirm failure to open/write the optional output handle does not stop ordinary input or general rumble.
- [ ] Confirm disconnect closes the optional handle.

A successful `SDL_hid_write` result is not physical actuator evidence. Use report capture and direct observation of the controller response.

## 4. Shared GameInput wrapper regression

- [ ] Verify `DeviceInfo.rumble_motors` is `0x3` when native PlayStation trigger hooks are absent.
- [ ] Verify `0xF` is advertised when native PlayStation trigger hooks are active.
- [ ] Verify Steam Controller settings do not advertise L2/R2 trigger channels.
- [ ] Verify Auto mode selects one physical rumble target and does not double-send.
- [ ] Verify departed motor targets are stopped before replacement targets are used.
- [ ] Verify feedback-strength mute invalidates queued rumble and preserves native PlayStation stop behavior.
- [ ] Verify native PlayStation trigger/PadHaptics behavior remains independent of the Steam SDL path.

## 5. Software and release verification

- [ ] Run focused Steam mapper tests (D-pad, analog, camera, gyro, shake, paddles).
- [ ] Run report encoder/intensity and HID write helper tests.
- [ ] Run common GameInput source selection, motor target handoff and mute tests.
- [ ] Run the complete Windows CI workflow against the final RC commit.
- [ ] Attach the exact commit, toolchain, test commands/results, SDL version/hash, firmware, VID/PID, transport, report bytes and physical observations to the release record.

No claim that the full suite or physical hardware matrix passed is made by this documentation update.

## 6. Optional follow-up work (not RC support)

### Broader transport support

Bluetooth PID `28DE:1303` is not enabled. Adding it requires transport-specific input/output investigation, a separate HID report compatibility review, reconnect/sleep/wake tests and automated coverage. Linux requires a separate loader/packaging, HIDAPI permissions and device-path audit.

### More robust output diagnostics

Current HID failures are intentionally rate-limited. Additional counters for open/write/retry/recovery, last error, device identity and per-report statistics may be added without logging every polling tick. Diagnostics must stay non-blocking and remain owned by the SDL thread.

### SDL runtime upgrades

The supported version remains exactly 3.4.20. A runtime change requires ABI/function signature review, event layout assertions, updated package provenance and SHA-256 pin, full Windows CI and physical regression on all supported transports.

### Further trackpad effects

Any new report family needs a defined user-visible behavior, exact report layout and side table, software tests and hardware acceptance. Do not equate an encoded report with a proven actuator effect.

## 7. Explicit RC non-goals

- **Steam trigger-rumble emulation:** the L2/R2-to-grip and L2/R2-to-trackpad prototype was removed from RC. It is not an RC setting, supported output route or release requirement.
- **Adaptive trigger resistance:** no trigger force, travel, breakpoint or resistance control is implemented.
- **Native trigger resistance/weapon reports:** these are not translated into vibration.
- **PCM streaming (`0x86`/`0x88`):** not implemented in RC.
- **Universal cross-controller haptics router:** Steam SDL/HIDAPI output and native PlayStation HID/PadHaptics remain independent.
- **Verified independent grip motors from SDL low/high:** not claimed until physical actuator mapping is recorded.
