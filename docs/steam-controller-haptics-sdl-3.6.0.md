# Steam Controller (2026): SDL 3.6.0 compatibility and validation boundary

**Status updated: 2026-12-17**  
Implementation branch: `feature/dualsense-steam-pcm-bridge`

This document describes the optional SDL 3.6.0+ compatibility path in the
current Triton implementation. It is not a statement that VODKA bundles SDL
3.6.0. The managed/default runtime remains SDL 3.4.20.

## Current branch and scope

The current feature branch includes:

1. The existing SDL 3.4.20 gamepad input path and MISC3–MISC6 touch fallback.
2. Optional SDL 3.6.0+ bindings for Capsense and `SDL_SendGamepadEffect`.
3. Version-gated routing of supported short Triton haptic reports
   (`0x81`–`0x85`) through SDL's open gamepad handle.
4. A raw HIDAPI fallback for short reports on the bundled SDL 3.4.20 path.
5. An independent raw-HID PCM bridge using reports `0x86` and `0x88`.
6. A separate bounded PadHaptics sample queue and monotonic packet scheduler.
7. Launcher switches for the mapper, trackpad haptics, trigger haptics and PCM Bridge.

The current working branch is
[`feature/dualsense-steam-pcm-bridge`](https://github.com/alex-p-nesterov/vodka/tree/feature/dualsense-steam-pcm-bridge).
Older branch names and earlier branch ancestry are historical and are not the
current development target.

## SDL version and integrity

The current managed runtime package is SDL 3.4.20. This branch does not
replace its DLL, change its SHA-256 pin or add a managed SDL 3.6.0 package.

SDL PR [#16398](https://github.com/libsdl-org/SDL/pull/16398) was merged to
SDL development and provides the Triton short-report and trigger-click/
Capsense changes targeted by the optional code path. Runtime detection checks
both the reported SDL version (at least 3.6.0) and the
`SDL_SendGamepadEffect` export before enabling short-report transport via
SDL. The optional Capsense exports are checked separately.

Do not infer that every custom or locally built DLL contains the required
changes. Before testing a custom runtime, record its source revision, build
provenance, version and SHA-256. Do not weaken the launcher's existing runtime
hash verification or overwrite the managed SDL 3.4.20 package.

## Input mapping differences

| Signal | SDL 3.4.x fallback | SDL 3.6.0+ path |
|---|---|---|
| Left-stick touch | MISC3 | Capsense left stick |
| Right-stick touch | MISC4 | Capsense right stick |
| Left-grip touch | MISC6 | Capsense left grip |
| Right-grip touch | MISC5 | Capsense right grip |
| Left trigger click | Not exposed through this newer mapping | MISC3 |
| Right trigger click | Not exposed through this newer mapping | MISC4 |

This distinction prevents the newer trigger-click buttons from being
misinterpreted as stick-touch gyro gates. When SDL reports the newer mapping
but the Capsense exports are unavailable, contact reads fail closed.

## Short Triton haptics

The default short effect is report `0x82` (trackpad tick/click). On SDL
3.6.0+, when the runtime version and `SDL_SendGamepadEffect` checks pass,
VODKA passes its typed report buffer to SDL. On SDL 3.4.x it uses a separate
HIDAPI output handle.

The code also has diagnostic encoders for reports `0x81`, `0x84` and
`0x85`. Report `0x83` is used separately for the optional trigger-to-grip
tone route and is not a default trackpad format. The normal launcher
experience does not select the other alternate formats. Their existence and successful software encoding do not establish
physical effect support.

Trackpad haptics default off in new/missing launcher settings. Users can
enable **Steam Controller Trackpad Haptics** explicitly. Existing saved
`true` settings remain preserved. A successful SDL call or HID write is not
evidence that a physical trackpad actuator moved.

The separate **Steam Controller Trigger Haptics** switch is also opt-in and
defaults off. It bypasses the SDL short-effect API and writes the typed
10-byte `0x83` tone report through the raw HIDAPI handle on both SDL paths.
For GameInput's independent L2/R2 channels it selects grip sides 3 (left) and
4 (right), maps level to -23..0 dB, and renews a 185 Hz/250 ms tone every
150 ms. Zero stops renewal; the firmware tone expires within its finite
duration. This is grip-actuator emulation, not adaptive-trigger resistance.
The protocol details follow community reverse engineering and have not been
physically validated on USB/Puck.

## PCM is separate from SDL 3.6.0 short effects

The PCM bridge does not use `SDL_SendGamepadEffect`. SDL PR #16398 does not
add reports `0x86` or `0x88`; VODKA writes those through the raw HIDAPI
output handle on both runtime paths.

The PCM output selects target 2 (both internal/grip actuators), mode 0 for
USB and mode 8 for Puck/Nereid. USB uses 8 kHz signed 16-bit stereo; Puck
uses 8 kHz G.711 μ-law. Reports are fixed 64-byte `0x88` packets. The
scheduler uses monotonic timing and does not read `0x44` through the extra
handle, avoiding competition with SDL's input reader.

The protocol details are reverse-engineered/community documented, not an
official Valve application API. There is no physical USB/Puck PCM validation
recorded in this branch.

## CI snapshot

At the time this note was prepared, the last completed full Windows workflow
for the implementation commit
[`ff3e355`](https://github.com/alex-p-nesterov/vodka/commit/ff3e355ee7b1dee3574c4e1825c5bcc233abf2e7)
failed in two unrelated `larp-gpu` DLSS-NR runtime tests. The independent HLE
input-mapper test step passed in that run. A later run for the subsequent
launcher-default fix was still in progress at the time of this documentation
update:

- [Windows checks #50001012150](https://github.com/alex-p-nesterov/vodka/actions/runs/50001012150)

This is not a green CI result. Re-check the latest Actions run after any push;
the docs-only commit may start another workflow.

## Hardware validation checklist

All items require the actual 2026 Steam Controller. Test USB and Puck
separately.

### USB

- [ ] Confirm PID `0x1302`, SDL version and output-handle/SDL-effect path.
- [ ] Confirm left/right `0x82` click and tick effects physically.
- [ ] Test alternate short reports only at conservative levels.
- [ ] Test low/high `0x80` rumble channels and record which motors respond.
- [ ] Enable PCM and validate `0x86` mode 0, target 2 and `0x88` layout.
- [ ] Measure PCM packet spacing, latency, silence and stop behavior.
- [ ] Test write failure, idle timeout, hot-plug and process exit.

### Puck / Nereid

- [ ] Confirm PID `0x1304` or `0x1305`.
- [ ] Repeat trackpad and general-rumble observations.
- [ ] Validate PCM mode 8 and G.711 μ-law samples/padding.
- [ ] Measure the nominal 3.875 ms packet interval and actual jitter.
- [ ] Test reconnect, failed writes and clean disarm.

### Regression

- [ ] Confirm stick/grip touch, trigger-click separation, touchpads, paddles
      and gyro work on both runtime paths.
- [ ] Confirm XInput and DualSense paths are unchanged.
- [ ] Run full Windows CI successfully.
- [ ] Record hardware revision, firmware, transport, SDL version/hash,
      report bytes and physical actuator observations.

Until these checks are complete, keep all Steam Controller output paths
experimental and do not claim four-motor haptics support.
