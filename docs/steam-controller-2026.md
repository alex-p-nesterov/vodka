# Steam Controller (2026 / Triton)

> **Status updated: 2026-12-17.** This guide describes the implementation on
> `feature/dualsense-steam-pcm-bridge`. It distinguishes implemented software
> paths from effects that have not been confirmed on physical hardware.
>
> Related technical notes:
> - [Haptics and motor-output status](steam-controller-haptics-roadmap.md)
> - [SDL runtime compatibility](steam-controller-haptics-implementation-options.md)
> - [SDL 3.6.0 compatibility and validation boundary](steam-controller-haptics-sdl-3.6.0.md)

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
[SDL runtime compatibility](steam-controller-haptics-implementation-options.md).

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
| **DualSense PadHaptics to Steam Controller** | Enables the experimental PCM bridge to the internal grip pair | Off |

**Trackpad Haptic Intensity** adjusts the relative level of the discrete
trackpad effects. Its default is +10%; 0% leaves the baseline gain unchanged.
The selectable range is -10% to +100% in 10% steps.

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
6. Discrete trackpad effects and PCM samples use separate output paths.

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
The right pad does not move the Windows desktop cursor.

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

## Trackpad haptics

Trackpad haptics are **implemented in software but not physically validated**.
The feature remains experimental and is off by default. A unit test passing or
a successful host-side HID/SDL call is not proof that the controller executed
the effect.

The mapper emits sparse semantic events, not continuous rumble:

| Input transition | Effect | Baseline gain |
|---|---|---:|
| Left-pad physical click pressed | Click | -14 dB |
| Left-pad physical click released | Click | -14 dB |
| D-pad sector changes while clicked | Tick | -3 dB |
| Left analog pad moves | None | — |
| Right camera pad moves | Tick | -3 dB |
| Initial contact without movement | None | — |
| Stationary finger | None | — |

A slide tick requires at least 0.006 normalized pad-coordinate displacement.
Right-camera slide ticks and left D-pad sector ticks share a 16-input-update per-pad cooldown.
Events inside the cooldown are discarded, not queued for a later burst.

The **Steam Controller Trackpad Haptics** switch controls the global path.
Left/right diagnostic environment flags can disable one side independently.
**Trackpad Haptic Intensity** converts a relative multiplier into an integer
dB offset; it is separate from SDL grip rumble and PCM sample amplitude.

### Trackpad output transport

For a runtime at SDL 3.6.0 or newer, when `SDL_SendGamepadEffect` is present,
the code sends short Triton reports through SDL's opened gamepad handle.
Otherwise, the SDL 3.4.x fallback opens a separate HIDAPI output handle for
the joystick path and writes the typed report. PCM always uses the raw HIDAPI
output handle because SDL's short-effect support does not include PCM reports.

The default command report is `0x82`:

| Field | Value |
|---|---|
| Report ID | `0x82` |
| Trackpad selector | `0x00` left, `0x01` right |
| Command | `0x01` tick, `0x02` click |
| Gain | Signed dB value, clamped to the protocol range used by the mapper |

Do not reuse the side table from other Triton report families. The `0x82`
selector is zero-based. The `0x83` tone report is also used by the optional
trigger-to-grip route, where its side table is 3/4 rather than the trackpad
selectors. Diagnostic encoders for `0x81`, `0x84` and `0x85` remain
available through environment settings, but are not launcher controls and
have no physical acceptance evidence in this branch. The normal trackpad
report selection remains `command` (`0x82`).

A failed HID write retains the optional handle and retries on a later haptic
event. Repeated warnings are suppressed until a write succeeds. Failure to
open or write the optional output handle must not disable ordinary controller
input.

## General rumble and grip motors

The game's normal low/high rumble request still goes through
`SDL_RumbleGamepad`. The SDL Triton driver maps those channels to its
`0x80` rumble report lanes. VODKA applies Steam-specific rumble scaling before
calling SDL.

