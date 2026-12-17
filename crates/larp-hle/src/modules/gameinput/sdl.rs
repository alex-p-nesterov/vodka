//! Host pads through SDL3's gamepad API: XInput's pads, and those XInput
//! does not see, the DualShock 4 and the DualSense over USB and Bluetooth.
//! `SDL3.dll` is loaded at run time from the folder `LARP_SDL_PATH` names,
//! else from beside the executable; without it, or when SDL's gamepads do
//! not start, the pads come from XInput (`super::host`). The keyboard is
//! read as with XInput (`host::keys`).
//!
//! One thread owns SDL. It starts it, then every [`TICK`] updates the pads,
//! opens those that came and closes those that went, writes each slot's
//! state into a snapshot, and applies the motor speeds the title asked for.
//! [`Sdl::pad`] reads the snapshot and never calls SDL. Pads take the lowest
//! free slot in the order SDL lists them (the order they connected); a slot
//! is free again when its pad goes. A pad beyond the slots gets one when
//! one is free.
//!
//! SDL has no packet number: the thread counts the changes of each pad's
//! state it sees, and that count stands in for XInput's in the counters and
//! the edge lines ([`super::Packets`]): it rises by more than one between
//! two polls when the pad changed more than once between them.
//!
//! SDL's video subsystem is not started, so SDL makes no window to show;
//! its joystick code makes message-only windows, which no enumeration of
//! windows lists.

use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
};

use super::{
    A, B, DOWN, KeyState, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, Motors, PADS, Packets, PadState,
    RIGHT, RIGHT_SHOULDER, RIGHT_STICK, Rumbler, Source, UP, VIEW, X, Y, host, lock,
};

/// The thread's period. XInput is read at each poll (`super::POLL`, 8 ms);
/// a snapshot is at most this much older than SDL's state when a poll
/// reads it.
const TICK: Duration = Duration::from_millis(1);
/// How long the hub's start waits for SDL to start before it gives up on it.
const START_WAIT: Duration = Duration::from_secs(10);
/// SDL runs a rumble for a duration; the title, as XInput, sets a speed
/// that holds until the next. A speed is sent for this long and sent again
/// after [`RUMBLE_RESEND`] (SDL then only moves its end), so it holds until
/// the title changes it, and ends by itself should this thread stop.
const RUMBLE_HOLD_MS: u32 = 2000;
const RUMBLE_RESEND: Duration = Duration::from_secs(1);
/// A trigger at least this far down (of 32767) counts as down in the edge
/// lines: half way, as XInput's 128 of 255.
const TRIGGER_DOWN: i16 = 16384;

const SDL_INIT_GAMEPAD: u32 = 0x2000;
const SDL_SENSOR_ACCEL: c_int = 1;
const SDL_SENSOR_GYRO: c_int = 2;
const SDL_EVENT_GAMEPAD_SENSOR_UPDATE: u32 = 0x659;
const SDL_GETEVENT: c_int = 2;
const SDL_EVENT_SIZE: usize = 128;
const SENSOR_EVENT_BATCH_SIZE: usize = 64;
const SENSOR_EVENT_MAX_BATCHES: usize = 4;
#[derive(Clone, Copy, Default)]
struct SensorSample {
    which: u32,
    gyro: Option<([f32; 3], u64)>,
    accelerometer: Option<([f32; 3], u64)>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GamepadSensorEvent {
    _type: u32,
    _reserved: u32,
    _timestamp: u64,
    which: u32,
    sensor: i32,
    data: [f32; 3],
    sensor_timestamp: u64,
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
union SdlEvent {
    sensor: GamepadSensorEvent,
    padding: [u8; SDL_EVENT_SIZE],
}

// Keep this FFI layout pinned to SDL3's public SDL_GamepadSensorEvent and
// SDL_Event ABI. A header/layout change must fail at compile time, not corrupt
// the polling thread's stack when SDL_PeepEvents writes its event array.
const _: [(); 48] = [(); std::mem::size_of::<GamepadSensorEvent>()];
const _: [(); SDL_EVENT_SIZE] = [(); std::mem::size_of::<SdlEvent>()];
const _: [(); 8] = [(); std::mem::align_of::<SdlEvent>()];
const SDL_GAMEPAD_BUTTON_RIGHT_PADDLE1: c_int = 16;
const SDL_GAMEPAD_BUTTON_LEFT_PADDLE1: c_int = 17;
const SDL_GAMEPAD_BUTTON_RIGHT_PADDLE2: c_int = 18;
const SDL_GAMEPAD_BUTTON_LEFT_PADDLE2: c_int = 19;
const SDL_GAMEPAD_BUTTON_TOUCHPAD: c_int = 20;
const SDL_GAMEPAD_BUTTON_MISC3: c_int = 22;
const SDL_GAMEPAD_BUTTON_MISC5: c_int = 24;
const SDL_GAMEPAD_BUTTON_MISC6: c_int = 25;
const SDL_GAMEPAD_BUTTON_MISC4: c_int = 23;

/// `SDL_GamepadButton` by position (south: Xbox A, PlayStation cross), and
/// our bit for it. Touchpad click (20) maps to `VIEW` alongside Back (4) for
/// ordinary SDL input. The opt-in Steam mapper consumes it as left-pad click.
/// Guide, paddles and other misc buttons are not given to the title.
const BUTTONS: [(c_int, u32); 15] = [
    (0, A), // south
    (1, B), // east
    (2, X), // west
    (3, Y), // north
    (4, VIEW),
    (6, MENU), // start
    (7, LEFT_STICK),
    (8, RIGHT_STICK),
    (9, LEFT_SHOULDER),
    (10, RIGHT_SHOULDER),
    (11, UP),
    (12, DOWN),
    (13, LEFT),
    (14, RIGHT),
    (20, VIEW), // touchpad click
];
/// `SDL_GamepadAxis`: left x and y, right x and y, left and right trigger.
const AXES: usize = 6;

/// SDL's hints for a process that is not SDL's app, set before it starts
/// (`SDL_hints.h`).
const HINTS: [(&CStr, &CStr); 3] = [
    // SDL would set the system timer to 1 ms for the process: the title's
    // timing would then differ with SDL3.dll there or not.
    (c"SDL_TIMER_RESOLUTION", c"0"),
    // SDL would turn SIGINT and SIGTERM into a quit event nobody here reads
    // (documented for POSIX; set wherever).
    (c"SDL_NO_SIGNAL_HANDLERS", c"1"),
    // The pads are read whatever window has focus, as XInput reads them;
    // focus is the layer's to judge (the keyboard's).
    (c"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", c"1"),
];

/// Hints that keep SDL away from Sony's pads (its HIDAPI drivers and its
/// gamepad list), so the layer's own HID reader (`playstation.rs`) owns them:
/// only that reader sends the title's adaptive-trigger effects, light bar and
/// PS5 rumble. SDL would otherwise read them first and the HID reader would
/// stand aside (larpcity/larp's docs: "Not with SDL3.dll").
const PS_TO_HID_HINTS: [(&CStr, &CStr); 3] = [
    (c"SDL_JOYSTICK_HIDAPI_PS4", c"0"),
    (c"SDL_JOYSTICK_HIDAPI_PS5", c"0"),
    (
        c"SDL_GAMECONTROLLER_IGNORE_DEVICES",
        c"0x054C/0x05C4,0x054C/0x09CC,0x054C/0x0BA0,0x054C/0x0CE6,0x054C/0x0DF2",
    ),
];

/// An explicit Native preference takes precedence over an inherited
/// LARP_DS_SDL=1. Otherwise keep SDL and disabled-reader overrides.
fn prefer_hid(mode: super::playstation::Mode, sdl_requested: bool) -> bool {
    use super::playstation::Mode;
    match mode {
        Mode::Native => true,
        Mode::Off => false,
        Mode::Auto | Mode::Both => !sdl_requested,
    }
}

fn ps_pads_to_hid() -> bool {
    prefer_hid(
        super::playstation::mode(),
        std::env::var("LARP_DS_SDL").is_ok_and(|v| v.trim() == "1"),
    )
}

type Gamepad = *mut c_void;
type HidDevice = *mut c_void;
type Export = unsafe extern "system" fn() -> isize;

const TRITON_HAPTIC_COMMAND_REPORT_ID: u8 = 0x82;
const TRITON_HAPTIC_COMMAND_REPORT_LEN: usize = 4;
const TRITON_TRIGGER_HAPTIC_REPORT_ID: u8 = 0x83;
const TRITON_TRIGGER_LEFT_GRIP_SIDE: u8 = 3;
const TRITON_TRIGGER_RIGHT_GRIP_SIDE: u8 = 4;
const TRITON_TRIGGER_TONE_HZ: u16 = 185;
const TRITON_TRIGGER_TONE_MS: u16 = 250;
const TRITON_TRIGGER_TONE_RENEW: Duration = Duration::from_millis(150);
const TRITON_TRIGGER_TONE_MIN_GAP: Duration = Duration::from_millis(30);

const SDL_VERSION_3_6_0: c_int = 3_006_000;

fn supports_short_triton_haptics(version: c_int, has_send_gamepad_effect: bool) -> bool {
    version >= SDL_VERSION_3_6_0 && has_send_gamepad_effect
}

/// The 0x82 command report uses zero-based trackpad indexes, not the 1/2
/// side mask used by other Triton messages (for example the feature report).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TritonTrackpadSide {
    Left,
    Right,
}

impl TritonTrackpadSide {
    const fn report_value(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }
}

fn encode_trackpad_haptic(
    side: TritonTrackpadSide,
    effect: super::steam::HapticEffect,
) -> [u8; TRITON_HAPTIC_COMMAND_REPORT_LEN] {
    [TRITON_HAPTIC_COMMAND_REPORT_ID, side.report_value(), effect.command, effect.gain_db as u8]
}

/// Triton's 0x83 tone report addresses the grip actuators with a different side
/// table from the trackpads: left grip=3, right grip=4. The tone is finite and
/// renewed while the game's corresponding trigger-rumble channel remains active.
fn trigger_haptic_gain_db(level: f32) -> Option<i8> {
    if !level.is_finite() || level <= 0.0 {
        return None;
    }
    let level = level.clamp(1.0 / 255.0, 1.0);
    Some((20.0 * level.log10()).round().clamp(-23.0, 0.0) as i8)
}

fn encode_trigger_haptic_report(side: u8, level: f32) -> Option<[u8; 10]> {
    if !matches!(side, TRITON_TRIGGER_LEFT_GRIP_SIDE | TRITON_TRIGGER_RIGHT_GRIP_SIDE) {
        return None;
    }
    let gain_db = trigger_haptic_gain_db(level)?;
    let frequency = TRITON_TRIGGER_TONE_HZ.to_le_bytes();
    let duration = TRITON_TRIGGER_TONE_MS.to_le_bytes();
    Some([
        TRITON_TRIGGER_HAPTIC_REPORT_ID,
        side,
        gain_db as u8,
        frequency[0],
        frequency[1],
        duration[0],
        duration[1],
        0,
        0,
        0,
    ])
}


/// Convert the effective DualSense trigger program to a Steam grip amplitude.
/// Native vibration (0x26) carries a ten-zone mask and packed 3-bit amplitudes;
/// resistance/weapon modes are deliberately not faked as vibration.
fn steam_trigger_level(effect: [u8; 11], fallback: f32) -> f32 {
    match effect[0] {
        0 => fallback,
        0x05 => 0.0,
        0x26 => {
            let active = u16::from_le_bytes([effect[1], effect[2]]);
            let packed = u32::from_le_bytes([effect[3], effect[4], effect[5], effect[6]]);
            let mut maximum = 0u8;
            for zone in 0..10 {
                if active & (1 << zone) != 0 {
                    let amplitude = (((packed >> (3 * zone)) & 7) as u8) + 1;
                    maximum = maximum.max(amplitude);
                }
            }
            f32::from(maximum) / 8.0
        }
        0x21 | 0x25 => {
            static WARNED: std::sync::atomic::AtomicBool =
                std::sync::atomic::AtomicBool::new(false);
            if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                tracing::warn!(
                    mode = effect[0],
                    "Steam Controller trigger haptics: native resistance effect is not representable as vibration; skipping"
                );
            }
            0.0
        }
        _ => fallback,
    }
}

