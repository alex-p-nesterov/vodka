# Steam Controller (2026 / Triton): mapper and input — 1.0

**Status snapshot:** 2026-12-17  
**Release baseline:** `Steam Controller 1.0`  
**Branch reviewed:** `release-candidate/steamcontroller-3`

This guide describes the 1.0 input mapper. The support boundary is Windows x64
over USB or a supported Puck/Nereid receiver, using exactly SDL 3.4.20.

VODKA runs the mapper inside its existing SDL3 gamepad polling service. It
does not use Steamworks or Steam Input as a runtime dependency, and it does not
create a second gamepad-input backend. The mapper is opt-in.

## Compatibility and requirements

The mapper matches hardware IDs, not the controller's display name:

| VID | PID | Connection |
|---|---|---|
| `0x28DE` | `0x1302` | USB controller |
| `0x28DE` | `0x1304` | Proteus Puck |
| `0x28DE` | `0x1305` | Nereid receiver |

Native Steam Controller Bluetooth PID `0x1303` is not enabled. Linux support
is not claimed. This does not disable ordinary Bluetooth XInput-compatible
controllers.

The Steam Controller path accepts **exactly SDL 3.4.20**. The loader rejects
any other reported SDL version before starting the gamepad service. The
managed runtime package remains SHA-256 pinned; this branch does not update
its binary or hash. See [runtime compatibility](runtime.md).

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
| **Steam Controller Trigger Haptics** | Routes L2/R2 values to grip-side haptic tones | Off |

**Trackpad Haptic Intensity** uses +50% as the neutral point (no gain change).
The selectable range remains -10% to +100% in 10% steps. The left pad emits
haptics only on physical click/release; left-pad movement and sector changes
are silent. The right pad emits sparse movement ticks during camera control.

The input settings also include left-pad mode and sensitivity, right-pad
camera sensitivity, gyro settings and rear-paddle assignments. Changes take
effect on the next game launch.

New configurations and older configurations that do not contain the
`steamHaptics` field default to **off**. A previously saved explicit value
is preserved; therefore, an existing configuration with trackpad haptics
already set to `true` remains enabled until the user turns it off.

### Grip rumble and accelerometer controls

The Controller settings page exposes **Grip Rumble** and **Grip Rumble
Intensity**. They gate and scale the ordinary SDL low/high rumble path for
the Steam Controller; they are separate from trackpad haptics and
trigger-to-grip tone emulation. The defaults are enabled and 100% scaling.
The physical actuator mapping of the low/high channels is not yet confirmed.

**Accelerometer Shake Action** is configurable in the launcher and defaults
to **Off**. Selecting an action enables SDL accelerometer sampling. A
deliberate shake can emit the selected gamepad button; selecting **Gyro while
shaking** opens a temporary gyro activation gate, which still requires
**Gyroscope Camera** to be enabled.

## Input architecture

The existing SDL polling thread owns SDL initialization, device enumeration,
sampling and rumble calls. It polls at a 1 ms cadence. The Steam mapper is a
state translator: it converts SDL samples into VODKA's existing `PadState`,
relative camera deltas and typed haptic events.

The data path is:

1. SDL enumerates and opens a gamepad.
2. VODKA matches the Triton VID/PID.
3. SDL supplies ordinary buttons/axes, both touchpads and enabled sensor data.
4. `gameinput/steam.rs` applies the configured mapper.
5. The normal input path receives virtual pad state; relative camera movement
   is added to VODKA's look accumulator, not sent as OS cursor motion.
6. Discrete trackpad effects use the Steam-specific output path.

The SDL event queue is configured to enable only gamepad sensor-update events.
The polling thread drains at most four batches of 64 events per poll and keeps
the newest valid gyro/accelerometer sample per joystick instance and sensor.
Compile-time assertions check the FFI event structure size and alignment.
This bounds queue work per poll and avoids consuming ordinary button/window
events.

### SDL 3.4.20 input mapping

Triton capacitive contacts are exposed through device-specific MISC buttons:

| SDL button | Signal |
|---|---|
| MISC3 | Left-stick touch |
| MISC4 | Right-stick touch |
| MISC6 | Left-grip touch |
| MISC5 | Right-grip touch |

The mapper does not expose separate digital trigger-click inputs; analog
trigger axes are forwarded unchanged.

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
The right pad does not move the Windows desktop cursor. During camera
movement, the right pad emits sparse haptic ticks. The left pad remains
independent: physical click/release feedback works, while left-pad movement
and D-pad sector changes do not emit haptics.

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

## Troubleshooting

- **No controller detected:** connect USB/Puck/Nereid before launching, then
  check the VODKA log for VID/PID. Only `28DE:1302`, `28DE:1304` and
  `28DE:1305` are matched.
- **Touchpads or gyro are unavailable:** confirm the runtime contains the
  Triton SDL driver and inspect warnings for unavailable touchpad/sensor APIs.
  Native Bluetooth PID `0x1303` is not supported by this mapper.
- **Duplicate or remapped input:** disable Steam Input for VODKA in Steam's
  per-game settings and reconnect the controller.

## Verification boundary

Software tests cover D-pad sectors/click gating, analog-stick math, touchpad
camera deltas, gyro gates/timestamps, paddle mapping, sensor-sample selection,
haptic event selection, report encoders and queue bounds. The presence of
these tests is not a claim that the current branch's complete test suite has
passed.

Steam Controller non-haptic input operation on USB/Puck was reported in
earlier project testing. This documentation pass did not repeat that hardware
test. Physical haptic acceptance is tracked separately in [todo.md](todo.md).
