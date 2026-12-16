# Steam Controller haptics — SDL 3.6.0 integration boundary

This document records the software integration boundary for the Steam Controller
(Triton) work. It intentionally stops before PCM streaming and the DualSense
PadHaptics bridge.

## Branch and scope

Working branch: `feature/steam-haptics-sdl-3.6.0`.

The branch is based on
`feature/steam-haptics-intensity-dualsense-analysis`, which already contains
the earlier `feature/steam-haptics-strength` work. Do not open or merge a PR
against `release`, `main`, or any upstream repository until the owner has
validated the build on physical hardware.

Included scope:

1. Keep the existing SDL 3.4.x + raw HIDAPI fallback operational.
2. Route Triton short haptic reports through SDL's own gamepad handle when
   running a build that contains SDL PR #16398.
3. Use SDL 3.6.0 capacitive-sensing exports for right-stick touch. In SDL
   3.6.0, MISC3/MISC4 are left/right trigger-click buttons, so MISC4 must no
   longer be interpreted as right-stick touch.
4. Preserve old-config compatibility and keep the experimental SDL runtime
   opt-in.
5. Stop before PCM reports 0x86/0x88 and any DualSense-to-Triton audio bridge.

## SDL pin and release status

SDL PR [#16398](https://github.com/libsdl-org/SDL/pull/16398) was merged on
2026-11-07 as merge commit
[`bc0cbbdd98f18730cce4cf2a26591a89d15ddebf`](https://github.com/libsdl-org/SDL/commit/bc0cbbdd98f18730cce4cf2a26591a89d15ddebf).

The PR is associated with SDL milestone 3.6.0. A stable
`release-3.6.0` tag/release was not available when this integration was
prepared. Do not fabricate a release URL, binary checksum, or claim that a
development build is an official stable SDL 3.6.0 package.

For a reproducible local test build, use the exact merge commit above rather
than tracking the moving `main` branch. Build the Windows x64 shared SDL
library from that source and record the resulting `SDL3.dll` SHA-256 in the
hardware-validation report. The existing stable `sdl` package (3.4.20)
must remain untouched.

## Runtime selection gate

The launcher currently verifies runtime files against compile-time SHA-256
pins. An experimental DLL cannot safely be offered as a downloadable or
importable managed package until its exact binary and checksum are known.
Do not weaken the existing verification to accept an arbitrary DLL.

Until an official SDL 3.6.0 Windows x64 asset is published, or a project-owned
binary is built, reviewed and pinned:

- keep SDL 3.4.20 as the only managed/default SDL package;
- use a separate test installation directory for the locally built DLL;
- do not overwrite the stable root `SDL3.dll`;
- do not silently change the launch path;
- record the exact DLL version and SHA-256 in logs/test notes.

The runtime manager's side-by-side package and selector can be completed once
the binary provenance and hash are available. This is a deliberate integrity
gate, not a reason to bypass runtime verification.

## Hardware validation — required before release consideration

All items below require the owner's physical Steam Controller hardware.
Software API success or a successful HID write is not proof that a motor
responded.

### USB / wired

- [ ] Confirm controller PID and selected SDL version in logs.
- [ ] Confirm left/right trackpad click and tick are felt on the intended pad.
- [ ] Confirm the 0x82 report is accepted through SDL_SendGamepadEffect.
- [ ] Confirm the right trigger click does not activate gyro.
- [ ] Confirm right-stick capacitive touch still activates gyro.
- [ ] Confirm left/right trigger clicks are distinct from stick-touch signals.
- [ ] Confirm reconnect does not leave a motor active.

### Puck receiver

- [ ] Repeat all input and haptics checks on the Puck.
- [ ] Confirm the correct device collection is used.
- [ ] Confirm short haptic reports reach the intended trackpad.
- [ ] Confirm reconnect and stop behavior.

### Regression

- [ ] SDL 3.4.20 continues to use raw HIDAPI for short Triton haptic reports.
- [ ] XInput and DualSense input remain unchanged.
- [ ] Existing Steam Controller mapping and intensity settings remain intact.
- [ ] Full Windows CI passes.

## Implemented without SDL 3.6.0

The feature branch now includes the SDL 3.4.x MISC3/MISC4/MISC5/MISC6 fallback
for left/right stick touch and left/right grip touch, optional gyro gates for
those inputs, accelerometer sensor sampling and a configurable shake action.
The launcher exposes Grip Rumble enable/intensity settings; the runtime scales
the existing SDL low/high rumble request for Steam Controller pads only.

The finite haptics writer can encode output reports 0x81, 0x83, 0x84 and 0x85
as well as the existing 0x82 command. The default remains 0x82. Alternate
reports are selected only through diagnostic environment variables and remain
unverified on physical hardware.

## Still not implemented

- Physical validation of the 0x86/0x88 PCM bridge, transport pacing and output
  quality on USB and Puck. The current writer is synchronous and experimental.
- PCM routing currently targets the internal grip motors; per-trackpad PCM and
  Bluetooth PCM are not implemented.
- Physical grip motor calibration and validation of all newly added effects.
- Any PR or merge to release/main/upstream before owner hardware validation.