fn trigger_haptic_due(previous: Option<(i8, Instant)>, gain_db: i8, now: Instant) -> bool {
    previous.is_none_or(|(last_gain, sent)| {
        let elapsed = now.saturating_duration_since(sent);
        elapsed >= TRITON_TRIGGER_TONE_RENEW
            || (last_gain != gain_db && elapsed >= TRITON_TRIGGER_TONE_MIN_GAP)
    })
}

fn encode_trackpad_effect_report(
    side: TritonTrackpadSide,
    effect: super::steam::HapticEffect,
    kind: super::steam::HapticReportKind,
    script_id: u8,
) -> Vec<u8> {
    let side_value = side.report_value();
    match kind {
        super::steam::HapticReportKind::Command => encode_trackpad_haptic(side, effect).to_vec(),
        super::steam::HapticReportKind::Pulse => {
            // 0x81 has its own side table: right=0, left=1.
            let pulse_side = match side { TritonTrackpadSide::Left => 1, TritonTrackpadSide::Right => 0 };
            let base_on_us: f32 = if effect.command == 0x02 { 1_800.0 } else { 650.0 };
            let gain_scale = 10.0_f32.powf(f32::from(effect.gain_db) / 20.0).clamp(0.05, 1.0);
            let on_us = (base_on_us * gain_scale).round() as u16;
            let mut report = vec![0x81, pulse_side];
            report.extend_from_slice(&on_us.to_le_bytes());
            report.extend_from_slice(&0u16.to_le_bytes());
            report.extend_from_slice(&1u16.to_le_bytes());
            report
        }
        super::steam::HapticReportKind::LfoTone => {
            let frequency: u16 = if effect.command == 0x02 { 135 } else { 190 };
            let duration_ms: u16 = if effect.command == 0x02 { 90 } else { 45 };
            let mut report = vec![0x83, side_value, effect.gain_db as u8];
            report.extend_from_slice(&frequency.to_le_bytes());
            report.extend_from_slice(&duration_ms.to_le_bytes());
            report.extend_from_slice(&0u16.to_le_bytes());
            report.push(0);
            report
        }
        super::steam::HapticReportKind::LogSweep => {
            let (start, end) = if effect.command == 0x02 { (110u16, 260u16) } else { (150u16, 320u16) };
            let mut report = vec![0x84, side_value, effect.gain_db as u8];
            report.extend_from_slice(&80u16.to_le_bytes());
            report.extend_from_slice(&start.to_le_bytes());
            report.extend_from_slice(&end.to_le_bytes());
            report
        }
        super::steam::HapticReportKind::Script => vec![0x85, side_value, script_id.clamp(1, 16), effect.gain_db as u8],
    }
}

/// Optional public SDL HIDAPI entry points used for a second, write-only-in-
/// practice handle. The gamepad handle remains owned by SDL's input driver.
#[derive(Clone, Copy)]
struct HidApi {
    get_joystick_path_for_id: unsafe extern "C" fn(u32) -> *const c_char,
    open_path: unsafe extern "C" fn(*const c_char) -> HidDevice,
    write: unsafe extern "C" fn(HidDevice, *const u8, usize) -> c_int,
    close: unsafe extern "C" fn(HidDevice),
}

/// The SDL functions used, with their signatures from SDL 3.4's headers.
macro_rules! api {
    ($($field:ident: $name:literal => $ty:ty,)*) => {
        struct Api {
            $($field: $ty,)*
            hid: Option<HidApi>,
            /// SDL 3.6.0+ routes short Triton haptic reports through its
            /// already-open HIDAPI device. Older SDL builds use the raw fallback.
            send_gamepad_effect: Option<unsafe extern "C" fn(Gamepad, *const c_void, c_int) -> bool>,
            gamepad_has_capsense: Option<unsafe extern "C" fn(Gamepad, c_int) -> bool>,
            get_gamepad_capsense: Option<unsafe extern "C" fn(Gamepad, c_int) -> bool>,
            short_haptic_reports: bool,
            trigger_click_buttons: bool,
        }

        impl Api {
            fn bind(find: impl Fn(&CStr) -> Result<Export, String>) -> Result<Api, String> {
                // Trackpad haptics are optional: an older or reduced SDL build
                // must not prevent ordinary gamepad input from starting.
                let hid = (|| -> Option<HidApi> {
                    Some(HidApi {
                        get_joystick_path_for_id: unsafe {
                            std::mem::transmute::<Export, unsafe extern "C" fn(u32) -> *const c_char>(
                                find(c"SDL_GetJoystickPathForID").ok()?
                            )
                        },
                        open_path: unsafe {
                            std::mem::transmute::<Export, unsafe extern "C" fn(*const c_char) -> HidDevice>(
                                find(c"SDL_hid_open_path").ok()?
                            )
                        },
                        write: unsafe {
                            std::mem::transmute::<Export, unsafe extern "C" fn(HidDevice, *const u8, usize) -> c_int>(
                                find(c"SDL_hid_write").ok()?
                            )
                        },
                        close: unsafe {
                            std::mem::transmute::<Export, unsafe extern "C" fn(HidDevice)>(
                                find(c"SDL_hid_close").ok()?
                            )
                        },
                    })
                })();
                let send_gamepad_effect = find(c"SDL_SendGamepadEffect").ok().map(|f| {
                    // SAFETY: SDL 3 declares SDL_SendGamepadEffect(Gamepad, const void *, int).
                    unsafe {
                        std::mem::transmute::<Export, unsafe extern "C" fn(Gamepad, *const c_void, c_int) -> bool>(f)
                    }
                });
                let gamepad_has_capsense = find(c"SDL_GamepadHasCapSense").ok().map(|f| {
                    // SAFETY: SDL 3.6.0 declares (SDL_Gamepad *, SDL_GamepadCapSenseType).
                    unsafe { std::mem::transmute::<Export, unsafe extern "C" fn(Gamepad, c_int) -> bool>(f) }
                });
                let get_gamepad_capsense = find(c"SDL_GetGamepadCapSense").ok().map(|f| {
                    // SAFETY: SDL 3.6.0 declares (SDL_Gamepad *, SDL_GamepadCapSenseType).
                    unsafe { std::mem::transmute::<Export, unsafe extern "C" fn(Gamepad, c_int) -> bool>(f) }
                });
                let version = {
                    let f = find(c"SDL_GetVersion")?;
                    // SAFETY: SDL_GetVersion returns SDL's encoded version integer.
                    unsafe { std::mem::transmute::<Export, unsafe extern "C" fn() -> c_int>(f)() }
                };
                let short_haptic_reports = supports_short_triton_haptics(version, send_gamepad_effect.is_some());
                Ok(Api {
                    $($field: {
                        let f = find($name)?;
                        // SAFETY: SDL's export of that name, of that signature.
                        unsafe { std::mem::transmute::<Export, $ty>(f) }
                    },)*
                    hid,
                    send_gamepad_effect,
                    gamepad_has_capsense,
                    get_gamepad_capsense,
                    short_haptic_reports,
                    trigger_click_buttons: version >= SDL_VERSION_3_6_0,
                })
            }
        }
    };
}

api! {
    get_version: c"SDL_GetVersion" => unsafe extern "C" fn() -> c_int,
    set_main_ready: c"SDL_SetMainReady" => unsafe extern "C" fn(),
    set_hint: c"SDL_SetHint" => unsafe extern "C" fn(*const c_char, *const c_char) -> bool,
    init: c"SDL_Init" => unsafe extern "C" fn(u32) -> bool,
    quit: c"SDL_Quit" => unsafe extern "C" fn(),
    get_error: c"SDL_GetError" => unsafe extern "C" fn() -> *const c_char,
    free: c"SDL_free" => unsafe extern "C" fn(*mut c_void),
    set_joystick_events_enabled: c"SDL_SetJoystickEventsEnabled" => unsafe extern "C" fn(bool),
    set_gamepad_events_enabled: c"SDL_SetGamepadEventsEnabled" => unsafe extern "C" fn(bool),
    set_event_enabled: c"SDL_SetEventEnabled" => unsafe extern "C" fn(u32, bool),
    peep_events: c"SDL_PeepEvents" => unsafe extern "C" fn(*mut SdlEvent, c_int, c_int, u32, u32) -> c_int,
    update_gamepads: c"SDL_UpdateGamepads" => unsafe extern "C" fn(),
    get_gamepads: c"SDL_GetGamepads" => unsafe extern "C" fn(*mut c_int) -> *mut u32,
    open_gamepad: c"SDL_OpenGamepad" => unsafe extern "C" fn(u32) -> Gamepad,
    close_gamepad: c"SDL_CloseGamepad" => unsafe extern "C" fn(Gamepad),
    gamepad_connected: c"SDL_GamepadConnected" => unsafe extern "C" fn(Gamepad) -> bool,
    get_gamepad_name: c"SDL_GetGamepadName" => unsafe extern "C" fn(Gamepad) -> *const c_char,
    get_gamepad_vendor_for_id: c"SDL_GetGamepadVendorForID" => unsafe extern "C" fn(u32) -> u16,
    get_gamepad_product_for_id: c"SDL_GetGamepadProductForID" => unsafe extern "C" fn(u32) -> u16,
    get_gamepad_button: c"SDL_GetGamepadButton" => unsafe extern "C" fn(Gamepad, c_int) -> bool,
    get_gamepad_axis: c"SDL_GetGamepadAxis" => unsafe extern "C" fn(Gamepad, c_int) -> i16,
    get_num_gamepad_touchpads: c"SDL_GetNumGamepadTouchpads" => unsafe extern "C" fn(Gamepad) -> c_int,
    get_gamepad_touchpad_finger: c"SDL_GetGamepadTouchpadFinger" => unsafe extern "C" fn(Gamepad, c_int, c_int, *mut bool, *mut f32, *mut f32, *mut f32) -> bool,
    gamepad_has_sensor: c"SDL_GamepadHasSensor" => unsafe extern "C" fn(Gamepad, c_int) -> bool,
    set_gamepad_sensor_enabled: c"SDL_SetGamepadSensorEnabled" => unsafe extern "C" fn(Gamepad, c_int, bool) -> bool,
    rumble_gamepad: c"SDL_RumbleGamepad" => unsafe extern "C" fn(Gamepad, u16, u16, u32) -> bool,
}

