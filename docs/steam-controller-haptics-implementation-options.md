# Steam Controller haptics: implementation options by SDL runtime

Status: implementation plan, not an implementation. Reviewed 2026-12-16.
Target device: Steam Controller (2026 / Triton), Windows x64, USB and Puck.

This document separates work that can be implemented with the SDL 3.4.20
runtime currently bundled by VODKA from work that benefits from a newer SDL
build. The newer SDL must be optional and side-by-side with the existing
runtime; do not silently replace the known-good SDL3.dll.

## Decision summary

**Most useful work does not require an SDL upgrade.** The current runtime
already provides:

- ordinary two-channel rumble through Triton output report \`0x80\`;
- the trackpad input, gyro and accelerometer;
- left/right stick-touch and left/right grip-touch signals through the
  Triton-specific SDL button mapping;
- raw HIDAPI open/write functions, which VODKA already uses for report
  \`0x82\`.

With the current runtime, VODKA can add independent grip-rumble settings,
read the currently unused capacitive-touch and accelerometer inputs, send
additional short Triton output reports (\`0x81\`, \`0x83\`, \`0x84\`, \`0x85\`)
using the existing raw HIDAPI output handle, and prototype PCM streaming
(\`0x86\`/\`0x88\`) for USB/Puck. Those are VODKA-side changes, not features
that require a new SDL API.

A newer SDL build is primarily useful for routing the short \`0x81\`-\`0x85\`
reports through SDL's own HIDAPI handle via \`SDL_SendGamepadEffect\`, and
for using the public capacitive-sensing API instead of relying on the
Triton-specific private button mapping. It also exposes trigger-click
inputs as distinct buttons. It does **not** add the PCM stream reports
\`0x86\`/\`0x88\` to SDL; PCM remains a separate VODKA raw-HID subsystem.

## 1. What can be implemented with the current SDL runtime

### 1.1 Keep the existing general rumble path and add grip controls

VODKA already calls \`SDL_RumbleGamepad(gamepad, low, high, duration)\`
from its ordinary SDL rumble worker. This is not confined to the Steam
Controller mapper. For Triton, SDL 3.4.20 encodes this as output report
\`0x80\`, placing the low-frequency value in the left speed field and the
high-frequency value in the right speed field. SDL 3.4.22 keeps the same
Triton rumble implementation.

What can be added without changing SDL:

- a Steam-specific **Grip Rumble** enable/disable setting;
- a separate **Grip Rumble Intensity** control;
- independent clamping/scaling of the two 16-bit channel values;
- diagnostics and a test pattern for low-only, high-only, both and stop.

Keep the input game's low/high ratio; apply one common gain to both channels
unless hardware testing establishes a useful independent balance control.
Zero/zero must always remain an immediate stop. Do not apply the current
trackpad dB adjustment to the grip-rumble values.

The \`0x80\` report's fields are described by SDL as left/right rumble
channels. The controller's separate trackpad report family and the PCM
actuator-pair selector make the grip pair the likely ordinary game-rumble
target, but VODKA still needs to confirm the physical actuator location
with low-only and high-only tests. An accepted SDL return value is not
proof that the expected grip motor moved.

### 1.2 Add Triton pulse, tone, sweep and script effects through raw HIDAPI

The existing Steam output path in \`crates/larp-hle/src/modules/gameinput/sdl.rs\`
already dynamically binds and uses:

- \`SDL_GetJoystickPathForID\`;
- \`SDL_hid_open_path\`;
- \`SDL_hid_write\`;
- \`SDL_hid_close\`.

It opens a second HID handle for the SDL joystick path and uses that handle
to send report \`0x82\` for left/right trackpad click/tick effects.

That same raw HID output mechanism can be extended with typed encoders for:

| Report | Effect | Useful VODKA use |
|---|---|---|
| \`0x81\` | Pulse pattern | A short pulse or a bounded repeated pulse sequence |
| \`0x82\` | Tick/click command | Existing localized trackpad feedback |
| \`0x83\` | LFO tone | Grip test tone, sustained event tone, or Bluetooth fallback |
| \`0x84\` | Logarithmic frequency sweep | Impact, acceleration or engine-change cue |
| \`0x85\` | Built-in script | Firmware-supported preset effect |

The Triton protocol layouts and fixed report sizes are defined in SDL's
controller structures. Use fixed-size Rust structs/encoders and golden-byte
tests. Never expose an arbitrary byte-array sender to game event code.
Initially allow only known report IDs, known actuator selectors, bounded
duration/frequency/gain and explicitly supported transports.

**Important distinction:** SDL 3.4.20's public \`SDL_SendGamepadEffect\`
function exists, but its Triton driver handler accepts the fixed-size
feature-report form only. It returns unsupported for the short haptic
output reports. Therefore these effects can be attempted with the current
runtime only through the existing raw HIDAPI writer, not through
\`SDL_SendGamepadEffect\`.

This is a practical current-version task: the raw HID writer is already
present, but each new report still requires hardware validation. Start with
one low-amplitude \`0x83\` effect at a time (left grip, right grip, then both
where supported). Do not assume that a report being accepted by HIDAPI
means the selected actuator responded.

### 1.3 Add grip-touch and stick-touch input using SDL 3.4.20

The SDL 3.4.20 Triton driver already parses these four physical touch
signals and exposes them through its Triton-specific SDL gamepad button
mapping:

| SDL mapping | Physical signal | Current VODKA use |
|---|---|---|
| MISC3 | Left-stick capacitive touch | Not currently read by the Steam mapper |
| MISC4 | Right-stick capacitive touch | Currently used as the gyro activation gate |
| MISC5 | Left-grip capacitive touch | Not currently read |
| MISC6 | Right-grip capacitive touch | Not currently read |

This means basic grip-touch support does **not** require a newer SDL. VODKA
can extend its Steam \`Input\` model and read MISC3/MISC5/MISC6 through the
existing \`SDL_GetGamepadButton\` binding. The physical mapping must be
confirmed on both USB and Puck, and the values must remain isolated to
Triton devices.

Possible features:

- enable gyro only while a grip is held;
- use grip contact as a gate for game rumble or custom effects;
- modulate haptic intensity with a deliberate squeeze/hold input, if the
  hardware signal exposes enough useful state (the current SDL mapping is
  a digital contact flag, not a pressure measurement);
- distinguish hands-off controller state from active play.

Do not describe capacitive contact as analog squeeze pressure. The current
button mapping provides a pressed/not-pressed state.

### 1.4 Use the accelerometer already available in SDL 3.4.20

The SDL 3.4.20 Triton driver registers both a gyroscope and an accelerometer.
VODKA currently enables and consumes gyro events only. Extend the existing
sensor event handling to enable/read \`SDL_SENSOR_ACCEL\`, retaining the
sensor timestamp and per-device event routing already used for gyro.

Potential uses:

- detect a deliberate controller shake or tilt gesture;
- estimate impact/motion context for an in-game haptic cue;
- distinguish stationary from moving controller state;
- add an optional motion-conditioned rumble effect.

Acceleration is noisy and includes gravity. Filter it, establish a neutral
baseline, and require a minimum duration/confidence before triggering any
effect. Do not drive strong haptics directly from a single raw acceleration
sample.

### 1.5 Prototype direct PCM reports \`0x86\` and \`0x88\` without an SDL upgrade

The PCM stream is not a public SDL Triton feature in 3.4.20 or 3.4.22, but
VODKA does not need SDL to understand the report contents. The existing
raw HIDAPI output handle can be extended to send the experimental PCM
control and data reports directly.

Community implementations document the following transport modes:

| Connection | Controller PID | Report mode | Format |
|---|---:|---:|---|
| Wired USB | \`0x1302\` | 0 | 8 kHz stereo signed 16-bit PCM |
| Proteus Puck / Nereid | \`0x1304\` / \`0x1305\` | 8 | 8 kHz stereo G.711 μ-law |
| Native Bluetooth | \`0x1303\` | No sustained PCM mode documented | Use a discrete/tone fallback |

The reported stream control is \`0x86\`; stereo samples are carried in
fixed 64-byte \`0x88\` packets. The target codes for \`0x86\` are a different
enum from the per-actuator selector used by \`0x83\`. Keep separate Rust
types so values cannot be mixed accidentally.

This could carry VODKA's existing DualSense \`PadHaptics\` stereo audio:
48 kHz float stereo -> anti-alias low-pass -> 8 kHz resampling -> s16 or
G.711 μ-law encoding -> 64-byte \`0x88\` packets.

PCM does not require the newer SDL API, but it is a substantial real-time
transport feature. It needs a bounded producer/consumer ring, a dedicated
pacing worker, format-specific silence padding, an explicit arm/disarm
state machine, underrun/overrun accounting, disconnect cleanup, and a
strict limit on queued latency. Start with synthetic low-amplitude samples
on USB; only move to Puck after USB packet timing and stop behavior are
repeatable. Treat all report/mode/target details as reverse-engineered
until reproduced on VODKA's target hardware.

### 1.6 Current-runtime implementation order

Recommended sequence while retaining SDL 3.4.20:

1. Add grip rumble enable/intensity settings around the existing
   \`SDL_RumbleGamepad\` path.
2. Extend input with MISC3/MISC5/MISC6 and the SDL accelerometer.
3. Add a controlled diagnostic effect sender for \`0x83\`; verify physical
   grip actuators and safe stop behavior.
4. Add typed \`0x81\`, \`0x84\`, \`0x85\` encoders and test them one at a time.
5. Prototype \`0x86\`/\`0x88\` PCM on USB, then Puck.
6. Only after transport acceptance, connect game events and DualSense
   PadHaptics to the available Steam output lanes.

## 2. What requires or benefits from a newer SDL build

### 2.1 SDL 3.4.22 is not the haptics upgrade

As of 2026-12-16, SDL 3.4.22 is the latest stable 3.4.x release reviewed.
Its release notes are a stable bugfix list; they do not contain the Triton
short-haptic-report or trigger-click changes from PR #16398. The 3.4.22
Triton driver retains the same key behavior as 3.4.20:

- ordinary \`0x80\` rumble is supported;
- trigger rumble returns unsupported;
- \`SDL_SendGamepadEffect\` accepts the feature-report form but not the
  short \`0x81\`-\`0x85\` haptic output reports;
- the Triton-specific button mapping includes stick-touch and grip-touch
  inputs.

Upgrading from 3.4.20 to 3.4.22 may be useful for other SDL fixes, but it
does not unlock the new Triton haptic API path.

### 2.2 SDL main change: PR #16398

SDL PR [#16398, “expose Steam Controller trigger clicks and haptics”]
(https://github.com/libsdl-org/SDL/pull/16398) was merged into SDL
\`main\` on 2026-11-07. It is associated with the 3.6.0 development
milestone; do not assume that the change is present in any stable binary
until the exact release and DLL are checked.

The change adds two useful capabilities:

**A. Short Triton haptic output reports through \`SDL_SendGamepadEffect\`.**

The Triton driver accepts the known fixed-size short output reports:

- \`0x81\` Pulse;
- \`0x82\` Command;
- \`0x83\` LFO Tone;
- \`0x84\` Log Sweep;
- \`0x85\` Script.

The application still creates each report payload and calls
\`SDL_SendGamepadEffect(gamepad, data, size)\`; SDL does not provide a
high-level “play grip tone” helper or automatically translate game events
into these reports.

Benefits for VODKA:

- use the HID handle SDL already owns for the controller;
- avoid opening/maintaining a second HID handle just for reports
  \`0x81\`-\`0x85\`;
- reduce the chance of opening the wrong HID collection/interface;
- keep output writes within the SDL device lifecycle.

Keep the current raw-HID path as a fallback for older SDL builds and for
reports SDL does not whitelist. In particular, PR #16398 does not add
\`0x86\` or \`0x88\` PCM streaming.

**B. Explicit trigger-click buttons and public capacitive-sense state.**

The Triton mapping adds left/right digital trigger-click inputs as MISC3
and MISC4. It moves the left/right stick-touch and left/right grip-touch
signals into SDL's public capacitive-sensing channel, exposed through
\`SDL_GamepadHasCapSense\` and \`SDL_GetGamepadCapSense\`.

This provides a cleaner and less device-private API than treating every
touch signal as a synthetic gamepad button. It also frees MISC3/MISC4 for
the actual trigger-click controls.

### 2.3 Mandatory VODKA input migration before using the newer SDL mapping

Current VODKA reads \`SDL_GAMEPAD_BUTTON_MISC4\` as right-stick capacitive
touch. Under the new mapping MISC4 means **right trigger click**. MISC3
also becomes left trigger click instead of left-stick touch.

If VODKA loads a build containing PR #16398 without updating its input
mapping, pressing the right trigger click can be misinterpreted as
right-stick touch and accidentally activate the gyro. Left trigger click
can also be lost or misclassified.

Before enabling the new SDL runtime:

1. Dynamically bind \`SDL_GamepadHasCapSense\` and
   \`SDL_GetGamepadCapSense\` as optional exports.
2. Read right-stick touch from \`SDL_GAMEPAD_CAPSENSE_RIGHT_STICK\`, not
   MISC4.
3. Read left-stick and left/right grip contact through the corresponding
   capsense types.
4. Read trigger clicks from MISC3/MISC4 as separate digital inputs.
5. Keep the 3.4.20 path using MISC3/MISC4/MISC5/MISC6 behind an SDL-version
   or capability check.
6. Test both trigger clicks, all four touch channels, both trackpads,
   paddles, gyro gating and reconnect on USB and Puck.

The dynamic loader must not require the new symbols when the selected SDL
is 3.4.20. Missing optional exports should disable only the newer input
features, not prevent ordinary gamepad input from starting.

### 2.4 What the newer SDL does not provide

Do not expect the newer SDL build to add:

- a dedicated “left grip motor” / “right grip motor” high-level API;
- trigger rumble for the Triton controller (the current Triton driver still
  reports trigger rumble unsupported);
- an automatic mapping from the DualSense PCM samples to Steam haptics;
- PCM reports \`0x86\` and \`0x88\`;
- an automatic selector for all four independent actuators.

The newer SDL is an improved transport and input API for a subset of
Triton reports. VODKA still owns semantic effect selection, payload
construction, PCM transport, gain policy and safe lifecycle.

## 3. Recommended launcher integration for a newer SDL

### 3.1 Current launcher behavior

The launcher already manages SDL as a runtime package:

- package ID: \`sdl\`;
- displayed version: SDL3 3.4.20;
- source: official SDL release archive;
- installed file: \`SDL3.dll\` in the VODKA runtime root (\`folder: ""\`);
- integrity: the runtime manager checks the SHA-256 of each package member;
- UI: **System → Runtimes**, with status, Verify, Install/Repair,
  Import and Open folder actions.

The relevant implementation is in:

- \`launcher/src-tauri/src/runtimes.rs\` — package definition, download,
  staging, SHA-256 verification and installation;
- \`launcher/src/pages/system.ts\` — runtime status and actions;
- \`launcher/src/runtimePlan.ts\` — mandatory/recommended runtime selection;
- \`launcher/src-tauri/src/process/environment.rs\` — child-process
  environment construction;
- \`crates/larp-hle/src/modules/gameinput/sdl.rs\` — dynamic loading.

The Steam SDL loader reads \`LARP_SDL_PATH\` as a **directory** and loads
\`SDL3.dll\` from that directory. If the variable is absent, it loads the
DLL from beside the executable.

### 3.2 Keep stable and experimental SDL side by side

Do not change the existing \`sdl\` package to point at a development build.
That would overwrite the currently verified DLL and make rollback depend
on downloading/importing it again.

Recommended package layout:

| Package | Suggested folder | Role |
|---|---|---|
| \`sdl\` | VODKA runtime root | Existing, required SDL 3.4.20 baseline |
| \`sdl-experimental\` | \`runtimes/sdl-experimental\` | Optional SDL build containing PR #16398 |

The exact experimental version should be selected only after a stable SDL
release containing the merged Triton changes exists, or after a deliberate
test build is pinned to an exact commit. Do not track a moving \`main\`
branch URL.

Add the optional package through the same \`PACKAGES\` table. It should have:

- an exact official release/archive URL (or a pinned commit build URL);
- a separate target folder;
- a pinned archive SHA-256 where an archive checksum is available;
- a member entry for \`SDL3.dll\` with its exact SHA-256;
- the SDL license file;
- a package title clearly marked Stable or Experimental.

The package must remain optional in \`runtimePlan\`. Keep the current
\`sdl\` dependency as the default/recommended runtime. The optional package
must not be installed as part of “Install recommended” unless the user
explicitly selects the experimental runtime.

### 3.3 Add an explicit launcher selection

Add a persisted setting such as:

- \`Bundled SDL (3.4.20)\` — default and safe fallback;
- \`Experimental SDL (version)\` — opt-in, enabled only when the package is
  installed and SHA-256 verified.

The selector may live in **Settings → Controller** or
**Settings → Advanced**. The download/repair/import action remains in
**System → Runtimes**, consistent with the existing runtime manager.

At launch:

- bundled selection: leave \`LARP_SDL_PATH\` unset (or explicitly point it
  to the existing runtime root);
- experimental selection: set \`LARP_SDL_PATH\` to the verified
  \`runtimes/sdl-experimental\` directory;
- do not copy the experimental DLL over the stable root DLL;
- log the selected folder and the version returned by SDL's
  \`SDL_GetVersion\`;
- reject/fallback with a clear warning if the selected package is missing,
  has a SHA mismatch, or lacks the required runtime symbols.

If experimental SDL fails to initialize, provide a clear path back to the
bundled runtime. Do not silently select a different DLL without recording
the fallback in the log.

### 3.4 Version and capability checks

Do not rely only on a version string. At SDL startup:

1. load the selected DLL from the selected directory;
2. resolve the baseline symbols required by the existing SDL backend;
3. query \`SDL_GetVersion\`;
4. resolve newer haptic/capsense symbols optionally;
5. expose a capability record to the Steam mapper:
   - \`short_haptic_reports\`;
   - \`gamepad_capsense\`;
   - \`trigger_click_buttons\`;
   - \`accelerometer\`;
6. select the matching input/output implementation from those capabilities.

The presence of \`SDL_SendGamepadEffect\` alone is not sufficient: that
function exists in older SDL versions too. The version-specific Triton
driver behavior is what changes. Keep raw HID output for report types
that the selected SDL does not support.

### 3.5 Rollback and integrity

The stable runtime must remain untouched. Runtime package installation
already stages files before committing them and verifies package-member
hashes. Extend that mechanism rather than implementing a separate download
path.

Required safeguards:

- stable and experimental DLLs have separate directories and hashes;
- selection is stored in launcher configuration, not inferred from which
  folder was most recently installed;
- a failed experimental update does not corrupt or replace stable SDL;
- Verify all runtimes reports missing/mismatched experimental files;
- the launcher refuses to select an unverified experimental DLL;
- logs include selected SDL version and DLL directory;
- tests cover switching stable → experimental → stable without restarting
  the launcher or leaving stale environment variables.

This approach uses the same launcher-managed runtime model as DLSS, FSR,
XeSS and the current SDL package while preserving a known-good baseline.

## 4. Recommended staged delivery

| Stage | Runtime | Work | Acceptance condition |
|---|---|---|---|
| A | SDL 3.4.20 | Grip rumble settings, MISC3/MISC5/MISC6 input, accelerometer | Existing input remains unchanged; grip contacts and rumble tests are logged |
| B | SDL 3.4.20 | Raw-HID typed encoders for 0x81/0x83/0x84/0x85 | Each tested report reaches the intended actuator and stops safely |
| C | SDL 3.4.20 | PCM USB prototype | 0x86 arm/disarm and 0x88 timing/format validated on USB |
| D | SDL 3.4.20 | PCM Puck adaptation | μ-law samples, packet cadence, silence padding and reconnect validated |
| E | Optional newer SDL | Launcher side-by-side package and selector | Both DLLs verify; selection and rollback work |
| F | Newer SDL | Use SDL_SendGamepadEffect and public capsense API | No MISC3/MISC4 collision; short effects and all capacitive inputs work |
| G | Either | Route DualSense PadHaptics/game events to Steam output lanes | Audio/event mapping has bounded latency, no stale playback and safe shutdown |

Do not make the experimental SDL runtime the default until Stage F passes
on both USB and Puck and the ordinary XInput/DualSense paths remain
regression-free.

## 5. Verification checklist

### Current SDL 3.4.20

- [ ] Low-only, high-only, combined and stop patterns through
      \`SDL_RumbleGamepad\`.
- [ ] Verify which physical actuators respond to report \`0x80\`.
- [ ] Confirm MISC3 = left-stick touch, MISC4 = right-stick touch,
      MISC5 = left-grip touch, MISC6 = right-grip touch.
- [ ] Read accelerometer without regressing gyro timing.
- [ ] Test \`0x81\`, \`0x83\`, \`0x84\`, \`0x85\` individually with low gain.
- [ ] Test \`0x86\`/\`0x88\` PCM on USB before Puck.
- [ ] Confirm trackpad effects and grip rumble can run concurrently or
      define an explicit priority/mixing policy.

### Newer SDL build

- [ ] Confirm the exact SDL release/commit contains PR #16398.
- [ ] Confirm \`SDL_SendGamepadEffect\` accepts the five short report types
      and rejects unknown IDs/sizes.
- [ ] Confirm MISC3/MISC4 are trigger clicks in that build.
- [ ] Confirm capsense reports left/right sticks and left/right grips.
- [ ] Verify that MISC4 no longer gates gyro.
- [ ] Verify runtime package SHA-256 and license.
- [ ] Verify stable/experimental selection and rollback.
- [ ] Run \`cargo test -p larp-hle\` and launcher contract/runtime tests.
- [ ] Test physical output on USB and Puck; API success is not hardware proof.

## 6. References

Repository:
- \`launcher/src-tauri/src/runtimes.rs\`
- \`launcher/src/pages/system.ts\`
- \`launcher/src/runtimePlan.ts\`
- \`launcher/src-tauri/src/process/environment.rs\`
- \`crates/larp-hle/src/modules/gameinput/sdl.rs\`
- \`crates/larp-hle/src/modules/gameinput/steam.rs\`

SDL official:
- SDL 3.4.20 release:
  https://github.com/libsdl-org/SDL/releases/tag/release-3.4.20
- SDL 3.4.22 release:
  https://github.com/libsdl-org/SDL/releases/tag/release-3.4.22
- SDL 3.4.20 Triton driver:
  https://github.com/libsdl-org/SDL/blob/release-3.4.20/src/joystick/hidapi/SDL_hidapi_steam_triton.c
- SDL 3.4.22 Triton driver:
  https://github.com/libsdl-org/SDL/blob/release-3.4.22/src/joystick/hidapi/SDL_hidapi_steam_triton.c
- SDL PR #16398 (merged into main 2026-11-07):
  https://github.com/libsdl-org/SDL/pull/16398
- SDL \`SDL_SendGamepadEffect\` API:
  https://wiki.libsdl.org/SDL3/SDL_SendGamepadEffect
- SDL capacitive-sense API reference:
  https://wiki.libsdl.org/SDL3/SDL_GamepadCapSenseType

Community protocol references (reverse-engineered; not official Valve/SDL):
- PadForge Steam Controller Haptics Internals:
  https://padforge.org/docs/reference/steam-controller-haptics-internals/
- PadForge discussion on native PCM passthrough:
  https://github.com/hifihedgehog/PadForge/discussions/371
- OpenPuck protocol documentation:
  https://github.com/safijari/openpuck/blob/main/docs/PROTOCOL.md
- SC2 research haptics protocol:
  https://github.com/CouchTurtle/sc2-research/blob/main/docs/HAPTICS.md
