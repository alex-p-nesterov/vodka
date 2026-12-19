# Shared GameInput and output ownership

This page explains how the Steam Controller mapper fits into VODKA's existing controller infrastructure. Native PlayStation output remains a separate implementation.

## Common source model

VODKA exposes its existing virtual GameInput pad backed by a source abstraction. The active source supplies pad snapshots and a rumble callback. The Steam Controller mapper is part of the SDL source; it does not create another gamepad backend.

The common flow is:

1. Host devices publish pad states through the active source.
2. VODKA selects/merges the active host or HID input according to the existing PlayStation input mode.
3. The title reads the existing virtual GameInput device.
4. GameInput motor requests enter the common output mailbox.
5. The common output worker routes the newest request to the selected host-source rumbler or native PlayStation HID output.

The output worker and SDL polling thread are distinct owners. The common wrapper selects the target; the SDL source performs SDL and HIDAPI operations on its owner thread.

## Feedback-strength gate and handoff

The shared feedback-strength state uses a generation counter. A mute transition invalidates previously packed requests so stale nonzero rumble cannot be replayed after mute/unmute between worker ticks.

The output worker compares the previous target set with the new one. It sends a zero motor request to departed targets before applying a new request to current targets. This prevents a device that no longer owns output from continuing to rumble.

This routing and handoff logic is shared controller infrastructure, not a Steam-specific protocol.

## Steam output layers

| Layer | Responsibility |
|---|---|
| Common GameInput/source wrapper | Receives input snapshots and generic low/high rumble requests |
| `gameinput/steam.rs` | Maps touch/sensor/button samples to pad state, camera deltas and semantic finite trackpad events |
| `gameinput/sdl.rs` | Owns SDL and optional HIDAPI handles, samples devices, applies SDL rumble and writes Triton trackpad reports |

General rumble follows:

`GameInput low/high` → common feedback gate/mailbox → source rumble callback → SDL owner thread → `SDL_RumbleGamepad`.

Discrete trackpad effects follow a separate path:

`SDL sample` → `steam::Processor::update` → semantic effect → report encoder → `SDL_hid_write`.

The two paths are independent. Failure of optional trackpad HIDAPI output must not disable ordinary input or general SDL rumble.

## Native PlayStation separation

Native PlayStation pads may own an HID input reader and their own haptic effects. The common wrapper selects the target and invokes the PlayStation adapter for those devices. PlayStation haptic reports, light-bar operations, PadHaptics and device lifecycle are not routed through Steam's Triton report encoder.

Steam SDL/HIDAPI handles are not reused for native PlayStation output. No shared controller-specific report translator is introduced.

## Thread ownership invariants

- GameInput callbacks publish state; they do not call SDL or HIDAPI.
- The common rumble worker owns source-target routing and invokes the selected source's rumbler.
- The SDL polling thread owns SDL initialization, enumeration, sampling, SDL rumble and the Steam HIDAPI output handle.
- The native PlayStation path owns its own HID reader/output and PadHaptics integration.
- Native handles are not moved between workers.
- Disconnect and target changes stop departed motor targets.
- Missing or failed Steam haptic output must not disable ordinary pad input.
- A successful host-side report write does not prove a physical actuator responded.

For device mapping and reports see [protocol.md](protocol.md); for the SDL owner-thread lifecycle see [runtime.md](runtime.md).