fn retain_latest_sensor_sample(samples: &mut [Option<SensorSample>; PADS], event: GamepadSensorEvent) {
    if event._type != SDL_EVENT_GAMEPAD_SENSOR_UPDATE
        || !matches!(event.sensor, SDL_SENSOR_ACCEL | SDL_SENSOR_GYRO)
        || event.sensor_timestamp == 0
        || !event.data.iter().all(|value| value.is_finite())
    { return; }
    let slot = samples.iter().position(|sample| sample.as_ref().is_some_and(|s| s.which == event.which))
        .or_else(|| samples.iter().position(Option::is_none));
    let Some(slot) = slot else { return };
    let sample = samples[slot].get_or_insert_with(|| SensorSample { which: event.which, ..Default::default() });
    let target = if event.sensor == SDL_SENSOR_GYRO { &mut sample.gyro } else { &mut sample.accelerometer };
    if target.is_none_or(|(_, ts)| event.sensor_timestamp > ts) {
        *target = Some((event.data, event.sensor_timestamp));
    }
}

impl Api {
    /// `SDL3.dll` from `LARP_SDL_PATH`'s folder or the executable's, and its
    /// path.
    fn load() -> Result<(Api, PathBuf), String> {
        let folder = match std::env::var_os("LARP_SDL_PATH").filter(|p| !p.is_empty()) {
            Some(folder) => PathBuf::from(folder),
            None => std::env::current_exe()
                .map_err(|e| format!("no SDL3.dll: the executable's folder is not known ({e})"))?
                .parent()
                .map(PathBuf::from)
                .unwrap_or_default(),
        };
        let path = folder.join("SDL3.dll");
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a terminated path.
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if module.is_null() {
            return Err(format!(
                "SDL3.dll not loaded from {} ({}; LARP_SDL_PATH names its folder)",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }
        let api = Api::bind(|name| {
            // SAFETY: a loaded module and a terminated name.
            unsafe { GetProcAddress(module, name.as_ptr().cast()) }
                .ok_or_else(|| format!("{} has no {}", path.display(), name.to_string_lossy()))
        })?;
        Ok((api, path))
    }

    /// SDL's message for the last error on this thread.
    fn error(&self) -> String {
        // SAFETY: SDL's own string, valid until its next call on this thread.
        unsafe { text((self.get_error)()) }
    }

    /// Open a second HIDAPI handle for the exact collection SDL assigned to
    /// this joystick. On Windows HIDAPI opens with shared read/write access,
    /// so this output handle does not take ownership of SDL's input stream.
    fn open_haptics(&self, id: u32) -> Option<HidDevice> {
        let hid = self.hid?;
        // SAFETY: SDL returns a borrowed path for this live joystick ID.
        let path = unsafe { (hid.get_joystick_path_for_id)(id) };
        if path.is_null() {
            return None;
        }
        // SAFETY: the path is the UTF-8 device path returned by SDL.
        let handle = unsafe { (hid.open_path)(path) };
        (!handle.is_null()).then_some(handle)
    }

    fn close_haptics(&self, handle: HidDevice) {
        if let Some(hid) = self.hid {
            // SAFETY: this is an open handle returned by SDL_hid_open_path.
            unsafe { (hid.close)(handle) };
        }
    }

    /// Sends one of the typed Triton output reports for a semantic pad event.
    fn write_trackpad_haptic(
        &self,
        gamepad: Gamepad,
        handle: Option<HidDevice>,
        side: TritonTrackpadSide,
        effect: super::steam::HapticEffect,
        kind: super::steam::HapticReportKind,
        script_id: u8,
    ) -> Result<usize, c_int> {
        let report = encode_trackpad_effect_report(side, effect, kind, script_id);
        if self.short_haptic_reports {
            let Some(send) = self.send_gamepad_effect else { return Err(-1) };
            // SAFETY: the live gamepad belongs to this SDL-owning thread and
            // the report is a bounded, typed Triton output payload.
            return if unsafe { send(gamepad, report.as_ptr().cast(), report.len() as c_int) } {
                Ok(report.len())
            } else {
                Err(-1)
            };
        }
        let (Some(hid), Some(handle)) = (self.hid, handle) else { return Err(-1) };
        // SAFETY: an open HIDAPI handle and a fixed, typed report buffer.
        let written = unsafe { (hid.write)(handle, report.as_ptr(), report.len()) };
        if hid_write_succeeded(written, report.len()) { Ok(written as usize) } else { Err(written) }
    }

    /// Reads one finger from one of Triton's two SDL touchpads.
    fn touchpad(&self, gamepad: Gamepad, index: c_int) -> super::steam::Touch {
        // SAFETY: all SDL access is confined to this thread and the pad is open.
        if unsafe { (self.get_num_gamepad_touchpads)(gamepad) } <= index {
            return super::steam::Touch::default();
        }
        let (mut down, mut x, mut y, mut pressure) = (false, 0.5, 0.5, 0.0);
        // SAFETY: pointers refer to writable locals and finger zero is queried on an open pad.
        let ok = unsafe {
            (self.get_gamepad_touchpad_finger)(
                gamepad, index, 0, &mut down, &mut x, &mut y, &mut pressure,
            )
        };
        if !ok || !x.is_finite() || !y.is_finite() || !pressure.is_finite() {
            return super::steam::Touch::default();
        }
        super::steam::Touch {
            down,
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
        }
    }

    /// Reads the newest gyro and accelerometer samples per SDL joystick instance.
    /// Only the sensor update event type is enabled on this private SDL thread,
    /// so consuming it cannot steal button/window events from another client.
    fn sensor_samples(&self) -> [Option<SensorSample>; PADS] {
        let mut events = [SdlEvent { padding: [0; SDL_EVENT_SIZE] }; SENSOR_EVENT_BATCH_SIZE];
        let mut samples: [Option<SensorSample>; PADS] = [None; PADS];

        // Drain a bounded number of full batches: a burst must not leave the
        // mapper using an old sample, but event backlog must not stall polling.
        for _ in 0..SENSOR_EVENT_MAX_BATCHES {
            // SAFETY: PeepEvents writes at most SENSOR_EVENT_BATCH_SIZE complete
            // SDL_Event unions into this array. The SDL queue is read only by
            // the SDL-owning polling thread and only this event type is enabled.
            let count = unsafe {
                (self.peep_events)(
                    events.as_mut_ptr(),
                    events.len() as c_int,
                    SDL_GETEVENT,
                    SDL_EVENT_GAMEPAD_SENSOR_UPDATE,
                    SDL_EVENT_GAMEPAD_SENSOR_UPDATE,
                )
            };
            if count <= 0 {
                break;
            }
            let count = (count as usize).min(events.len());
            for event in events.iter().take(count) {
                // SAFETY: the requested event range contains only sensor updates;
                // compile-time assertions above pin the SDL event ABI.
                let event = unsafe { event.sensor };
                retain_latest_sensor_sample(&mut samples, event);
            }
            if count < events.len() {
                break;
            }
        }
        samples
    }

    /// Read a Triton capacitive sensor. SDL 3.6 uses the explicit Capsense API;
    /// SDL 3.4 maps these inputs to MISC3..MISC6 buttons.
    fn capsense(&self, gamepad: Gamepad, kind: c_int, fallback_button: c_int) -> bool {
        if self.trigger_click_buttons {
            if let (Some(has), Some(get)) = (self.gamepad_has_capsense, self.get_gamepad_capsense) {
                // SAFETY: the live gamepad belongs to this SDL-owning thread.
                return unsafe { has(gamepad, kind) && get(gamepad, kind) };
            }
            // MISC3/MISC4 become trigger-click buttons in SDL 3.6.
            return false;
        }
        unsafe { (self.get_gamepad_button)(gamepad, fallback_button) }
    }

    /// The current extended state of an opened Steam Controller.
    fn steam_input(
        &self,
        gamepad: Gamepad,
        gyro: Option<([f32; 3], u64)>,
        accelerometer: Option<([f32; 3], u64)>,
    ) -> super::steam::Input {
        const CAPSENSE_LEFT_STICK: c_int = 0;
        const CAPSENSE_RIGHT_STICK: c_int = 1;
        const CAPSENSE_LEFT_GRIP: c_int = 2;
        const CAPSENSE_RIGHT_GRIP: c_int = 3;
        let left = self.touchpad(gamepad, 0);
        let right = self.touchpad(gamepad, 1);
        let (gyro_data, gyro_timestamp_ns, gyro_valid) = gyro
            .map(|(data, timestamp)| (data, timestamp, true)).unwrap_or(([0.0; 3], 0, false));
        let (accel_data, accel_timestamp_ns, accelerometer_valid) = accelerometer
            .map(|(data, timestamp)| (data, timestamp, true)).unwrap_or(([0.0; 3], 0, false));
        let button = |index| unsafe { (self.get_gamepad_button)(gamepad, index) };
        super::steam::Input {
            left,
            right,
            left_click: button(SDL_GAMEPAD_BUTTON_TOUCHPAD),
            left_stick_touch: self.capsense(gamepad, CAPSENSE_LEFT_STICK, SDL_GAMEPAD_BUTTON_MISC3),
            right_stick_touch: self.capsense(gamepad, CAPSENSE_RIGHT_STICK, SDL_GAMEPAD_BUTTON_MISC4),
            left_grip_touch: self.capsense(gamepad, CAPSENSE_LEFT_GRIP, SDL_GAMEPAD_BUTTON_MISC6),
            right_grip_touch: self.capsense(gamepad, CAPSENSE_RIGHT_GRIP, SDL_GAMEPAD_BUTTON_MISC5),
            gyro: gyro_data,
            gyro_valid,
            gyro_timestamp_ns,
            accelerometer: accel_data,
            accelerometer_valid,
            accelerometer_timestamp_ns: accel_timestamp_ns,
            paddles: [
                button(SDL_GAMEPAD_BUTTON_LEFT_PADDLE1),
                button(SDL_GAMEPAD_BUTTON_LEFT_PADDLE2),
                button(SDL_GAMEPAD_BUTTON_RIGHT_PADDLE1),
                button(SDL_GAMEPAD_BUTTON_RIGHT_PADDLE2),
            ],
        }
    }

    /// The pads SDL lists now, in the order they connected; `None` when SDL
    /// fails to say.
    fn gamepads(&self) -> Option<Vec<u32>> {
        let mut count = 0;
        // SAFETY: room for the count.
        let list = unsafe { (self.get_gamepads)(&mut count) };
        if list.is_null() {
            return None;
        }
        // SAFETY: SDL's array of `count` ids, freed with SDL_free.
        let ids = unsafe { std::slice::from_raw_parts(list, count.max(0) as usize) }.to_vec();
        // SAFETY: as above.
        unsafe { (self.free)(list.cast()) };
        Some(ids)
    }
}

fn hid_write_succeeded(written: c_int, requested: usize) -> bool {
    written >= 0 && (written as usize) >= requested
}

#[cfg(test)]
mod haptic_transport_tests {
    use super::*;

    #[test]
    fn windows_hidapi_padded_output_report_counts_as_success() {
        assert!(hid_write_succeeded(4, 4));
        assert!(hid_write_succeeded(10, 4));
        assert!(!hid_write_succeeded(3, 4));
        assert!(!hid_write_succeeded(0, 4));
        assert!(!hid_write_succeeded(-1, 4));
    }

    #[test]
    fn command_report_uses_zero_based_trackpad_indexes() {
        use super::super::steam::HapticEffect;

        assert_eq!(
            encode_trackpad_haptic(
                TritonTrackpadSide::Left,
                HapticEffect { command: 0x01, gain_db: -3 },
            ),
            [0x82, 0x00, 0x01, 0xFD],
        );
        assert_eq!(
            encode_trackpad_haptic(
                TritonTrackpadSide::Right,
                HapticEffect { command: 0x02, gain_db: -14 },
            ),
            [0x82, 0x01, 0x02, 0xF2],
        );
    }
}

/// A C string of SDL's, or "" for none.
///
/// # Safety
/// `s` is null or a terminated string.
unsafe fn text(s: *const c_char) -> String {
    if s.is_null() {
        String::new()
    } else {
        // SAFETY: the caller's.
        unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
    }
}

fn is_playstation_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("dualsense")
        || lower.contains("dualshock")
        || lower.contains("playstation")
        || lower.contains("ps5")
        || lower.contains("ps4")
        || lower.contains("sony")
}

/// A slot's pad as the poll reads it.
#[derive(Clone, Copy)]
struct Snapshot {
    id: u32,
    state: PadState,
    /// What is down, in [`Packets`]' layout.
    down: u32,
    /// The changes of the slot's state the thread has seen.
    changes: u32,
    /// Whether this pad is a PlayStation controller (DualSense / DualShock 4).
    is_playstation: bool,
}

/// Between the thread and the source.
struct Shared {
    pads: Mutex<[Option<Snapshot>; PADS]>,
    /// The motor speeds the title asked for last per slot (low, high) that
    /// the thread has not sent yet.
    rumble: Mutex<[Option<Motors>; PADS]>,
}

/// The source: SDL's pads, the keyboard as with XInput.
pub(super) struct Sdl {
    shared: Arc<Shared>,
    packets: Packets,
}

impl Source for Sdl {
    fn pad(&mut self, slot: usize) -> Option<(PadState, u32)> {
        let Some(pad) = lock(&self.shared.pads)[slot] else {
            self.packets.gone(slot);
            return None;
        };
        self.packets.read(slot, pad.changes, pad.down);
        Some((pad.state, pad.id))
    }

