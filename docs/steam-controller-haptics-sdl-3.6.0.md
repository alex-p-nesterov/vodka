# Steam Controller haptics — SDL 3.6.0 integration boundary

This document records the software integration boundary for the Steam Controller
(Triton) work. SDL 3.4.x remains the default runtime; SDL 3.6 runtime selection
is still gated on a verified binary and checksum. The feature branch now also
contains experimental PCM streaming and a DualSense PadHaptics bridge.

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
3. Use SDL 3.6.0 capacitive-sensing exports for left/right stick and grip
   touch. In SDL 3.6.0, MISC3/MISC4 are left/right trigger-click buttons, so
   they must no longer be interpreted as stick touch.
4. Preserve old-config compatibility and keep the experimental SDL runtime
   opt-in.
5. Add Grip Rumble controls, accelerometer shake input, and diagnostic
   0x81/0x83/0x84/0x85 output reports without requiring SDL 3.6.0.
6. Add an opt-in DualSense PadHaptics-to-Triton internal-motor PCM bridge using
   0x86/0x88 and monotonic transport-rate pacing; do not read 0x44 from the
   secondary HID handle. Keep the bridge experimental and disabled by default.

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


## CI verification snapshot — 2026-12-16

Workflow [#70](https://github.com/alex-p-nesterov/vodka/actions/runs/49846729323)
ran against commit `a6af30bc0d607cb661555627b324698e65acfaf0` on
`feature/steam-haptics-sdl-3.6.0` and completed with **failure**.

The independent HLE input-mapper step passed. Packaging, launcher setup,
offline issue-attachment handling and pnpm setup also passed. The combined
runtime/launcher step failed in two `larp-gpu` NGX compatibility tests:

- `dlss::nr::runtime::tests::missing_or_tampered_compatibility_gives_f10_guidance`
- `dlss::nr::runtime::tests::ordinary_local_model_is_pinned_and_still_requires_a_signature`

The logged failures concern NGX model-folder/hash compatibility and Windows
runner paths. They are outside the Steam Controller mapper, but they remain
real failures in the required full workflow. Do not mark CI as passing until
they are resolved and a new full Windows run is green.

This CI result is separate from the outstanding physical USB/Puck validation
below. No controller hardware result is implied by the workflow.

## Hardware validation — required before release consideration

All items below require the owner's physical Steam Controller hardware.
Software API success or a successful HID write is not proof that a motor
responded.

### USB / wired

- [ ] Confirm controller PID and selected SDL version in logs.
- [ ] Confirm left/right trackpad click and tick are felt on the intended pad.
- [ ] Confirm the 0x82 report is accepted through SDL_SendGamepadEffect.
- [ ] Confirm the 0x81/0x83/0x84/0x85 diagnostic modes each produce the intended
      trackpad effect and that switching back to command restores 0x82.
- [ ] Confirm Grip Rumble enable and intensity do not change trackpad haptics.
- [ ] Confirm left/right stick and grip touch gates activate gyro independently.
- [ ] Confirm the accelerometer shake action is quiet at rest and triggers only
      on deliberate movement.
- [ ] Enable the PCM bridge and confirm 0x86 configures INT_BOTH in mode 0,
      0x88 respects a nominal 1.875 ms minimum packet interval without catch-up bursts,
      and only the internal motors respond.
- [ ] Confirm PCM stops after the idle hangover, mute, disconnect and process exit.
- [ ] Confirm the right trigger click does not activate gyro.
- [ ] Confirm reconnect does not leave a motor active.

### Puck receiver

- [ ] Repeat the input, grip-rumble and haptics checks on the Puck.
- [ ] Confirm the correct device collection is used.
- [ ] Confirm short haptic reports reach the intended trackpad.
- [ ] Confirm PCM configures INT_BOTH in mode 8 (8 kHz G.711 mu-law).
- [ ] Confirm 0x88 respects a nominal 3.875 ms minimum packet interval and
      packets reach the internal motors without audible gaps or stale playback.
- [ ] Confirm reconnect and stop behavior.

### Regression

- [ ] SDL 3.4.20 continues to use raw HIDAPI for short Triton haptic reports.
- [ ] XInput and DualSense input remain unchanged.
- [ ] Existing Steam Controller mapping and intensity settings remain intact.
- [ ] PCM bridge disabled by default and has no effect on non-Steam controllers.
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