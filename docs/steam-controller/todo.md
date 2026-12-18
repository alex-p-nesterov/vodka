# Steam Controller — RC validation checklist

**Branch:** `release-candidate/steamcontroller`

This checklist covers verification of the features implemented in RC: input mapping, general low/high rumble, discrete trackpad effects and integration with the common GameInput controller wrapper.

## 1. Physical input acceptance

For each supported transport, record a separate pass/fail result:

- [ ] USB controller — VID/PID `28DE:1302`.
- [ ] Proteus Puck — VID/PID `28DE:1304`.
- [ ] Nereid receiver — VID/PID `28DE:1305`.
- [ ] Verify left/right touchpad coordinates and physical left-pad click.
- [ ] Verify six standard gamepad axes and button mappings.
- [ ] Verify left/right stick capacitive contact and left/right grip contact.
- [ ] Verify all four rear paddles.
- [ ] Verify gyro activation gates, inversion, sample-gap handling and camera output.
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

- [ ] Verify the GameInput capability mask is `0x3` without native PlayStation extended-effect hooks.
- [ ] Verify the mask is `0xF` when native PlayStation extended-effect hooks are active.
- [ ] Verify Auto mode selects one physical rumble target and does not double-send.
- [ ] Verify departed motor targets are stopped before replacement targets are used.
- [ ] Verify feedback-strength mute invalidates queued rumble and preserves native PlayStation stop behavior.
- [ ] Verify native PlayStation haptics remain independent of the Steam SDL path.

## 5. Software and release verification

- [ ] Run focused Steam mapper tests (D-pad, analog, camera, gyro, shake, paddles).
- [ ] Run report encoder/intensity and HID write helper tests.
- [ ] Run common GameInput source selection, motor target handoff and mute tests.
- [ ] Run the complete Windows CI workflow against the final RC commit.
- [ ] Attach the exact commit, toolchain, test commands/results, SDL version/hash, firmware, VID/PID, transport, report bytes and physical observations to the release record.

No claim that the full suite or physical hardware matrix passed is made by this documentation update.