    fn pad_is_playstation(&self, slot: usize) -> bool {
        lock(&self.shared.pads)[slot].is_some_and(|p| p.is_playstation)
    }

    fn keys(&mut self) -> Vec<KeyState> {
        host::keys()
    }

    /// Leaves the speeds for the thread, which owns SDL.
    fn rumbler(&self) -> Rumbler {
        let shared = self.shared.clone();
        Box::new(move |slot, request| lock(&shared.rumble)[slot] = Some(request))
    }
}

/// Starts SDL on a thread of its own and, once its gamepads run and the pads
/// there are open, the source over them; why not, when it does not start.
pub(super) fn start() -> Result<Box<dyn Source>, String> {
    let shared = Arc::new(Shared {
        pads: Mutex::new([None; PADS]),
        rumble: Mutex::new([None; PADS]),
    });
    // Unbuffered: a thread that starts after the wait gave up finds no one
    // to tell, and stops SDL.
    let (ready, started) = std::sync::mpsc::sync_channel(0);
    let theirs = shared.clone();
    std::thread::spawn(move || {
        larp_tracy::thread_name("gameinput: sdl");
        run(ready, &theirs);
    });
    match started.recv_timeout(START_WAIT) {
        Ok(Ok(what)) => {
            tracing::info!("host pads: from {what}");
            Ok(Box::new(Sdl {
                shared,
                packets: Packets::default(),
            }))
        }
        Ok(Err(why)) => Err(why),
        Err(RecvTimeoutError::Timeout) => Err(format!(
            "SDL's gamepads did not start within {} s",
            START_WAIT.as_secs()
        )),
        Err(RecvTimeoutError::Disconnected) => Err("SDL's thread ended before SDL started".into()),
    }
}

/// SDL loaded, its hints set and its gamepads started.
fn sdl() -> Result<(Api, String), String> {
    let (api, path) = Api::load()?;
    // SAFETY: SDL's functions, called on the one thread that calls SDL, with
    // terminated strings.
    unsafe {
        // SDL_Init refuses a process whose entry point is not SDL's without it.
        (api.set_main_ready)();
        for (name, value) in HINTS {
            (api.set_hint)(name.as_ptr(), value.as_ptr());
        }
        if ps_pads_to_hid() {
            for (name, value) in PS_TO_HID_HINTS {
                (api.set_hint)(name.as_ptr(), value.as_ptr());
            }
            tracing::info!("host pads: PlayStation pads left to the HID reader (adaptive triggers, light bar, rumble). LARP_DS_SDL=1 selects SDL in Auto or Both mode only");
        }
        if !(api.init)(SDL_INIT_GAMEPAD) {
            let why = api.error();
            (api.quit)();
            return Err(format!("SDL's gamepads did not start: {why}"));
        }
        // Read pad state directly; only the timestamped gyro event type is enabled.
        (api.set_joystick_events_enabled)(false);
        (api.set_gamepad_events_enabled)(false);
        // Keep only timestamped sensor updates; unrelated SDL events remain
        // disabled so this private polling thread cannot accumulate input events.
        (api.set_event_enabled)(SDL_EVENT_GAMEPAD_SENSOR_UPDATE, true);
    }
    // SAFETY: as above.
    let version = unsafe { (api.get_version)() };
    let what = format!(
        "SDL {}.{}.{} ({})",
        version / 1_000_000,
        version / 1000 % 1000,
        version % 1000,
        path.display()
    );
    Ok((api, what))
}

/// A pad SDL opened, in a slot.
struct Pad {
    id: u32,
    gamepad: Gamepad,
    name: String,
    raw: Raw,
    state: PadState,
    steam: Option<SteamPad>,
    /// The speeds being held, and when they were last sent.
    rumble: Option<(Motors, Instant)>,
    /// Separate HID output handle for trackpad, trigger and optional PCM haptics.
    haptics: Option<HidDevice>,
    /// Suppress repeated warnings until a trackpad output write succeeds again.
    haptics_write_warned: bool,
    trigger_haptics: Option<TritonTriggerHaptics>,
    /// Trigger tone reports have their own warning state and retry cadence.
    trigger_haptics_write_warned: bool,
}

struct SteamPad {
    processor: super::steam::Processor,
    settings: super::steam::Settings,
    gyro_enabled: bool,
    accelerometer_enabled: bool,
    pcm: Option<TritonPcmState>,
}

#[derive(Clone, Copy)]
enum TritonPcmPhase {
    Disarmed,
    WaitingToArm(Instant),
    Armed,
    Backoff(Instant),
}

/// Optional GameInput L2/R2 to grip-tone route for Triton.
#[derive(Default)]
struct TritonTriggerHaptics {
    /// Last attempted gain and timestamp per grip side.
    last_sent: [Option<(i8, Instant)>; 2],
}

impl TritonTriggerHaptics {
    fn tick(
        &mut self,
        hid: Option<HidApi>,
        handle: Option<HidDevice>,
        levels: [f32; 2],
        slot: usize,
        warned: &mut bool,
    ) {
        let (Some(hid), Some(handle)) = (hid, handle) else { return };
        let now = Instant::now();
        for (index, (side, level)) in [
            (TRITON_TRIGGER_LEFT_GRIP_SIDE, levels[0]),
            (TRITON_TRIGGER_RIGHT_GRIP_SIDE, levels[1]),
        ].into_iter().enumerate() {
            let Some(report) = encode_trigger_haptic_report(side, level) else {
                // A zero channel stops renewal. The firmware's finite tone expires
                // by itself, bounding the release tail to TRITON_TRIGGER_TONE_MS.
                self.last_sent[index] = None;
                continue;
            };
            let gain_db = report[2] as i8;
            if !trigger_haptic_due(self.last_sent[index], gain_db, now) {
                continue;
            }
            // SAFETY: this SDL thread owns the separate HIDAPI output handle and
            // the ten-byte 0x83 tone report is a fixed, typed Triton payload.
            let written = unsafe { (hid.write)(handle, report.as_ptr(), report.len()) };
            self.last_sent[index] = Some((gain_db, now));
            if hid_write_succeeded(written, report.len()) {
                if *warned {
                    tracing::info!(slot, "Steam Controller trigger haptic HID writes resumed");
                    *warned = false;
                }
            } else if !*warned {
                tracing::warn!(
                    slot,
                    side,
                    gain_db,
                    written,
                    "Steam Controller trigger haptic HID write failed; it will retry while the channel remains active"
                );
                *warned = true;
            }
        }
    }
}

/// Experimental DualSense PadHaptics -> Triton internal-motor PCM sink.
/// USB uses 8 kHz signed 16-bit; the Puck uses 8 kHz G.711 mu-law.
const TRITON_PCM_DECIMATION: usize = 6;
const TRITON_PCM_FIR: [f32; 48] = [-0.0009312890, -0.0006610567, -0.0002046823, 0.0005364452, 0.0015980219, 0.0028605729, 0.0039970062, 0.0044965334, 0.0037802087, 0.0013929368, -0.0027736785, -0.0082938323, -0.0141242653, -0.0186758636, -0.0200543343, -0.0164383708, -0.0065207665, 0.0100896409, 0.0326103120, 0.0590521832, 0.0864445134, 0.1112904032, 0.1301689312, 0.1403604305, 0.1403604305, 0.1301689312, 0.1112904032, 0.0864445134, 0.0590521832, 0.0326103120, 0.0100896409, -0.0065207665, -0.0164383708, -0.0200543343, -0.0186758636, -0.0141242653, -0.0082938323, -0.0027736785, 0.0013929368, 0.0037802087, 0.0044965334, 0.0039970062, 0.0028605729, 0.0015980219, 0.0005364452, -0.0002046823, -0.0006610567, -0.0009312890];

fn steam_pcm_gain() -> f32 {
    let db = std::env::var("LARP_STEAM_PCM_GAIN_DB")
        .ok()
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(6.0)
        .clamp(-12.0, 18.0);
    10.0f32.powf(db / 20.0)
}

fn soft_clip_pcm(sample: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    let magnitude = sample.abs();
    if magnitude <= 0.85 {
        return sample;
    }
    let shaped = 0.85 + 0.15 * ((magnitude - 0.85) / 0.15).tanh();
    sample.signum() * shaped.min(1.0)
}

struct TritonPcmState {
    mode: u8,
    frames_per_packet: usize,
    packet_period: Duration,
    history: [[f32; 2]; 48],
    history_index: usize,
    input_count: usize,
    gain: f32,
    pending: VecDeque<[i16; 2]>,
    phase: TritonPcmPhase,
    last_content: Option<Instant>,
    last_packet: Instant,
}

impl TritonPcmState {
    fn new(puck: bool) -> Self {
        Self {
            mode: if puck { 8 } else { 0 },
            frames_per_packet: if puck { 31 } else { 15 },
            packet_period: if puck { Duration::from_micros(3_875) } else { Duration::from_micros(1_875) },
            history: [[0.0; 2]; 48],
            history_index: 0,
            input_count: 0,
            gain: steam_pcm_gain(),
            pending: VecDeque::with_capacity(320),
            phase: TritonPcmPhase::Disarmed,
            last_content: None,
            last_packet: Instant::now(),
        }
    }