This is a distinct path from the explicit `0x82` trackpad effects and from
the PCM bridge. The exact physical actuator routing of the `0x80` low/high
channels has not been confirmed on USB/Puck hardware. Treat them as the
general rumble/grip candidate path, not as verified independent left/right
grip control.

## Trigger rumble / grip-side haptics

The **Steam Controller Trigger Haptics** switch routes the two trigger-specific
levels from the game's GameInput `SetRumble` call to Triton's corresponding
grip-side haptic actuators. The call carries four floats: low/high general
rumble plus independent left/right trigger channels. VODKA now captures the
last two independently of whether a PlayStation controller is connected; the
DualSense path continues to consume them separately when enabled.

For each nonzero channel the SDL polling thread sends a typed `0x83` tone
report through the secondary raw HIDAPI output handle:

| Field | Value |
|---|---|
| Report ID | `0x83` (tone) |
| Side | `3` left grip, `4` right grip |
| Gain | The channel level mapped to -23..0 dB |
| Carrier | 185 Hz |
| Duration | 250 ms |

The report is renewed every 150 ms while the channel stays active. A changed
level can update after a 30 ms minimum gap. Once a channel reaches zero, VODKA
stops renewing it and the finite firmware tone expires naturally (up to
250 ms release tail). Left and right channels are encoded and scheduled
independently. Writes stay on the SDL polling thread; this path does not add
Steamworks or Steam Input as a runtime dependency.

