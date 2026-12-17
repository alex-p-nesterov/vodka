# Steam Controller haptics: trackpads and grips

Status: implementation and hardware-validation roadmap for the Steam Controller (2026 / Triton),
working branch `feature/steam-haptics-sdl-3.6.0`.

This document records what VODKA currently sends, what it does not send, and
how to extend and validate the haptics implementation. It deliberately
separates the two physical actuator pairs and distinguishes software-path
support from verified device-side output.


## Current implementation status — 2026-12-16

This section supersedes older “not implemented” statements and staged-work
lists later in this historical audit. It describes the feature branch at
commit `a6af30bc0d607cb661555627b324698e65acfaf0`.

| Area | Implemented in this branch | Automated evidence | Physical-device status |
|---|---|---|---|
| Trackpad click/tick | Semantic left/right events, `0x82` encoder and optional HID writer; intensity control | Encoder and mapper unit tests | Not verified on USB/Puck |
| Grip rumble | Launcher enable/intensity settings; scales Steam pad SDL low/high rumble channels | Software tests cover settings/conversion | Actual left/right motor routing and intensity still unverified |
| Stick/grip touch | SDL 3.4.x MISC3–MISC6 fallback; SDL 3.6 Capsense exports are optional and fail closed; gyro gates are configurable | Input mapper tests | Touch mapping and trigger-click separation need USB/Puck confirmation |
| Accelerometer | Sensor sampling, gravity-following shake detection and configurable button/gyro action | Software tests | Gesture threshold/noise behavior not validated on hardware |
| Triton reports `0x81`, `0x83`, `0x84`, `0x85` | Typed report-specific encoders and diagnostic environment selection; `0x82` remains default | Encoder tests, including side tables and valid script IDs | No report has been confirmed physically |
| PCM bridge | Opt-in DualSense PadHaptics capture, bounded queue, USB s16/Puck μ-law encoding, `0x86` configure/stop, `0x88` packets and monotonic transport-rate pacing; does not read `0x44` on the second HID handle | Software tests cover config bytes, packet layout, downsampling and μ-law encoding | Experimental; synchronous HID writes and all transport/output behavior need hardware validation |
| SDL 3.6.0 runtime | Optional API binding/capability gates are present; bundled runtime remains SDL 3.4.20 | Compile/unit coverage only | No verified managed 3.6.0 binary/package; stable runtime must remain unchanged |

### Verification snapshot