    fn ingest(&mut self, frames: &[[f32; 2]]) {
        let now = Instant::now();
        for frame in frames {
            self.history[self.history_index] = [
                if frame[0].is_finite() { frame[0] } else { 0.0 },
                if frame[1].is_finite() { frame[1] } else { 0.0 },
            ];
            self.history_index = (self.history_index + 1) % TRITON_PCM_FIR.len();
            self.input_count += 1;
            if self.input_count < TRITON_PCM_DECIMATION {
                continue;
            }
            self.input_count = 0;
            let mut filtered = [0.0f32; 2];
            for (tap, coefficient) in TRITON_PCM_FIR.iter().enumerate() {
                let index = (self.history_index + TRITON_PCM_FIR.len() - 1 - tap)
                    % TRITON_PCM_FIR.len();
                filtered[0] += self.history[index][0] * coefficient;
                filtered[1] += self.history[index][1] * coefficient;
            }
            let left = soft_clip_pcm(filtered[0] * self.gain);
            let right = soft_clip_pcm(filtered[1] * self.gain);
            if left.abs().max(right.abs()) > 0.001 {
                self.last_content = Some(now);
            }
            if self.pending.len() >= 320 {
                self.pending.pop_front();
            }
            self.pending.push_back([
                (left * 32767.0).round() as i16,
                (right * 32767.0).round() as i16,
            ]);
        }
    }

    fn reset_filter(&mut self) {
        self.history = [[0.0; 2]; 48];
        self.history_index = 0;
        self.input_count = 0;
    }

    fn config_report(&self, operation: u8) -> [u8; 4] {
        [0x86, operation, 2, if operation == 2 { self.mode } else { 0 }]
    }

    fn write_config(&self, hid: HidApi, handle: HidDevice, operation: u8) -> bool {
        // Output report 0x86: byte 2 selects INT_BOTH (both grip actuators).
        let report = self.config_report(operation);
        // SAFETY: the raw HID handle is owned by this SDL thread; report is a
        // four-byte output-only Triton stream configuration.
        let written = unsafe { (hid.write)(handle, report.as_ptr(), report.len()) };
        hid_write_succeeded(written, report.len())
    }

    fn packet(&mut self) -> [u8; 64] {
        let mut report = [0u8; 64];
        report[0] = 0x88;
        if self.mode == 0 {
            report[1] = 30;
            for index in 0..self.frames_per_packet {
                let frame = self.pending.pop_front().unwrap_or([0, 0]);
                let left = frame[0].to_le_bytes();
                let right = frame[1].to_le_bytes();
                let offset = 2 + index * 2;
                report[offset..offset + 2].copy_from_slice(&left);
                let right_offset = 33 + index * 2;
                report[right_offset..right_offset + 2].copy_from_slice(&right);
            }
        } else {
            report[1] = 31;
            for index in 0..self.frames_per_packet {
                let frame = self.pending.pop_front().unwrap_or([0, 0]);
                report[2 + index] = linear_to_mulaw(frame[0]);
                report[33 + index] = linear_to_mulaw(frame[1]);
            }
        }
        report
    }

    fn tick(&mut self, hid: Option<HidApi>, handle: Option<HidDevice>) {
        let (Some(hid), Some(handle)) = (hid, handle) else { return };
        const HANGOVER: Duration = Duration::from_secs(2);
        const ARM_DELAY: Duration = Duration::from_millis(10);
        const RETRY_DELAY: Duration = Duration::from_millis(250);
        let now = Instant::now();
        let recent = self.last_content.is_some_and(|last| now.saturating_duration_since(last) < HANGOVER);
        match self.phase {
            TritonPcmPhase::Disarmed if recent => {
                if self.write_config(hid, handle, 1) {
                    self.phase = TritonPcmPhase::WaitingToArm(now + ARM_DELAY);
                } else {
                    self.phase = TritonPcmPhase::Backoff(now + RETRY_DELAY);
                    tracing::warn!("Steam Controller PCM: failed to stop a previous stream before arming");
                }
            }
            TritonPcmPhase::WaitingToArm(at) if now >= at => {
                if recent && self.write_config(hid, handle, 2) {
                    self.phase = TritonPcmPhase::Armed;
                    self.last_packet = now;
                    tracing::info!(mode = self.mode, "Steam Controller PCM stream armed");
                } else {
                    self.phase = TritonPcmPhase::Backoff(now + RETRY_DELAY);
                    tracing::warn!("Steam Controller PCM: stream configuration failed");
                }
            }
            TritonPcmPhase::WaitingToArm(_) => {}
            TritonPcmPhase::Backoff(at) if now >= at && recent => {
                self.phase = TritonPcmPhase::Disarmed;
            }
            TritonPcmPhase::Backoff(at) if now >= at => {
                self.phase = TritonPcmPhase::Disarmed;
            }
            TritonPcmPhase::Backoff(_) => {}
            TritonPcmPhase::Armed if !recent => {
                let _ = self.write_config(hid, handle, 1);
                self.phase = TritonPcmPhase::Disarmed;
                self.pending.clear();
                self.reset_filter();
                tracing::info!("Steam Controller PCM stream disarmed after idle hangover");
            }
            TritonPcmPhase::Armed => {
                // Use a monotonic fixed-rate pacer. Do not read 0x44 from this
                // second HID handle: doing so can consume controller input
                // reports that SDL is reading on its own handle. The reverse-
                // engineered status report is not required for the 0x88 stream.
                // Submit at most one packet per 1 ms SDL tick to avoid bursts.
                if now.saturating_duration_since(self.last_packet) >= self.packet_period {
                    let report = self.packet();
                    // SAFETY: the handle and fixed-size 0x88 report belong to this SDL thread.
                    let written = unsafe { (hid.write)(handle, report.as_ptr(), report.len()) };
                    if !hid_write_succeeded(written, report.len()) {
                        let _ = self.write_config(hid, handle, 1);
                        self.phase = TritonPcmPhase::Backoff(now + RETRY_DELAY);
                        self.pending.clear();
                        self.reset_filter();
                        tracing::warn!(written, "Steam Controller PCM: HID output failed; stream stopped");
                    } else {
                        // Anchor the next interval to this send attempt. If
                        // the thread was delayed, do not burst through old deadlines.
                        self.last_packet = now;
                    }
                }
            }
            TritonPcmPhase::Disarmed => {}
        }
    }

