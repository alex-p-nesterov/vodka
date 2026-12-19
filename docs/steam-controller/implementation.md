# Source map and call flow

This page is a navigation aid for maintainers. It identifies the source ownership boundaries without duplicating the user-facing mapping, SDL lifecycle or protocol descriptions in the other guides.

## Source ownership

| Source | Responsibility |
|---|---|
| `crates/larp-hle/src/modules/gameinput.rs` | Virtual GameInput device, source abstraction, pad-state history, source selection and common rumble mailbox/worker |
| `crates/larp-hle/src/modules/gameinput/feedback.rs` | Feedback-strength generation gate and generic low/high motor requests |
| `crates/larp-hle/src/modules/gameinput/steam.rs` | Pure Steam mapper: configuration, touchpad/gyro/paddle/shake translation and semantic trackpad effects |
| `crates/larp-hle/src/modules/gameinput/sdl.rs` | SDL binding, device discovery, input/sensor sampling, Steam lifecycle, SDL rumble and optional Triton HIDAPI output |
| `crates/larp-hle/src/modules/gameinput/playstation.rs` and `haptics.rs` | Separate native PlayStation output and PadHaptics integration |
| Launcher environment projection | Projects controller settings to the child process environment before startup |

## Input call flow

1. The SDL owner thread discovers and opens a gamepad.
2. The adapter samples raw SDL axes, buttons, touchpad contacts and available sensor data.
3. It builds `steam::Input` and calls `Processor::update(input, pad_state, settings)`.
4. The mapper returns a pad state, camera delta and optional semantic trackpad events.
5. The SDL source publishes the pad snapshot; camera deltas go to VODKA's camera-look accumulator.
6. The SDL owner thread encodes and writes any eligible trackpad event.

The mapper is deliberately pure with respect to SDL/HIDAPI. It returns semantic effects; the adapter owns transport and native handles.

## Output call flow

General rumble:

`GameInput callback` → common feedback gate/mailbox → source rumble callback → SDL owner thread → Steam rumble gate/scale → `SDL_RumbleGamepad`.

Trackpad effects:

`Processor::update` → semantic effect → Triton report encoder → optional HIDAPI output handle → `SDL_hid_write`.

These paths are independent. The optional HIDAPI handle is output-only and does not replace SDL as the input transport.

## Further reading

- [Input mapping and configuration](mapper.md)
- [SDL runtime and device lifecycle](runtime.md)
- [Haptics and output](haptics.md)
- [Device and protocol reference](protocol.md)
- [Shared GameInput and output ownership](shared-haptics-architecture.md)