- Workflow run [#70](https://github.com/alex-p-nesterov/vodka/actions/runs/49846729323)
  for commit `a6af30bc0d607cb661555627b324698e65acfaf0` completed with
  **failure**. Packaging, launcher setup, issue-attachment handling, pnpm
  installation and the independent HLE input-mapper test passed.
- The combined runtime/launcher check failed in `larp-gpu` tests, not in the
  Steam input mapper. The two failures were
  `dlss::nr::runtime::tests::missing_or_tampered_compatibility_gives_f10_guidance`
  and
  `dlss::nr::runtime::tests::ordinary_local_model_is_pinned_and_still_requires_a_signature`.
  The logged assertions concern NGX model-folder/hash compatibility and
  Windows runner paths. Treat these as unresolved CI failures; do not describe
  the overall workflow as green.
- The previous HLE run reported 503 passed, 1 failed and 4 ignored; the
  failing report-encoder test was corrected to use valid script ID 3 in the
  test. The newer run's HLE input-mapper step passed independently, but the
  full workflow remains red for the unrelated GPU runtime tests above.
- No physical USB/Puck test evidence is recorded. A passing software test or
  successful HID write is not evidence that an actuator moved.

### Remaining work before calling the feature complete

1. Resolve the two NGX runtime test failures and obtain a green full Windows
   Actions run.
2. Run the hardware matrix below on USB and Puck: identify each trackpad and
   grip motor independently; verify stop, gain, concurrency and reconnect.
3. Validate all `0x81`–`0x85` report modes individually at safe gain.
4. Validate PCM configure, format, fixed packet cadence, queue latency, stop,
   mute, idle timeout, disconnect and process-exit behavior on both transports.
5. Verify stick/grip capacitive sensing, trigger clicks, gyro gates and shake
   action without false activation.
6. Keep SDL 3.6.0 selection opt-in until an exact DLL/build provenance and
   SHA-256 are pinned and the runtime is tested.
7. Do not open a PR or merge to release/main/upstream until the owner has
   personally completed physical-device validation.


For a staged plan split by the currently bundled SDL runtime versus an optional newer SDL package, see [Steam Controller haptics implementation options](steam-controller-haptics-implementation-options.md).

## Executive findings

The 2026 Steam Controller has four haptic motors:

- two LRA motors in the trackpads, intended for localized tactile feedback;
- two high-output LRA motors in the grips, intended for game haptics and rumble.

Valve's current product specification lists these as separate actuator pairs:
https://store.steampowered.com/hardware/steamcontroller

The repository currently has **two different output paths**:

1. **Trackpad effects: explicit Triton HID report.** VODKA generates typed
   left/right tick and click events and writes a four-byte `0x82` report.
   This path explicitly selects the left or right trackpad.
2. **General game rumble: SDL Gamepad rumble API.** The title's low/high
   frequency motor levels are forwarded through `SDL_RumbleGamepad`. This
   path is invoked for every SDL gamepad, including a recognized Steam
   Controller. It is the existing candidate path for the grip actuators.

Therefore, the code is **not trackpad-only**. The project already sends
whole-controller rumble through SDL, and the SDL Triton driver translates
those channels into the left/right speed fields of report `0x80`. This is a
real Triton output report, not a generic no-op. Given the controller's
separate trackpad output family and the reverse-engineered PCM target
selection, this is the likely ordinary grip-rumble route. However, neither
SDL nor VODKA labels those two `0x80` channels explicitly as "left grip" and
"right grip", and VODKA has not physically verified which actuator pair
responds. Keep that mapping as a strong implementation indication, not a
hardware acceptance claim.

The older 2015 Steam Controller is a different device generation. Valve's
Steamworks documentation describes its two haptic trackpads and haptic
pulses, not the four-motor 2026 layout:
https://partner.steamgames.com/doc/features/steam_controller/device/steam_controller?l=english&language=english
Do not assume the 2026 grip actuator design or output routing applies to the
2015 controller.

## 1. Current code paths

### 1.1 Trackpad click/tick path

Relevant files:

- `crates/larp-hle/src/modules/gameinput/steam.rs`
- `crates/larp-hle/src/modules/gameinput/sdl.rs`
- `launcher/src/controls.ts`
- `launcher/src-tauri/src/config.rs`
- `launcher/src-tauri/src/process/environment.rs`

Flow:

1. SDL reads touchpad finger state and the physical left-pad click.
2. `steam::Processor` turns meaningful transitions into typed
   `HapticEffect` values: `tick` or `click`, independently for left and
   right pads.
3. Initial touch is a baseline, not an event. Sliding requires a minimum
   normalized displacement; secondary movement/sector ticks are rate-limited.
4. `sdl.rs` applies the configured relative intensity and encodes
   `[0x82, side, command, gain]`.
5. SDL HIDAPI writes the report using an additional handle opened for the
   joystick path.

Report layout:

| Byte | Meaning |
|---|---|
| 0 | `0x82`, Triton haptic command report ID |
| 1 | `0` left trackpad, `1` right trackpad |
| 2 | `1` tick, `2` click |
| 3 | signed gain in dB, encoded as a byte; protocol range `-23..=24 dB` |

The side byte is a zero-based trackpad index. It is not the 1/2 side mask
used by other Triton message formats.

Baseline gains are `-3 dB` for subtle ticks and `-14 dB` for clicks.
Launcher intensity is a relative amplitude adjustment from -10% to +100%,
default +10%, quantized to whole dB because the report accepts integer dB.
This control currently applies only to these typed trackpad effects.

The trackpad writer does not carry arbitrary audio samples or continuous
rumble. A successful HID write means only that the host HID API accepted the
report; it does not prove that the controller executed it.

### 1.2 General rumble path (grip candidate)

Relevant files:

- `crates/larp-hle/src/modules/gameinput.rs`
- `crates/larp-hle/src/modules/gameinput/feedback.rs`
- `crates/larp-hle/src/modules/gameinput/sdl.rs`
- `crates/larp-hle/src/modules/gameinput/playstation.rs`

Flow:

1. The emulated GameInput device receives the title's two motor levels:
   `low` and `high`.
2. `Feedback::motors(low, high)` packs the two unsigned 16-bit values into
   `Motors`. A global in-game feedback strength of zero mutes the request;
   other nonzero strength settings preserve the title's levels.
3. The rumble worker resolves the active output targets and calls the current
   source's `Rumbler` callback for host targets.
4. For the SDL source, `Thread::rumble()` unpacks the request and calls
   `SDL_RumbleGamepad(gamepad, low, high, duration)`.
5. The request is held for up to 2000 ms and resent every second while the
   title continues to request the same nonzero rumble. A zero/zero request
   stops it.

Important details:

- This path is not inside the Steam-only branch. It is the ordinary host
  rumble route and runs for any opened SDL gamepad with a pending request.
- A Steam Controller recognized by VID/PID still has an SDL gamepad handle,
  so it is eligible for this call.
- `low` and `high` are 16-bit low-frequency/left and high-frequency/right
  channels (0..65535), following SDL's API contract.
- In the Triton driver, those values are placed in report `0x80`:
  `left.speed = low`, `right.speed = high`; the two gains are zero and
  report type/intensity are also zero. This is the controller's ordinary
  left/right rumble output path. It is the strongest current candidate for
  the two grip motors, while the actual physical actuator routing still
  needs USB/Puck hardware confirmation.
- `SDL_RumbleGamepad` does not expose a choice between grips and trackpads.
  The explicit trackpad output family is separate (`0x81`-`0x85` and the
  project’s current `0x82` writer).
- The current launcher **Trackpad Haptic Intensity** setting does not scale
  this generic rumble path. The title's global Vibration & Haptics Strength
  can mute it, but VODKA does not currently expose an independent Steam grip
  intensity setting.

This means the project already drives Triton's `0x80` left/right rumble lane
through SDL. Treat grip routing as strongly indicated by the protocol split,
but not physically verified until low-only and high-only tests identify the
responding motors on the controller itself.

## 2. Device-generation and capability boundaries

### Steam Controller (2026 / Triton)

Valve's published specification identifies four motors: two trackpad LRAs
and two high-output grip LRAs. Generic rumble is a plausible API for game
rumble, but the actual mapping must be confirmed in the bundled SDL 3.4.20
Triton driver and on the target device.

The mapper currently recognizes VID `0x28DE` and PIDs `0x1302`,
`0x1304`, and `0x1305`; native Bluetooth PID `0x1303` is excluded.
Current documented testing is Windows x64 over USB/Puck. Do not silently
extend the support claim to Bluetooth or Linux.

### Steam Controller (2015 / original)

Valve's Steamworks page describes two haptic trackpads and haptic pulses.
It should not be treated as having the 2026 controller's two high-output
grip LRAs. Generic rumble support and device-side effects may differ by
firmware and SDL driver.

## 3. What is supported today

| Capability | Software path in VODKA | Device-side status |
|---|---|---|
| Left trackpad tick/click | Explicit `0x82` report | Experimental; physical output not verified |
| Right trackpad tick/click | Explicit `0x82` report | Experimental; physical output not verified |
| General low/high rumble | `SDL_RumbleGamepad` -> Triton report `0x80`, left/right speed fields | Likely grip-rumble lane; exact physical mapping not yet verified |
| Independent left/right grip control | No explicit path | Not implemented |
| Arbitrary stereo haptic waveform | No Steam HID audio stream | Not implemented |
| Trackpad/grip independent intensity | Trackpad relative dB control only | Grip intensity control not implemented |

Avoid using the phrase “four-motor haptics supported” until each actuator
pair has been tested separately and the output mapping is documented.

## 4. Recommended implementation direction

Do not replace the existing paths with one opaque “haptics” switch. Keep
the semantic distinction between localized trackpad feedback and game
rumble.

Recommended staged design (updated after comparison with SDL 3.4.20,
3.4.22 and the SDL main-branch Triton changes):

1. **Hardware-confirm report `0x80` first.** The SDL Triton driver is already
   known to map SDL's low/high channels to its left/right rumble speed fields.
   Test low-only, high-only, both and stop. Record where the vibration is felt.
   This validates the likely grip path without writing another HID protocol.
2. **Use SDL's typed path for reports `0x81`-`0x85` when available.**
   SDL PR #16398 adds these Triton output report IDs to
   `SDL_SendGamepadEffect` on SDL `main` (milestone 3.6.0). On the currently
   pinned 3.4.20 and latest stable 3.4.22, the Triton driver does not accept
   these short output reports through that function. Keep the current
   isolated `0x82` writer until the runtime is deliberately upgraded or
   rebuilt with the change.
3. **Migrate touch sensing before adopting the newer trigger-click mapping.**
   The SDL change maps digital trigger clicks to MISC3/MISC4. VODKA currently
   interprets MISC4 as right-stick capacitive touch. With that SDL build,
   this can become a semantic collision. SDL 3.6.0 adds explicit
   `SDL_GamepadHasCapSense`/`SDL_GetGamepadCapSense` APIs for left/right
   sticks and left/right grips. Bind them optionally and move right-stick
   touch to `SDL_GAMEPAD_CAPSENSE_RIGHT_STICK`; map trigger-click buttons
   separately.
4. **Add grip-touch and accelerometer input as optional capabilities.**
   The current Triton SDL driver registers both grip capsense channels and
   an accelerometer. VODKA currently reads gyro but not accelerometer or
   grip touch. These are input features, not actuator commands, but could
   support squeeze-to-modulate effects, hold-to-activate haptics, gesture
   recognition, and motion-aware feedback.
5. **Prototype Triton PCM over raw HID after a contained protocol test.**
   Community reverse-engineering describes report `0x86` for selecting and
   arming the actuator pair and report `0x88` for streaming stereo PCM.
   This is the most promising high-fidelity path for forwarding DualSense
   `PadHaptics` audio to the Steam Controller. It is not part of SDL's
   current public Triton driver or PR #16398, so it needs a separate,
   carefully isolated HID transport and hardware validation.
6. **Keep a fallback ladder.** For USB/Puck use PCM if the device and
   transport validate it; use `0x83` LFO tones or `0x81` pulses as a
   lower-bandwidth event/tone fallback; retain `0x80` for ordinary game
   rumble and `0x82` for trackpad click/tick feedback. Do not confuse their
   actuator selectors: the `0x86` target codes and `0x83` actuator indexes
   are different tables.

A future interface could expose separate controls:
- Trackpad haptics: on/off and relative intensity.
- Grip rumble: on/off and rumble intensity.
- Optional per-channel low/high balance only if the underlying transport
  demonstrably supports it.

## 5. Hardware validation plan

Run on the actual 2026 Steam Controller, not only an emulator or a different
generation. Test USB tethered and Puck separately if both are supported.

### Test matrix

| Test | Stimulus | Expected observation to record |
|---|---|---|
| Trackpad left | Left-only click and tick report | Left trackpad actuator only |
| Trackpad right | Right-only click and tick report | Right trackpad actuator only |
| Grip low channel | `low > 0, high = 0` through SDL rumble | Which physical actuator(s) respond |
| Grip high channel | `low = 0, high > 0` through SDL rumble | Which physical actuator(s) respond |
| Grip both | `low > 0, high > 0` | Whether both grip motors respond and whether channels differ |
| Stop | `low = 0, high = 0` | All rumble stops promptly |
| Intensity | Several known levels | Monotonic, repeatable output; no unexpected saturation |
| Concurrency | Trackpad tick while grip rumble runs | No output-path interference |
| Reconnect | Disconnect/reconnect during rumble | Handles close; no stuck vibration |
| Failure | HID open/write failure and SDL rumble rejection | Input remains operational; useful diagnostic is logged |

For every run record:
- controller generation/model and hardware revision;
- VID/PID, USB or Puck connection, and firmware version;
- SDL runtime version and SHA-256;
- exact input levels/report bytes and returned API byte counts/status;
- physical location of vibration (left/right trackpad, left/right grip);
- whether any other actuator pair also responds;
- repeatability and stop latency.

A host API success return is not a substitute for the physical observation.
If possible, record a short video/audio or use an accelerometer attached to
each grip/trackpad to make actuator routing reproducible.

## 6. Diagnostics and failure isolation

- Trackpad failures are logged separately as
  `Steam Controller trackpad haptics unavailable` or
  `Steam Controller trackpad haptic HID write failed`.
- Generic rumble rejection is logged by the SDL host path as
  `host pads: SDL refused a rumble`; this currently has a process-wide
  one-time warning flag.
- A trackpad HID handle failure must not disable generic SDL rumble.
- A generic rumble failure must not disable touchpad input, buttons, paddles,
  gyro, or the trackpad output writer.
- On disconnect, both the optional trackpad HID handle and SDL gamepad
  handle are closed. The rumble worker should send/resolve a stop when its
  active target changes.

When adding a dedicated grip output path, keep its handle lifecycle and
failure diagnostics independent from the trackpad handle.

## 7. Test and review checklist for future changes

- [ ] Unit-test generic rumble channel packing, clamping, stop, and resend
      behavior if any new conversion is added.
- [ ] Unit-test trackpad report bytes independently from grip output.
- [ ] Confirm the Steam Controller is identified by VID/PID, not localized
      device name.
- [ ] Confirm non-Steam SDL pads retain their existing rumble behavior.
- [ ] Confirm the DualSense HID/audio paths are not accidentally routed into
      Steam-specific HID output.
- [ ] Test simultaneous trackpad effects and grip rumble.
- [ ] Test hot-plug and output failure without regressing input.
- [ ] Verify on physical hardware and document which motor(s) respond.
- [ ] Update the compatibility/status table only after hardware evidence.
- [ ] Run `cargo test -p larp-hle` and launcher checks.

## 8. Source references

Repository implementation:
- `crates/larp-hle/src/modules/gameinput/steam.rs` — Steam mapper,
  semantic trackpad events, gains and intensity conversion.
- `crates/larp-hle/src/modules/gameinput/sdl.rs` — Triton `0x82`
  encoder/HID writer and generic `SDL_RumbleGamepad` path.
- `crates/larp-hle/src/modules/gameinput/feedback.rs` — title low/high
  rumble levels, feedback mute generation, and `Motors` packing.
- `crates/larp-hle/src/modules/gameinput.rs` — GameInput rumble callback
  and routing to host/HID targets.
- `docs/steam-controller-2026.md` — device setup, mapper behavior and
  existing trackpad-haptics notes.

External hardware references:
- Valve Steam Controller (2026) specifications:
  https://store.steampowered.com/hardware/steamcontroller
- Valve Steamworks documentation for the original 2015 Steam Controller:
  https://partner.steamgames.com/doc/features/steam_controller/device/steam_controller?l=english&language=english


## 9. SDL3 API and runtime comparison

Review date: 2026-12-16.

### Version status

| SDL version / source | Status | Relevance to Triton haptics |
|---|---|---|
| SDL 3.4.20 | Pinned by the current VODKA runtime manifest | Existing touchpad/sensor input, generic rumble, no Triton short-output route through `SDL_SendGamepadEffect` |
| SDL 3.4.22 | Latest stable SDL3 release reviewed on 2026-12-16 | Bugfix release; its release notes do not list the Triton haptic/trigger-click work from PR #16398 |
| SDL `main` after PR #16398 | Merged 2026-11-07; PR targets milestone 3.6.0 | Adds Triton trigger-click button mapping and support for `0x81`-`0x85` output effects through `SDL_SendGamepadEffect`; not in stable 3.4.22 |

Do not replace the pinned DLL with 3.4.22 or a development build just because
its version number is higher. The launcher verifies runtime files by SHA-256;
a runtime change requires a matching manifest/hash update and regression
tests. SDL 3.4.22 is a useful candidate for a controlled runtime update, but
it does not by itself provide the newer Triton features described below.
PR #16398 is merged to SDL `main`, not evidence that the feature is present
in 3.4.22.

### SDL functions relevant to this controller

| SDL function / API | Availability | Triton driver behavior | VODKA status / decision |
|---|---|---|---|
| `SDL_RumbleGamepad` | Since SDL 3.2.0 | Sends report `0x80`; low channel becomes left speed, high channel becomes right speed | Already called for SDL pads; keep as the ordinary rumble/grip candidate |
| `SDL_RumbleGamepadTriggers` | Since SDL 3.2.0 | Triton implementation returns `SDL_Unsupported()`; capability flags advertise only `SDL_JOYSTICK_CAP_RUMBLE` | Do not expose this as a Steam trigger motor feature. It is not an actuator selector for the grips |
| `SDL_SendGamepadEffect` | Since SDL 3.2.0 | In the pinned/stable Triton driver, the handler accepts a feature report of the expected fixed length only. PR #16398 adds short output reports `0x81`-`0x85` on SDL `main` | Not currently bound by VODKA. Bind optionally after runtime adoption; it can replace the second HID handle for supported short reports |
| `SDL_GetGamepadProperties` plus rumble capability property | Since SDL 3.2.0 | Triton reports ordinary rumble support, not trigger rumble | Useful for feature gating, but it does not enumerate four motors or identify grip vs trackpad routing |
| `SDL_GetGamepadType` / `SDL_GetGamepadTypeForID` | Since SDL 3.2.0; Steam type recognition is present in SDL 3.4.x | Provides a generic Steam gamepad classification | Optional extra sanity check, but retain VID/PID checks to distinguish USB, Puck and Bluetooth transports |
| `SDL_GamepadHasSensor`, `SDL_SetGamepadSensorEnabled`, `SDL_GetGamepadSensorData` | Since SDL 3.2.0 | Triton driver registers gyro and accelerometer | VODKA enables/consumes gyro; accelerometer is currently unused |
| `SDL_GamepadHasCapSense`, `SDL_GetGamepadCapSense`, `SDL_GamepadCapSenseType` | Since SDL 3.6.0 | Newer Triton driver registers left/right stick and left/right grip touch sensors | Not available in the pinned 3.4.20 API; add optional runtime bindings when adopting SDL 3.6.0 |
| `SDL_SetGamepadLED` | Since SDL 3.2.0 | Triton driver returns unsupported for LED control | Not a useful haptics extension |
| SDL Haptic subsystem / `SDL_HapticEffect` | General SDL haptic API | Not the Triton driver's path for gamepad rumble or its typed HD haptic reports | Do not use this instead of Gamepad rumble or Triton output reports |

The `SDL_RumbleGamepad` API contract defines low-frequency/left and
high-frequency/right channels, each 16-bit, and a call cancels the previous
rumble effect. The Triton HIDAPI implementation constructs a report
`0x80` with `left.speed = low` and `right.speed = high`, both gains zero.
This is more specific than merely knowing that SDL accepts a rumble call:
the request reaches a real Triton output report. It still does not prove,
without a physical test, exactly which chassis-mounted actuators respond.

The current Triton driver explicitly returns unsupported for
`SDL_RumbleGamepadTriggers` and advertises only ordinary rumble capability.
Do not confuse the Steam Controller's mechanical trigger-click digital
switches (input) with motorized adaptive triggers or trigger rumble (output).
The SDL PR adds trigger-click button mapping, not trigger haptic motors.

### SDL 3.6.0 Triton additions and an important input-mapping hazard

PR [libsdl-org/SDL #16398](https://github.com/libsdl-org/SDL/pull/16398)
was merged into SDL `main` on 2026-11-07 and assigned milestone 3.6.0.
Its Triton changes include:

- Map the two digital trigger-click inputs to SDL gamepad buttons MISC3 and
  MISC4.
- Extend the Triton `SendJoystickEffect` handler to accept the fixed-size
  short output reports `0x81` Pulse, `0x82` Command,
  `0x83` LFO Tone, `0x84` Log Sweep and `0x85` Script.
- Send those output reports with SDL's own HID handle. On Windows, the
  driver accepts a padded HID write length greater than or equal to the
  short report size.

The PR does not add a high-level helper for each effect and does not
synthesize the packets: the application still constructs the report bytes
and passes them to `SDL_SendGamepadEffect`. It also does not add PCM reports
`0x86` or `0x88`.

**VODKA compatibility hazard:** current `sdl.rs` interprets
`SDL_GAMEPAD_BUTTON_MISC4` as right-stick capacitive touch. The newer
Triton mapping assigns MISC4 to a digital trigger-click input. If VODKA loads
an SDL runtime with PR #16398 without changing this mapping, trigger clicks
can be mistaken for right-stick touch and accidentally activate the gyro.
Before upgrading to a build with this PR:

1. Add optional dynamic bindings for `SDL_GamepadHasCapSense` and
   `SDL_GetGamepadCapSense`.
2. Read right-stick touch from `SDL_GAMEPAD_CAPSENSE_RIGHT_STICK`.
3. Read the new MISC3/MISC4 trigger-click buttons independently and expose
   them as digital input state if useful.
4. Test button numbering, all four paddles, two pad clicks, both trigger
   clicks and right-stick touch on USB and Puck.

The newer SDL Triton driver also registers left-grip and right-grip
capacitive sensors. These measure whether the user is holding the grips;
they are not grip motor output commands. They could later be used for
squeeze-to-intensity modulation, context-sensitive effects, or disabling
unwanted rumble while the controller is not held.

The driver registers an accelerometer as well as a gyroscope. VODKA currently
only turns on and consumes gyro events. Accelerometer data may enable
impact/gesture estimation, but should not directly trigger strong haptics
without filtering and false-positive control.

## 10. Triton report family and the PCM path beyond SDL

### Reports known from the SDL driver

The Triton output report IDs are not interchangeable. The report family
currently understood by SDL and the newer main-branch PR is:

| Report | Purpose | SDL 3.4.20 / 3.4.22 | SDL main after PR #16398 |
|---|---|---|---|
| `0x80` | General left/right rumble | Used internally by `SDL_RumbleGamepad` | Used internally by `SDL_RumbleGamepad` |
| `0x81` | Finite pulse pattern | Not sent by Triton `SDL_SendGamepadEffect` | Accepted by `SDL_SendGamepadEffect` |
| `0x82` | Trackpad tick/click command | Not sent by Triton `SDL_SendGamepadEffect`; VODKA sends it via separate HID handle | Accepted by `SDL_SendGamepadEffect` |
| `0x83` | LFO tone | Not sent by Triton `SDL_SendGamepadEffect` | Accepted by `SDL_SendGamepadEffect` |
| `0x84` | Logarithmic frequency sweep | Not sent by Triton `SDL_SendGamepadEffect` | Accepted by `SDL_SendGamepadEffect` |
| `0x85` | Built-in script | Not sent by Triton `SDL_SendGamepadEffect` | Accepted by `SDL_SendGamepadEffect` |
| `0x86` | PCM stream configure | Not handled by SDL's Triton effect whitelist | Not handled by PR #16398 |
| `0x88` | Stereo PCM sample packet | Not handled by SDL's Triton effect whitelist | Not handled by PR #16398 |

Payload layouts from the SDL Triton protocol structures (length includes
the report-ID byte) are:

| Report | Length | Core payload fields |
|---|---:|---|
| `0x80` rumble | 10 bytes | Type, intensity, left speed/gain, right speed/gain |
| `0x81` pulse | 8 bytes | Side, on-time, off-time, repeat count |
| `0x82` command | 4 bytes | Side, tick/click command, gain dB |
| `0x83` LFO tone | 10 bytes | Actuator selector, gain, frequency, duration, LFO frequency/depth |
| `0x84` log sweep | 9 bytes | Side/selector, gain, duration and start/end frequency |
| `0x85` script | 4 bytes | Side/selector, script ID, gain |

The `0x81`-`0x85` descriptions and exact payloads should be taken from
the protocol structures, not inferred from report IDs alone. The most
immediately useful extensions are `0x81` for pulse sequences, `0x83` for
a generated tone, `0x84` for a swept-frequency effect and `0x85` for
firmware-provided patterns. These can reduce the need to spam many
individual `0x82` tick commands. Keep `0x82` for localized tactile clicks.

### Experimental/reverse-engineered PCM reports `0x86` and `0x88`

Independent community protocol research describes a continuous stereo
sample path that is not exposed by SDL's current public Triton driver:

- Output report `0x86` configures/enables or disables a PCM stream.
  Report shape: `[0x86, operation, target, mode]`; operation 1 disables,
  operation 2 enables.
- Output report `0x88` carries a fixed 64-byte stereo sample packet.
  It is de-interleaved into left and right channel areas rather than
  interleaved sample-by-sample.

The reverse-engineered target values for report `0x86` are:

| Target | Meaning |
|---:|---|
| `2` | Both internal/grip actuators |
| `5` | Both trackpad actuators |

Do not reuse the `0x83` actuator-index enum for `0x86`: the tables are
different. Do not treat `0x86` as a feature-report command. The community
documentation warns that the same numeric value in a feature-report
namespace has a different factory-reset meaning; keep this encoder strictly
for output reports. Reconfiguring an already-running stream is reported as
unsupported; the documented arm sequence disables the target, waits about
10 ms, then enables it in the chosen mode.

Reported transport modes:

| Connection | Reported PCM format | Packet data |
|---|---|---|
| USB controller PID `0x1302` | 8 kHz stereo signed 16-bit PCM (mode 0) | 15 stereo frames per `0x88` packet; about 1.875 ms |
| Proteus Puck / Nereid PID `0x1304` / `0x1305` | 8 kHz stereo G.711 μ-law (mode 8) | 31 frames per `0x88` packet; about 3.875 ms |
| Native Bluetooth PID `0x1303` | No sustained PCM path reported | Use tone/effect fallback; verify independently |

The 64-byte `0x88` packet is reported as:

| Offset | Meaning |
|---|---|
| 0 | Report ID `0x88` |
| 1 | Bytes per channel: 30 for s16, 31 for 8-bit formats |
| 2..32 | Left channel area |
| 33..63 | Right channel area |

For s16, the payload carries 15 little-endian stereo frames, with one
unused/padding byte at the end of each channel area. For μ-law, it carries
31 samples per channel. Padding must be encoded as real digital silence;
for G.711 μ-law that is `0xFF`, not `0x00`. Incorrect tail padding can
create audible/physical clicks.

This protocol is reverse-engineered and community-documented, not a
documented Valve/SDL application API. The target IDs, mode values, allowed
formats and packet timing need independent validation for each transport
and firmware. In particular, community implementations report different
limits and fallback behavior between wired, Puck and Bluetooth. Do not
enable PCM by default or ship an unvalidated writer based only on this
document.

### Why PCM is relevant to DualSense

VODKA's DualSense USB Haptics path currently receives two channels of
48 kHz float audio samples from the game's PadHaptics route. The Triton
PCM protocol is reported as 8 kHz stereo. A future adapter could therefore
preserve far more waveform detail than converting the DualSense audio into
sparse Steam `tick/click` events:

`PadHaptics (48 kHz float stereo) -> anti-alias low-pass -> resample to 8 kHz
-> clamp/convert to s16 or G.711 μ-law -> packetize 0x88 -> USB/Puck HID`

The `0x86` target selector may let VODKA route the PCM stream to the grip
pair or the trackpad pair. Whether both pairs can be streamed at once,
whether they share timing/configuration, and which modes are accepted for
each target must be tested rather than assumed. The stereo channels are
left/right channels within the selected pair, not a guarantee of
four-channel independent output.

A PCM writer is a real-time streaming subsystem, not another per-frame
button callback. It needs:

- a bounded producer/consumer ring buffer;
- a dedicated output worker and strict packet pacing;
- anti-alias filtering before downsampling 48 kHz to 8 kHz;
- exact 64-byte packet construction and format-specific silence padding;
- an arm/disarm state machine, including safe stop and disconnect handling;
- underrun/overrun accounting and diagnostics;
- a maximum output queue depth so stale effects do not play long after the
  game event that created them;
- tests with golden byte vectors and deterministic sample sequences.

Community documentation describes input report `0x44` as carrying per-actuator
stream state, but references disagree on whether it is useful for flow control.
VODKA does not read it through its second HID handle: that handle shares the
controller interface with SDL's input reader, so an extra read could compete
for input reports. The bridge instead uses the transport's documented fixed
packet cadence. Revisit `0x44` only with a non-interfering input path and
hardware captures.

### `0x83` LFO tone as a bridge/fallback

The community reverse-engineered `0x83` payload selects an actuator index
and contains gain, frequency, duration and LFO parameters. Reported
actuator indexes are 0 and 1 for the trackpads and 3 and 4 for the grips,
with index 2 unused. Some community implementations report only a subset
of simultaneous actuators working over wired/Puck, while Bluetooth behavior
differs. This is useful for generated tones and semantic events, but not a
substitute for a validated PCM stream. Treat the actuator index table and
simultaneous-output limits as experimental until reproduced on VODKA's
target hardware.

## 11. Updated implementation priorities

1. **P0 — Verify current outputs physically.** Test `0x80` low/high
   individually; current `0x82` left/right; then `0x81`, `0x83`,
   `0x84` and `0x85` only with a safe experimental transport. Record
   which of the four physical actuators responds.
2. **P1 — Prevent SDL upgrade input regressions.** Before using an SDL build
   with PR #16398, stop interpreting MISC4 as right-stick touch. Migrate to
   the 3.6.0 capsense API and add separate trigger-click inputs. Use runtime
   symbol checks so an older 3.4.20 DLL continues to run without those APIs.
3. **P2 — Use SDL's own output handle for `0x81`-`0x85`.** Once the
   runtime includes PR #16398, dynamically bind `SDL_SendGamepadEffect`
   and use typed, fixed-size report encoders. This can remove VODKA's second
   HID handle for supported report types and reduce interface/handle
   ambiguity. Keep report `0x86`/`0x88` on a separate raw-HID research path.
4. **P3 — Add grip/touch and motion inputs.** Read left/right grip capsense
   and accelerometer samples where supported. Treat them as contextual input
   for future haptic modulation, not as output features.
5. **P4 — Prototype PCM on USB first, then Puck.** Start with a low-amplitude
   synthetic sine/sweep and known silence; validate stream arm, packet
   period, stop and actuator target. Only then route game/DualSense
   `PadHaptics` buffers through the filter/resampler/encoder.
6. **P5 — Add independent settings.** Keep separate settings for trackpad
   command intensity, grip rumble intensity, and PCM gain/low-pass. Avoid
   applying the trackpad dB percentage to SDL rumble or PCM samples.
7. **P6 — Update support claims only after evidence.** SDL function success,
   HID write byte count and protocol acceptance are not a substitute for
   confirming physical output at the intended actuator.

## 12. Additional source references

SDL:
- SDL 3.4.22 release (latest stable reviewed 2026-12-16):
  https://github.com/libsdl-org/SDL/releases/tag/release-3.4.22
- SDL 3.4.20 release:
  https://github.com/libsdl-org/SDL/releases/tag/release-3.4.20
- SDL Triton HIDAPI implementation snapshot used for the pre-PR behavior comparison (check release tags before runtime upgrades):
  https://github.com/libsdl-org/SDL/blob/634dff3725b8419902b832d1c84363da211a3596/src/joystick/hidapi/SDL_hidapi_steam_triton.c
- SDL PR #16398 (merged to `main`, milestone 3.6.0):
  https://github.com/libsdl-org/SDL/pull/16398
- SDL `SDL_RumbleGamepad`:
  https://wiki.libsdl.org/SDL3/SDL_RumbleGamepad
- SDL `SDL_RumbleGamepadTriggers`:
  https://wiki.libsdl.org/SDL3/SDL_RumbleGamepadTriggers
- SDL `SDL_SendGamepadEffect`:
  https://wiki.libsdl.org/SDL3/SDL_SendGamepadEffect
- SDL capsense APIs:
  https://wiki.libsdl.org/SDL3/SDL_GamepadCapSenseType
  https://wiki.libsdl.org/SDL3/SDL_GamepadHasCapSense
  https://wiki.libsdl.org/SDL3/SDL_GetGamepadCapSense
- SDL gamepad properties/capability flags:
  https://wiki.libsdl.org/SDL3/SDL_GetGamepadProperties

Community reverse-engineering references (not official Valve or SDL specs):
- PadForge, Steam Controller Haptics Internals:
  https://padforge.org/docs/reference/steam-controller-haptics-internals/
- OpenPuck protocol documentation:
  https://github.com/safijari/openpuck/blob/main/docs/PROTOCOL.md
- SC2 research haptics protocol:
  https://github.com/CouchTurtle/sc2-research/blob/main/docs/HAPTICS.md