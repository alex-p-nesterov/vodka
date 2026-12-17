# Steam Controller (2026)

> Haptics implementation audit and future-work plan (including grip rumble): [Steam Controller haptics — trackpads and grips](steam-controller-haptics-roadmap.md).
> Runtime-version split and launcher-managed SDL update plan: [Steam Controller haptics implementation options](steam-controller-haptics-implementation-options.md).
> SDL 3.6.0 integration boundary and required hardware validation: [Steam Controller haptics — SDL 3.6.0](steam-controller-haptics-sdl-3.6.0.md).

This is an experimental Windows-first input path for Valve's 2026 Steam Controller (Triton), including the USB Puck receiver. It is implemented as an optional mapper on top of VODKA's existing SDL3 gamepad polling thread. It does not add Steamworks, Steam Input, or a second gamepad polling service.

## Runtime requirements and pairing

- This feature branch retains the verified SDL 3.4.20 runtime in the upstream base. It includes the Triton HIDAPI driver, Puck device IDs, and the public Gamepad touchpad/sensor APIs used here. Do not silently substitute an unverified SDL 3.4.22 or 3.6.0 DLL: VODKA verifies runtime files by SHA-256, so any runtime update must include the exact verified DLL hash.
- VODKA loads `SDL3.dll` from its runtime folder or the folder named by `LARP_SDL_PATH`. Do not replace a verified runtime DLL with an unverified build.
- The mapper recognises Valve VID `0x28DE` and Triton PIDs `0x1302` (USB controller), `0x1304` (Proteus Puck) and `0x1305` (Nereid receiver). The Steam Controller's native Bluetooth PID `0x1303` is deliberately excluded from this first USB/Puck stage. This limitation applies only to the Steam Controller's own Bluetooth mode; ordinary Bluetooth gamepads using the existing XInput path are separate. SDL remains responsible for enumeration, transport and HID report decoding.
- Pair the Steam Controller with the Puck before launching the game. **The paired controller has been verified working in VODKA with the Steam Client completely closed.** Steamworks and Steam Input are not runtime requirements. Initial/manual pairing may still follow Valve's pairing procedure.
- Steam Input can create a virtual controller or remap the same physical device. If inputs are duplicated, the Puck is not visible to SDL, or extra controls disappear, disable Steam Input for VODKA in Steam's per-game controller settings and test again. Steam Client is not an intended runtime dependency.

The Steam Controller's native Bluetooth mode (PID `0x1303`) and Linux support are not claimed by this implementation; the verified Steam Controller connection is USB/Puck on Windows x64. This does not disable standard Bluetooth XInput controllers. A Flydigi Direwolf 2 connected over Bluetooth in XInput mode has been tested with VODKA.

## Implementation architecture

The Steam Controller mapper is a translation layer, not a replacement gamepad backend.

The data path is:

