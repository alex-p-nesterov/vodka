# SDL runtime and device lifecycle

Implementation: `crates/larp-hle/src/modules/gameinput/sdl.rs`.

The SDL source owns runtime loading, device discovery, sampling, rumble, optional HIDAPI output and teardown. The common GameInput-facing reader consumes published snapshots; it does not call SDL directly.

## Runtime loading and compatibility

- SDL is loaded from `LARP_SDL_PATH` (a directory containing `SDL3.dll`) or beside the executable.
- The project-managed runtime is supplied by the repository's runtime packaging process.
- The loader resolves required SDL exports dynamically and reads the version with `SDL_GetVersion()`.
- Ordinary SDL gamepad input is not rejected solely because the runtime is below 3.4.20.
- The Steam-specific Triton extension requires SDL **3.4.20 or newer**. Below that minimum, ordinary SDL input can remain available while Steam-specific mapping, sensor interpretation and Triton output are disabled.
- HIDAPI exports are optional. Missing HIDAPI support disables the separate trackpad-output path; it must not prevent ordinary gamepad input.

Do not add an unconditional process-wide exact-version gate. Keep the minimum-version check limited to the Steam-specific extension.

## Event observation

The adapter registers an SDL event watch with `SDL_AddEventWatch` to observe `SDL_EVENT_GAMEPAD_SENSOR_UPDATE` events. The callback records valid gyro/accelerometer samples for the mapper.

The callback is passive:

- it does not remove events from the host queue;
- it does not use `SDL_PeepEvents(SDL_GETEVENT)` to drain sensor events;
- it does not change process-wide joystick/gamepad/event enablement;
- it does not enable sensor-update events on the host's behalf.

The host must already have enabled `SDL_EVENT_GAMEPAD_SENSOR_UPDATE` for sensor samples to be delivered. If the event is disabled, sensor-driven features are unavailable; the adapter must not change host event policy to force them on.

The observer accepts only the expected sensor-update event, gyro or accelerometer data, a nonzero timestamp and three finite values. Samples are retained in arrival order per joystick ID and sensor. The mapper validates timestamp progression and handles short intervals, gaps and regressions.

The local event declarations are ABI-pinned: the gamepad sensor event is 48 bytes and the enclosing event union is 128 bytes with 8-byte alignment. Recheck these assertions when changing the SDL runtime ABI.

## Thread and ownership model

One owner thread initializes SDL, owns SDL handles, polls pads, performs SDL/HIDAPI calls and shuts SDL down. GameInput callbacks and the common rumble worker do not directly call SDL or HIDAPI.

The lifecycle is:

1. **Initialize:** load SDL, initialize the gamepad subsystem and register the passive sensor event watch.
2. **Discover:** enumerate gamepad IDs and classify supported Steam devices by SDL vendor/product identifiers.
3. **Open input:** open an SDL gamepad handle; this remains the authoritative input transport.
4. **Configure sensors:** request only the sensors required by the active mapper and available on the device. Track whether SDL accepted each request.
5. **Open optional output:** when trackpad haptics are opted in and the necessary exports/path are available, open a separate HIDAPI output handle. It is not a second input reader.
6. **Read and publish:** sample buttons, axes and touchpad contacts, consume samples recorded by the event watch, run the mapper and publish the pad snapshot. Ordinary rumble is issued through SDL; discrete trackpad effects use the HIDAPI output handle.
7. **Recover:** on disconnect, close resources. If an SDL handle is lost while the device remains listed, close it and attempt a fresh open. Re-arm requested sensors on the replacement handle. Failed opens and HID output recovery use bounded backoff. A failed HID open/write must not take down SDL input.
8. **Stop:** close optional HID and SDL gamepad handles once, remove the event watch if installed, and call `SDL_Quit` on the initializing thread.

A failed gamepad-list update alone does not prove that a live pad disappeared. The implementation retains the live handle until enumeration can be trusted again. A refused initial open is not retried on every poll while the same device remains listed; removal clears that refusal so a later reappearance can be attempted.

## Optional HIDAPI output

The SDL gamepad handle remains the input owner. The additional HIDAPI handle is opened only for supported Steam devices when trackpad haptics are enabled and is used for output only. This avoids creating a competing input reader.

The output writer emits reports from a closed set of encoders rather than forwarding arbitrary game-controlled report data. A failed write is logged and may be retried on a later eligible event. Failure does not tear down the SDL pad or stop ordinary input. A successful host write means only that the API accepted the bytes, not that an actuator physically responded.

Experimental report formats require `LARP_STEAM_HAPTICS_EXPERIMENTAL=1` in addition to the normal haptics opt-in. See [haptics.md](haptics.md) for user-facing behavior and [protocol.md](protocol.md) for report details.