This is **trigger-rumble emulation**, not adaptive-trigger resistance and not
a motor physically mounted inside either trigger. Each trigger channel drives
the corresponding grip-side haptic actuator. The controller does not provide
DualSense-style adaptive trigger travel/resistance through this path. The
report layout and grip side values follow the independently reverse-engineered
Triton tone implementation in
[FlexInput](https://github.com/x-iso/FlexInput/blob/main/crates/devices/src/steam_haptics.rs);
this is community protocol research, not an official Valve application API.

The switch requires **Steam Controller 2026** and defaults off for new
configurations and older configurations missing the field. A successful HID
write only confirms that the host accepted the report; the physical effect
still requires USB/Puck hardware validation. This switch is separate from
trackpad haptics, general low/high rumble and the PadHaptics PCM bridge.

## DualSense PadHaptics PCM bridge

The **DualSense PadHaptics to Steam Controller** launcher switch enables an
experimental path from the game's software `PadHaptics` mixer submix to the
Triton's two internal grip actuators. It copies the game's stereo mix buffers;
it does not read samples back from a physical DualSense controller. When the
bridge is enabled, it requests the mixer capture hook independently of
whether a PlayStation controller is present.

The path is:

`PadHaptics stereo float (48 kHz) → six-sample averaging/downsample to 8 kHz
→ signed 16-bit samples → USB/Puck format conversion → 0x88 HID packets`

The producer runs in the mixer's callback and uses a non-blocking queue.
Inputs are sanitized (non-finite samples become silence and values are
clamped), and the source queue is capped at 4,800 stereo frames (about 100 ms
at 48 kHz). The SDL polling thread owns the HID output and packet scheduler.
The pending 8 kHz output queue is also bounded.

The PCM configuration uses output report `0x86`, target value `2`
(`INT_BOTH`, both internal/grip actuators), followed by fixed-size 64-byte
`0x88` packets:

| Connection | Mode | Encoding | Frames per packet | Nominal packet period |
|---|---:|---|---:|---:|
| USB (`0x1302`) | 0 | 8 kHz stereo signed 16-bit little-endian | 15 | 1.875 ms |
| Puck / Nereid (`0x1304` / `0x1305`) | 8 | 8 kHz stereo G.711 μ-law | 31 | 3.875 ms |

The 64-byte packet stores left and right channel regions separately. The
pacer uses a monotonic clock, sends no more than one packet per 1 ms polling
tick and anchors the next interval to the send attempt. The nominal periods
are minimum intervals; scheduler or HID delays can make the actual period
longer. The implementation does not read report `0x44` through the secondary
HID handle, because doing so could consume reports intended for SDL's input
reader.

The stream is disarmed before arming, waits 10 ms before the enable report,
and disarms after a two-second content hangover. An output failure requests
stop, clears pending/decimator state and enters a 250 ms retry backoff. Stop,
idle and teardown clear buffered samples. These timing and protocol details
are based on reverse-engineered/community references and software behavior;
they have not been confirmed on physical USB/Puck hardware.

**PCM is opt-in and experimental.** It requires both **Steam Controller 2026**
and the PCM Bridge switch, a recognized USB/Puck device and an open raw HIDAPI
output handle. It is not enabled by the trackpad-haptics switch. The bridge
uses the game's PadHaptics mix hook; it is not a validated DualSense-to-Valve
hardware protocol conversion.

## Physical validation still required

No physical USB/Puck acceptance result is recorded for trackpad haptics,
general grip rumble or PCM in this branch. Before describing any motor path as
supported, test each transport separately and record which physical actuator
responds.

At minimum:

- identify the actual output collection/interface used by USB and Puck;
- verify left/right `0x82` click and tick effects at conservative gains;
- test `0x80` low-only/high-only/both/stop and document physical routing;
- test `0x83` left-trigger-only/right-trigger-only/both/release and confirm
  that side 3 and side 4 activate the intended grip actuators;
- verify the trigger tone release tail, level changes and interaction with PCM;
- verify PCM `0x86` configure/disable, `0x88` packet format and pacing;
- check PCM latency, underrun/overrun behavior, idle disarm and recovery;
- test reconnect, process exit and write failure for stuck output;
- verify the newer SDL path and older raw-HID fallback separately;
- repeat input regression tests for touchpads, paddles, capsense and gyro.

## Troubleshooting

- **No controller detected:** connect USB/Puck before launching, then check
  the VODKA log for VID/PID. Only `28DE:1302`, `28DE:1304` and
  `28DE:1305` are matched.
- **Touchpads or gyro are unavailable:** confirm the runtime contains the
  Triton SDL driver and inspect warnings for unavailable touchpad/sensor APIs.
  Native Bluetooth PID `0x1303` is not supported by this mapper.
- **Trackpad haptics do nothing:** enable both **Steam Controller 2026** and
  **Steam Controller Trackpad Haptics**, then restart. Check whether the log
  reports an unavailable output handle or a failed write. A successful write
  does not prove a physical effect.
- **No trigger haptics:** enable **Steam Controller 2026** and
  **Steam Controller Trigger Haptics**, then restart. Trigger channels are
  converted to finite tones on the corresponding grip actuator; this is not
  adaptive-trigger resistance. Check the log for a raw HID output failure.
- **PCM does not start:** enable **Steam Controller 2026** and the PCM Bridge
  switch; use USB/Puck; check that the raw HIDAPI output handle opened. PCM
  output failures are logged and cause the stream to stop and retry.
- **Duplicate or remapped input:** disable Steam Input for VODKA in Steam's
  per-game settings and reconnect the controller.

## Verification notes

Software tests cover D-pad sectors/click gating, analog-stick math, touchpad
camera deltas, gyro gates/timestamps, paddle mapping, sensor-sample selection,
haptic event selection, report encoders, queue bounds, PCM packet layout,
downsampling and μ-law conversion. These tests do not exercise physical
actuators.

The Steam Controller non-haptic input path has previously been reported as
tested on USB/Puck. This documentation pass did not repeat the hardware test.
The Bluetooth Flydigi Direwolf 2 test concerns the existing XInput path, not
the Steam Controller Bluetooth mode.

The full Windows workflow is not currently recorded as green. See the dated
CI snapshot in the [haptics status note](steam-controller-haptics-roadmap.md).