1. VODKA loads the configured `SDL3.dll` at runtime.
2. SDL enumerates and opens the controller. VODKA identifies the Steam Controller by its Valve VID/PID.
3. The existing SDL polling thread samples ordinary gamepad buttons and axes, both touchpads, and (when enabled) timestamped gyro events.
4. `modules/gameinput/steam.rs` converts those samples into VODKA's existing `PadState`, relative camera deltas, and semantic haptic events.
5. The normal game-input path receives the virtual pad state. Camera deltas are added to the existing relative-look accumulator; they are not sent as operating-system cursor movement.
6. Haptic events are passed to a separate output path. The Triton `0x82` command report uses zero-based left/right trackpad indexes and corrected gain defaults. Trackpad haptics are enabled by default in the launcher, but physical output remains experimental and requires USB/Puck hardware verification. See [Trackpad haptics](#trackpad-haptics).

SDL calls are owned by one polling thread. The thread initializes the gamepad subsystem, pumps its message queue, updates the gamepads, detects connection changes, reads state, and applies pending rumble requests. The Steam mapper itself does not call SDL or access Windows handles. This keeps input translation deterministic and keeps device I/O out of launcher/UI code.

The polling period is 1 ms. The SDL event queue is configured to retain gyro sensor-update events; ordinary button and touchpad state is read from the opened gamepad. Each poll drains up to four bounded batches of 64 sensor events and keeps the newest valid gyro sample for each joystick instance ID, so a sample from one controller cannot be applied to another and an older event in a burst does not win. Compile-time size and alignment assertions pin the SDL sensor-event and `SDL_Event` layouts used by the FFI.

### SDL data mapping

The implementation uses SDL's public Gamepad API:

- `SDL_GetGamepadTouchpadFinger` reads finger zero from touchpad index 0 (left) and index 1 (right).
- Touchpad coordinates are normalized to the `0.0..=1.0` range. Invalid or non-finite readings are rejected.
- The left touchpad physical click is read from SDL's Triton touchpad button mapping. When the extended Steam mapper is enabled, that button is consumed as the left-pad click; with the mapper disabled, it retains the ordinary SDL `View` mapping.
- Rear paddles and right-stick capacitive touch are read from SDL's Triton-specific button mappings.
- The gyro is enabled with `SDL_SetGamepadSensorEnabled` and sampled from timestamped gamepad sensor events.

SDL's raw controller mapping remains in use for ordinary buttons, sticks, triggers, and non-Steam devices. Steam-specific virtual state is applied only after the hardware IDs match the supported Triton device list.

### Input processing and state rules

The mapper keeps only the state needed to interpret transitions: whether each pad is being touched, the previous right-pad coordinate, the left-pad virtual-stick origin, the current D-pad sector, the last gyro timestamp, and the fractional part of relative mouse counts.

A touch beginning establishes a baseline. It is not treated as movement. A touch ending clears the corresponding baseline, so the next touch cannot inherit an old coordinate or produce a jump. Device disconnection destroys the per-device mapper state.

The left physical stick remains available in analog touchpad mode. The virtual touchpad stick replaces it only when its vector is at least as strong as the physical stick vector; weaker touchpad input does not suppress a stronger physical-stick input.

### Gyroscope integration

SDL reports angular velocity in radians per second. VODKA integrates each new sample over the elapsed sensor time:

`delta_angle = angular_velocity × delta_time`

The integrated angle is scaled into relative camera counts and added to the right touchpad's camera delta. The mapper uses the sensor-provided timestamp, not the polling-thread tick, to calculate elapsed time.

- A first sample establishes the timestamp baseline and produces no movement.
- A repeated or older timestamp is ignored.
- Samples separated by less than 3.5 ms are ignored.
- A gap greater than 35 ms is treated as a discontinuity; it produces no catch-up movement.
- The horizontal yaw contribution is sign-corrected for the Triton-to-camera convention. The launcher's horizontal inversion option applies an additional user-selected inversion. Vertical inversion is independent.
- When all activation gates are released, gyro integration is reset. The next activation starts from a fresh timestamp baseline.

These rules prevent stale samples from being integrated repeatedly and reduce camera jumps after focus changes, sensor pauses, or reconnection.

## Enable and configure

Open **Settings → Controller** in the desktop launcher and enable **Steam Controller 2026**. The mapper itself remains off by default, so other controllers keep the existing path. **Steam Controller Trackpad Haptics** is a separate switch in the same section and is on by default. Changes apply when the game next starts.

### Left touchpad

- **8-way D-pad**: a physical click is required. Touch or sliding alone does not generate a button. The active sector is recomputed while the click is held, so the prior direction is released when the finger crosses into another sector. A small angular hysteresis reduces boundary chatter.
- **Analog**: the default Hybrid algorithm records the first touch point as a temporary center. Moving away from it creates a virtual left-stick vector; lifting the finger returns it to neutral. Absolute maps the pad's normalized center-relative position to the virtual stick.
- Left-pad mapping can be disabled independently of the right pad and gyro.

The physical left stick is retained. The virtual touchpad stick only takes precedence when its vector is at least as strong as the physical stick vector.

### Right touchpad and gyro

The right pad generates relative camera counts. Its first contact establishes a baseline and produces no jump. Motion is added to VODKA's existing relative-look accumulator; it does not move the Windows cursor or overwrite global mouse state.

The gyro adds to the same relative camera delta. It is enabled while **any** configured activation condition is true:

- right touchpad contact;
- right-stick capacitive touch;
- a rear paddle assigned to **Gyro while held**.

Sensitivity, dead zone, and horizontal/vertical inversion are configurable. SDL sensor events are consumed with their sensor timestamps; repeated timestamps are ignored and long gaps re-baseline instead of producing a camera jump.

### Rear paddles

The four paddles have independent assignments: left upper, left lower, right upper and right lower. Each can be unassigned, mapped to A/B/X/Y, LB/RB, View/Menu, left/right stick click, or used as a hold-to-activate gyro gate. Multiple held paddles are processed together. The normal per-device state lifecycle clears virtual holds when the device disconnects.

## Trackpad haptics

**Status in this v0.7.6 Steam Controller update: the report encoding and failure handling are corrected; physical output remains experimental and has not been verified on USB/Puck hardware.** The `0x82` command report uses left/right indexes `0`/`1`, within its documented `-23..=24 dB` gain range. Defaults are `-3 dB` for ticks and `-14 dB` for clicks. Launcher setting **Trackpad Haptic Intensity** adjusts the gain relative to those defaults from -10% to +100% in 10% steps (default +10%; 0% preserves the current baseline). The Triton protocol accepts integer dB, so the percentage is converted to a rounded dB offset. Software tests cover the encoded bytes, but a successful host HID write does not prove that the controller produced a physical effect.

### Event-generation model

Haptics are designed as discrete events, not continuous rumble. The mapper produces a semantic event for a particular pad; it does not send arbitrary HID data from the input-processing code.

The current event policy is:

| Input event | Semantic output | Configured gain |
|---|---|---:|
| Left D-pad physical click pressed | Click | -14 dB |
| Left D-pad physical click released | Click | -14 dB |
| Left D-pad sector changed while clicked | Tick | -3 dB |
| Left analog pad begins moving | Tick | -3 dB |
| Right camera pad begins moving | Tick | -3 dB |
| Initial touch without movement | No event | — |
| Finger stationary | No event | — |

The same press/release click feedback is generated for the left pad in analog mode. A sector tick is secondary feedback; it must not replace the stronger physical-click event.

For slide feedback, the first touch only records a coordinate baseline. A movement of at least `0.006` in normalized pad coordinates is required before a tick can be requested. Secondary ticks (movement and sector-change feedback) share an approximately 80 ms cooldown per pad. Movement occurring during the cooldown is discarded, not queued. A stationary finger therefore cannot generate delayed repeated events.

Global and per-pad runtime flags are available:

- `LARP_STEAM_HAPTICS=0` disables all Steam Controller haptics.
- `LARP_STEAM_LEFT_HAPTICS=0` disables left-pad haptics.
- `LARP_STEAM_RIGHT_HAPTICS=0` disables right-pad haptics.

`LARP_STEAM_HAPTICS` is managed by the **Steam Controller Trackpad Haptics** launcher switch and defaults to `1` in new and existing launcher configurations. `LARP_STEAM_HAPTIC_INTENSITY` is managed by **Trackpad Haptic Intensity**, clamped to -10..100 in 10% steps; it applies a decibel offset to each Triton effect gain. Turn the switch off to disable haptics. The left/right environment flags default to `1` and can still disable an individual side for diagnostics. Enabling haptics does not guarantee physical output.

### Intended output transport

The current experimental output path uses SDL's public HIDAPI functions rather than the ordinary SDL gamepad rumble API:

1. `SDL_GetJoystickPathForID` retrieves the device path associated with the SDL joystick instance.
2. `SDL_hid_open_path` attempts to open a second HID handle for that path.
3. `SDL_hid_write` attempts to send a narrowly constructed Triton output report.
4. `SDL_hid_close` closes the additional handle on disconnect or shutdown. A failed write does not close the handle; the mapper retains it and retries on a later haptic event.

The gamepad input handle remains owned by SDL. The additional handle is intended only for output. No DualSense WASAPI/audio-channel transport is reused, and no continuous rumble is used for the trackpad effects.

The output command report follows SDL's Triton `MsgHapticCommand` layout:

| Byte | Meaning |
|---|---|
| `0x82` | Output report ID: haptic command |
| `0x00` / `0x01` | Left / right trackpad index for this report |
| `0x01` / `0x02` | Tick / click command |
| signed byte | Gain in dB (`-23..=24`) |

**Important:** the `0x82` command report uses zero-based trackpad indexes: `0x00` = left and `0x01` = right. Do not copy the `0x01`/`0x02` side mask used by other Triton message formats. This report-specific mapping is documented by the [SC2 haptics protocol cross-reference](https://github.com/CouchTurtle/sc2-research/blob/main/docs/HAPTICS.md) and appears in the [hardware-tested SteamlessController writer](https://github.com/ddeverill/SteamlessController/blob/main/src/steam/SteamController.cpp#L468-L493). The `-3 dB` tick and `-14 dB` click defaults match the Steam client values noted in [PadForge's protocol investigation](https://github.com/hifihedgehog/PadForge/issues/622); the same hardware-tested SteamlessController writer uses `0 dB` for direct test pulses.

The four-byte report layout follows SDL's Triton `MsgHapticCommand` definition. The separate HID handle still opens the path SDL assigned to the joystick, and this branch has not yet verified the output collection on a physical USB/Puck setup. A complete HID write only proves that the host HID API accepted the data, not that the controller executed the effect. If the joystick path does not expose the output-capable collection, the backend will need to enumerate and open the correct Triton HID interface explicitly.

### Failure handling and diagnostics

Haptics are deliberately isolated from input. Failure to open or write to the output handle must not disable touchpad input, buttons, paddles, or gyro camera control. When opening the optional HID handle fails, the runtime logs:

`Steam Controller trackpad haptics unavailable: SDL HIDAPI output handle could not be opened`

When an output write fails, the runtime logs the failed side, command, gain and byte count together with:

`Steam Controller trackpad haptic HID write failed; retaining the handle and retrying on the next haptic event`

The current implementation retains the optional handle after a write failure and retries when a later haptic event occurs. Repeated warnings are suppressed until a write succeeds again. A successful return from the HID write function only confirms that the host HID API accepted the write; it does not prove that the controller executed the effect.

### Work required before haptics can be called supported

- Confirm which HID interface/collection accepts Triton haptic output for each supported USB/Puck connection.
- Verify that the corrected `0x82` report is physically accepted on USB and Puck connections, and that left/right effects reach the matching panels.
- Confirm that opening the second handle does not interfere with SDL's input handle on the target Windows driver.
- Confirm that click, tick, side selection, and gain are actually observable on the left and right pads.
- Test repeated movement, sector changes, quick contact/release, hot-plug, and write failures.
- Only after physical acceptance should the implementation be described as working or exposed as a supported user-facing feature.

Until these checks pass, the event-generation policy is implemented, but **physical trackpad haptics remain a known limitation and are not supported**.

## Grip sensors, grip rumble and accelerometer

SDL 3.4.x exposes the Triton left-stick touch, right-stick touch and grip-touch
signals through MISC3/MISC4/MISC6/MISC5 respectively. VODKA now consumes all
four signals. SDL 3.6.0 uses the explicit Capsense API instead, because
MISC3/MISC4 become left/right trigger-click buttons there. Missing SDL 3.6
Capsense exports fail closed rather than treating a trigger click as stick touch.

Gyro activation can be configured independently for the right pad, both
sticks and both grips. Grip-touch gates are off by default. The launcher also
exposes Grip Rumble enable/intensity settings; gain is applied to the existing
low/high SDL rumble channels, while trackpad click/tick feedback keeps its
separate intensity setting. Physical left/right motor routing still requires
USB/Puck confirmation.

The optional Accelerometer Shake Action is off by default. When enabled,
SDL accelerometer samples feed a gravity-following high-pass detector with a
cooldown; the configured action can be a button or a temporary gyro gate.
Sensor API availability is checked when the device connects, and missing
accelerometer support leaves the rest of the controller functional.

The launcher also exposes an opt-in DualSense PadHaptics-to-Triton PCM bridge.
It captures the existing game haptics submix, downsamples it on the SDL output
thread and streams 0x88 packets after a 0x86 configure/arm sequence. A monotonic
pacer uses the transport cadence: a nominal 1.875 ms minimum interval for
15-frame USB packets, or 3.875 ms for 31-frame Puck packets. Scheduling
delays may lengthen these intervals; the pacer never sends catch-up bursts. The bridge deliberately does not
read the reverse-engineered 0x44 status report through its secondary HID
handle, avoiding competition with SDL's own controller-input reader. USB uses
8 kHz signed 16-bit; Puck uses 8 kHz G.711 mu-law. It targets the two internal
grip actuators only. The queue is bounded and non-blocking on the mixer's audio
thread; stale queued samples are cleared on stop or output failure, and the
stream is disarmed after an idle hangover or device teardown. This is
experimental and still requires physical USB/Puck validation.

## Experimental Triton output reports

The normal 0x82 click/tick path remains the default. For protocol diagnostics,
the output report can be changed through the inherited environment variable
LARP_STEAM_HAPTIC_REPORT (command, pulse, tone, sweep or script). Script mode
uses LARP_STEAM_HAPTIC_SCRIPT (IDs 1–16; default 3). Reports 0x81, 0x83, 0x84
and 0x85 are encoded as distinct output formats; their side fields are not
interchangeable. This is diagnostic-only and has not been physically validated.
Return to command for normal use.

## Troubleshooting

- **No controller appears:** confirm the controller is paired to the official Puck, connect the Puck before launching VODKA, and check the VODKA log for the SDL-reported VID/PID. This first stage recognises only `0x28DE:0x1302`, `0x28DE:0x1304`, and `0x28DE:0x1305`.
- **The sticks/buttons work but touchpads do not:** check that the runtime SDL3.dll is 3.4.20 or newer and that it includes the Steam Triton HIDAPI driver. A generic older SDL runtime may expose only the standard gamepad mapping.
- **The gyro is unavailable:** the mapper logs a warning if SDL cannot enable the gyro. Touchpad and button input remain enabled; verify that the controller/Puck firmware exposes the gyro through the SDL sensor API.
- **Camera input is absent:** test with the game window focused and camera capture active. The right pad/gyro feed the same relative-look path as native mouse input; they do not move the desktop cursor.
- **Trackpad haptics do not respond:** confirm **Steam Controller 2026** and **Steam Controller Trackpad Haptics** are enabled in launcher Settings → Controller, then restart the game. Haptics are on by default, but physical output remains experimental and still requires USB/Puck validation. Check for `Steam Controller trackpad haptics unavailable` (the additional HID handle could not be opened) or `Steam Controller trackpad haptic HID write failed` (the log includes side, command, gain and returned byte count). A failed write retains the handle and retries on a later haptic event. The corrected `0x82` command report uses side `0` for left and `1` for right. A write accepted by Windows is not proof of device-side execution.
- **Inputs are duplicated or remapped:** disable Steam Input for VODKA and reconnect the controller before relaunching.

## Compatibility and verification status

- Existing XInput and DualSense backends are not rewritten. Steam-specific button filtering and virtual state are applied only after SDL identifies the Triton VID/PID pair.
- The Steam mapper is opt-in. Non-Steam SDL pads continue through the existing raw state path.
- The existing XInput path has been tested with a Flydigi Direwolf 2 connected over Bluetooth. Switching active input between the Steam Controller and this XInput gamepad works at runtime without restarting the game.
- Unit tests cover the eight D-pad sectors, click gating, direction changes and hysteresis, hybrid/absolute stick maths, dead zone and diagonal normalization, right-pad relative deltas, gyro gate/repeat-timestamp behaviour, paddle mappings and independent left-pad disable.
- Additional mapper tests cover haptic event selection for D-pad click/sector transitions, analog and camera sliding, touch-only silence, click feedback in analog mode, cooldown behavior, and global/per-pad disable flags. Transport tests assert the four-byte `0x82` report, zero-based left/right indexes, signed gain encoding and padded HID write lengths. These tests do not exercise physical controller output.
- Run `cargo test -p larp-hle` and the launcher's existing checks before packaging.
- Non-haptic input behavior has been tested on the USB/Puck setup and is working: device discovery and reconnect, touchpad coordinates and click mapping, right-stick capacitive touch, all four paddles, gyro axes/signs/timing, right-pad and gyro camera input, and capture/focus transitions. These are not outstanding hardware-acceptance items.
- The existing XInput and DualSense backends remain unchanged; the Bluetooth Flydigi Direwolf 2 test exercises the existing XInput path, not the Steam Controller mapper.
- The Triton `0x82` report encodes the left and right trackpads as indexes `0` and `1`; click/release gains are `-14 dB` and subtle ticks are `-3 dB` before the launcher-selected relative intensity adjustment. Haptics are enabled by default, with the intensity selector defaulting to +10%. Unit tests cover report bytes and host write-length handling but do not validate device-side output.

No in-game settings menu or F10 hotkey is added. All new configuration is stored in the existing launcher configuration and takes effect on the next launch.