    fn stop(&mut self, hid: Option<HidApi>, handle: Option<HidDevice>) {
        if matches!(self.phase, TritonPcmPhase::Armed | TritonPcmPhase::WaitingToArm(_)) {
            if let (Some(hid), Some(handle)) = (hid, handle) {
                let _ = self.write_config(hid, handle, 1);
            }
        }
        self.phase = TritonPcmPhase::Disarmed;
        self.pending.clear();
        self.reset_filter();
        self.last_content = None;
    }
}

fn linear_to_mulaw(sample: i16) -> u8 {
    const BIAS: i32 = 0x84;
    const CLIP: i32 = 32_635;
    const SEGMENT_ENDS: [i32; 8] = [0xFF, 0x1FF, 0x3FF, 0x7FF, 0xFFF, 0x1FFF, 0x3FFF, 0x7FFF];
    let value = i32::from(sample);
    let sign = if value < 0 { 0x80 } else { 0 };
    let magnitude = value.abs().min(CLIP) + BIAS;
    let segment = SEGMENT_ENDS.iter().position(|end| magnitude <= *end).unwrap_or(7);
    let mantissa = (magnitude >> (segment + 3)) & 0x0F;
    !(sign | ((segment as i32) << 4) | mantissa) as u8
}

/// A pad's state as SDL gives it: our button bits, the axes.
#[derive(Clone, Copy, Default, PartialEq)]
struct Raw {
    buttons: u32,
    axes: [i16; AXES],
}

fn buttons_from(mut pressed: impl FnMut(c_int) -> bool) -> u32 {
    BUTTONS
        .iter()
        .filter(|&&(button, _)| pressed(button))
        .fold(0, |all, (_, bit)| all | bit)
}

fn state_down(state: PadState) -> u32 {
    u32::from(host::xinput_buttons(state.buttons))
        | u32::from(state.left_trigger >= 0.5) << 16
        | u32::from(state.right_trigger >= 0.5) << 17
}

fn raw_button_is_forwarded(button: c_int, steam_mapper_enabled: bool) -> bool {
    button != SDL_GAMEPAD_BUTTON_TOUCHPAD || !steam_mapper_enabled
}

impl Raw {
    fn read(api: &Api, gamepad: Gamepad, steam_mapper_enabled: bool) -> Raw {
        // SAFETY: an open gamepad and SDL's button and axis numbers. With the
        // opt-in Steam mapper enabled, TOUCHPAD (20) is consumed separately as
        // left-pad click; otherwise it retains its ordinary VIEW mapping.
        unsafe {
            Raw {
                buttons: buttons_from(|button| {
                    raw_button_is_forwarded(button, steam_mapper_enabled)
                        && (api.get_gamepad_button)(gamepad, button)
                }),
                axes: {
                    let mut axes = std::array::from_fn(|axis| (api.get_gamepad_axis)(gamepad, axis as c_int));
                    // SDL 3.6.0 maps Triton's digital trigger clicks to MISC3/4.
                    // Preserve them for the title as a fully pressed trigger,
                    // while 3.4.x continues to use the analog axes unchanged.
                    if steam_mapper_enabled && api.trigger_click_buttons {
                        if (api.get_gamepad_button)(gamepad, SDL_GAMEPAD_BUTTON_MISC3) {
                            axes[4] = i16::MAX;
                        }
                        if (api.get_gamepad_button)(gamepad, SDL_GAMEPAD_BUTTON_MISC4) {
                            axes[5] = i16::MAX;
                        }
                    }
                    axes
                },
            }
        }
    }

    /// Raw values, no dead zone, as XInput's (`host::convert`): sticks -1
    /// to 1 with up positive (SDL's y is positive down), triggers 0 to 1.
    fn state(&self) -> PadState {
        let [
            left_x,
            left_y,
            right_x,
            right_y,
            left_trigger,
            right_trigger,
        ] = self.axes.map(f32::from);
        let stick = |v: f32| (v / 32767.0).clamp(-1.0, 1.0);
        let trigger = |v: f32| (v / 32767.0).clamp(0.0, 1.0);
        PadState {
            buttons: self.buttons,
            left_trigger: trigger(left_trigger),
            right_trigger: trigger(right_trigger),
            left_x: stick(left_x),
            left_y: stick(-left_y),
            right_x: stick(right_x),
            right_y: stick(-right_y),
        }
    }

    /// What is down, in [`Packets`]' layout: XInput's button bits, the
    /// triggers past half way above them.
    fn down(&self) -> u32 {
        u32::from(host::xinput_buttons(self.buttons))
            | u32::from(self.axes[4] >= TRIGGER_DOWN) << 16
            | u32::from(self.axes[5] >= TRIGGER_DOWN) << 17
    }
}

/// What the thread keeps across ticks.
struct Thread<'a> {
    api: Api,
    shared: &'a Shared,
    pads: [Option<Pad>; PADS],
    /// Per slot, the changes of its state seen, a pad coming counting as
    /// one: it only rises, whichever pad is in the slot.
    changes: [u32; PADS],
    /// Pads SDL did not open, not tried again while it lists them.
    refused: Vec<u32>,
    /// SDL refused a rumble (said once).
    rumble_refused: bool,
    steam_settings: super::steam::Settings,
}

/// The thread that owns SDL: starts it, tells `ready` how it went, then
/// ticks for as long as the process runs.
fn run(ready: SyncSender<Result<String, String>>, shared: &Shared) {
    let (api, what) = match sdl() {
        Ok(started) => started,
        Err(why) => {
            let _ = ready.send(Err(why));
            return;
        }
    };
    let mut thread = Thread {
        api,
        shared,
        pads: [const { None }; PADS],
        changes: [0; PADS],
        refused: Vec::new(),
        rumble_refused: false,
        steam_settings: super::steam::Settings::from_env(),
    };
    // The first poll sees the pads there are.
    thread.tick();
    if ready.send(Ok(what)).is_err() {
        thread.stop();
        return;
    }
    loop {
        std::thread::sleep(TICK);
        thread.tick();
    }
}

