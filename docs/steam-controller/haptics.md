# Haptics and output

VODKA has two independent Steam Controller output paths: ordinary GameInput rumble and discrete trackpad effects. Their producers, transports and failure behavior differ.

## Output paths

| Output | Producer | Transport |
|---|---|---|
| General rumble | GameInput low/high motor values | SDL `SDL_RumbleGamepad` |
| Left trackpad click/release | Physical left-pad click edges from the mapper | Triton HIDAPI report |
| Right trackpad movement tick | Right-pad slide detector | Triton HIDAPI report |

## General rumble

The title's GameInput rumble callback publishes low/high motor levels to the common VODKA rumble worker. For a Steam pad, the mapper gates and scales the values before the SDL call:

`scaled = round(channel × clamp(GripRumbleIntensity, 0, 200) / 100)`

Both values are saturated to the unsigned 16-bit range. **Grip Rumble** off forces both channels to zero. A nonzero request is issued for 2000 ms and refreshed after one second while active. A zero request sends a stop.

The physical actuator mapping of the low/high channels has not been established for every transport. Do not interpret the API names as verified left/right grip motors.

## Discrete trackpad effects

The mapper produces finite semantic events; it does not write protocol bytes.

| Event | Trigger | Command | Baseline gain |
|---|---|---:|---:|
| Left pad click pressed | Click edge while left contact is down | `0x02` | -14 dB |
| Left pad click released | Release edge | `0x02` | -14 dB |
| Right pad movement tick | Movement threshold and cooldown satisfied | `0x01` | -3 dB |

No event is generated for initial contact, left-pad movement, D-pad sector changes or stationary right-pad contact. Right-pad feedback requires at least 0.006 normalized movement from its current anchor and is rate-limited to one event per 16 mapper updates. Events inside the cooldown are dropped, not queued.

The global **Steam Controller Trackpad Haptics** switch is off by default. Internal side gates `LARP_STEAM_LEFT_HAPTICS=0` and `LARP_STEAM_RIGHT_HAPTICS=0` can disable individual event producers.

### Intensity

**Trackpad Haptic Intensity** ranges from -10% to +100% in 10-point steps. +50% is neutral. The mapper converts the deviation from +50% to an amplitude multiplier, converts that multiplier to a rounded dB offset, adds it to the event's baseline gain and clamps the result to -23..24 dB.

This setting affects discrete trackpad effects only; it does not scale general SDL rumble.

## HIDAPI transport

The SDL adapter opens an additional HIDAPI handle using the joystick path supplied by SDL. The normal SDL gamepad handle remains the input owner; the HIDAPI handle is output-only and optional.

The default report is `0x82`:

| Byte | Value |
|---:|---|
| 0 | Report ID `0x82` |
| 1 | Trackpad selector: left `0`, right `1` |
| 2 | Command: tick `1`, click `2` |
| 3 | Signed gain in dB encoded in one byte |

The 0x82 side selector is zero-based. Other report families have their own layouts and selector tables; do not reuse selectors across report IDs. See [protocol.md](protocol.md).

If HIDAPI exports are unavailable or the output handle cannot be opened, trackpad effects are unavailable but ordinary input and SDL rumble continue. Failed writes are logged and can be retried on a later eligible event. The SDL owner thread closes the handle on disconnect and shutdown.

A successful `SDL_hid_write` result confirms host-side write acceptance only. It does not prove that an actuator physically responded.

## Experimental report formats

Alternative report encoders are experimental and are disabled unless `LARP_STEAM_HAPTICS_EXPERIMENTAL=1` is explicitly set, in addition to the normal `LARP_STEAM_HAPTICS=1` opt-in. They are not a stable public interface and must not be enabled by default. Their existence in code or fake-backend tests is not evidence of physical hardware validation.

## Validation boundaries

USB (28DE:1302) and Proteus Puck (28DE:1304) haptic functionality is user-reported working on Windows x64. This is a manual hardware report, not a claim that every report variant or physical actuator mapping has been independently verified.

Software tests can validate event selection, intensity conversion, byte encoding and transport failure handling. They cannot establish physical actuator response.