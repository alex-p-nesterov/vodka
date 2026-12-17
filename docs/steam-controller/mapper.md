# Steam Controller (2026 / Triton)

> **Status updated: 2026-12-17.** This guide describes the implementation on
> `release-candidate/dualsense-trigger-only`. It distinguishes implemented software
> paths from effects that have not been confirmed on physical hardware.
>
> Related pages:
> - [Haptics and output transport](haptics.md)
> - [SDL runtime compatibility](runtime.md)
> - [Shared controller haptics architecture](shared-haptics-architecture.md)
> - [Documentation home](README.md)

VODKA has an experimental, Windows-first mapper for Valve's 2026 Steam
Controller (Triton). It runs inside the existing SDL3 gamepad polling service.
It does not use Steamworks or Steam Input as a runtime dependency, and it does
not create a second gamepad-input backend.

The mapper is opt-in. The standard XInput, DualSense and non-Triton SDL paths
remain separate.

## Compatibility and requirements

The first supported connection stage is Windows x64 over USB or a Puck
receiver. The mapper matches hardware IDs, not the controller's display name:

| VID | PID | Connection |
|---|---|---|
| `0x28DE` | `0x1302` | USB controller |
| `0x28DE` | `0x1304` | Proteus Puck |
| `0x28DE` | `0x1305` | Nereid receiver |

Native Steam Controller Bluetooth PID `0x1303` is not enabled. Linux support
is not claimed. This does not disable ordinary Bluetooth XInput-compatible
controllers.

The bundled/managed SDL runtime remains **SDL 3.4.20**. Do not replace it with
an arbitrary SDL DLL. The runtime package is SHA-256 pinned, and this branch
does not update its binary or hash. The code can detect selected SDL 3.6.0+
APIs at runtime, but that is a compatibility path—not a bundled or launcher-
managed SDL 3.6.0 package. See
[SDL runtime compatibility](runtime.md).

VODKA loads `SDL3.dll` from its runtime folder or from the directory named by
`LARP_SDL_PATH`. The latter is a directory, not a DLL filename. Any custom
runtime must be tested separately and its exact version and SHA-256 recorded.

## Enable the mapper

In the desktop launcher, open **Settings → Controller → Steam Controller
(2026)**.

The relevant switches are independent:

| Launcher setting | Purpose | Default for new/missing settings |
|---|---|---:|
| **Steam Controller 2026** | Enables the Triton input mapper | Off |
| **Steam Controller Trackpad Haptics** | Enables discrete trackpad click/tick feedback | Off |
| **Steam Controller Trigger Haptics** | Routes the game's separate L2/R2 rumble channels to the matching grip-side haptic actuator | Off |

**Trackpad Haptic Intensity** uses +50% as the neutral point (no gain change).
The selectable range remains -10% to +100% in 10% steps. The left pad emits
haptics only on physical click/release; left-pad movement and sector changes
are silent. The right pad emits sparse movement ticks during camera control.

The input settings on this page also include left-pad mode and sensitivity,
right-pad camera sensitivity, gyro settings and rear-paddle assignments.
Changes take effect on the next game launch.

New configurations and older configurations that do not contain the
`steamHaptics` field default to **off**. A previously saved explicit value is
preserved; therefore, an existing configuration with trackpad haptics already
set to `true` remains enabled until the user turns it off.

### Controls that are not currently exposed on this page

The runtime has a general SDL rumble path for Triton and configuration fields
for grip-rumble scaling. However, the current Controller settings field list
does not display separate **Grip Rumble** enable/intensity controls. Do not
assume those are currently configurable from the launcher UI.

The accelerometer shake-action parser also exists in the runtime, but a
user-facing **Accelerometer Shake Action** control is not currently displayed
on this page. Its default action is none.

## Input architecture

The existing SDL polling thread owns SDL initialization, device enumeration,
sampling and rumble calls. It polls at a 1 ms cadence. The Steam mapper itself
is a pure state translator: it converts SDL samples into VODKA's existing
`PadState`, relative camera deltas and typed haptic events.

The data path is:

1. SDL enumerates and opens a gamepad.
2. VODKA matches the Triton VID/PID.
3. SDL supplies ordinary buttons/axes, both touchpads and enabled sensor data.
4. `gameinput/steam.rs` applies the configured mapper.
5. The normal input path receives the virtual pad state; relative camera
   movement is added to VODKA's look accumulator, not sent as OS cursor motion.
