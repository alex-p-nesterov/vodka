# Steam Controller haptics: trackpads and grips

Status: code-path audit for the Steam Controller (2026 / Triton), feature branch
`feature/steam-haptics-intensity-dualsense-analysis`.

This document records what VODKA currently sends, what it does not send, and
how to extend and validate the haptics implementation. It deliberately
separates the two physical actuator pairs and distinguishes software-path
support from verified device-side output.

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

Therefore, the code is **not trackpad-only**: it already forwards general
rumble requests for the Steam Controller. However, the repository does not
contain a grip-specific HID report, a grip actuator selector, or a
Steam-specific mapping from the two rumble channels to the two grip LRAs.
Whether the bundled SDL Triton driver routes `SDL_RumbleGamepad` to the grip
motors, and whether the physical controller actually vibrates in its grips,
must be verified against the exact runtime SDL build and hardware. Do not
describe grip haptics as hardware-verified based only on the API call.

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
- `low` and `high` are the conventional low-frequency and high-frequency
  rumble channels, each 16-bit (0..65535). They are not documented by VODKA
  as left-grip and right-grip actuator values.
- The call does not choose an actuator pair or send a Triton grip-specific
  report. The SDL driver and device firmware own the mapping from generic
  rumble channels to physical actuators.
- The current launcher **Trackpad Haptic Intensity** setting does not scale
  this generic rumble path. The title's global Vibration & Haptics Strength
  can mute it, but VODKA does not currently expose an independent Steam grip
  intensity setting.

This means the project already attempts generic rumble for Steam Controller;
it does not yet prove that the grips are addressed or physically activated.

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
| General low/high rumble | `SDL_RumbleGamepad` called for SDL pads, including Steam | Grip routing not confirmed; physical grip output not verified |
| Independent left/right grip control | No explicit path | Not implemented |
| Arbitrary stereo haptic waveform | No Steam HID audio stream | Not implemented |
| Trackpad/grip independent intensity | Trackpad relative dB control only | Grip intensity control not implemented |

Avoid using the phrase “four-motor haptics supported” until each actuator
pair has been tested separately and the output mapping is documented.

## 4. Recommended implementation direction

Do not replace the existing paths with one opaque “haptics” switch. Keep
the semantic distinction between localized trackpad feedback and game
rumble.

Recommended staged design:

1. **Validate the generic rumble path first.** Use the existing
   `SDL_RumbleGamepad` call with low-only, high-only, and combined test
   patterns. Confirm whether each pattern is felt in the grips, trackpads,
   or both. Record the exact SDL DLL hash, firmware, connection mode, and
   controller model.
2. **Inspect SDL 3.4.20 Triton implementation.** Determine whether
   `SDL_RumbleGamepad` maps to the two grip LRAs, whether it synthesizes
   trackpad pulses, and whether the driver has a separate HID report/API for
   HD haptics. Do not infer this from SDL's generic API name.
3. **Keep the trackpad `0x82` writer isolated.** It is a pad-local discrete
   command with a documented side index. Do not send speculative grip
   commands through this report.
4. **If generic rumble already addresses grips**, add a separate
   Steam-controller grip-rumble intensity setting around the SDL rumble
   values. Keep the title's low/high ratio, clamp safely to 0..65535, and
   ensure zero/zero still stops immediately. Avoid applying the existing
   trackpad dB adjustment to the grip path.
5. **If generic rumble does not address grips**, research the correct Triton
   HID output collection/report from SDL source and hardware captures before
   implementing a direct writer. Keep output report construction in a
   small typed encoder with unit tests; do not expose arbitrary byte writes
   to game event code.
6. **Add a semantic mapper only after the output transport is known.** Map
   game rumble levels and any analyzed DualSense haptic events to the
   available Steam outputs. Preserve the distinction between continuous
   low/high rumble and finite trackpad ticks/clicks.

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