impl Thread<'_> {
    fn tick(&mut self) {
        pump();
        // SAFETY: SDL's call, on its thread.
        unsafe { (self.api.update_gamepads)() };
        self.plug();
        self.read();
        self.rumble();
        self.trigger_haptics();
        self.pcm();
    }

    /// Closes the pads that went, opens those that came.
    fn plug(&mut self) {
        let Some(listed) = self.api.gamepads() else {
            return;
        };
        for slot in 0..PADS {
            let Some(pad) = &self.pads[slot] else {
                continue;
            };
            // SAFETY: an open gamepad.
            if listed.contains(&pad.id) && unsafe { (self.api.gamepad_connected)(pad.gamepad) } {
                continue;
            }
            tracing::info!(slot, "host pads: disconnected: {}", pad.name);
            let mut pad = self.pads[slot].take().expect("checked above");
            if let Some(steam) = pad.steam.as_mut() {
                if let Some(pcm) = steam.pcm.as_mut() {
                    pcm.stop(self.api.hid, pad.haptics);
                }
            }
            if let Some(handle) = pad.haptics {
                self.api.close_haptics(handle);
            }
            // SAFETY: an open gamepad, closed once.
            unsafe { (self.api.close_gamepad)(pad.gamepad) };
            lock(&self.shared.pads)[slot] = None;
        }
        self.refused.retain(|id| listed.contains(id));
        for id in listed {
            if self.refused.contains(&id) || self.pads.iter().flatten().any(|p| p.id == id) {
                continue;
            }
            let Some(slot) = self.pads.iter().position(Option::is_none) else {
                return;
            };
            // SAFETY: an id SDL listed.
            let gamepad = unsafe { (self.api.open_gamepad)(id) };
            if gamepad.is_null() {
                tracing::warn!(
                    id,
                    "host pads: SDL did not open a pad, it is left out: {}",
                    self.api.error()
                );
                self.refused.push(id);
                continue;
            }
            // SAFETY: an open gamepad; its name or null.
            let name = unsafe { text((self.api.get_gamepad_name)(gamepad)) };
            let is_playstation = is_playstation_name(&name);
            // SDL's public VID/PID API is stable since SDL 3.2. Identify Triton
            // by hardware IDs, never by its localized/display name.
            let vendor = unsafe { (self.api.get_gamepad_vendor_for_id)(id) };
            let product = unsafe { (self.api.get_gamepad_product_for_id)(id) };
            let is_steam = super::steam::is_device(vendor, product);
            tracing::info!(slot, is_playstation, is_steam, vendor = format_args!("{vendor:#06x}"), product = format_args!("{product:#06x}"), "host pads: connected: {name}");
            let steam_mapper_enabled = is_steam && self.steam_settings.enabled;
            let raw = Raw::read(&self.api, gamepad, steam_mapper_enabled);
            let state = raw.state();
            let haptics = if is_steam
                && ((self.steam_settings.haptics_enabled() && !self.api.short_haptic_reports)
                    || self.steam_settings.pcm_bridge_enabled()
                    || self.steam_settings.trigger_haptics_enabled())
            {
                let handle = self.api.open_haptics(id);
                if handle.is_none() {
                    tracing::warn!(slot, "Steam Controller raw HID haptics unavailable: SDL HIDAPI output handle could not be opened");
                }
                handle
            } else {
                None
            };
            if is_steam && self.steam_settings.pcm_bridge_enabled() && haptics.is_none() {
                tracing::warn!(slot, "Steam Controller PCM bridge unavailable: raw HIDAPI output handle could not be opened");
            }
            if is_steam && self.steam_settings.trigger_haptics_enabled() && haptics.is_none() {
                tracing::warn!(slot, "Steam Controller trigger haptics unavailable: raw HIDAPI output handle could not be opened");
            }
            let steam = if steam_mapper_enabled {
                let wants_gyro = self.steam_settings.gyro_enabled();
                let has_gyro = wants_gyro && unsafe { (self.api.gamepad_has_sensor)(gamepad, SDL_SENSOR_GYRO) };
                let gyro_enabled = has_gyro && unsafe {
                    (self.api.set_gamepad_sensor_enabled)(gamepad, SDL_SENSOR_GYRO, true)
                };
                if wants_gyro && !gyro_enabled {
                    tracing::warn!(slot, "Steam Controller gyro is unavailable; touchpads and buttons remain enabled");
                }
                let wants_accelerometer = self.steam_settings.accelerometer_enabled();
                let has_accelerometer = wants_accelerometer && unsafe {
                    (self.api.gamepad_has_sensor)(gamepad, SDL_SENSOR_ACCEL)
                };
                let accelerometer_enabled = has_accelerometer && unsafe {
                    (self.api.set_gamepad_sensor_enabled)(gamepad, SDL_SENSOR_ACCEL, true)
                };
                if wants_accelerometer && !accelerometer_enabled {
                    tracing::warn!(slot, "Steam Controller accelerometer is unavailable; shake actions remain inactive");
                }
                Some(SteamPad {
                    processor: super::steam::Processor::default(),
                    settings: self.steam_settings,
                    gyro_enabled,
                    accelerometer_enabled,
                    pcm: self.steam_settings.pcm_bridge_enabled().then(|| {
                        TritonPcmState::new(matches!(product, 0x1304 | 0x1305))
                    }),
                })
            } else {
                None
            };
            if is_steam && self.steam_settings.enabled {
                let touchpads = unsafe { (self.api.get_num_gamepad_touchpads)(gamepad) };
                tracing::info!(slot, touchpads, "Steam Controller 2026 extended input enabled");
            }
            self.pads[slot] = Some(Pad {
                id,
                gamepad,
                name,
                raw,
                state,
                steam,
                rumble: None,
                haptics,
                haptics_write_warned: false,
                trigger_haptics: (steam_mapper_enabled && self.steam_settings.trigger_haptics_enabled())
                    .then(TritonTriggerHaptics::default),
                trigger_haptics_write_warned: false,
            });
            self.changes[slot] = self.changes[slot].wrapping_add(1);
            lock(&self.shared.pads)[slot] = Some(Snapshot {
                id,
                state,
                down: if is_steam { state_down(state) } else { raw.down() },
                changes: self.changes[slot],
                is_playstation,
            });
        }
    }

    /// The open pads' states into the snapshot.
    fn read(&mut self) {
        // Avoid touching SDL's event queue or reserving the sensor buffer when
        // no enabled Steam pad is currently consuming gyro input.
        let read_sensors = self.pads.iter().flatten().any(|pad| {
            pad.steam.as_ref().is_some_and(|steam| steam.gyro_enabled || steam.accelerometer_enabled)
        });
        let sensor_samples = if read_sensors { self.api.sensor_samples() } else { [None; PADS] };
        let mut changed = [None; PADS];
        for (slot, pad) in self.pads.iter_mut().enumerate() {
            let Some(pad) = pad else {
                continue;
            };
            let raw = Raw::read(&self.api, pad.gamepad, pad.steam.is_some());
            let mut state = raw.state();
            let mut down = raw.down();
            if let Some(steam) = &mut pad.steam {
                let sample = sensor_samples.iter().flatten().find(|sample| sample.which == pad.id);
                let gyro = if steam.gyro_enabled { sample.and_then(|sample| sample.gyro) } else { None };
                let accelerometer = if steam.accelerometer_enabled {
                    sample.and_then(|sample| sample.accelerometer)
                } else { None };
                let input = self.api.steam_input(pad.gamepad, gyro, accelerometer);
                let output = steam.processor.update(input, state, steam.settings);
                state = output.pad;
                down = state_down(state);
                if output.mouse_delta != [0, 0] {
                    crate::mouselook::add_controller_delta(output.mouse_delta[0], output.mouse_delta[1]);
                }
                if pad.haptics.is_some() || self.api.short_haptic_reports {
                    for (side, effect) in [
                        (TritonTrackpadSide::Left, output.haptics.left),
                        (TritonTrackpadSide::Right, output.haptics.right),
                    ] {
                        let Some(effect) = effect else {
                            continue;
                        };
                        let effect = effect.with_intensity(steam.settings.haptic_intensity_percent);
                        match self.api.write_trackpad_haptic(
                            pad.gamepad, pad.haptics, side, effect,
                            steam.settings.haptic_report, steam.settings.haptic_script_id,
                        ) {
                            Ok(_) => {
                                if pad.haptics_write_warned {
                                    tracing::info!(slot, "Steam Controller trackpad haptic HID writes resumed");
                                    pad.haptics_write_warned = false;
                                }
                            }
                            Err(written) => {
                                if !pad.haptics_write_warned {
                                    tracing::warn!(
                                        slot,
                                        side = side.report_value(),
                                        command = effect.command,
                                        gain_db = effect.gain_db,
                                        written,
                                        "Steam Controller trackpad haptic HID write failed; retaining the handle and retrying on the next haptic event"
                                    );
                                    pad.haptics_write_warned = true;
                                }
                                break;
                            }
                        }
                    }
                }
            }
            let state_changed = raw != pad.raw || state != pad.state;
            pad.raw = raw;
            pad.state = state;
            if state_changed {
                self.changes[slot] = self.changes[slot].wrapping_add(1);
                changed[slot] = Some(Snapshot {
                    id: pad.id,
                    state,
                    down,
                    changes: self.changes[slot],
                    is_playstation: is_playstation_name(&pad.name),
                });
            }
        }
        if changed.iter().any(Option::is_some) {
            let mut snapshot = lock(&self.shared.pads);
            for (slot, pad) in changed.into_iter().enumerate() {
                if pad.is_some() {
                    snapshot[slot] = pad;
                }
            }
        }
    }

    /// Sends the game's independent L2/R2 rumble channels as finite tone
    /// reports to the matching Triton grip actuators.
    fn trigger_haptics(&mut self) {
        let fallback = super::steam::trigger_rumble_levels();
        let native = super::playstation::triggers();
        let levels = [
            steam_trigger_level(native.left, fallback[0]),
            steam_trigger_level(native.right, fallback[1]),
        ];
        let hid = self.api.hid;
        for (slot, pad) in self.pads.iter_mut().enumerate() {
            let Some(pad) = pad else { continue };
            let Some(trigger_haptics) = pad.trigger_haptics.as_mut() else { continue };
            trigger_haptics.tick(
                hid,
                pad.haptics,
                levels,
                slot,
                &mut pad.trigger_haptics_write_warned,
            );
        }
    }

    /// Feeds the optional DualSense PadHaptics mix to one connected Triton
    /// output. The PCM queue is drained only by this SDL-owning thread.
    fn pcm(&mut self) {
        let sink = self.pads.iter().position(|pad| {
            pad.as_ref().is_some_and(|pad| {
                pad.haptics.is_some()
                    && pad.steam.as_ref().is_some_and(|steam| steam.pcm.is_some())
            })
        });
        super::steam::set_pcm_consumer_active(sink.is_some());
        let Some(slot) = sink else { return };
        let Some(pad) = self.pads[slot].as_mut() else { return };
        let Some(steam) = pad.steam.as_mut() else { return };
        let Some(pcm) = steam.pcm.as_mut() else { return };
        let frames = super::steam::take_pcm_samples(2_048);
        pcm.ingest(&frames);
        pcm.tick(self.api.hid, pad.haptics);
    }

    /// Sends the speeds the title asked for, and again those held (a request
    /// for an empty slot is dropped, as XInput's fails); 0, 0 stops.
    fn rumble(&mut self) {
        let asked = std::mem::take(&mut *lock(&self.shared.rumble));
        for (slot, pad) in self.pads.iter_mut().enumerate() {
            let Some(pad) = pad else {
                continue;
            };
            let held = pad
                .rumble
                .filter(|(request, sent)| {
                    request.speeds() == (0, 0) || sent.elapsed() >= RUMBLE_RESEND
                })
                .map(|(request, _)| request);
            let Some(request) = asked[slot].or(held) else {
                continue;
            };
            let (requested_low, requested_high) = request.speeds();
            let speeds = pad.steam.as_ref().map_or((requested_low, requested_high), |steam| {
                steam.settings.grip_rumble_speeds(requested_low, requested_high)
            });
            let (low, high) = speeds;
            let stop = speeds == (0, 0);
            // SAFETY: an open gamepad.
            let sent = unsafe {
                (self.api.rumble_gamepad)(
                    pad.gamepad,
                    low,
                    high,
                    if stop { 0 } else { RUMBLE_HOLD_MS },
                )
            };
            if !sent && !self.rumble_refused {
                self.rumble_refused = true;
                tracing::warn!(
                    slot,
                    "host pads: SDL refused a rumble, the pad stays still: {}",
                    self.api.error()
                );
            }
            pad.rumble = (!stop).then(|| (request, Instant::now()));
        }
    }

    /// Closes the pads and stops SDL.
    fn stop(&mut self) {
        super::steam::set_pcm_consumer_active(false);
        for mut pad in self.pads.iter_mut().filter_map(Option::take) {
            if let Some(steam) = pad.steam.as_mut() {
                if let Some(pcm) = steam.pcm.as_mut() {
                    pcm.stop(self.api.hid, pad.haptics);
                }
            }
            if let Some(handle) = pad.haptics {
                self.api.close_haptics(handle);
            }
            // SAFETY: an open gamepad, closed once.
            unsafe { (self.api.close_gamepad)(pad.gamepad) };
        }
        // SAFETY: SDL's call, on the thread that started it.
        unsafe { (self.api.quit)() };
    }
}