6. Discrete trackpad effects use the Steam-specific output path.

The SDL event queue is configured to enable only gamepad sensor-update events.
The polling thread drains at most four batches of 64 events per poll and keeps
the newest valid gyro/accelerometer sample per joystick instance and sensor.
Compile-time assertions check the FFI event structure size and alignment.
This limits the amount of queue work per poll and avoids consuming ordinary
button/window events.

### SDL 3.4.x and SDL 3.6.0 input mapping

With the bundled SDL 3.4.20 mapping, Triton capacitive contacts are exposed
through device-specific MISC buttons:

| SDL button | Signal |
|---|---|
| MISC3 | Left-stick touch |
| MISC4 | Right-stick touch |
| MISC6 | Left-grip touch |
| MISC5 | Right-grip touch |

The optional SDL 3.6.0+ path uses the public Capsense API for stick/grip
contacts. In that mapping MISC3/MISC4 are digital left/right trigger-click
inputs, not stick-touch signals. If the required Capsense exports are missing,
the code fails closed for those contacts rather than interpreting a trigger
click as a gyro gate.

The physical left-pad click is read separately. With the Steam mapper enabled,
it becomes the left-pad click input; with the mapper disabled, the ordinary
SDL View mapping is retained. All four rear paddles are mapped independently.

### Left touchpad

Two modes are available:

- **8-way D-pad:** a physical pad click is required. Touching or moving without
  clicking does not press a direction. The sector is updated while the click
  remains held; crossing into another sector releases the previous direction.
  Hysteresis reduces switching around sector boundaries.
- **Analog:** Hybrid mode uses the first touch point as a temporary stick
  center. Absolute mode maps position relative to the pad center. Releasing
  the finger returns the virtual stick to neutral.

The physical left stick remains available. The touchpad's virtual-stick vector
only takes precedence when it is at least as strong as the physical-stick
vector. The left-pad mapper can be disabled independently.

### Right touchpad and gyro

The right pad generates relative camera input. The first contact establishes
a baseline; it does not create a jump. Lifting the finger clears the baseline.
The right pad does not move the Windows desktop cursor. During camera movement,
the right pad emits sparse haptic ticks. The left pad remains independent:
physical click/release feedback works, while left-pad movement and D-pad sector
changes do not emit haptics.

The gyro integrates timestamped angular-velocity samples. The first sample
establishes a baseline; repeated/older timestamps are ignored; very short
intervals are skipped; and a gap over 35 ms re-baselines instead of applying
catch-up movement. Horizontal and vertical inversion are independent.

Gyro activation is an OR of the configured gates: right-pad contact,
right-stick capacitive touch, and any rear paddle assigned to **Gyro while
held**. Left-stick and grip touch can also be selected as gates in the runtime
settings.

### Rear paddles

The four paddles—left upper, left lower, right upper and right lower—have
independent assignments. Available actions include no action, supported
gamepad buttons and **Gyro while held**. Multiple held paddles are processed
together. Device removal clears per-device state.

## Troubleshooting (mapper and input)

- **No controller detected:** connect USB/Puck before launching, then check
  the VODKA log for VID/PID. Only `28DE:1302`, `28DE:1304` and
  `28DE:1305` are matched.
- **Touchpads or gyro are unavailable:** confirm the runtime contains the Triton
  SDL driver and inspect warnings for unavailable touchpad/sensor APIs. Native
  Bluetooth PID `0x1303` is not supported by this mapper.
- **Duplicate or remapped input:** disable Steam Input for VODKA in Steam's
  per-game settings and reconnect the controller.

## Input verification notes

Software tests cover D-pad sectors/click gating, analog-stick math, touchpad
camera deltas, gyro gates/timestamps, paddle mapping, sensor-sample selection,
haptic event selection, report encoders and queue bounds. These tests do not exercise physical
actuators.

The Steam Controller non-haptic input path has previously been reported as
tested on USB/Puck. This documentation pass did not repeat the hardware test.
The Bluetooth Flydigi Direwolf 2 test concerns the existing XInput path, not
the Steam Controller Bluetooth mode.

The full Windows workflow is not currently recorded as green. See the dated
CI snapshot in the [haptics status note](haptics.md).
