# Steam Controller (Triton): haptics and output — RC

**Branch:** `release-candidate/steamcontroller`  
**Status:** source implementation documented; physical output acceptance remains unrecorded.

This page distinguishes the output paths that exist in RC from features that were removed or are only reverse-engineered possibilities. The Triton report layouts are not an official Valve application specification.

## 1. RC output inventory

| Output path | Producer | Transport | RC status |
|---|---|---|---|
| General game rumble | GameInput low/high motor values | SDL `SDL_RumbleGamepad` | Implemented, physical low/high actuator mapping unconfirmed |
| Discrete left trackpad click/release | Steam mapper physical-click edge | HIDAPI short report (default `0x82`) | Implemented in software, hardware acceptance pending |
| Sparse right trackpad movement tick | Steam mapper movement detector | HIDAPI short report (default `0x82`) | Implemented in software, hardware acceptance pending |
| GameInput L2/R2 trigger-rumble emulation | — | — | **Removed from RC** |
| Adaptive-trigger force/resistance | — | — | Not implemented |
| Continuous PCM haptics | — | — | Not implemented |

The ordinary analog LT/RT input axes continue to be delivered as gamepad input. That does not make them a haptic-output source.

## 2. General rumble

The title's ordinary GameInput rumble callback publishes low/high motor levels to the common VODKA rumble worker. If the selected host source is SDL and the connected pad is a Steam Controller, the Steam settings apply:

`scaled = round(channel × clamp(GripRumbleIntensity, 0, 200) / 100)`

Both values saturate to the unsigned 16-bit range. **Grip Rumble** off forces both channels to zero. The SDL thread calls `SDL_RumbleGamepad(gamepad, low, high, duration_ms)`; a nonzero request is held for 2000 ms and resent after one second while still active. A zero request sends a stop.

The two SDL channels must not be described as verified independent left/right grip motors. The exact physical actuator mapping remains unconfirmed for USB, Puck and Nereid.

The following controls are independent of trackpad effects:

- **Grip Rumble**: gate for ordinary low/high SDL rumble.
- **Grip Rumble Intensity**: 0–200% scale, default 100%.

## 3. Discrete trackpad events

The mapper returns typed semantic events. It does not write a report itself.

| Event | Producer | Command | Baseline gain |
|---|---|---:|---:|
| Left pad physical click pressed | Click edge while left contact is down | `0x02` | -14 dB |
| Left pad physical click released | Release edge | `0x02` | -14 dB |
| Right pad moved past threshold and cooldown | Right-pad slide detector | `0x01` | -3 dB |

No event is generated for initial contact, left-pad movement, D-pad sector changes or stationary right-pad contact. Right-pad slide feedback requires at least 0.006 normalized movement from its current anchor and is rate-limited to one event per 16 mapper updates. Events inside the cooldown are dropped, not queued.

The global **Steam Controller Trackpad Haptics** switch is off by default. Internal side gates `LARP_STEAM_LEFT_HAPTICS=0` and `LARP_STEAM_RIGHT_HAPTICS=0` can disable individual event producers.

### Intensity

**Trackpad Haptic Intensity** is -10% to +100% in 10-point steps. +50% is the neutral point. The mapper converts the deviation from +50% to an amplitude multiplier, converts that multiplier to a rounded dB offset, adds the offset to the event's baseline gain, and clamps to the encoder's accepted range (-23..24 dB).

This control affects discrete trackpad events only. It does not scale general SDL rumble.

## 4. Triton short-report transport

The SDL adapter opens a second HIDAPI handle using the exact joystick path supplied by SDL. SDL retains the normal input gamepad handle; the new handle is used for output writes only. It is optional and its absence does not disable gamepad input.

The default report is `0x82`:

| Byte | Value |
|---:|---|
| 0 | Report ID `0x82` |
| 1 | Trackpad selector: left `0`, right `1` |
| 2 | Command: tick `1`, click `2` |
| 3 | Signed gain dB encoded in one byte |

The 0x82 selector is zero-based. Other Triton message families use different side tables; do not copy selectors between report types.

For diagnostics, the mapper can also select alternate encoders for discrete trackpad events:

| Report | Behavior | Side selector |
|---|---|---|
| `0x81` | Pulse | Right=0, left=1 |
| `0x83` | LFO tone: tick 190 Hz/45 ms; click 135 Hz/90 ms | Left=0, right=1 |
| `0x84` | Sweep: tick 150→320 Hz, click 110→260 Hz, 80 ms | Left=0, right=1 |
| `0x85` | Script ID 1..16 | Left=0, right=1 |

These are alternate report layouts for left/right trackpad events. Specifically, RC retains trackpad `0x83` with selectors 0/1. This is not the previous grip-side `0x83` implementation, which used grip selectors 3/4 and has been deleted.

### Failure handling

If SDL lacks the optional HIDAPI exports or cannot open the output handle, trackpad haptics are unavailable and an explanatory warning is logged. Ordinary input and SDL rumble continue. A failed report write is logged once until a later write succeeds; a subsequent eligible event retries the output. The SDL polling thread owns all HIDAPI calls and closes the handle on disconnect/teardown.

A positive `SDL_hid_write` result is a host-side transport result only. It is not proof of physical motor response.

## 5. What was deliberately removed from RC

The older experimental trigger-to-grip implementation consumed the generic GameInput `SetRumble` L2/R2 channels and translated them into finite Triton grip tones. That entire Steam route is absent from this branch:

- no `steam_trigger_haptics` setting in launcher config;
- no `LARP_STEAM_TRIGGER_HAPTICS` child environment variable;
- no atomic L2/R2 scalar state in `steam.rs`;
- no trigger-channel capability advertisement for Steam in GameInput;
- no grip-side trigger report encoder or periodic renewer;
- no trigger rumble mixer for the right trackpad.

The independent GameInput L2/R2 channels remain available when native PlayStation trigger hooks advertise and consume them. That PlayStation path is independent of Steam and must not be conflated with Steam Controller haptics.

## 6. Not implemented

- **Adaptive trigger resistance:** no trigger travel, force, breakpoint or resistance control is provided.
- **Native trigger programs:** resistance/weapon report families are not translated into rumble.
- **PCM streaming:** report families `0x86` and `0x88` are not emitted.
- **Trigger vibration emulation:** no approximation of L2/R2 rumble is sent to Steam grips or trackpads in RC.
- **Verified independent physical grip channels:** not claimed from the generic low/high SDL rumble API.

## 7. Verification and references

Software tests cover semantic event selection, intensity conversion, report encoding and selected HID write helper behavior. This is not a statement that all tests passed; nor does it replace a device test.

No physical output acceptance record is included here for USB/Puck/Nereid. Validation must identify the exact transport and firmware, verify each intended physical actuator independently, record report bytes and logs, test stop/release behavior, and confirm ordinary input survives output failure.

Protocol and implementation detail: [protocol.md](protocol.md), [implementation.md](implementation.md). Outstanding validation: [todo.md](todo.md).

References:
- [SDL 3.4.20 release](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.20)
- [SDL Gamepad API](https://wiki.libsdl.org/SDL3/CategoryGamepad)
- [SDL HIDAPI](https://wiki.libsdl.org/SDL3/CategoryHIDAPI)
- [PadForge: Steam Controller haptics internals](https://padforge.org/docs/reference/steam-controller-haptics-internals/)
- [OpenPuck protocol](https://github.com/safijari/openpuck/blob/main/docs/PROTOCOL.md)
- [SC2 research haptics protocol](https://github.com/CouchTurtle/sc2-research/blob/main/docs/HAPTICS.md)