/// The messages of this thread's windows: any window SDL made on it gets
/// them here, as an app's event loop would give them.
fn pump() {
    // SAFETY: room for a message; a message taken is handed on as is.
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sensor_event(which: u32, sensor: i32, timestamp: u64, data: [f32; 3]) -> GamepadSensorEvent {
        GamepadSensorEvent { _type: SDL_EVENT_GAMEPAD_SENSOR_UPDATE, _reserved: 0, _timestamp: timestamp, which, sensor, data, sensor_timestamp: timestamp }
    }

    #[test]
    fn short_triton_haptics_are_enabled_only_for_sdl_3_6_or_newer() {
        assert!(!supports_short_triton_haptics(3_004_020, true));
        assert!(!supports_short_triton_haptics(3_006_000, false));
        assert!(supports_short_triton_haptics(3_006_000, true));
        assert!(supports_short_triton_haptics(3_007_000, true));
    }

    #[test]
    fn trigger_click_button_ids_match_sdl_36_mapping() {
        assert_eq!(SDL_GAMEPAD_BUTTON_MISC3, 22);
        assert_eq!(SDL_GAMEPAD_BUTTON_MISC4, 23);
    }

    #[test]
    fn trigger_haptic_reports_route_each_game_channel_to_its_matching_grip() {
        let left = encode_trigger_haptic_report(TRITON_TRIGGER_LEFT_GRIP_SIDE, 1.0).unwrap();
        let right = encode_trigger_haptic_report(TRITON_TRIGGER_RIGHT_GRIP_SIDE, 0.5).unwrap();
        assert_eq!(left, [0x83, 3, 0, 185, 0, 250, 0, 0, 0, 0]);
        assert_eq!(right, [0x83, 4, (-6_i8) as u8, 185, 0, 250, 0, 0, 0, 0]);
        assert_eq!(encode_trigger_haptic_report(0, 1.0), None);
        assert_eq!(encode_trigger_haptic_report(TRITON_TRIGGER_LEFT_GRIP_SIDE, 0.0), None);
        assert_eq!(encode_trigger_haptic_report(TRITON_TRIGGER_RIGHT_GRIP_SIDE, f32::NAN), None);
    }

    #[test]
    fn trigger_haptic_reports_refresh_and_follow_gain_changes_without_spamming() {
        let now = Instant::now();
        assert!(trigger_haptic_due(None, -6, now));
        assert!(!trigger_haptic_due(Some((-6, now)), -6, now + Duration::from_millis(149)));
        assert!(trigger_haptic_due(Some((-6, now)), -6, now + Duration::from_millis(150)));
        assert!(!trigger_haptic_due(Some((-6, now)), -3, now + Duration::from_millis(29)));
        assert!(trigger_haptic_due(Some((-6, now)), -3, now + Duration::from_millis(30)));
    }

    #[test]
    fn trackpad_haptic_report_has_expected_wire_layout() {
        let left = encode_trackpad_haptic(
            TritonTrackpadSide::Left,
            super::super::steam::HapticEffect { command: 0x01, gain_db: -3 },
        );
        let right = encode_trackpad_haptic(
            TritonTrackpadSide::Right,
            super::super::steam::HapticEffect { command: 0x02, gain_db: -14 },
        );
        assert_eq!(left, [0x82, 0, 0x01, (-3_i8) as u8]);
        assert_eq!(right, [0x82, 1, 0x02, (-14_i8) as u8]);
    }

    #[test]
    fn sdl_sensor_event_layout_matches_the_sdl3_abi() {
        assert_eq!(std::mem::size_of::<GamepadSensorEvent>(), 48);
        assert_eq!(std::mem::size_of::<SdlEvent>(), SDL_EVENT_SIZE);
        assert_eq!(std::mem::align_of::<SdlEvent>(), 8);
    }

    #[test]
    fn newest_gyro_sample_wins_per_joystick_instance() {
        let mut samples = [None; PADS];
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 100, [1.0, 0.0, 0.0]));
        retain_latest_sensor_sample(&mut samples, sensor_event(19, SDL_SENSOR_GYRO, 110, [0.0, 1.0, 0.0]));
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 120, [0.0, 0.0, 1.0]));
        assert_eq!(samples[0].and_then(|s| s.gyro), Some(([0.0, 0.0, 1.0], 120)));
        assert_eq!(samples[1].and_then(|s| s.gyro), Some(([0.0, 1.0, 0.0], 110)));
    }

    #[test]
    fn invalid_or_non_gyro_sensor_events_are_ignored() {
        let mut samples = [None; PADS];
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 0, [1.0, 0.0, 0.0]));
        let mut wrong_type = sensor_event(17, SDL_SENSOR_GYRO, 100, [1.0, 0.0, 0.0]);
        wrong_type._type = 0;
        retain_latest_sensor_sample(&mut samples, wrong_type);
        let mut wrong_sensor = sensor_event(17, 99, 100, [1.0, 0.0, 0.0]);
        retain_latest_sensor_sample(&mut samples, wrong_sensor);
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 120, [f32::NAN, 0.0, 0.0]));
        assert!(samples.iter().all(Option::is_none));
    }

    #[test]
    fn gyro_and_accelerometer_samples_are_kept_independently_per_device() {
        let mut samples = [None; PADS];
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 100, [1.0, 0.0, 0.0]));
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_ACCEL, 110, [0.0, 9.8, 0.0]));
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 120, [0.0, 1.0, 0.0]));
        let sample = samples[0].unwrap();
        assert_eq!(sample.which, 17);
        assert_eq!(sample.gyro, Some(([0.0, 1.0, 0.0], 120)));
        assert_eq!(sample.accelerometer, Some(([0.0, 9.8, 0.0], 110)));
    }

    #[test]
    fn extended_haptic_report_encoders_have_report_specific_side_tables() {
        use super::super::steam::{HapticEffect, HapticReportKind};
        let effect = HapticEffect { command: 0x01, gain_db: -3 };
        assert_eq!(encode_trackpad_effect_report(TritonTrackpadSide::Left, effect, HapticReportKind::Pulse, 3), [0x81, 1, 0xCC, 0x01, 0, 0, 1, 0]);
        assert_eq!(encode_trackpad_effect_report(TritonTrackpadSide::Right, effect, HapticReportKind::LfoTone, 3), [0x83, 1, 0xFD, 190, 0, 45, 0, 0, 0, 0]);
        assert_eq!(encode_trackpad_effect_report(TritonTrackpadSide::Left, effect, HapticReportKind::LogSweep, 3), [0x84, 0, 0xFD, 80, 0, 150, 0, 64, 1]);
        assert_eq!(encode_trackpad_effect_report(TritonTrackpadSide::Right, effect, HapticReportKind::Script, 3), [0x85, 1, 3, 0xFD]);
    }

    #[test]
    fn triton_pcm_config_targets_both_grips_and_uses_transport_mode() {
        let usb = TritonPcmState::new(false);
        assert_eq!(usb.config_report(1), [0x86, 1, 2, 0]);
        assert_eq!(usb.config_report(2), [0x86, 2, 2, 0]);

        let puck = TritonPcmState::new(true);
        assert_eq!(puck.config_report(1), [0x86, 1, 2, 0]);
        assert_eq!(puck.config_report(2), [0x86, 2, 2, 8]);
    }

    #[test]
    fn triton_pcm_packet_keeps_left_and_right_channels_in_separate_regions() {
        let mut usb = TritonPcmState::new(false);
        usb.pending.push_back([0x1234, -0x1234]);
        let report = usb.packet();
        assert_eq!(report[0], 0x88);
        assert_eq!(report[1], 30);
        assert_eq!(&report[2..4], &0x1234_i16.to_le_bytes());
        assert_eq!(&report[33..35], &(-0x1234_i16).to_le_bytes());

        let mut puck = TritonPcmState::new(true);
        puck.pending.push_back([0x1234, -0x1234]);
        let report = puck.packet();
        assert_eq!(report[0], 0x88);
        assert_eq!(report[1], 31);
        assert_eq!(report[2], linear_to_mulaw(0x1234));
        assert_eq!(report[33], linear_to_mulaw(-0x1234));
    }

    #[test]
    fn triton_pcm_packets_have_fixed_64_byte_layout_and_silence_padding() {
        let mut usb = TritonPcmState::new(false);
        let report = usb.packet();
        assert_eq!(report.len(), 64);
        assert_eq!(report[0], 0x88);
        assert_eq!(report[1], 30);
        assert!(report[2..].iter().all(|byte| *byte == 0));

        let mut puck = TritonPcmState::new(true);
        let report = puck.packet();
        assert_eq!(report.len(), 64);
        assert_eq!(report[0], 0x88);
        assert_eq!(report[1], 31);
        assert!(report[2..].iter().all(|byte| *byte == 0xFF));
    }

    #[test]
    fn triton_pcm_downsampling_produces_the_expected_packet_frame_count() {
        let mut usb = TritonPcmState::new(false);
        usb.ingest(&vec![[0.5, -0.5]; 90]);
        assert_eq!(usb.pending.len(), 15);
        let mut puck = TritonPcmState::new(true);
        puck.ingest(&vec![[0.5, -0.5]; 186]);
        assert_eq!(puck.pending.len(), 31);
    }

    #[test]
    fn triton_pcm_mulaw_has_expected_silence_and_polarity() {
        assert_eq!(linear_to_mulaw(0), 0xFF);
        assert_eq!(linear_to_mulaw(32_767), 0x80);
        assert_eq!(linear_to_mulaw(-32_767), 0x00);
    }

    #[test]
    fn explicit_native_wins_over_sdl_without_changing_other_modes() {
        use super::super::playstation::Mode;
        for sdl in [false, true] {
            assert!(prefer_hid(Mode::Native, sdl));
            assert!(!prefer_hid(Mode::Off, sdl));
            assert_eq!(prefer_hid(Mode::Auto, sdl), !sdl);
            assert_eq!(prefer_hid(Mode::Both, sdl), !sdl);
        }
    }

    #[test]
    fn steam_touchpad_click_is_consumed_only_when_extended_mapper_is_enabled() {
        assert!(raw_button_is_forwarded(SDL_GAMEPAD_BUTTON_TOUCHPAD, false));
        assert!(!raw_button_is_forwarded(SDL_GAMEPAD_BUTTON_TOUCHPAD, true));
        assert!(raw_button_is_forwarded(4, true));
    }

    #[test]
    fn touchpad_click_and_back_both_map_to_view() {
        const SDL_GAMEPAD_BUTTON_BACK: c_int = 4;
        const SDL_GAMEPAD_BUTTON_TOUCHPAD: c_int = 20;

        assert_eq!(buttons_from(|b| b == SDL_GAMEPAD_BUTTON_TOUCHPAD), VIEW);
        assert_eq!(buttons_from(|b| b == SDL_GAMEPAD_BUTTON_BACK), VIEW);
        assert_eq!(
            buttons_from(|b| b == SDL_GAMEPAD_BUTTON_TOUCHPAD || b == SDL_GAMEPAD_BUTTON_BACK),
            VIEW
        );

        let raw = Raw {
            buttons: buttons_from(|b| b == SDL_GAMEPAD_BUTTON_TOUCHPAD),
            axes: [0; AXES],
        };
        assert_eq!(raw.state().buttons, VIEW);
        // XINPUT_GAMEPAD_BACK (0x0020) is reflected in edge-line `down()`.
        assert_eq!(raw.down(), 0x0020);
    }

    #[test]
    fn unmapped_sdl_buttons_do_not_leak_bits() {
        // Guide (5), Misc1 (15), Paddles (16..=19), Misc2+ (21..=25).
        assert_eq!(buttons_from(|b| matches!(b, 5 | 15..=19 | 21..=25)), 0);
        assert_eq!(buttons_from(|b| b == 0 || b == 6 || b == 20), A | MENU | VIEW);
    }
    #[test]
    fn steam_trigger_source_maps_vibration_and_does_not_fake_resistance() {
        let mut vibration = [0u8; 11];
        vibration[0] = 0x26;
        vibration[1] = 0b10; // zone 1 active
        vibration[3..7].copy_from_slice(&(6u32 << 3).to_le_bytes()); // amplitude 7/8
        assert!((steam_trigger_level(vibration, 0.2) - 0.875).abs() < 1e-6);
        assert_eq!(steam_trigger_level([0; 11], 0.35), 0.35);

        let mut resistance = [0u8; 11];
        resistance[0] = 0x21;
        assert_eq!(steam_trigger_level(resistance, 0.9), 0.0);
        let mut released = [0u8; 11];
        released[0] = 0x05;
        assert_eq!(steam_trigger_level(released, 0.9), 0.0);
    }

    #[test]
    fn steam_pcm_soft_limiter_is_finite_bounded_and_linear_below_knee() {
        assert_eq!(soft_clip_pcm(f32::NAN), 0.0);
        assert_eq!(soft_clip_pcm(f32::INFINITY), 0.0);
        assert_eq!(soft_clip_pcm(0.5), 0.5);
        assert_eq!(soft_clip_pcm(-0.5), -0.5);
        assert!(soft_clip_pcm(4.0) <= 1.0);
        assert!(soft_clip_pcm(-4.0) >= -1.0);
        assert!(soft_clip_pcm(4.0) > 0.99);
        assert!(soft_clip_pcm(-4.0) < -0.99);
    }

    #[test]
    fn steam_pcm_fir_is_unity_gain_and_keeps_state_across_callbacks() {
        let sum: f32 = TRITON_PCM_FIR.iter().sum();
        assert!((sum - 1.0).abs() < 1e-5);

        let mut pcm = TritonPcmState::new(false);
        pcm.gain = 1.0;
        pcm.ingest(&[[0.25, -0.25]; 3]);
        assert!(pcm.pending.is_empty());
        assert_eq!(pcm.input_count, 3);
        pcm.ingest(&[[0.25, -0.25]; 3]);
        assert_eq!(pcm.pending.len(), 1);
        assert_eq!(pcm.input_count, 0);
        pcm.reset_filter();
        assert_eq!(pcm.input_count, 0);
        assert_eq!(pcm.history, [[0.0; 2]; 48]);
    }

}
