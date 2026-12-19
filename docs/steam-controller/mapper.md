# Input mapping and configuration

Implementation: `crates/larp-hle/src/modules/gameinput/steam.rs` and the SDL adapter in `gameinput/sdl.rs`.

The Steam mapper is a translator inside VODKA's existing SDL gamepad source. It converts buttons, axes, touchpads and sensor samples into the existing GameInput pad state, camera-look deltas and optional discrete trackpad events. It does not create a second input backend.

## Device matching and compatibility

Matching uses SDL-reported vendor/product identifiers, not the localized device name:

| VID | PID | Device |
|---|---|---|
| `0x28DE` | `0x1302` | Steam Controller over USB |
| `0x28DE` | `0x1304` | Proteus Puck receiver |
| `0x28DE` | `0x1305` | Nereid receiver |

Native Bluetooth PID `0x1303` is deliberately excluded. Linux support is not claimed. The Steam-specific extension requires SDL 3.4.20 or newer; ordinary SDL gamepad input is not subject to that minimum-version gate. See [runtime.md](runtime.md).

## Enable and configure

Open **Settings → Controller → Steam Controller (2026)**.

| Setting | Purpose | Default |
|---|---|---:|
| Steam Controller 2026 | Global mapper enable | Off |
| Left touchpad mapper | Enables left-pad D-pad/analog mapping | On when mapper enabled |
| Left mode | `dpad` or `analog` | D-pad |
| Left analog algorithm | `hybrid` or `absolute` | Hybrid |
| Left sensitivity | Analog vector scaling | 1.0 |
| Left dead zone | Analog dead zone / D-pad center threshold | 0.10 |
| Right touchpad | Relative camera input gate | On |
| Right sensitivity | Camera delta scale | 1400 |
| Gyroscope Camera | Global gyro feature | On |
| Gyro sensitivity / dead zone | Integrated camera response | 5.0 / 0.025 |
| Gyro activation gates | Right pad, right stick, left stick, left/right grip touch | Right pad and right stick on; others off |
| Rear paddles | Four independent button/gyro actions | None |
| Accelerometer Shake Action | Shake-to-button or shake-to-gyro | Off |
| Steam Controller Trackpad Haptics | Discrete left click/right movement output | Off |
| Trackpad Haptic Intensity | Event amplitude adjustment | +50% (neutral) |
| Grip Rumble | Ordinary SDL low/high rumble gate | On |
| Grip Rumble Intensity | Ordinary low/high scale | 100% |

Launcher settings are projected to `LARP_*` environment variables before process startup. The SDL thread parses its Steam settings during startup; changed values take effect on the next game launch.

## Input model

The adapter samples six standard SDL axes, buttons, two touchpads and any requested sensors. Stick axes are normalized to -1..1, with Y inverted so up is positive. The two additional analog axes are normalized to 0..1. Touchpad index 0 is the left pad and index 1 is the right; finger zero supplies contact and normalized coordinates.

| SDL input | Meaning |
|---|---|
| Buttons 16–19 | Four rear paddles |
| Button 20 | Physical left touchpad click; otherwise the ordinary View mapping |
| MISC3 (22) | Left-stick touch |
| MISC4 (23) | Right-stick touch |
| MISC5 (24) | Left-grip touch |
| MISC6 (25) | Right-grip touch |

The left-pad mapper owns button 20 only while enabled. Paddles are interpreted by four independent action slots rather than added to the ordinary title button set.

## Left touchpad

### D-pad mode

The left pad acts as an eight-way D-pad only while the physical pad click is held. Touching or moving without clicking does not press a direction. A center dead zone and hysteresis prevent directional flicker near sector boundaries. Releasing the click clears the virtual direction.

### Analog mode

The touch coordinate becomes a virtual left-stick vector:

- **Hybrid:** the first touch point becomes a temporary center; movement away from it moves the virtual stick.
- **Absolute:** the normalized pad center `(0.5, 0.5)` is the fixed center.

Sensitivity and dead zone are applied before clamping. The physical left stick remains active; VODKA retains whichever of the physical and virtual vectors has the greater squared magnitude.

## Right touchpad camera

The first contact establishes a baseline and produces no camera jump. Subsequent coordinate differences are clamped to ±0.25 per update, scaled by right-pad sensitivity and passed to VODKA's camera-look accumulator. This is relative camera input, not a Windows cursor event. Lifting the finger resets the baseline.

## Gyroscope and accelerometer

Gyro activation requires the global Gyroscope Camera option and at least one configured activation gate: right-pad contact, stick/grip capacitive touch, a paddle assigned to gyro, or a shake action assigned to gyro.

The mapper integrates timestamped gyro samples rather than assuming a fixed frame interval. It skips intervals below 3.5 ms and re-baselines after gaps over 35 ms. X/Y inversion is independent. If the sensor is absent or SDL refuses to enable it, ordinary buttons, axes and touchpad input remain available.

Accelerometer sampling is requested only when a non-`none` shake action is configured. A gravity estimate and high-pass component detect deliberate shakes; a cooldown prevents repeated actions from one movement.

## Rear paddles

The four slots are left upper, left lower, right upper and right lower. Each can be unassigned, mapped to a supported gamepad button (A/B/X/Y, LB/RB, View/Menu, LS/RS), or assigned to activate gyro while held. Multiple paddles are processed in the same mapper update.

## Troubleshooting

- **Mapper does not activate:** check that the SDL-reported VID/PID is one of the supported identifiers and inspect the SDL source log. Device names are not used for matching.
- **SDL startup fails:** check that `SDL3.dll` is beside the executable or in the directory named by `LARP_SDL_PATH`. The Steam extension requires SDL 3.4.20 or newer.
- **No sensor input:** check device capability, host sensor-event enablement and SDL logs. Sensor failure should not disable ordinary input.
- **No trackpad effects:** enable the mapper and Trackpad Haptics, then inspect optional HIDAPI open/write diagnostics.
- **No general rumble:** check Grip Rumble independently of Trackpad Haptics.
- **Duplicate or remapped input:** check Steam Input's per-game configuration for VODKA.