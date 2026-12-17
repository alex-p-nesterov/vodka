# Steam Controller (2026): SDL runtime compatibility

**Status updated: 2026-12-17**  
Current implementation branch: `feature/dualsense-steam-pcm-bridge`

This note records which parts of the Triton integration are available with
the bundled SDL runtime, which are conditional on newer SDL exports, and
which remain VODKA-owned raw-HID functionality. It replaces the earlier
prospective implementation plan: most of the items listed there now exist in
the feature branch.

For user-facing setup and mapper behavior, see
[Steam Controller (2026 / Triton)](steam-controller-2026.md). For current
haptics status and hardware acceptance, see the
[haptics status and validation plan](steam-controller-haptics-roadmap.md).

## Decision summary

- Keep the managed/default SDL package at **3.4.20**. Its DLL and SHA-256 pin
  are unchanged by this feature branch.
- Do not silently substitute SDL 3.4.22, an SDL development build or a
  locally compiled DLL. A runtime change requires provenance, ABI checks,
  an exact hash and regression tests.
- The code has optional runtime bindings for SDL 3.6.0+ capabilities. It uses
  them only when the reported version and required exports are present.
- SDL 3.6.0+ can carry short Triton effects `0x81`–`0x85` through
  `SDL_SendGamepadEffect`; it does not add Triton PCM reports `0x86`/`0x88`.
- PCM remains a VODKA raw-HIDAPI subsystem on both runtime paths.

## Runtime capability matrix

| Capability | Bundled SDL 3.4.20 path | Optional SDL 3.6.0+ path |
|---|---|---|
| Gamepad enumeration, axes/buttons and touchpads | SDL Gamepad API | SDL Gamepad API |
| Stick/grip capacitive contacts | MISC3–MISC6 fallback | Public Capsense API |
| Digital trigger clicks | Not split out by the newer mapping | MISC3/MISC4 |
| Gyro and accelerometer sensor events | SDL sensor API | SDL sensor API |
| General rumble `0x80` | `SDL_RumbleGamepad` | `SDL_RumbleGamepad` |
| Short trackpad reports `0x81`–`0x85` | Raw HIDAPI output handle | `SDL_SendGamepadEffect` when version/export checks pass |
| Trigger tone report `0x83` (grip sides 3/4) | Raw HIDAPI output handle | Raw HIDAPI output handle |
| PCM `0x86`/`0x88` | Raw HIDAPI output handle | Raw HIDAPI output handle |

The `SDL_SendGamepadEffect` symbol exists in older SDL versions too.
VODKA therefore does not select the short-report path by symbol presence
alone: it also checks the runtime version is at least 3.6.0.

## Input mapping boundary

On SDL 3.4.x, VODKA reads:

| SDL button | Triton signal |
|---|---|
| MISC3 | Left-stick touch |
| MISC4 | Right-stick touch |
| MISC6 | Left-grip touch |
| MISC5 | Right-grip touch |

With the newer mapping, MISC3/MISC4 are digital left/right trigger-click
buttons and the stick/grip touch signals move to the public Capsense API.
The Steam input path uses those APIs when running the newer mapping. If the
Capsense exports are absent, it fails closed for contact input instead of
mistaking a trigger click for right-stick touch.

This migration is already present in `sdl.rs`; it is not a pending step.
The regular touchpad-click button is handled independently.

## Trackpad output boundary

The mapper creates typed, bounded Triton reports from semantic events.
The default report is `0x82` (tick/click). The report's side selector is
zero-based: 0 for left and 1 for right.

- SDL 3.4.x: VODKA opens a separate HIDAPI handle for the joystick path and
  writes short reports through it.
- SDL 3.6.0+: when `SDL_SendGamepadEffect` is available and the version gate
  passes, VODKA sends supported short reports through SDL's already-open
  gamepad handle.
- PCM reports `0x86` and `0x88` are not in SDL PR #16398's short-effect
  whitelist. They remain raw HIDAPI writes and require the extra output
  handle.

The raw handle is output-only in this implementation. VODKA does not read
report `0x44` from it. A failed trackpad write retains the handle and retries
on a later semantic event. Physical output still requires hardware validation.

## PCM compatibility boundary

Trigger rumble also uses the raw HIDAPI output handle on both runtime paths.
It does not go through `SDL_SendGamepadEffect`: the `0x83` tone message
selects grip actuators using side values 3 (left) and 4 (right), rather than
the trackpad side tables. The launcher exposes **Steam Controller Trigger
Haptics** separately; it is off by default. Active channels send a 185 Hz,
250 ms tone, renewed every 150 ms. Zero stops renewal and the finite tone
expires naturally. This is an experimental grip-side emulation of the game's
L2/R2 rumble values, not adaptive trigger resistance; physical routing has not
been verified.

The PCM path is independent of the SDL short-haptics API. It uses the same
output-capable HIDAPI handle to send:

- `0x86`: stream disable/enable configuration, target 2 (both internal/grip
  actuators), mode 0 for USB and mode 8 for Puck/Nereid;
- `0x88`: fixed 64-byte stereo sample packet.

It downsamples the game's `PadHaptics` stereo submix from 48 kHz to 8 kHz by
averaging six consecutive input frames. USB uses signed 16-bit little-endian
samples; Puck/Nereid uses G.711 μ-law. The output scheduler uses a monotonic
clock and does not send catch-up bursts. No report `0x44` reads are performed
through the output handle.

The report protocol and transport assumptions are reverse-engineered and
remain unverified on physical USB/Puck hardware.

## Launcher and runtime integrity

The launcher exposes controller features under **Settings → Controller →
Steam Controller (2026)**. The Steam Controller mapper, trackpad haptics,
trigger haptics and PCM bridge are separate switches. All default off for
new/missing settings.

The launcher does **not** currently provide an SDL version selector or a
side-by-side experimental SDL 3.6.0 package for this feature. The bundled
SDL package remains the pinned 3.4.20 runtime. `LARP_SDL_PATH` is an existing
runtime override that names a directory; using it does not make an arbitrary
DLL verified or supported.

## What must be checked before changing the bundled SDL version

1. Confirm the exact SDL source commit/release and Windows x64 build provenance.
2. Record the DLL's SHA-256 and add it through the normal runtime integrity
   mechanism; do not weaken hash verification.
3. Verify that optional function signatures and struct layouts match the
   selected binary.
4. Run both SDL 3.4.20 fallback tests and SDL 3.6.0+ Capsense/trigger-click
   tests.
5. Test short-report routing and PCM raw-HID output separately on USB and Puck.
6. Run the full Windows CI workflow and existing XInput/DualSense regressions.

SDL PR [#16398](https://github.com/libsdl-org/SDL/pull/16398) is the source
for the newer Triton short-effect and input-mapping behavior. Its presence in
SDL development history is not proof that an arbitrary distributed DLL
contains that code.

## References

- [SDL PR #16398](https://github.com/libsdl-org/SDL/pull/16398)
- [SDL 3.4.20 release](https://github.com/libsdl-org/SDL/releases/tag/release-3.4.20)
- [SDL SendGamepadEffect](https://wiki.libsdl.org/SDL3/SDL_SendGamepadEffect)
- [SDL Gamepad Capsense types](https://wiki.libsdl.org/SDL3/SDL_GamepadCapSenseType)
