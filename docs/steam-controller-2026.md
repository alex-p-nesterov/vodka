# Steam Controller (2026)

This is an experimental Windows-first input path for Valve's 2026 Steam Controller (Triton), including the USB Puck receiver. It is implemented as an optional mapper on top of VODKA's existing SDL3 gamepad polling thread. It does not add Steamworks, Steam Input, or a second gamepad polling service.

## Runtime requirements and pairing

- Use an SDL 3.4.x runtime with the Steam Triton HIDAPI driver. The VODKA runtime manifest currently pins SDL 3.4.20; the SDL 3.4.20 source already includes the Triton driver, its Puck device IDs, and the public Gamepad touchpad/sensor APIs used here. The 3.4.22 target from the original specification is not silently substituted: VODKA verifies runtime files by SHA-256, so a runtime update must include the exact verified DLL hash.
- VODKA loads `SDL3.dll` from its runtime folder or the folder named by `LARP_SDL_PATH`. Do not replace a verified runtime DLL with an unverified build.
- The mapper recognises Valve VID `0x28DE` and Triton PIDs `0x1302` (USB controller), `0x1304` (Proteus Puck) and `0x1305` (Nereid receiver). Bluetooth PID `0x1303` is deliberately excluded from this first USB/Puck stage. SDL remains responsible for enumeration, transport and HID report decoding.
- Pair the controller with the Puck before launching the game. Steam's support instructions may require opening Steam for the initial/manual re-pair. VODKA's runtime input path itself does not call Steamworks or Steam Input; **operation on a host with Steam completely closed has not yet been confirmed on physical hardware**.
- Steam Input can create a virtual controller or remap the same physical device. If inputs are duplicated, the Puck is not visible to SDL, or extra controls disappear, disable Steam Input for VODKA in Steam's per-game controller settings and test again. Steam Client is not an intended runtime dependency.

Bluetooth and Linux are not claimed as supported by this implementation. The first acceptance target is the USB Puck on Windows x64.

## Enable and configure

Open **Settings → Controller** in the desktop launcher, enable **Steam Controller 2026**, and apply the settings by starting the game again. The option is off by default, so other controllers keep the existing path.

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

Trackpad haptics are emitted as finite, pad-local events through a second SDL HIDAPI handle opened for the exact joystick path returned by `SDL_GetJoystickPathForID`. SDL keeps owning the gamepad input handle; the haptics handle is used only for the restricted Triton output report `0x82` and is closed on disconnect, write failure, and shutdown. It does not use DualSense's WASAPI transport or SDL's ordinary grip-rumble path.

The implemented effects are deliberately sparse:

- **Left pad, D-pad mode:** physical click down sends a short click event at `-24 dB`; physical release sends the same event at `-30 dB`. A held-click sector transition sends one weaker tick at `-36 dB`. No event repeats while a sector stays unchanged.
- **Left pad, analog mode:** first touch only establishes a baseline. Sliding by at least `0.006` of the normalized pad width/height sends a weak `-36 dB` tick. A physical click also sends the short press/release click events.
- **Right pad, camera mode:** first touch only establishes a baseline. Sliding uses the same weak `-36 dB` tick.
- Secondary ticks (sector transitions and movement) are limited to one per 80 poll updates per relevant pad (approximately 80 ms at the current 1 ms polling period). Rate-limited movement is discarded rather than queued, so a stationary finger cannot cause delayed or repeating vibration. Main physical click press/release events are never delayed by this cooldown.

Simple touch does not generate haptics. No continuous rumble is used. Input and camera operation continue if the HID output handle cannot be opened or a write fails; in that case only trackpad haptics are disabled for that connection.

Haptics default to enabled when Steam Controller support is enabled. They can be disabled globally or per pad with environment overrides: `LARP_STEAM_HAPTICS=0`, `LARP_STEAM_LEFT_HAPTICS=0`, and `LARP_STEAM_RIGHT_HAPTICS=0`. These are runtime overrides; no separate launcher controls are added in this stage.

The output command layout follows SDL's Triton `MsgHapticCommand` definition: report `0x82`, side `0x01` (left) or `0x02` (right), command `0x02` (click) or `0x01` (tick), then signed gain in dB. Physical acceptance is still required on the USB Puck: verify click down/up feel, one weak transition tick per sector change, and movement ticks on both pads at the intended strength.

## Troubleshooting

- **No controller appears:** confirm the controller is paired to the official Puck, connect the Puck before launching VODKA, and check the VODKA log for the SDL-reported VID/PID. This first stage recognises only `0x28DE:0x1302`, `0x28DE:0x1304`, and `0x28DE:0x1305`.
- **The sticks/buttons work but touchpads do not:** check that the runtime SDL3.dll is 3.4.20 or newer and that it includes the Steam Triton HIDAPI driver. A generic older SDL runtime may expose only the standard gamepad mapping.
- **The gyro is unavailable:** the mapper logs a warning if SDL cannot enable the gyro. Touchpad and button input remain enabled; verify that the controller/Puck firmware exposes the gyro through the SDL sensor API.
- **Camera input is absent:** test with the game window focused and camera capture active. The right pad/gyro feed the same relative-look path as native mouse input; they do not move the desktop cursor.
- **Inputs are duplicated or remapped:** disable Steam Input for VODKA and reconnect the controller before relaunching.

## Compatibility and verification status

- Existing XInput and DualSense backends are not rewritten. Steam-specific button filtering and virtual state are applied only after SDL identifies the Triton VID/PID pair.
- The Steam mapper is opt-in. Non-Steam SDL pads continue through the existing raw state path.
- Unit tests cover the eight D-pad sectors, click gating, direction changes and hysteresis, hybrid/absolute stick maths, dead zone and diagonal normalization, right-pad relative deltas, gyro gate/repeat-timestamp behaviour, paddle mappings and independent left-pad disable.
- Run `cargo test -p larp-hle` and the launcher's existing checks before packaging.
- Physical acceptance is still required: USB Puck discovery, hot-plug/reconnect, all four paddles, gyro axes/signs, touchpad click mapping, camera capture/focus transitions, the new pad-local haptic effects, and regression tests with XInput and DualSense. These hardware tests have **not** been run as part of this source change.

No in-game settings menu or F10 hotkey is added. All new configuration is stored in the existing launcher configuration and takes effect on the next launch.
