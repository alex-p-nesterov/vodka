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

use std::ffi::{CStr, c_char, c_int, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::FreeLibrary;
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
const SDL_EVENT_SIZE: usize = 128;
/// Keep a last-known contact through a brief SDL read failure, but never let
/// an unavailable touchpad hold a contact indefinitely.
const TOUCHPAD_READ_GRACE: Duration = Duration::from_millis(125);
/// Reopen the SDL gamepad only when touchpad reads fail continuously.
const TOUCHPAD_REOPEN_TIMEOUT: Duration = Duration::from_secs(2);
const TOUCHPAD_REOPEN_BACKOFF: Duration = Duration::from_secs(5);
/// Avoid hammering HIDAPI when a controller's optional output collection is unavailable.
const HAPTICS_REOPEN_BACKOFF: Duration = Duration::from_secs(2);
/// A healthy Triton gyro emits much more frequently than this. Re-arm it
/// after a prolonged lack of advancing sensor timestamps.
const GYRO_SENSOR_STALL_TIMEOUT: Duration = Duration::from_millis(750);
const GYRO_SENSOR_RETRY_INTERVAL: Duration = Duration::from_secs(3);
#[derive(Clone, Copy, Default)]
struct SensorSample {
    which: u32,
    gyro: Option<([f32; 3], u64)>,
    accelerometer: Option<([f32; 3], u64)>,
}

/// Tracks progress in the SDL sensor clock independently of wall-clock time.
/// The SDL sensor timestamp is not guaranteed to be synchronized with the
/// system clock, so only changes in that timestamp count as sensor progress.
struct SensorWatchdog {
    last_progress_at: Instant,
    retry_after: Instant,
    last_timestamp: Option<u64>,
    stalled: bool,
    retries: u32,
}

impl SensorWatchdog {
    fn new(now: Instant) -> Self {
        Self {
            last_progress_at: now,
            retry_after: now + GYRO_SENSOR_STALL_TIMEOUT,
            last_timestamp: None,
            stalled: false,
            retries: 0,
        }
    }

    /// Returns true when a previously stalled stream starts advancing again.
    fn note_sample(&mut self, timestamp: u64, now: Instant) -> bool {
        if timestamp == 0 || self.last_timestamp == Some(timestamp) {
            return false;
        }
        self.last_timestamp = Some(timestamp);
        self.last_progress_at = now;
        let resumed = self.stalled;
        self.stalled = false;
        resumed
    }

    fn should_retry(&self, enabled: bool, now: Instant) -> bool {
        now >= self.retry_after
            && (!enabled
                || now.duration_since(self.last_progress_at) >= GYRO_SENSOR_STALL_TIMEOUT)
    }

    fn retry_attempted(&mut self, now: Instant) -> u32 {
        self.last_progress_at = now;
        self.retry_after = now + GYRO_SENSOR_RETRY_INTERVAL;
        self.last_timestamp = None;
        self.stalled = true;
        self.retries = self.retries.saturating_add(1);
        self.retries
    }
}

#[derive(Default)]
struct TouchpadState {
    last_touch: super::steam::Touch,
    last_success_at: Option<Instant>,
    failed_since: Option<Instant>,
    warned: bool,
}

struct TouchpadUpdate {
    touch: super::steam::Touch,
    error: Option<String>,
    recovered: bool,
}

impl TouchpadState {
    fn update(
        &mut self,
        sample: Result<super::steam::Touch, String>,
        now: Instant,
    ) -> TouchpadUpdate {
        match sample {
            Ok(touch) => {
                let recovered = self.warned;
                self.warned = false;
                self.last_touch = touch;
                self.last_success_at = Some(now);
                self.failed_since = None;
                TouchpadUpdate {
                    touch,
                    error: None,
                    recovered,
                }
            }
            Err(error) => {
                let first_failure = !self.warned;
                self.warned = true;
                self.failed_since.get_or_insert(now);
                let touch = self.last_success_at
                    .filter(|last| now.duration_since(*last) <= TOUCHPAD_READ_GRACE)
                    .map_or_else(super::steam::Touch::default, |_| self.last_touch);
                TouchpadUpdate {
                    touch,
                    error: first_failure.then_some(error),
                    recovered: false,
                }
            }
        }
    }

    fn should_reopen(&self, now: Instant) -> bool {
        self.failed_since.is_some_and(|since| {
            now.duration_since(since) >= TOUCHPAD_REOPEN_TIMEOUT
        })
    }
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
// the event-watch callback when SDL writes a sensor event.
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
// SDL 3.4.20's Triton mapping sends b21 (left grip touch) to MISC5 and
// b20 (right grip touch) to MISC6. Keep the semantic aliases explicit.
const SDL_GAMEPAD_BUTTON_LEFT_GRIP_TOUCH: c_int = SDL_GAMEPAD_BUTTON_MISC5;
const SDL_GAMEPAD_BUTTON_RIGHT_GRIP_TOUCH: c_int = SDL_GAMEPAD_BUTTON_MISC6;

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

const SDL_MINIMUM_VERSION: c_int = 3_004_020;

fn supported_sdl_version(version: c_int) -> bool {
    version >= SDL_MINIMUM_VERSION
}

/// Steam Controller's Triton mapping requires SDL 3.4.20 or newer. Older
/// versions disable only the extended Steam path, never the ordinary SDL backend.
fn steam_features_enabled(version: c_int, is_steam: bool, requested: bool) -> bool {
    is_steam && requested && supported_sdl_version(version)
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

impl HidApi {
    fn open(&self, id: u32) -> Option<HidDevice> {
        // SAFETY: SDL returns a borrowed path for this live joystick ID.
        let path = unsafe { (self.get_joystick_path_for_id)(id) };
        if path.is_null() {
            return None;
        }
        // SAFETY: the path is the UTF-8 device path returned by SDL.
        let handle = unsafe { (self.open_path)(path) };
        (!handle.is_null()).then_some(handle)
    }

    fn close(&self, handle: HidDevice) {
        // SAFETY: this is an open handle returned by SDL_hid_open_path.
        unsafe { (self.close)(handle) };
    }

    fn write_report(&self, handle: HidDevice, report: &[u8]) -> Result<usize, c_int> {
        // SAFETY: an open HIDAPI handle and a live report buffer.
        let written = unsafe { (self.write)(handle, report.as_ptr(), report.len()) };
        if hid_write_succeeded(written, report.len()) {
            Ok(written as usize)
        } else {
            Err(written)
        }
    }
}

fn bind_hid_api(find: impl Fn(&CStr) -> Result<Export, String>) -> Option<HidApi> {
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
}

/// The SDL functions used, with their signatures from SDL 3.4's headers.
macro_rules! api {
    ($($field:ident: $name:literal => $ty:ty,)*) => {
        struct Api {
            $($field: $ty,)*
            hid: Option<HidApi>,
            version: c_int,
        }

        impl Api {
            fn bind(find: impl Fn(&CStr) -> Result<Export, String>) -> Result<Api, String> {
                // Trackpad haptics are optional: missing HIDAPI exports must not
                // prevent ordinary gamepad input from starting.
                let hid = bind_hid_api(&find);
                let version = {
                    let f = find(c"SDL_GetVersion")?;
                    // SAFETY: SDL_GetVersion returns SDL's encoded version integer.
                    unsafe { std::mem::transmute::<Export, unsafe extern "C" fn() -> c_int>(f)() }
                };
                Ok(Api {
                    $($field: {
                        let f = find($name)?;
                        // SAFETY: SDL's export of that name, of that signature.
                        unsafe { std::mem::transmute::<Export, $ty>(f) }
                    },)*
                    hid,
                    version,
                })
            }
        }
    };
}

api! {
    set_main_ready: c"SDL_SetMainReady" => unsafe extern "C" fn(),
    set_hint: c"SDL_SetHint" => unsafe extern "C" fn(*const c_char, *const c_char) -> bool,
    init: c"SDL_Init" => unsafe extern "C" fn(u32) -> bool,
    quit: c"SDL_Quit" => unsafe extern "C" fn(),
    get_error: c"SDL_GetError" => unsafe extern "C" fn() -> *const c_char,
    free: c"SDL_free" => unsafe extern "C" fn(*mut c_void),
    event_enabled: c"SDL_EventEnabled" => unsafe extern "C" fn(u32) -> bool,
    push_event: c"SDL_PushEvent" => unsafe extern "C" fn(*mut SdlEvent) -> bool,
    poll_event: c"SDL_PollEvent" => unsafe extern "C" fn(*mut SdlEvent) -> bool,
    add_event_watch: c"SDL_AddEventWatch" => unsafe extern "C" fn(unsafe extern "C" fn(*mut c_void, *mut SdlEvent) -> bool, *mut c_void) -> bool,
    remove_event_watch: c"SDL_RemoveEventWatch" => unsafe extern "C" fn(unsafe extern "C" fn(*mut c_void, *mut SdlEvent) -> bool, *mut c_void),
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

fn retain_latest_sensor_sample(
    samples: &mut [Option<SensorSample>; PADS],
    event: GamepadSensorEvent,
) {
    if event._type != SDL_EVENT_GAMEPAD_SENSOR_UPDATE
        || !matches!(event.sensor, SDL_SENSOR_ACCEL | SDL_SENSOR_GYRO)
        || event.sensor_timestamp == 0
        || !event.data.iter().all(|value| value.is_finite())
    {
        return;
    }

    let slot = samples
        .iter()
        .position(|sample| sample.as_ref().is_some_and(|sample| sample.which == event.which))
        .or_else(|| samples.iter().position(Option::is_none));
    let Some(slot) = slot else {
        return;
    };
    let sample = samples[slot].get_or_insert_with(|| SensorSample {
        which: event.which,
        ..Default::default()
    });
    let target = if event.sensor == SDL_SENSOR_GYRO {
        &mut sample.gyro
    } else {
        &mut sample.accelerometer
    };

    // Arrival order is authoritative. A controller/driver clock reset can
    // make a newer event's timestamp smaller than the preceding timestamp.
    *target = Some((event.data, event.sensor_timestamp));
}

static SENSOR_EVENT_SAMPLES: OnceLock<Mutex<[Option<SensorSample>; PADS]>> = OnceLock::new();

fn sensor_event_samples() -> &'static Mutex<[Option<SensorSample>; PADS]> {
    SENSOR_EVENT_SAMPLES.get_or_init(|| Mutex::new([None; PADS]))
}

fn take_sensor_samples() -> [Option<SensorSample>; PADS] {
    let mut samples = sensor_event_samples()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::mem::replace(&mut *samples, [None; PADS])
}

/// SDL event watches run on whichever thread pushes the event. Keep this
/// callback bounded and copy-only; a process-lifetime buffer avoids userdata
/// lifetime hazards during concurrent event delivery and watch removal.
unsafe extern "C" fn sensor_event_watch(
    _userdata: *mut c_void,
    event: *mut SdlEvent,
) -> bool {
    if event.is_null() {
        return true;
    }

    // SAFETY: SDL invokes the watch with a live SDL_Event for this callback.
    let event = unsafe { (*event).sensor };
    if event._type == SDL_EVENT_GAMEPAD_SENSOR_UPDATE {
        let mut samples = sensor_event_samples()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        retain_latest_sensor_sample(&mut samples, event);
    }
    true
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
        let api = match Api::bind(|name| {
            // SAFETY: a loaded module and a terminated name.
            unsafe { GetProcAddress(module, name.as_ptr().cast()) }
                .ok_or_else(|| format!("{} has no {}", path.display(), name.to_string_lossy()))
        }) {
            Ok(api) => api,
            Err(error) => {
                // SAFETY: this module was loaded above and no API was retained.
                unsafe { FreeLibrary(module) };
                return Err(error);
            }
        };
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
        self.hid?.open(id)
    }

    fn close_haptics(&self, handle: HidDevice) {
        if let Some(hid) = self.hid {
            hid.close(handle);
        }
    }

    /// Sends one of the typed Triton output reports for a semantic pad event.
    fn write_trackpad_haptic(
        &self,
        handle: Option<HidDevice>,
        side: TritonTrackpadSide,
        effect: super::steam::HapticEffect,
        kind: super::steam::HapticReportKind,
        script_id: u8,
    ) -> Result<usize, c_int> {
        let report = encode_trackpad_effect_report(side, effect, kind, script_id);
        let (Some(hid), Some(handle)) = (self.hid, handle) else { return Err(-1) };
        // SAFETY: an open HIDAPI handle and a fixed, typed report buffer.
        hid.write_report(handle, &report)
    }

    /// Reads one finger from one of Triton's two SDL touchpads.
    /// A successful call with down=false is a real release; API failures stay
    /// distinct so the caller can bridge short read glitches safely.
    fn touchpad(
        &self,
        gamepad: Gamepad,
        index: c_int,
    ) -> Result<super::steam::Touch, String> {
        // SAFETY: all SDL access is confined to this thread and the pad is open.
        let count = unsafe { (self.get_num_gamepad_touchpads)(gamepad) };
        if count <= index {
            return Err(format!("SDL reports {count} touchpads; index {index} is unavailable"));
        }
        let (mut down, mut x, mut y, mut pressure) = (false, 0.5, 0.5, 0.0);
        // SAFETY: pointers refer to writable locals and finger zero is queried on an open pad.
        let ok = unsafe {
            (self.get_gamepad_touchpad_finger)(
                gamepad, index, 0, &mut down, &mut x, &mut y, &mut pressure,
            )
        };
        if !ok {
            return Err(format!(
                "SDL_GetGamepadTouchpadFinger({index}) failed: {}",
                self.error()
            ));
        }
        if !x.is_finite() || !y.is_finite() || !pressure.is_finite() {
            return Err(format!("SDL touchpad {index} returned a non-finite finger sample"));
        }
        Ok(super::steam::Touch {
            down,
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
        })
    }

    /// SDL 3.4.20 exposes Triton's capacitive sensors as MISC3..MISC6 buttons.
    fn capsense(&self, gamepad: Gamepad, fallback_button: c_int) -> bool {
        unsafe { (self.get_gamepad_button)(gamepad, fallback_button) }
    }

    /// The current extended state of an opened Steam Controller.
    fn steam_input(
        &self,
        gamepad: Gamepad,
        left: super::steam::Touch,
        right: super::steam::Touch,
        gyro: Option<([f32; 3], u64)>,
        accelerometer: Option<([f32; 3], u64)>,
    ) -> super::steam::Input {
        let (gyro_data, gyro_timestamp_ns, gyro_valid) = gyro
            .map(|(data, timestamp)| (data, timestamp, true)).unwrap_or(([0.0; 3], 0, false));
        let (accel_data, accel_timestamp_ns, accelerometer_valid) = accelerometer
            .map(|(data, timestamp)| (data, timestamp, true)).unwrap_or(([0.0; 3], 0, false));
        let button = |index| unsafe { (self.get_gamepad_button)(gamepad, index) };
        super::steam::Input {
            left,
            right,
            left_click: button(SDL_GAMEPAD_BUTTON_TOUCHPAD),
            left_stick_touch: self.capsense(gamepad, SDL_GAMEPAD_BUTTON_MISC3),
            right_stick_touch: self.capsense(gamepad, SDL_GAMEPAD_BUTTON_MISC4),
            left_grip_touch: self.capsense(gamepad, SDL_GAMEPAD_BUTTON_LEFT_GRIP_TOUCH),
            right_grip_touch: self.capsense(gamepad, SDL_GAMEPAD_BUTTON_RIGHT_GRIP_TOUCH),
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

/// Narrow SDL sensor surface shared by production pad lifecycle and fake tests.
trait SensorBackend {
    type Handle: Copy;
    fn has_sensor(&self, handle: Self::Handle, sensor: c_int) -> bool;
    fn set_sensor_enabled(&self, handle: Self::Handle, sensor: c_int, enabled: bool) -> bool;
}

impl SensorBackend for Api {
    type Handle = Gamepad;
    fn has_sensor(&self, handle: Gamepad, sensor: c_int) -> bool {
        // SAFETY: caller supplies a live handle on SDL's owner thread.
        unsafe { (self.gamepad_has_sensor)(handle, sensor) }
    }
    fn set_sensor_enabled(&self, handle: Gamepad, sensor: c_int, enabled: bool) -> bool {
        // SAFETY: caller supplies a live handle on SDL's owner thread.
        unsafe { (self.set_gamepad_sensor_enabled)(handle, sensor, enabled) }
    }
}

fn enable_requested_sensor<B: SensorBackend>(backend: &B, handle: B::Handle, requested: bool, sensor: c_int) -> bool {
    requested && backend.has_sensor(handle, sensor) && backend.set_sensor_enabled(handle, sensor, true)
}

fn reenable_sensor<B: SensorBackend>(backend: &B, handle: B::Handle, sensor: c_int, was_enabled: bool) -> bool {
    if was_enabled { backend.set_sensor_enabled(handle, sensor, false); }
    enable_requested_sensor(backend, handle, true, sensor)
}

/// Optional output transport is independent from the SDL gamepad input handle.
trait HapticsBackend {
    type Handle: Copy;
    fn open_output(&self, id: u32) -> Option<Self::Handle>;
    fn close_output(&self, handle: Self::Handle);
    fn write_output(&self, handle: Self::Handle, side: TritonTrackpadSide, effect: super::steam::HapticEffect, kind: super::steam::HapticReportKind, script_id: u8) -> Result<usize, c_int>;
}

impl HapticsBackend for Api {
    type Handle = HidDevice;
    fn open_output(&self, id: u32) -> Option<HidDevice> { self.open_haptics(id) }
    fn close_output(&self, handle: HidDevice) { self.close_haptics(handle); }
    fn write_output(&self, handle: HidDevice, side: TritonTrackpadSide, effect: super::steam::HapticEffect, kind: super::steam::HapticReportKind, script_id: u8) -> Result<usize, c_int> {
        self.write_trackpad_haptic(Some(handle), side, effect, kind, script_id)
    }
}


/// The resource operations needed to replace a live pad. This is deliberately
/// the same boundary used by the production Thread and lifecycle tests.
trait PadLifecycleBackend:
    SensorBackend<Handle = Gamepad> + HapticsBackend<Handle = HidDevice>
{
    fn open_gamepad_handle(&self, id: u32) -> Gamepad;
    fn close_gamepad_handle(&self, handle: Gamepad);
}

impl PadLifecycleBackend for Api {
    fn open_gamepad_handle(&self, id: u32) -> Gamepad {
        // SAFETY: the caller passes an ID currently listed by SDL on its owner thread.
        unsafe { (self.open_gamepad)(id) }
    }

    fn close_gamepad_handle(&self, handle: Gamepad) {
        // SAFETY: the caller passes a live handle owned by this SDL thread.
        unsafe { (self.close_gamepad)(handle) };
    }
}

/// The complete SDL-facing surface used by the pad owner thread.
/// Production delegates to SDL; tests can drive the same Thread state machine
/// without loading SDL or opening real devices.
trait ThreadPadBackend: PadLifecycleBackend {
    fn update_gamepads_backend(&self) ;
    fn list_gamepads(&self) -> Option<Vec<u32>> ;
    fn is_gamepad_connected(&self, _handle: Gamepad) -> bool ;
    fn gamepad_name(&self, _handle: Gamepad) -> String ;
    fn device_ids(&self, _id: u32) -> (u16, u16) ;
    fn sdl_version(&self) -> c_int ;
    fn read_raw(&self, _handle: Gamepad, _steam_left_mapper_enabled: bool) -> Raw ;
    fn touchpad_count(&self, _handle: Gamepad) -> c_int ;
    fn read_touchpad(&self, _handle: Gamepad, _index: c_int) -> Result<super::steam::Touch, String> ;
    fn steam_input(
        &self,
        handle: Gamepad,
        left: super::steam::Touch,
        right: super::steam::Touch,
        gyro: Option<([f32; 3], u64)>,
        accelerometer: Option<([f32; 3], u64)>,
    ) -> super::steam::Input;
    fn rumble_gamepad_backend(&self, _handle: Gamepad, _low: u16, _high: u16, _duration_ms: u32) -> bool ;
    fn error_message(&self) -> String ;
    fn remove_sensor_watch(&self) ;
    fn quit_sdl(&self) ;
}

impl ThreadPadBackend for Api {
    fn update_gamepads_backend(&self) {
        // SAFETY: SDL is called only on its owner thread.
        unsafe { (self.update_gamepads)() };
    }
    fn list_gamepads(&self) -> Option<Vec<u32>> { self.gamepads() }
    fn is_gamepad_connected(&self, handle: Gamepad) -> bool {
        // SAFETY: the handle is owned by this SDL thread.
        unsafe { (self.gamepad_connected)(handle) }
    }
    fn gamepad_name(&self, handle: Gamepad) -> String {
        // SAFETY: the handle is open on this SDL thread.
        unsafe { text((self.get_gamepad_name)(handle)) }
    }
    fn device_ids(&self, id: u32) -> (u16, u16) {
        // SAFETY: SDL accepts a currently listed joystick ID.
        unsafe { ((self.get_gamepad_vendor_for_id)(id), (self.get_gamepad_product_for_id)(id)) }
    }
    fn sdl_version(&self) -> c_int { self.version }
    fn read_raw(&self, handle: Gamepad, steam_left_mapper_enabled: bool) -> Raw {
        Raw::read(self, handle, steam_left_mapper_enabled)
    }
    fn touchpad_count(&self, handle: Gamepad) -> c_int {
        // SAFETY: the gamepad handle is open on this SDL thread.
        unsafe { (self.get_num_gamepad_touchpads)(handle) }
    }
    fn read_touchpad(&self, handle: Gamepad, index: c_int) -> Result<super::steam::Touch, String> {
        self.touchpad(handle, index)
    }
    fn steam_input(
        &self,
        handle: Gamepad,
        left: super::steam::Touch,
        right: super::steam::Touch,
        gyro: Option<([f32; 3], u64)>,
        accelerometer: Option<([f32; 3], u64)>,
    ) -> super::steam::Input {
        Api::steam_input(self, handle, left, right, gyro, accelerometer)
    }
    fn rumble_gamepad_backend(&self, handle: Gamepad, low: u16, high: u16, duration_ms: u32) -> bool {
        // SAFETY: the gamepad handle is open on this SDL thread.
        unsafe { (self.rumble_gamepad)(handle, low, high, duration_ms) }
    }
    fn error_message(&self) -> String { self.error() }
    fn remove_sensor_watch(&self) {
        // SAFETY: callback and userdata exactly match the registration.
        unsafe { (self.remove_event_watch)(sensor_event_watch, std::ptr::null_mut()) };
    }
    fn quit_sdl(&self) {
        // SAFETY: SDL is shut down on the thread that initialized it.
        unsafe { (self.quit)() };
    }
}

/// Close both independent transports without ever treating HID output as the
/// SDL input handle. Used by disconnect and replacement paths.
fn close_pad_resources<B: PadLifecycleBackend>(
    backend: &B,
    gamepad: &mut Gamepad,
    haptics: &mut Option<HidDevice>,
) {
    if let Some(output) = haptics.take() {
        backend.close_output(output);
    }
    let input = std::mem::replace(gamepad, std::ptr::null_mut());
    if !input.is_null() {
        backend.close_gamepad_handle(input);
    }
}

/// Replace the SDL input handle and rebuild every optional resource attached
/// to it. A missing HID output collection never prevents input from reopening.
fn reopen_pad_resources<B: PadLifecycleBackend>(
    backend: &B,
    id: u32,
    gamepad: &mut Gamepad,
    haptics: &mut Option<HidDevice>,
    gyro_requested: bool,
    gyro_was_enabled: bool,
    accelerometer_requested: bool,
    accelerometer_was_enabled: bool,
    haptics_requested: bool,
) -> Option<(bool, bool)> {
    close_pad_resources(backend, gamepad, haptics);

    let replacement = backend.open_gamepad_handle(id);
    if replacement.is_null() {
        return None;
    }
    *gamepad = replacement;

    let gyro_enabled = if gyro_requested {
        reenable_sensor(backend, replacement, SDL_SENSOR_GYRO, gyro_was_enabled)
    } else {
        false
    };
    let accelerometer_enabled = if accelerometer_requested {
        reenable_sensor(backend, replacement, SDL_SENSOR_ACCEL, accelerometer_was_enabled)
    } else {
        false
    };
    *haptics = open_requested_haptics(backend, haptics_requested, id);

    Some((gyro_enabled, accelerometer_enabled))
}

fn open_requested_haptics<B: HapticsBackend>(backend: &B, requested: bool, id: u32) -> Option<B::Handle> {
    requested.then(|| backend.open_output(id)).flatten()
}

/// Failed writes close only the optional HID output handle; input stays live.
fn write_haptics_or_close<B: HapticsBackend>(backend: &B, handle: &mut Option<B::Handle>, side: TritonTrackpadSide, effect: super::steam::HapticEffect, kind: super::steam::HapticReportKind, script_id: u8) -> Result<usize, c_int> {
    let Some(open) = *handle else { return Err(-1) };
    match backend.write_output(open, side, effect, kind, script_id) {
        Ok(written) => Ok(written),
        Err(error) => {
            if let Some(open) = handle.take() { backend.close_output(open); }
            Err(error)
        }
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

    thread_local! {
        static FAKE_HID_NULL_PATH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static FAKE_HID_NULL_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static FAKE_HID_WRITE_RESULT: std::cell::Cell<c_int> = const { std::cell::Cell::new(4) };
        static FAKE_HID_CLOSE_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    unsafe extern "C" fn fake_hid_path(_id: u32) -> *const c_char {
        FAKE_HID_NULL_PATH.with(|value| {
            if value.get() { std::ptr::null() } else { c"fake-device".as_ptr() }
        })
    }

    unsafe extern "C" fn fake_hid_open(_path: *const c_char) -> HidDevice {
        FAKE_HID_NULL_OPEN.with(|value| {
            if value.get() { std::ptr::null_mut() } else { 1usize as HidDevice }
        })
    }

    unsafe extern "C" fn fake_hid_write(_handle: HidDevice, _data: *const u8, _len: usize) -> c_int {
        FAKE_HID_WRITE_RESULT.with(std::cell::Cell::get)
    }

    unsafe extern "C" fn fake_hid_close(_handle: HidDevice) {
        FAKE_HID_CLOSE_COUNT.with(|value| value.set(value.get() + 1));
    }

    fn fake_hid_api() -> HidApi {
        HidApi {
            get_joystick_path_for_id: fake_hid_path,
            open_path: fake_hid_open,
            write: fake_hid_write,
            close: fake_hid_close,
        }
    }

    fn fake_export(name: &CStr) -> Option<Export> {
        Some(unsafe {
            if name == c"SDL_GetJoystickPathForID" {
                std::mem::transmute::<unsafe extern "C" fn(u32) -> *const c_char, Export>(fake_hid_path)
            } else if name == c"SDL_hid_open_path" {
                std::mem::transmute::<unsafe extern "C" fn(*const c_char) -> HidDevice, Export>(fake_hid_open)
            } else if name == c"SDL_hid_write" {
                std::mem::transmute::<unsafe extern "C" fn(HidDevice, *const u8, usize) -> c_int, Export>(fake_hid_write)
            } else if name == c"SDL_hid_close" {
                std::mem::transmute::<unsafe extern "C" fn(HidDevice), Export>(fake_hid_close)
            } else {
                return None;
            }
        })
    }

    #[test]
    fn missing_hidapi_exports_disable_only_the_optional_transport() {
        for missing in [
            c"SDL_GetJoystickPathForID",
            c"SDL_hid_open_path",
            c"SDL_hid_write",
            c"SDL_hid_close",
        ] {
            let hid = bind_hid_api(|name| {
                if name == missing {
                    Err(format!("missing {}", name.to_string_lossy()))
                } else {
                    fake_export(name).ok_or_else(|| "unknown export".to_owned())
                }
            });
            assert!(hid.is_none(), "missing export {} must disable HID output", missing.to_string_lossy());
        }
    }

    #[test]
    fn fake_hid_null_path_and_open_failure_return_no_handle() {
        let hid = fake_hid_api();
        FAKE_HID_NULL_PATH.with(|value| value.set(true));
        assert!(hid.open(42).is_none());
        FAKE_HID_NULL_PATH.with(|value| value.set(false));

        FAKE_HID_NULL_OPEN.with(|value| value.set(true));
        assert!(hid.open(42).is_none());
        FAKE_HID_NULL_OPEN.with(|value| value.set(false));
    }

    #[test]
    fn fake_hid_short_write_is_rejected_and_handle_can_be_reopened() {
        let hid = fake_hid_api();
        FAKE_HID_CLOSE_COUNT.with(|value| value.set(0));

        let handle = hid.open(42).expect("fake HID open succeeds");
        FAKE_HID_WRITE_RESULT.with(|value| value.set(3));
        assert_eq!(hid.write_report(handle, &[0x82, 0, 1, 0xFD]), Err(3));
        hid.close(handle);
        FAKE_HID_CLOSE_COUNT.with(|value| assert_eq!(value.get(), 1));

        FAKE_HID_WRITE_RESULT.with(|value| value.set(4));
        let reopened = hid.open(42).expect("fake HID handle reopens");
        assert_eq!(hid.write_report(reopened, &[0x82, 0, 1, 0xFD]), Ok(4));
        hid.close(reopened);
        FAKE_HID_CLOSE_COUNT.with(|value| assert_eq!(value.get(), 2));
    }

    #[derive(Default)]
    struct FakeHapticsBackend {
        open_ok: std::cell::Cell<bool>,
        write_result: std::cell::Cell<c_int>,
        next: std::cell::Cell<usize>,
        closed: std::cell::RefCell<Vec<usize>>,
    }

    impl HapticsBackend for FakeHapticsBackend {
        type Handle = usize;
        fn open_output(&self, _id: u32) -> Option<usize> {
            if !self.open_ok.get() { return None; }
            let handle = self.next.get() + 1;
            self.next.set(handle);
            Some(handle)
        }
        fn close_output(&self, handle: usize) { self.closed.borrow_mut().push(handle); }
        fn write_output(&self, _handle: usize, _side: TritonTrackpadSide, _effect: super::super::steam::HapticEffect, _kind: super::super::steam::HapticReportKind, _script_id: u8) -> Result<usize, c_int> {
            let written = self.write_result.get();
            if hid_write_succeeded(written, TRITON_HAPTIC_COMMAND_REPORT_LEN) { Ok(written as usize) } else { Err(written) }
        }
    }

    #[test]
    fn fake_hid_output_failure_closes_and_reopens_only_the_optional_handle() {
        use super::super::steam::{HapticEffect, HapticReportKind};
        let backend = FakeHapticsBackend {
            open_ok: std::cell::Cell::new(true),
            write_result: std::cell::Cell::new(3),
            ..FakeHapticsBackend::default()
        };
        let mut output = open_requested_haptics(&backend, true, 44);
        assert_eq!(output, Some(1));
        let effect = HapticEffect { command: 1, gain_db: -3 };
        assert_eq!(write_haptics_or_close(&backend, &mut output, TritonTrackpadSide::Left, effect, HapticReportKind::Command, 1), Err(3));
        assert_eq!(output, None);
        assert_eq!(*backend.closed.borrow(), vec![1]);

        backend.write_result.set(4);
        output = open_requested_haptics(&backend, true, 44);
        assert_eq!(output, Some(2));
        assert_eq!(write_haptics_or_close(&backend, &mut output, TritonTrackpadSide::Right, effect, HapticReportKind::Command, 1), Ok(4));
        assert_eq!(output, Some(2));
    }

    #[test]
    fn absent_fake_hid_output_does_not_block_ordinary_gamepad_input() {
        let backend = FakeHapticsBackend::default();
        let output = open_requested_haptics(&backend, true, 44);
        let raw = Raw { buttons: buttons_from(|button| button == 0), axes: [8192, 0, 0, 0, 0, 0] };
        assert!(output.is_none());
        assert_eq!(raw.state().buttons, A);
        assert!(raw.state().left_x > 0.24);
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

    fn focused(&self) -> bool {
        host::focused()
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
fn sdl() -> Result<(Api, String, bool), String> {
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
    }
    // Do not change process-wide SDL event enablement or consume the host's
    // queue. Observe sensor updates only when Steam input is enabled and the
    // host has already enabled this event type.
    let sensor_watch_installed = if super::steam::enabled() {
        if unsafe { (api.event_enabled)(SDL_EVENT_GAMEPAD_SENSOR_UPDATE) } {
            *sensor_event_samples()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = [None; PADS];
            // SAFETY: callback uses a process-lifetime buffer and null userdata.
            let installed = unsafe {
                (api.add_event_watch)(sensor_event_watch, std::ptr::null_mut())
            };
            if !installed {
                tracing::warn!(
                    "host pads: SDL sensor event watch could not be installed: {}",
                    api.error()
                );
            }
            installed
        } else {
            tracing::warn!(
                "host pads: SDL sensor events are disabled by the host; Steam gyro input will be unavailable"
            );
            false
        }
    } else {
        false
    };
    // SAFETY: as above.
    let version = api.version;
    let what = format!(
        "SDL {}.{}.{} ({})",
        version / 1_000_000,
        version / 1000 % 1000,
        version % 1000,
        path.display()
    );
    Ok((api, what, sensor_watch_installed))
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
    /// Separate HID output handle for trackpad effects.
    haptics: Option<HidDevice>,
    /// Suppress repeated warnings until the optional output handle recovers.
    haptics_write_warned: bool,
    /// Earliest time to retry opening the optional HID output collection.
    haptics_reopen_after: Instant,
    touchpads: [TouchpadState; 2],
    touchpad_reopen_after: Instant,
}

struct SteamPad {
    processor: super::steam::Processor,
    settings: super::steam::Settings,
    gyro_requested: bool,
    gyro_enabled: bool,
    gyro_watchdog: SensorWatchdog,
    accelerometer_requested: bool,
    accelerometer_enabled: bool,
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

fn raw_button_is_forwarded(button: c_int, steam_left_mapper_enabled: bool) -> bool {
    button != SDL_GAMEPAD_BUTTON_TOUCHPAD || !steam_left_mapper_enabled
}

fn sensor_requested(requested: bool, event_watch_installed: bool) -> bool {
    requested && event_watch_installed
}

fn haptics_reopen_due(requested: bool, handle_open: bool, now: Instant, retry_after: Instant) -> bool {
    requested && !handle_open && now >= retry_after
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GamepadLifecycleAction {
    Keep,
    Reopen,
    Disconnect,
}

/// Decide the next lifecycle transition without performing SDL calls.
/// connected is None only while a previous full reopen left the slot
/// temporarily without an SDL handle.
fn gamepad_lifecycle_action(
    listed: bool,
    connected: Option<bool>,
    now: Instant,
    retry_after: Instant,
) -> GamepadLifecycleAction {
    if !listed {
        return GamepadLifecycleAction::Disconnect;
    }
    match connected {
        Some(true) => GamepadLifecycleAction::Keep,
        Some(false) => GamepadLifecycleAction::Disconnect,
        None if now >= retry_after => GamepadLifecycleAction::Reopen,
        None => GamepadLifecycleAction::Keep,
    }
}

impl Raw {
    fn read(api: &Api, gamepad: Gamepad, steam_left_mapper_enabled: bool) -> Raw {
        // SAFETY: an open gamepad and SDL's button and axis numbers. When the
        // left-pad mapper is active, TOUCHPAD (20) is consumed as its click;
        // otherwise it retains its ordinary VIEW mapping.
        unsafe {
            Raw {
                buttons: buttons_from(|button| {
                    raw_button_is_forwarded(button, steam_left_mapper_enabled)
                        && (api.get_gamepad_button)(gamepad, button)
                }),
                axes: {
                    let axes = std::array::from_fn(|axis| (api.get_gamepad_axis)(gamepad, axis as c_int));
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
struct Thread<'a, B: ThreadPadBackend> {
    api: B,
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
    sensor_watch_installed: bool,
}

/// The thread that owns SDL: starts it, tells `ready` how it went, then
/// ticks for as long as the process runs.
fn run(ready: SyncSender<Result<String, String>>, shared: &Shared) {
    let (api, what, sensor_watch_installed) = match sdl() {
        Ok(started) => started,
        Err(why) => {
            let _ = ready.send(Err(why));
            return;
        }
    };
    let mut thread = Thread::<Api> {
        api,
        shared,
        pads: [const { None }; PADS],
        changes: [0; PADS],
        refused: Vec::new(),
        rumble_refused: false,
        steam_settings: super::steam::Settings::from_env(),
        sensor_watch_installed,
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

impl<B: ThreadPadBackend> Thread<'_, B> {
    fn tick(&mut self) {
        pump();
        // SAFETY: SDL's call, on its thread.
        self.api.update_gamepads_backend();
        self.plug();
        self.read();
        self.rumble();
    }

    /// Closes the pads that went, opens those that came.
    fn plug(&mut self) {
        let Some(listed) = self.api.list_gamepads() else {
            return;
        };
        for slot in 0..PADS {
            let pending_reopen = self.pads[slot]
                .as_ref()
                .filter(|pad| pad.gamepad.is_null())
                .map(|pad| {
                    (
                        pad.id,
                        pad.name.clone(),
                        gamepad_lifecycle_action(
                            listed.contains(&pad.id),
                            None,
                            Instant::now(),
                            pad.touchpad_reopen_after,
                        ),
                    )
                });
            if let Some((_id, name, action)) = pending_reopen {
                match action {
                    GamepadLifecycleAction::Keep => {}
                    GamepadLifecycleAction::Reopen => self.reopen_steam_gamepad(slot),
                    GamepadLifecycleAction::Disconnect => {
                        tracing::info!(slot, "host pads: disconnected while recovering: {name}");
                        let pad = self.pads[slot].take().expect("checked above");
                        let mut gamepad = pad.gamepad;
                        let mut haptics = pad.haptics;
                        close_pad_resources(&self.api, &mut gamepad, &mut haptics);
                        lock(&self.shared.pads)[slot] = None;
                    }
                }
                continue;
            }

            let Some(pad) = self.pads[slot].as_ref() else {
                continue;
            };
            let id = pad.id;
            // SAFETY: an open gamepad.
            let connected = self.api.is_gamepad_connected(pad.gamepad);
            if gamepad_lifecycle_action(listed.contains(&id), Some(connected), Instant::now(), Instant::now())
                == GamepadLifecycleAction::Keep
            {
                continue;
            }
            tracing::info!(slot, "host pads: disconnected: {}", pad.name);
            let pad = self.pads[slot].take().expect("checked above");
            let mut gamepad = pad.gamepad;
            let mut haptics = pad.haptics;
            close_pad_resources(&self.api, &mut gamepad, &mut haptics);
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
            let gamepad = self.api.open_gamepad_handle(id);
            if gamepad.is_null() {
                tracing::warn!(
                    id,
                    "host pads: SDL did not open a pad, it is left out: {}",
                    self.api.error_message()
                );
                self.refused.push(id);
                continue;
            }
            // SAFETY: an open gamepad; its name or null.
            let name = self.api.gamepad_name(gamepad);
            let is_playstation = is_playstation_name(&name);
            // SDL's public VID/PID API is stable since SDL 3.2. Identify Triton
            // by hardware IDs, never by its localized/display name.
            let (vendor, product) = self.api.device_ids(id);
            let is_steam = super::steam::is_device(vendor, product);
            tracing::info!(slot, is_playstation, is_steam, vendor = format_args!("{vendor:#06x}"), product = format_args!("{product:#06x}"), "host pads: connected: {name}");
            let steam_mapper_enabled = steam_features_enabled(
                self.api.sdl_version(),
                is_steam,
                self.steam_settings.enabled,
            );
            if is_steam && self.steam_settings.enabled && !steam_mapper_enabled {
                tracing::warn!(
                    slot,
                    sdl_version = self.api.sdl_version(),
                    "Steam Controller extended input requires SDL 3.4.20; keeping ordinary SDL gamepad input enabled"
                );
            }
            let steam_left_mapper_enabled = steam_mapper_enabled
                && self.steam_settings.left_touchpad_mapper_enabled();
            let raw = self.api.read_raw(gamepad, steam_left_mapper_enabled);
            let state = raw.state();
            let haptics_requested = steam_features_enabled(
                self.api.sdl_version(),
                is_steam,
                self.steam_settings.haptics_enabled(),
            );
            let haptics = open_requested_haptics(&self.api, haptics_requested, id);
            let haptics_open_failed = haptics_requested && haptics.is_none();
            if haptics_open_failed {
                tracing::warn!(slot, "Steam Controller raw HID haptics unavailable: SDL HIDAPI output handle could not be opened; retrying with backoff");
            }
            let steam = if steam_mapper_enabled {
                let wants_gyro = sensor_requested(
                    self.steam_settings.gyro_enabled(),
                    self.sensor_watch_installed,
                );
                let gyro_enabled = enable_requested_sensor(&self.api, gamepad, wants_gyro, SDL_SENSOR_GYRO);
                if wants_gyro && !gyro_enabled {
                    tracing::warn!(slot, "Steam Controller gyro is unavailable; touchpads and buttons remain enabled");
                }
                let wants_accelerometer = sensor_requested(
                    self.steam_settings.accelerometer_enabled(),
                    self.sensor_watch_installed,
                );
                let accelerometer_enabled = enable_requested_sensor(&self.api, gamepad, wants_accelerometer, SDL_SENSOR_ACCEL);
                if wants_accelerometer && !accelerometer_enabled {
                    tracing::warn!(slot, "Steam Controller accelerometer is unavailable; shake actions remain inactive");
                }
                Some(SteamPad {
                    processor: super::steam::Processor::default(),
                    settings: self.steam_settings,
                    gyro_requested: wants_gyro,
                    gyro_enabled,
                    gyro_watchdog: SensorWatchdog::new(Instant::now()),
                    accelerometer_requested: wants_accelerometer,
                    accelerometer_enabled,
                })
            } else {
                None
            };
            if steam_mapper_enabled {
                let touchpads = self.api.touchpad_count(gamepad);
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
                haptics_write_warned: haptics_open_failed,
                haptics_reopen_after: Instant::now() + HAPTICS_REOPEN_BACKOFF,
                touchpads: [TouchpadState::default(), TouchpadState::default()],
                touchpad_reopen_after: Instant::now(),
            });
            self.changes[slot] = self.changes[slot].wrapping_add(1);
            lock(&self.shared.pads)[slot] = Some(Snapshot {
                id,
                state,
                down: if steam_mapper_enabled { state_down(state) } else { raw.down() },
                changes: self.changes[slot],
                is_playstation,
            });
        }
    }

    /// The open pads' states into the snapshot.
    fn read(&mut self) {
        // Only transfer samples when a Steam sensor stream is requested;
        // the SDL event queue itself remains owned by the host.
        let read_sensors = self.pads.iter().flatten().any(|pad| {
            !pad.gamepad.is_null()
                && pad.steam.as_ref().is_some_and(|steam| {
                    steam.gyro_requested || steam.accelerometer_enabled
                })
        });
        let sensor_samples = if read_sensors && self.sensor_watch_installed {
            take_sensor_samples()
        } else {
            [None; PADS]
        };
        let mut changed = [None; PADS];
        let mut reopen_touchpads = [false; PADS];
        for (slot, pad) in self.pads.iter_mut().enumerate() {
            let Some(pad) = pad else {
                continue;
            };
            if pad.gamepad.is_null() {
                continue;
            }
            let now = Instant::now();
            let haptics_requested = pad.steam.as_ref()
                .is_some_and(|steam| steam.settings.haptics_enabled());
            if haptics_reopen_due(haptics_requested, pad.haptics.is_some(), now, pad.haptics_reopen_after) {
                pad.haptics = self.api.open_output(pad.id);
                if pad.haptics.is_some() {
                    pad.haptics_write_warned = false;
                    tracing::info!(slot, "Steam Controller raw HID haptics output handle reopened");
                } else {
                    pad.haptics_reopen_after = now + HAPTICS_REOPEN_BACKOFF;
                    if !pad.haptics_write_warned {
                        tracing::warn!(slot, "Steam Controller raw HID haptics output handle reopen failed; retrying after backoff");
                    }
                    pad.haptics_write_warned = true;
                }
            }
            let steam_left_mapper_enabled = pad.steam.as_ref()
                .is_some_and(|steam| steam.settings.left_touchpad_mapper_enabled());
            let raw = self.api.read_raw(pad.gamepad, steam_left_mapper_enabled);
            let mut state = raw.state();
            let mut down = raw.down();
            if let Some(steam) = &mut pad.steam {
                let sample = sensor_samples.iter().flatten().find(|sample| sample.which == pad.id);
                let mut gyro = sample.and_then(|sample| sample.gyro);

                if let Some((_, timestamp)) = gyro {
                    if steam.gyro_watchdog.note_sample(timestamp, now) {
                        tracing::info!(slot, "Steam Controller gyro sensor events resumed");
                    }
                }

                // Sensor events can stop while SDL still reports the gamepad
                // connected. Re-arm only the gyro sensor; the gamepad handle,
                // touchpad state and general input path remain untouched.
                if steam.gyro_requested
                    && steam.gyro_watchdog.should_retry(steam.gyro_enabled, now)
                {
                    let reenabled = reenable_sensor(&self.api, pad.gamepad, SDL_SENSOR_GYRO, steam.gyro_enabled);
                    steam.gyro_enabled = reenabled;
                    let attempt = steam.gyro_watchdog.retry_attempted(now);
                    steam.processor.reset_gyro_timestamp();
                    // Do not process the pre-restart event as the first sample
                    // of the new sensor stream.
                    gyro = None;
                    if reenabled {
                        tracing::warn!(
                            slot,
                            attempt,
                            "Steam Controller gyro stream stalled; sensor was re-enabled"
                        );
                    } else {
                        tracing::warn!(
                            slot,
                            attempt,
                            error = %self.api.error_message(),
                            "Steam Controller gyro sensor recovery failed; will retry"
                        );
                    }
                }

                if !steam.gyro_enabled {
                    gyro = None;
                }
                let accelerometer = if steam.accelerometer_enabled {
                    sample.and_then(|sample| sample.accelerometer)
                } else { None };

                let left_sample = self.api.read_touchpad(pad.gamepad, 0);
                let left_update = pad.touchpads[0].update(left_sample, now);
                if let Some(error) = left_update.error.as_deref() {
                    tracing::warn!(
                        slot,
                        side = "left",
                        %error,
                        "Steam Controller touchpad read failed; holding the last contact briefly"
                    );
                } else if left_update.recovered {
                    tracing::info!(slot, side = "left", "Steam Controller touchpad reads resumed");
                }

                let right_sample = self.api.read_touchpad(pad.gamepad, 1);
                let right_update = pad.touchpads[1].update(right_sample, now);
                if let Some(error) = right_update.error.as_deref() {
                    tracing::warn!(
                        slot,
                        side = "right",
                        %error,
                        "Steam Controller touchpad read failed; holding the last contact briefly"
                    );
                } else if right_update.recovered {
                    tracing::info!(slot, side = "right", "Steam Controller touchpad reads resumed");
                }

                if now >= pad.touchpad_reopen_after
                    && pad.touchpads.iter().any(|touchpad| touchpad.should_reopen(now))
                {
                    reopen_touchpads[slot] = true;
                    pad.touchpad_reopen_after = now + TOUCHPAD_REOPEN_BACKOFF;
                }

                let input = self.api.steam_input(
                    pad.gamepad,
                    left_update.touch,
                    right_update.touch,
                    gyro,
                    accelerometer,
                );
                let output = steam.processor.update(input, state, steam.settings);
                state = output.pad;
                down = state_down(state);
                if output.mouse_delta != [0, 0] {
                    crate::mouselook::add_controller_delta(output.mouse_delta[0], output.mouse_delta[1]);
                }
                if pad.haptics.is_some() {
                    for (side, effect) in [
                        (TritonTrackpadSide::Left, output.haptics.left),
                        (TritonTrackpadSide::Right, output.haptics.right),
                    ] {
                        let Some(effect) = effect else { continue };
                        let effect = effect.with_intensity(steam.settings.haptic_intensity_percent);
                        match write_haptics_or_close(
                            &self.api, &mut pad.haptics, side, effect,
                            steam.settings.haptic_report, steam.settings.haptic_script_id,
                        ) {
                            Ok(_) => {
                                if pad.haptics_write_warned {
                                    tracing::info!(slot, "Steam Controller trackpad haptic HID writes resumed");
                                    pad.haptics_write_warned = false;
                                }
                            }
                            Err(written) => {
                                pad.haptics_reopen_after = now + HAPTICS_REOPEN_BACKOFF;
                                if !pad.haptics_write_warned {
                                    tracing::warn!(
                                        slot,
                                        side = side.report_value(),
                                        command = effect.command,
                                        gain_db = effect.gain_db,
                                        written,
                                        "Steam Controller trackpad haptic HID write failed; closed the output handle and scheduled a retry"
                                    );
                                }
                                pad.haptics_write_warned = true;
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
        // Reopen outside the read loop so the SDL gamepad handle can be
        // replaced without invalidating the current mutable pad borrow.
        for (slot, reopen) in reopen_touchpads.into_iter().enumerate() {
            if reopen {
                self.reopen_steam_gamepad(slot);
            }
        }
    }

    /// Fully closes and reopens one Steam gamepad after sustained touchpad
    /// read failures. SDL_OpenGamepad returns the already-open object with an
    /// incremented reference count, so closing the old handle first is required
    /// to create a fresh SDL gamepad/joystick instance.
    fn reopen_steam_gamepad(&mut self, slot: usize) {
        let now = Instant::now();
        let Some(pad) = self.pads[slot].as_mut() else {
            return;
        };
        let id = pad.id;

        if let Some((request, _)) = pad.rumble {
            let (low, high) = request.speeds();
            if low != 0 || high != 0 {
                // SAFETY: the existing gamepad is open on this SDL thread.
                if !pad.gamepad.is_null() {
                    self.api.rumble_gamepad_backend(pad.gamepad, 0, 0, 0);
                }
            }
        }
        let (gyro_requested, gyro_was_enabled, accelerometer_requested, accelerometer_was_enabled) =
            pad.steam.as_ref().map_or((false, false, false, false), |steam| (
                steam.gyro_requested,
                steam.gyro_enabled,
                steam.accelerometer_requested,
                steam.accelerometer_enabled,
            ));
        let haptics_requested = pad.steam.as_ref()
            .is_some_and(|steam| steam.settings.haptics_enabled());
        lock(&self.shared.pads)[slot] = None;

        let Some((gyro_enabled, accelerometer_enabled)) = reopen_pad_resources(
            &self.api,
            id,
            &mut pad.gamepad,
            &mut pad.haptics,
            gyro_requested,
            gyro_was_enabled,
            accelerometer_requested,
            accelerometer_was_enabled,
            haptics_requested,
        ) else {
            pad.touchpad_reopen_after = now + TOUCHPAD_REOPEN_BACKOFF;
            tracing::warn!(
                slot,
                id,
                error = %self.api.error_message(),
                "Steam Controller SDL gamepad reopen failed; retrying after backoff"
            );
            return;
        };

        let steam_left_mapper_enabled = pad.steam.as_ref()
            .is_some_and(|steam| steam.settings.left_touchpad_mapper_enabled());
        pad.raw = self.api.read_raw(pad.gamepad, steam_left_mapper_enabled);
        pad.state = pad.raw.state();
        pad.touchpads = [TouchpadState::default(), TouchpadState::default()];
        pad.touchpad_reopen_after = now + TOUCHPAD_REOPEN_BACKOFF;

        if let Some(steam) = &mut pad.steam {
            steam.processor = super::steam::Processor::default();

            steam.gyro_enabled = gyro_enabled;
            steam.gyro_watchdog = SensorWatchdog::new(now);
            steam.accelerometer_enabled = accelerometer_enabled;
        }

        let haptics_open_failed = haptics_requested && pad.haptics.is_none();
        if haptics_open_failed {
            tracing::warn!(slot, "Steam Controller trackpad haptics could not reopen after input handle recovery; retrying with backoff");
        }
        pad.haptics_write_warned = haptics_open_failed;
        pad.haptics_reopen_after = now + HAPTICS_REOPEN_BACKOFF;
        pad.rumble = pad.rumble.map(|(request, _)| {
            (request, now.checked_sub(RUMBLE_RESEND).unwrap_or(now))
        });

        let state = pad.state;
        let down = if pad.steam.is_some() { state_down(state) } else { pad.raw.down() };
        let is_playstation = is_playstation_name(&pad.name);
        self.changes[slot] = self.changes[slot].wrapping_add(1);
        lock(&self.shared.pads)[slot] = Some(Snapshot {
            id,
            state,
            down,
            changes: self.changes[slot],
            is_playstation,
        });
        tracing::warn!(slot, id, "Steam Controller SDL gamepad was fully reopened after sustained touchpad read failures");
    }

    /// Sends the speeds the title asked for, and again those held (a request
    /// for an empty slot is dropped, as XInput's fails); 0, 0 stops.
    fn rumble(&mut self) {
        let mut asked = std::mem::take(&mut *lock(&self.shared.rumble));
        for (slot, pad) in self.pads.iter_mut().enumerate() {
            let Some(pad) = pad else {
                continue;
            };
            if pad.gamepad.is_null() {
                // Preserve requests received during the bounded reopen window.
                // Do not overwrite a newer request posted after the mailbox was
                // drained at the start of this tick.
                if let Some(request) = asked[slot].take() {
                    let mut pending = lock(&self.shared.rumble);
                    if pending[slot].is_none() {
                        pending[slot] = Some(request);
                    }
                }
                continue;
            }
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
            let sent = self.api.rumble_gamepad_backend(
                pad.gamepad,
                low,
                high,
                if stop { 0 } else { RUMBLE_HOLD_MS },
            );
            if !sent && !self.rumble_refused {
                self.rumble_refused = true;
                tracing::warn!(
                    slot,
                    "host pads: SDL refused a rumble, the pad stays still: {}",
                    self.api.error_message()
                );
            }
            pad.rumble = (!stop).then(|| (request, Instant::now()));
        }
    }

    /// Closes the pads and releases only this module's SDL event observer.
    fn stop(&mut self) {
        if self.sensor_watch_installed {
            self.api.remove_sensor_watch();
            self.sensor_watch_installed = false;
        }
        for pad in self.pads.iter_mut().filter_map(Option::take) {
            if let Some(handle) = pad.haptics {
                self.api.close_output(handle);
            }
            // SAFETY: an open gamepad, closed once.
            if !pad.gamepad.is_null() {
                self.api.close_gamepad_handle(pad.gamepad);
            }
        }
        // SAFETY: SDL's call, on the thread that started it.
        self.api.quit_sdl();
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
    fn gamepad_lifecycle_keeps_live_handles_and_disconnects_removed_or_lost_pads() {
        use GamepadLifecycleAction::{Disconnect, Keep, Reopen};

        let now = Instant::now();
        assert_eq!(gamepad_lifecycle_action(true, Some(true), now, now), Keep);
        assert_eq!(gamepad_lifecycle_action(false, Some(true), now, now), Disconnect);
        assert_eq!(gamepad_lifecycle_action(true, Some(false), now, now), Disconnect);
        assert_eq!(gamepad_lifecycle_action(false, None, now, now), Disconnect);
        assert_eq!(gamepad_lifecycle_action(true, None, now, now + TOUCHPAD_REOPEN_BACKOFF), Keep);
        assert_eq!(gamepad_lifecycle_action(true, None, now + TOUCHPAD_REOPEN_BACKOFF, now + TOUCHPAD_REOPEN_BACKOFF), Reopen);
    }

    #[test]
    fn gamepad_reconnect_waits_for_backoff_and_retries_until_handle_returns() {
        use GamepadLifecycleAction::{Keep, Reopen};

        let now = Instant::now();
        let retry_after = now + TOUCHPAD_REOPEN_BACKOFF;
        assert_eq!(
            gamepad_lifecycle_action(true, None, now, retry_after),
            Keep,
            "a failed reopen must leave the slot pending during backoff"
        );
        assert_eq!(
            gamepad_lifecycle_action(true, None, retry_after, retry_after),
            Reopen,
            "a still-listed device is retried when its backoff expires"
        );
        assert_eq!(
            gamepad_lifecycle_action(true, Some(true), retry_after, retry_after),
            Keep,
            "once the replacement handle exists, the slot returns to the live state"
        );
    }

    #[test]
    fn haptics_output_handle_retries_only_after_backoff_and_when_enabled() {
        let now = Instant::now();
        let retry_after = now + HAPTICS_REOPEN_BACKOFF;

        assert!(!haptics_reopen_due(false, false, retry_after, now));
        assert!(!haptics_reopen_due(true, true, retry_after, now));
        assert!(!haptics_reopen_due(true, false, now, retry_after));
        assert!(haptics_reopen_due(true, false, retry_after, retry_after));
    }

    #[test]
    fn sensor_streams_require_an_installed_passive_event_watch() {
        assert!(!sensor_requested(false, false));
        assert!(!sensor_requested(false, true));
        assert!(!sensor_requested(true, false));
        assert!(sensor_requested(true, true));
    }

    #[test]
    fn sensor_event_watch_captures_samples_without_filtering_events() {
        *sensor_event_samples()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = [None; PADS];

        let mut event = SdlEvent {
            sensor: sensor_event(17, SDL_SENSOR_GYRO, 100, [1.0, 2.0, 3.0]),
        };
        // SDL_AddEventWatch ignores the callback's return value; returning
        // true also documents that this observer never vetoes the event.
        assert!(unsafe {
            sensor_event_watch(std::ptr::null_mut(), &mut event)
        });

        let samples = take_sensor_samples();
        assert_eq!(
            samples.iter().flatten().find(|sample| sample.which == 17).and_then(|sample| sample.gyro),
            Some(([1.0, 2.0, 3.0], 100))
        );

        let mut unrelated = SdlEvent {
            sensor: sensor_event(17, SDL_SENSOR_GYRO, 110, [4.0, 5.0, 6.0]),
        };
        // Non-sensor events are ignored by the watch's type guard.
        unrelated.sensor._type = 0x100;
        assert!(unsafe {
            sensor_event_watch(std::ptr::null_mut(), &mut unrelated)
        });
        assert!(take_sensor_samples().iter().all(Option::is_none));
    }

    #[test]
    fn triton_grip_touch_mapping_keeps_left_and_right_sides_distinct() {
        assert_eq!(SDL_GAMEPAD_BUTTON_LEFT_GRIP_TOUCH, SDL_GAMEPAD_BUTTON_MISC5);
        assert_eq!(SDL_GAMEPAD_BUTTON_RIGHT_GRIP_TOUCH, SDL_GAMEPAD_BUTTON_MISC6);
    }

    #[test]
    fn sdl_3_4_20_and_newer_enable_the_steam_controller_extension() {
        assert!(supported_sdl_version(3_004_020));
        assert!(!supported_sdl_version(3_004_018));
        assert!(supported_sdl_version(3_004_022));
        assert!(supported_sdl_version(3_006_000));

        assert!(steam_features_enabled(3_004_020, true, true));
        assert!(!steam_features_enabled(3_004_018, true, true));
        assert!(steam_features_enabled(3_004_022, true, true));
        assert!(steam_features_enabled(3_006_000, true, true));
        assert!(!steam_features_enabled(3_004_020, false, true));
        assert!(!steam_features_enabled(3_004_020, true, false));
    }

    #[test]
    fn unsupported_sdl_version_keeps_ordinary_gamepad_mapping_available() {
        let steam_mapper_enabled = steam_features_enabled(3_004_018, true, true);
        assert!(!steam_mapper_enabled);

        assert!(raw_button_is_forwarded(SDL_GAMEPAD_BUTTON_TOUCHPAD, steam_mapper_enabled));
        let raw = Raw {
            buttons: buttons_from(|button| {
                raw_button_is_forwarded(button, steam_mapper_enabled)
                    && matches!(button, 0 | SDL_GAMEPAD_BUTTON_TOUCHPAD)
            }),
            axes: [16_384, -16_384, 0, 0, 0, 0],
        };
        let state = raw.state();
        assert_eq!(state.buttons, A | VIEW);
        assert!(state.left_x > 0.49 && state.left_x < 0.51);
        assert!(state.left_y > 0.49 && state.left_y < 0.51);
        assert_eq!(raw.down() & 0x0020, 0x0020);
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
    fn last_arriving_gyro_sample_wins_per_joystick_instance() {
        let mut samples = [None; PADS];
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 100, [1.0, 0.0, 0.0]));
        retain_latest_sensor_sample(&mut samples, sensor_event(19, SDL_SENSOR_GYRO, 110, [0.0, 1.0, 0.0]));
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 120, [0.0, 0.0, 1.0]));
        assert_eq!(samples[0].and_then(|s| s.gyro), Some(([0.0, 0.0, 1.0], 120)));
        assert_eq!(samples[1].and_then(|s| s.gyro), Some(([0.0, 1.0, 0.0], 110)));
    }

    #[test]
    fn gyro_timestamp_regression_in_one_batch_keeps_the_later_event() {
        let mut samples = [None; PADS];
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 900, [1.0, 0.0, 0.0]));
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 12, [0.0, 1.0, 0.0]));
        assert_eq!(samples[0].and_then(|sample| sample.gyro), Some(([0.0, 1.0, 0.0], 12)));
    }

    #[test]
    fn gyro_watchdog_rearms_only_after_a_stall_and_backs_off() {
        let start = Instant::now();
        let mut watchdog = SensorWatchdog::new(start);
        assert!(!watchdog.should_retry(true, start + Duration::from_millis(749)));
        assert!(watchdog.should_retry(true, start + Duration::from_millis(750)));

        let first_retry = start + Duration::from_millis(750);
        assert_eq!(watchdog.retry_attempted(first_retry), 1);
        assert!(!watchdog.should_retry(true, first_retry + Duration::from_secs(2)));
        assert!(watchdog.should_retry(true, first_retry + GYRO_SENSOR_RETRY_INTERVAL));

        let resumed_at = first_retry + GYRO_SENSOR_RETRY_INTERVAL + Duration::from_millis(5);
        assert!(watchdog.note_sample(10, resumed_at));
        assert!(
            !watchdog.note_sample(10, resumed_at + Duration::from_secs(1)),
            "a repeated sensor timestamp is not progress"
        );
        assert!(!watchdog.should_retry(true, resumed_at + Duration::from_millis(500)));
        assert!(watchdog.should_retry(true, resumed_at + GYRO_SENSOR_RETRY_INTERVAL));
    }

    #[test]
    fn failed_touchpad_reads_bridge_short_glitches_then_release() {
        let start = Instant::now();
        let mut state = TouchpadState::default();
        let contact = super::super::steam::Touch { down: true, x: 0.3, y: 0.7 };
        let first = state.update(Ok(contact), start);
        assert!(first.touch.down);
        assert!(first.error.is_none());

        let transient = state.update(
            Err("temporary SDL read failure".into()),
            start + Duration::from_millis(50),
        );
        assert!(transient.touch.down, "brief failure must not look like a finger-up event");
        assert!(transient.error.is_some());

        let still_inside_grace = state.update(Err("still failing".into()), start + TOUCHPAD_READ_GRACE);
        assert!(still_inside_grace.touch.down);
        assert!(still_inside_grace.error.is_none(), "warn once per failure streak");

        let expired = state.update(
            Err("still failing".into()),
            start + TOUCHPAD_READ_GRACE + Duration::from_millis(1),
        );
        assert!(!expired.touch.down, "a persistent read failure must not leave the contact stuck");

        let recovered = state.update(
            Ok(contact),
            start + TOUCHPAD_READ_GRACE + Duration::from_millis(2),
        );
        assert!(recovered.touch.down);
        assert!(recovered.recovered);
        assert!(recovered.error.is_none());

        let released = state.update(
            Ok(super::super::steam::Touch::default()),
            start + TOUCHPAD_READ_GRACE + Duration::from_millis(3),
        );
        assert!(!released.touch.down, "a successful down=false sample is an immediate real release");
    }

    #[test]
    fn persistent_touchpad_failures_request_reopen_then_clear_after_recovery() {
        let start = Instant::now();
        let mut state = TouchpadState::default();
        assert!(!state.should_reopen(start));

        state.update(Err("touchpad unavailable".into()), start);
        assert!(!state.should_reopen(start + TOUCHPAD_REOPEN_TIMEOUT - Duration::from_millis(1)));
        assert!(state.should_reopen(start + TOUCHPAD_REOPEN_TIMEOUT));

        let contact = super::super::steam::Touch { down: true, x: 0.4, y: 0.6 };
        state.update(Ok(contact), start + TOUCHPAD_REOPEN_TIMEOUT + Duration::from_millis(1));
        assert!(!state.should_reopen(start + TOUCHPAD_REOPEN_TIMEOUT + Duration::from_secs(10)));
    }

    #[test]
    fn touchpad_read_failure_without_a_cached_contact_stays_released() {
        let start = Instant::now();
        let mut state = TouchpadState::default();
        let failed = state.update(Err("unavailable".into()), start);
        assert!(!failed.touch.down);
        assert!(failed.error.is_some());
    }

    #[test]
    fn invalid_or_non_gyro_sensor_events_are_ignored() {
        let mut samples = [None; PADS];
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 0, [1.0, 0.0, 0.0]));
        let mut wrong_type = sensor_event(17, SDL_SENSOR_GYRO, 100, [1.0, 0.0, 0.0]);
        wrong_type._type = 0;
        retain_latest_sensor_sample(&mut samples, wrong_type);
        let wrong_sensor = sensor_event(17, 99, 100, [1.0, 0.0, 0.0]);
        retain_latest_sensor_sample(&mut samples, wrong_sensor);
        retain_latest_sensor_sample(&mut samples, sensor_event(17, SDL_SENSOR_GYRO, 120, [f32::NAN, 0.0, 0.0]));
        assert!(samples.iter().all(Option::is_none));
    }

    #[test]
    fn sensor_sample_buffer_keeps_one_entry_per_device_and_does_not_evict_when_full() {
        let mut samples = [None; PADS];
        for id in 1..=PADS as u32 {
            retain_latest_sensor_sample(
                &mut samples,
                sensor_event(id, SDL_SENSOR_GYRO, id as u64, [id as f32, 0.0, 0.0]),
            );
        }
        assert!(samples.iter().all(Option::is_some));

        let original = samples[0].unwrap();
        retain_latest_sensor_sample(
            &mut samples,
            sensor_event(1, SDL_SENSOR_GYRO, 99, [99.0, 0.0, 0.0]),
        );
        assert_eq!(samples[0].unwrap().gyro, Some(([99.0, 0.0, 0.0], 99)));

        retain_latest_sensor_sample(
            &mut samples,
            sensor_event((PADS + 1) as u32, SDL_SENSOR_GYRO, 100, [100.0, 0.0, 0.0]),
        );
        assert_eq!(samples[0].unwrap().which, original.which);
        assert_eq!(samples[1..].iter().flatten().count(), PADS - 1);
        assert!(samples.iter().flatten().all(|sample| sample.which <= PADS as u32));
    }

    #[test]
    fn null_event_watch_pointer_is_ignored_without_panicking() {
        assert!(unsafe { sensor_event_watch(std::ptr::null_mut(), std::ptr::null_mut()) });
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
    fn steam_touchpad_click_is_consumed_only_when_left_mapper_is_enabled() {
        // The helper receives the effective gate (mapper enabled AND left
        // touchpad enabled), so a false gate preserves SDL's normal View map.
        assert!(raw_button_is_forwarded(SDL_GAMEPAD_BUTTON_TOUCHPAD, false));
        // Only the active left-pad mapper consumes the physical click.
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
    fn passive_sensor_watch_preserves_event_for_the_host_queue() {
        use std::collections::VecDeque;

        // SDL event watches run before SDL queues the event. Model that
        // contract explicitly: the observer records a sample, then the
        // unchanged event remains available to the host's normal poll.
        let _ = take_sensor_samples();
        let mut host_queue = VecDeque::new();
        let mut event = SdlEvent {
            sensor: sensor_event(41, SDL_SENSOR_GYRO, 123, [0.1, 0.2, 0.3]),
        };
        assert!(unsafe { sensor_event_watch(std::ptr::null_mut(), &mut event) });
        host_queue.push_back(event);

        let observed = take_sensor_samples();
        assert_eq!(
            observed.iter().flatten().find(|sample| sample.which == 41).and_then(|sample| sample.gyro),
            Some(([0.1, 0.2, 0.3], 123))
        );
        let delivered_to_host = host_queue.pop_front().expect("watch must not consume the event");
        // SAFETY: this queue entry was created as a sensor event above.
        assert_eq!(unsafe { delivered_to_host.sensor._type }, SDL_EVENT_GAMEPAD_SENSOR_UPDATE);
        assert!(host_queue.is_empty());
    }

    #[derive(Default)]
    struct FakeGamepadApi {
        open_results: std::collections::VecDeque<bool>,
        next_handle: usize,
        open_calls: usize,
        close_calls: usize,
        owned_handles: std::collections::HashSet<usize>,
        connected_handles: std::collections::HashSet<usize>,
    }

    impl FakeGamepadApi {
        fn open(&mut self) -> Option<usize> {
            self.open_calls += 1;
            if !self.open_results.pop_front().unwrap_or(true) {
                return None;
            }
            self.next_handle += 1;
            let handle = self.next_handle;
            assert!(self.owned_handles.insert(handle));
            assert!(self.connected_handles.insert(handle));
            Some(handle)
        }

        fn close(&mut self, handle: usize) {
            assert!(
                self.owned_handles.remove(&handle),
                "a fake SDL gamepad handle must be closed exactly once"
            );
            self.connected_handles.remove(&handle);
            self.close_calls += 1;
        }
    }

    struct FakeGamepadSlot {
        handle: Option<usize>,
        retry_after: Instant,
    }

    impl FakeGamepadSlot {
        fn tick(&mut self, api: &mut FakeGamepadApi, listed: bool, now: Instant) {
            let connected = self.handle.map(|handle| api.connected_handles.contains(&handle));
            match gamepad_lifecycle_action(listed, connected, now, self.retry_after) {
                GamepadLifecycleAction::Keep => {}
                GamepadLifecycleAction::Disconnect => {
                    if let Some(handle) = self.handle.take() {
                        api.close(handle);
                    }
                }
                GamepadLifecycleAction::Reopen => {
                    self.handle = api.open();
                    if self.handle.is_none() {
                        self.retry_after = now + TOUCHPAD_REOPEN_BACKOFF;
                    }
                }
            }
        }
    }

    #[test]
    fn fake_sdl_gamepad_lifecycle_closes_once_and_reconnects_with_a_fresh_handle() {
        let now = Instant::now();
        let mut api = FakeGamepadApi::default();
        let first = api.open().expect("initial gamepad open");
        let mut slot = FakeGamepadSlot {
            handle: Some(first),
            retry_after: now,
        };

        slot.tick(&mut api, true, now);
        assert_eq!(slot.handle, Some(first));
        assert_eq!(api.close_calls, 0);

        slot.tick(&mut api, false, now);
        assert_eq!(slot.handle, None);
        assert_eq!(api.close_calls, 1);
        assert!(api.owned_handles.is_empty());

        // Reappearance creates a new SDL handle; it never reuses the closed one.
        slot.tick(&mut api, true, now);
        let replacement = slot.handle.expect("reconnected gamepad");
        assert_ne!(replacement, first);
        assert_eq!(api.open_calls, 2);
        assert_eq!(api.close_calls, 1);

        // A second removal still closes exactly one handle.
        slot.tick(&mut api, false, now);
        assert_eq!(api.close_calls, 2);
        assert!(api.owned_handles.is_empty());
    }

    #[test]
    fn fake_sdl_reopen_failure_retries_only_after_backoff() {
        let now = Instant::now();
        let mut api = FakeGamepadApi {
            open_results: [false, true].into_iter().collect(),
            ..FakeGamepadApi::default()
        };
        let mut slot = FakeGamepadSlot {
            handle: None,
            retry_after: now,
        };

        slot.tick(&mut api, true, now);
        assert!(slot.handle.is_none());
        assert_eq!(api.open_calls, 1);
        let retry_at = now + TOUCHPAD_REOPEN_BACKOFF;
        assert_eq!(slot.retry_after, retry_at);

        slot.tick(&mut api, true, retry_at - Duration::from_nanos(1));
        assert_eq!(api.open_calls, 1, "no retry before the backoff expires");
        assert!(slot.handle.is_none());

        slot.tick(&mut api, true, retry_at);
        assert!(slot.handle.is_some(), "the still-listed pad must recover");
        assert_eq!(api.open_calls, 2);
        assert_eq!(api.close_calls, 0);
    }

    #[test]
    fn fake_sdl_lost_handle_is_disconnected_and_closed_once() {
        let now = Instant::now();
        let mut api = FakeGamepadApi::default();
        let handle = api.open().unwrap();
        let mut slot = FakeGamepadSlot {
            handle: Some(handle),
            retry_after: now,
        };

        // SDL reports the still-listed device's handle as disconnected.
        api.connected_handles.remove(&handle);
        slot.tick(&mut api, true, now);
        assert!(slot.handle.is_none());
        assert_eq!(api.close_calls, 1, "SDL must release the owned handle even after disconnect");
        assert!(api.owned_handles.is_empty());
        // A second tick must not close the same handle again.
        slot.tick(&mut api, false, now);
        assert!(slot.handle.is_none());
        assert_eq!(api.close_calls, 1);
    }

    #[test]
    fn ordinary_sdl_input_survives_missing_optional_hid_transport() {
        // The optional output path can be absent while the independent SDL
        // gamepad path still maps buttons and axes normally.
        let steam_mapper_enabled = steam_features_enabled(3_004_018, true, true);
        let raw = Raw {
            buttons: buttons_from(|button| button == 0 || button == SDL_GAMEPAD_BUTTON_TOUCHPAD),
            axes: [16_384, -16_384, 0, 0, 0, 0],
        };
        let state = raw.state();
        assert!(!steam_mapper_enabled);
        assert_eq!(state.buttons, A | VIEW);
        assert!(state.left_x > 0.49 && state.left_y > 0.49);
        assert_eq!(raw.down() & 0x20, 0x20);
        // No HID handle is represented here; it is deliberately not an input
        // precondition. This guards the separation between the two transports.
        let haptics_handle: Option<usize> = None;
        assert!(haptics_handle.is_none());
    }

    #[derive(Default)]
    struct FakePadLifecycleBackend {
        calls: std::cell::RefCell<Vec<String>>,
        fail_gamepad_open: std::cell::Cell<bool>,
        fail_haptics_open: std::cell::Cell<bool>,
        fail_haptics_write: std::cell::Cell<bool>,
        sensor_available: std::cell::Cell<bool>,
        sensor_enable_succeeds: std::cell::Cell<bool>,
        listed: std::cell::Cell<bool>,
        fail_list_update: std::cell::Cell<bool>,
        connected: std::cell::Cell<bool>,
        open_calls: std::cell::Cell<usize>,
        next_gamepad_handle: std::cell::Cell<usize>,
        steam_device: std::cell::Cell<bool>,
        remove_watch_calls: std::cell::Cell<usize>,
        quit_calls: std::cell::Cell<usize>,
        input_buttons: std::cell::Cell<u32>,
    }

    impl FakePadLifecycleBackend {
        fn close_gamepad_count(&self) -> usize {
            self.calls.borrow().iter().filter(|call| call.starts_with("close_gamepad:")).count()
        }
    }

    impl SensorBackend for FakePadLifecycleBackend {
        type Handle = Gamepad;

        fn has_sensor(&self, _handle: Gamepad, sensor: c_int) -> bool {
            self.calls.borrow_mut().push(format!("has_sensor:{sensor}"));
            self.sensor_available.get()
        }

        fn set_sensor_enabled(&self, handle: Gamepad, sensor: c_int, enabled: bool) -> bool {
            self.calls.borrow_mut().push(format!(
                "sensor:{}:{sensor}:{enabled}",
                handle as usize
            ));
            !enabled || self.sensor_enable_succeeds.get()
        }
    }

    impl HapticsBackend for FakePadLifecycleBackend {
        type Handle = HidDevice;

        fn open_output(&self, id: u32) -> Option<HidDevice> {
            self.calls.borrow_mut().push(format!("open_haptics:{id}"));
            (!self.fail_haptics_open.get()).then_some((id as usize + 1000) as HidDevice)
        }

        fn close_output(&self, handle: HidDevice) {
            self.calls.borrow_mut().push(format!("close_haptics:{}", handle as usize));
        }

        fn write_output(
            &self,
            _handle: HidDevice,
            _side: TritonTrackpadSide,
            _effect: super::super::steam::HapticEffect,
            _kind: super::super::steam::HapticReportKind,
            _script_id: u8,
        ) -> Result<usize, c_int> {
            self.calls.borrow_mut().push("write_haptics".into());
            if self.fail_haptics_write.get() { Err(-1) } else { Ok(4) }
        }
    }

    impl PadLifecycleBackend for FakePadLifecycleBackend {
        fn open_gamepad_handle(&self, id: u32) -> Gamepad {
            self.open_calls.set(self.open_calls.get() + 1);
            self.calls.borrow_mut().push(format!("open_gamepad:{id}"));
            if self.fail_gamepad_open.get() {
                std::ptr::null_mut()
            } else {
                let generation = self.next_gamepad_handle.get();
                self.next_gamepad_handle.set(generation + 1);
                (id as usize + 100 + generation) as Gamepad
            }
        }

        fn close_gamepad_handle(&self, handle: Gamepad) {
            self.calls.borrow_mut().push(format!("close_gamepad:{}", handle as usize));
        }
    }

    impl ThreadPadBackend for FakePadLifecycleBackend {
        fn update_gamepads_backend(&self) {}

        fn list_gamepads(&self) -> Option<Vec<u32>> {
            (!self.fail_list_update.get()).then(|| {
                if self.listed.get() { vec![1] } else { Vec::new() }
            })
        }

        fn is_gamepad_connected(&self, _handle: Gamepad) -> bool { self.connected.get() }

        fn gamepad_name(&self, _handle: Gamepad) -> String { "Fake gamepad".into() }

        fn device_ids(&self, _id: u32) -> (u16, u16) {
            if self.steam_device.get() { (0x28DE, 0x1302) } else { (0, 0) }
        }

        fn sdl_version(&self) -> c_int { SDL_MINIMUM_VERSION }

        fn read_raw(&self, _handle: Gamepad, _steam_left_mapper_enabled: bool) -> Raw {
            Raw { buttons: self.input_buttons.get(), axes: [0; AXES] }
        }

        fn touchpad_count(&self, _handle: Gamepad) -> c_int { if self.steam_device.get() { 2 } else { 0 } }

        fn read_touchpad(&self, _handle: Gamepad, _index: c_int) -> Result<super::super::steam::Touch, String> {
            Err("fake gamepad has no touchpad".into())
        }

        fn steam_input(
            &self,
            _handle: Gamepad,
            _left: super::super::steam::Touch,
            _right: super::super::steam::Touch,
            _gyro: Option<([f32; 3], u64)>,
            _accelerometer: Option<([f32; 3], u64)>,
        ) -> super::super::steam::Input {
            super::super::steam::Input::default()
        }

        fn rumble_gamepad_backend(&self, _handle: Gamepad, _low: u16, _high: u16, _duration_ms: u32) -> bool {
            true
        }

        fn error_message(&self) -> String { "fake SDL error".into() }

        fn remove_sensor_watch(&self) {
            self.remove_watch_calls.set(self.remove_watch_calls.get() + 1);
        }

        fn quit_sdl(&self) {
            self.quit_calls.set(self.quit_calls.get() + 1);
        }
    }

    #[test]
    fn fake_thread_backend_drives_pad_open_input_read_and_disconnect() {
        let backend = FakePadLifecycleBackend {
            listed: std::cell::Cell::new(true),
            input_buttons: std::cell::Cell::new(A),
            ..FakePadLifecycleBackend::default()
        };
        let shared = Shared {
            pads: Mutex::new([None; PADS]),
            rumble: Mutex::new([None; PADS]),
        };
        let mut thread = Thread {
            api: backend,
            shared: &shared,
            pads: [const { None }; PADS],
            changes: [0; PADS],
            refused: Vec::new(),
            rumble_refused: false,
            steam_settings: super::super::steam::Settings::from_env(),
            sensor_watch_installed: false,
        };

        thread.plug();
        assert!(thread.pads[0].is_some(), "Thread opens a listed pad through the fake backend");
        assert_eq!(lock(&shared.pads)[0].map(|snapshot| snapshot.state.buttons), Some(A));

        thread.api.input_buttons.set(B);
        thread.read();
        assert_eq!(lock(&shared.pads)[0].map(|snapshot| snapshot.state.buttons), Some(B));

        thread.api.listed.set(false);
        thread.plug();
        assert!(thread.pads[0].is_none(), "Thread disconnects a pad removed by the backend");
        assert_eq!(lock(&shared.pads)[0].map(|snapshot| snapshot.id), None);
        assert_eq!(thread.api.calls.borrow().iter().filter(|call| call.starts_with("close_gamepad:")).count(), 1);
    }

    #[test]
    fn fake_pad_lifecycle_reopens_input_sensors_and_optional_haptics_together() {
        let backend = FakePadLifecycleBackend {
            sensor_available: std::cell::Cell::new(true),
            sensor_enable_succeeds: std::cell::Cell::new(true),
            ..FakePadLifecycleBackend::default()
        };
        let mut gamepad = 101usize as Gamepad;
        let mut haptics = Some(1001usize as HidDevice);

        let enabled = reopen_pad_resources(
            &backend, 1, &mut gamepad, &mut haptics,
            true, true, true, true, true,
        );

        assert_eq!(enabled, Some((true, true)));
        assert_eq!(gamepad as usize, 101);
        assert_eq!(haptics.map(|handle| handle as usize), Some(1001));
        assert_eq!(
            *backend.calls.borrow(),
            vec![
                "close_haptics:1001",
                "close_gamepad:101",
                "open_gamepad:1",
                "sensor:101:2:false",
                "has_sensor:2",
                "sensor:101:2:true",
                "sensor:101:1:false",
                "has_sensor:1",
                "sensor:101:1:true",
                "open_haptics:1",
            ]
        );

        // A failed optional output write closes only HID. The input handle
        // remains available and can still be used by the caller.
        backend.fail_haptics_write.set(true);
        let input_before = gamepad;
        let mut output = haptics;
        assert!(write_haptics_or_close(
            &backend, &mut output, TritonTrackpadSide::Left,
            super::super::steam::HapticEffect { command: 1, gain_db: 0 },
            super::super::steam::HapticReportKind::Command, 0,
        ).is_err());
        assert!(output.is_none());
        assert_eq!(gamepad, input_before);
    }

    #[test]
    fn fake_pad_lifecycle_keeps_input_when_haptics_are_absent_and_retries_gamepad() {
        let backend = FakePadLifecycleBackend {
            sensor_available: std::cell::Cell::new(true),
            sensor_enable_succeeds: std::cell::Cell::new(true),
            fail_haptics_open: std::cell::Cell::new(true),
            ..FakePadLifecycleBackend::default()
        };
        let mut gamepad = std::ptr::null_mut();
        let mut haptics = None;
        let enabled = reopen_pad_resources(
            &backend, 7, &mut gamepad, &mut haptics,
            true, false, false, false, true,
        );
        assert_eq!(enabled, Some((true, false)));
        assert!(!gamepad.is_null());
        assert!(haptics.is_none());

        backend.fail_gamepad_open.set(true);
        let failed = reopen_pad_resources(
            &backend, 7, &mut gamepad, &mut haptics,
            true, true, false, false, true,
        );
        assert_eq!(failed, None);
        assert!(gamepad.is_null());
        assert!(haptics.is_none());
        assert!(backend.calls.borrow().iter().any(|call| call == "close_gamepad:107"));
    }

    #[test]
    fn fake_pad_disconnect_closes_each_transport_once() {
        let backend = FakePadLifecycleBackend::default();
        let mut gamepad = 111usize as Gamepad;
        let mut haptics = Some(1011usize as HidDevice);
        close_pad_resources(&backend, &mut gamepad, &mut haptics);
        close_pad_resources(&backend, &mut gamepad, &mut haptics);
        assert!(gamepad.is_null());
        assert!(haptics.is_none());
        assert_eq!(
            *backend.calls.borrow(),
            vec!["close_haptics:1011", "close_gamepad:111"]
        );
    }

    #[derive(Default)]
    struct FakeSensorBackend {
        available: std::cell::Cell<bool>,
        enable_succeeds: std::cell::Cell<bool>,
        calls: std::cell::RefCell<Vec<(usize, c_int, bool)>>,
    }

    impl SensorBackend for FakeSensorBackend {
        type Handle = usize;

        fn has_sensor(&self, _handle: usize, _sensor: c_int) -> bool {
            self.available.get()
        }

        fn set_sensor_enabled(&self, handle: usize, sensor: c_int, enabled: bool) -> bool {
            self.calls.borrow_mut().push((handle, sensor, enabled));
            !enabled || self.enable_succeeds.get()
        }
    }

    #[test]
    fn fake_sdl_sensor_setup_records_enable_disable_and_reenable_calls() {
        let backend = FakeSensorBackend {
            available: std::cell::Cell::new(true),
            enable_succeeds: std::cell::Cell::new(true),
            ..FakeSensorBackend::default()
        };

        assert!(enable_requested_sensor(&backend, 7, true, SDL_SENSOR_GYRO));
        assert_eq!(*backend.calls.borrow(), vec![(7, SDL_SENSOR_GYRO, true)]);

        assert!(reenable_sensor(&backend, 7, SDL_SENSOR_GYRO, true));
        assert_eq!(
            *backend.calls.borrow(),
            vec![
                (7, SDL_SENSOR_GYRO, true),
                (7, SDL_SENSOR_GYRO, false),
                (7, SDL_SENSOR_GYRO, true),
            ]
        );
    }

    #[test]
    fn fake_sdl_sensor_recovery_rearms_requested_sensors_on_replacement_handle() {
        let backend = FakeSensorBackend {
            available: std::cell::Cell::new(true),
            enable_succeeds: std::cell::Cell::new(true),
            ..FakeSensorBackend::default()
        };

        // Initial Pad creation and a later full SDL gamepad reopen both use
        // the production sensor helper, but the replacement gets a fresh handle.
        assert!(enable_requested_sensor(&backend, 11, true, SDL_SENSOR_GYRO));
        assert!(enable_requested_sensor(&backend, 11, true, SDL_SENSOR_ACCEL));
        assert!(enable_requested_sensor(&backend, 12, true, SDL_SENSOR_GYRO));
        assert!(enable_requested_sensor(&backend, 12, true, SDL_SENSOR_ACCEL));
        assert_eq!(
            *backend.calls.borrow(),
            vec![
                (11, SDL_SENSOR_GYRO, true),
                (11, SDL_SENSOR_ACCEL, true),
                (12, SDL_SENSOR_GYRO, true),
                (12, SDL_SENSOR_ACCEL, true),
            ]
        );
    }

    #[test]
    fn unavailable_or_failed_fake_sensor_does_not_claim_to_be_enabled() {
        let backend = FakeSensorBackend::default();
        assert!(!enable_requested_sensor(&backend, 21, true, SDL_SENSOR_GYRO));
        assert!(backend.calls.borrow().is_empty(), "unavailable sensors are not enabled");

        backend.available.set(true);
        backend.enable_succeeds.set(false);
        assert!(!enable_requested_sensor(&backend, 21, true, SDL_SENSOR_GYRO));
        assert_eq!(*backend.calls.borrow(), vec![(21, SDL_SENSOR_GYRO, true)]);
    }

    #[test]
    fn sensor_and_touchpad_recovery_policies_survive_timestamp_regression_and_stalls() {
        let start = Instant::now();
        let mut watchdog = SensorWatchdog::new(start);
        assert!(!watchdog.note_sample(900, start + Duration::from_millis(10)));
        // A restarted SDL sensor clock may move backwards; a changed timestamp
        // is progress and must not be mistaken for a repeated/stalled sample.
        assert!(!watchdog.note_sample(12, start + Duration::from_millis(20)));
        assert!(!watchdog.should_retry(true, start + Duration::from_millis(700)));
        assert!(watchdog.should_retry(true, start + Duration::from_millis(770)));

        let retry_at = start + Duration::from_millis(770);
        watchdog.retry_attempted(retry_at);
        assert!(!watchdog.should_retry(true, retry_at + Duration::from_secs(2)));
        assert!(watchdog.should_retry(true, retry_at + GYRO_SENSOR_RETRY_INTERVAL));

        let mut touchpad = TouchpadState::default();
        let contact = super::super::steam::Touch { down: true, x: 0.2, y: 0.8 };
        assert!(touchpad.update(Ok(contact), start).touch.down);
        assert!(touchpad.update(Err("temporary".into()), start + Duration::from_millis(50)).touch.down);
        let reopen_at = start + Duration::from_millis(50) + TOUCHPAD_REOPEN_TIMEOUT;
        assert!(touchpad.should_reopen(reopen_at));
        assert!(!touchpad.update(Err("persistent".into()), reopen_at).touch.down);
        let recovered = touchpad.update(Ok(contact), reopen_at + Duration::from_millis(1));
        assert!(recovered.touch.down);
        assert!(recovered.recovered);
        assert!(!touchpad.should_reopen(reopen_at + Duration::from_secs(10)));
    }

    #[test]
    fn fake_thread_reconnects_after_device_reappears() {
        let backend = FakePadLifecycleBackend {
            listed: std::cell::Cell::new(true),
            fail_list_update: std::cell::Cell::new(false),
            connected: std::cell::Cell::new(true),
            ..FakePadLifecycleBackend::default()
        };
        let shared = Shared {
            pads: Mutex::new([None; PADS]),
            rumble: Mutex::new([None; PADS]),
        };
        let mut thread = Thread {
            api: backend,
            shared: &shared,
            pads: [const { None }; PADS],
            changes: [0; PADS],
            refused: Vec::new(),
            rumble_refused: false,
            steam_settings: super::super::steam::Settings::from_env(),
            sensor_watch_installed: false,
        };

        thread.plug();
        let first = thread.pads[0].as_ref().unwrap().gamepad;
        assert!(!first.is_null());

        thread.api.listed.set(false);
        thread.plug();
        assert!(thread.pads[0].is_none());
        assert_eq!(thread.api.calls.borrow().iter().filter(|s| s.starts_with("close_gamepad:")).count(), 1);

        thread.api.listed.set(true);
        thread.plug();
        let replacement = thread.pads[0].as_ref().unwrap().gamepad;
        assert!(!replacement.is_null());
        assert_ne!(replacement, first, "reappearance must produce a fresh fake SDL handle");
        assert_eq!(thread.api.open_calls.get(), 2);
        assert_eq!(thread.api.close_gamepad_count(), 1);
    }

    #[test]
    fn fake_thread_does_not_discard_live_pad_when_gamepad_list_update_fails() {
        let backend = FakePadLifecycleBackend {
            listed: std::cell::Cell::new(true),
            fail_list_update: std::cell::Cell::new(false),
            connected: std::cell::Cell::new(true),
            ..FakePadLifecycleBackend::default()
        };
        let shared = Shared {
            pads: Mutex::new([None; PADS]),
            rumble: Mutex::new([None; PADS]),
        };
        let mut thread = Thread {
            api: backend,
            shared: &shared,
            pads: [const { None }; PADS],
            changes: [0; PADS],
            refused: Vec::new(),
            rumble_refused: false,
            steam_settings: super::super::steam::Settings::from_env(),
            sensor_watch_installed: false,
        };

        thread.plug();
        let handle = thread.pads[0].as_ref().unwrap().gamepad;
        thread.api.listed.set(false);
        thread.api.fail_list_update.set(true);
        thread.plug();

        assert_eq!(thread.pads[0].as_ref().unwrap().gamepad, handle);
        assert_eq!(thread.api.close_gamepad_count(), 0);
        assert!(lock(&shared.pads)[0].is_some());

        thread.api.fail_list_update.set(false);
        thread.plug();
        assert!(thread.pads[0].is_none());
        assert_eq!(thread.api.close_gamepad_count(), 1);
    }

    #[test]
    fn fake_thread_reopens_when_sdl_handle_is_lost() {
        let backend = FakePadLifecycleBackend {
            listed: std::cell::Cell::new(true),
            fail_list_update: std::cell::Cell::new(false),
            connected: std::cell::Cell::new(true),
            ..FakePadLifecycleBackend::default()
        };
        let shared = Shared {
            pads: Mutex::new([None; PADS]),
            rumble: Mutex::new([None; PADS]),
        };
        let mut thread = Thread {
            api: backend,
            shared: &shared,
            pads: [const { None }; PADS],
            changes: [0; PADS],
            refused: Vec::new(),
            rumble_refused: false,
            steam_settings: super::super::steam::Settings::from_env(),
            sensor_watch_installed: false,
        };

        thread.plug();
        let old_handle = thread.pads[0].as_ref().unwrap().gamepad;
        thread.api.connected.set(false);
        thread.plug();

        // The device is still listed, so plug() closes the disconnected handle
        // and opens a fresh one during the same enumeration pass.
        let replacement = thread.pads[0].as_ref().unwrap().gamepad;
        assert_ne!(replacement, old_handle, "a lost SDL handle must be replaced");
        assert!(lock(&shared.pads)[0].is_some());
        assert_eq!(thread.api.close_gamepad_count(), 1);
        assert_eq!(thread.api.open_calls.get(), 2);

        // The replacement handle represents a recovered device.
        thread.api.connected.set(true);
        thread.plug();
        assert_eq!(thread.api.close_gamepad_count(), 1, "the lost handle is closed exactly once");
        assert_eq!(thread.api.open_calls.get(), 2);
    }

    #[test]
    fn fake_thread_failed_initial_open_is_released_after_device_disappears() {
        let backend = FakePadLifecycleBackend {
            listed: std::cell::Cell::new(true),
            fail_list_update: std::cell::Cell::new(false),
            fail_gamepad_open: std::cell::Cell::new(true),
            ..FakePadLifecycleBackend::default()
        };
        let shared = Shared {
            pads: Mutex::new([None; PADS]),
            rumble: Mutex::new([None; PADS]),
        };
        let mut thread = Thread {
            api: backend,
            shared: &shared,
            pads: [const { None }; PADS],
            changes: [0; PADS],
            refused: Vec::new(),
            rumble_refused: false,
            steam_settings: super::super::steam::Settings::from_env(),
            sensor_watch_installed: false,
        };

        thread.plug();
        assert_eq!(thread.api.open_calls.get(), 1);
        assert!(thread.pads[0].is_none());

        // The current policy suppresses repeated opens while SDL continues to
        // list a refused ID. Removal clears that refusal; reappearance retries.
        thread.api.fail_gamepad_open.set(false);
        thread.plug();
        assert_eq!(thread.api.open_calls.get(), 1);

        thread.api.listed.set(false);
        thread.plug();
        thread.api.listed.set(true);
        thread.plug();
        assert_eq!(thread.api.open_calls.get(), 2);
        assert!(thread.pads[0].is_some());
    }

    #[test]
    fn fake_thread_stop_closes_resources_removes_watch_and_quits_once() {
        let backend = FakePadLifecycleBackend {
            listed: std::cell::Cell::new(true),
            fail_list_update: std::cell::Cell::new(false),
            connected: std::cell::Cell::new(true),
            ..FakePadLifecycleBackend::default()
        };
        let shared = Shared {
            pads: Mutex::new([None; PADS]),
            rumble: Mutex::new([None; PADS]),
        };
        let mut thread = Thread {
            api: backend,
            shared: &shared,
            pads: [const { None }; PADS],
            changes: [0; PADS],
            refused: Vec::new(),
            rumble_refused: false,
            steam_settings: super::super::steam::Settings::from_env(),
            sensor_watch_installed: true,
        };

        thread.plug();
        thread.stop();

        assert!(thread.pads.iter().all(Option::is_none));
        assert_eq!(thread.api.close_gamepad_count(), 1);
        assert_eq!(thread.api.remove_watch_calls.get(), 1);
        assert_eq!(thread.api.quit_calls.get(), 1);
    }

    #[test]
    fn fake_thread_stop_closes_both_input_and_optional_haptics_handles_once() {
        let backend = FakePadLifecycleBackend::default();
        let shared = Shared {
            pads: Mutex::new([None; PADS]),
            rumble: Mutex::new([None; PADS]),
        };
        let mut thread = Thread {
            api: backend,
            shared: &shared,
            pads: [const { None }; PADS],
            changes: [0; PADS],
            refused: Vec::new(),
            rumble_refused: false,
            steam_settings: super::super::steam::Settings::from_env(),
            sensor_watch_installed: true,
        };
        thread.pads[0] = Some(Pad {
            id: 1,
            gamepad: 101usize as Gamepad,
            name: "Fake Steam Controller".into(),
            raw: Raw::default(),
            state: PadState::default(),
            steam: None,
            rumble: None,
            haptics: Some(1001usize as HidDevice),
            haptics_write_warned: false,
            haptics_reopen_after: Instant::now(),
            touchpads: [TouchpadState::default(), TouchpadState::default()],
            touchpad_reopen_after: Instant::now(),
        });

        thread.stop();

        assert!(thread.pads.iter().all(Option::is_none));
        assert_eq!(
            *thread.api.calls.borrow(),
            vec!["close_haptics:1001", "close_gamepad:101"],
            "shutdown must close each independent transport exactly once"
        );
        assert_eq!(thread.api.remove_watch_calls.get(), 1);
        assert_eq!(thread.api.quit_calls.get(), 1);
    }

    #[test]
    #[ignore = "SDL integration: requires SDL3.dll; run explicitly with --ignored"]
    fn sdl_runtime_event_watch_observes_sensor_event_without_consuming_it() {
        // Unlike the ordinary unit suite, this test must never silently pass
        // because SDL is missing or the event is disabled. Use the same
        // project-managed SDL runtime as the packaged application; the generic
        // event-watch path must not require the Steam-specific SDL version.
        let (api, path) = Api::load().unwrap_or_else(|error| {
            panic!("SDL integration prerequisite failed: {error}")
        });
        eprintln!(
            "Testing SDL {}.{}.{} from {}",
            api.version / 1_000_000,
            api.version / 1000 % 1000,
            api.version % 1000,
            path.display()
        );

        // SAFETY: this ignored integration test owns SDL initialization and
        // teardown on its test thread. No other test initializes SDL here.
        unsafe {
            (api.set_main_ready)();
            assert!( (api.init)(SDL_INIT_GAMEPAD), "SDL_Init failed: {}", api.error());
        }

        struct SdlTestGuard<'a> {
            api: &'a Api,
            watch_installed: bool,
        }
        impl Drop for SdlTestGuard<'_> {
            fn drop(&mut self) {
                // SAFETY: this guard is scoped to the SDL initialization above.
                unsafe {
                    if self.watch_installed {
                        (self.api.remove_event_watch)(sensor_event_watch, std::ptr::null_mut());
                    }
                    (self.api.quit)();
                }
            }
        }
        let mut guard = SdlTestGuard { api: &api, watch_installed: false };

        assert!(
            unsafe { (api.event_enabled)(SDL_EVENT_GAMEPAD_SENSOR_UPDATE) },
            "SDL sensor update events must be enabled for the integration test"
        );

        let _ = take_sensor_samples();
        let installed = unsafe {
            (api.add_event_watch)(sensor_event_watch, std::ptr::null_mut())
        };
        assert!(installed, "SDL_AddEventWatch failed: {}", api.error());
        guard.watch_installed = true;

        // Drain unrelated startup events before injecting the test event.
        let mut queued = SdlEvent { padding: [0; SDL_EVENT_SIZE] };
        while unsafe { (api.poll_event)(&mut queued) } {}

        let mut pushed = SdlEvent {
            sensor: sensor_event(0x51A7, SDL_SENSOR_GYRO, 987_654, [0.25, -0.5, 1.0]),
        };
        assert!(
            unsafe { (api.push_event)(&mut pushed) },
            "SDL_PushEvent rejected the enabled sensor event: {}",
            api.error()
        );

        let observed = take_sensor_samples();
        assert_eq!(
            observed.iter().flatten().find(|sample| sample.which == 0x51A7).and_then(|sample| sample.gyro),
            Some(([0.25, -0.5, 1.0], 987_654)),
            "the real SDL event watch must capture the sensor sample"
        );

        let mut delivered = SdlEvent { padding: [0; SDL_EVENT_SIZE] };
        assert!(
            unsafe { (api.poll_event)(&mut delivered) },
            "the event watch must not consume the host event"
        );
        // SAFETY: the pushed event has the sensor-update type and ABI layout.
        let delivered_sensor = unsafe { delivered.sensor };
        assert_eq!(delivered_sensor._type, SDL_EVENT_GAMEPAD_SENSOR_UPDATE);
        assert_eq!(delivered_sensor.which, 0x51A7);
        assert_eq!(delivered_sensor.sensor_timestamp, 987_654);
    }

    #[test]
    fn fake_thread_reenables_stalled_gyro_and_recovers_after_failed_reenable() {
        let backend = FakePadLifecycleBackend {
            listed: std::cell::Cell::new(true),
            connected: std::cell::Cell::new(true),
            steam_device: std::cell::Cell::new(true),
            sensor_available: std::cell::Cell::new(true),
            sensor_enable_succeeds: std::cell::Cell::new(true),
            ..FakePadLifecycleBackend::default()
        };
        let shared = Shared {
            pads: Mutex::new([None; PADS]),
            rumble: Mutex::new([None; PADS]),
        };
        let mut thread = Thread {
            api: backend,
            shared: &shared,
            pads: [const { None }; PADS],
            changes: [0; PADS],
            refused: Vec::new(),
            rumble_refused: false,
            steam_settings: super::super::steam::Settings::for_test(),
            sensor_watch_installed: true,
        };
        thread.plug();
        let pad = thread.pads[0].as_mut().unwrap();
        let steam = pad.steam.as_mut().unwrap();
        assert!(steam.gyro_requested);
        assert!(steam.gyro_enabled);

        let now = Instant::now();
        steam.gyro_watchdog.last_progress_at = now - GYRO_SENSOR_STALL_TIMEOUT - Duration::from_secs(1);
        steam.gyro_watchdog.retry_after = now - Duration::from_secs(1);
        thread.read();
        assert!(thread.pads[0].as_ref().unwrap().steam.as_ref().unwrap().gyro_enabled);
        assert!(thread.api.calls.borrow().iter().any(|call| call == "sensor:101:2:false"));
        assert!(thread.api.calls.borrow().iter().any(|call| call == "sensor:101:2:true"));

        thread.api.sensor_enable_succeeds.set(false);
        let now = Instant::now();
        let steam = thread.pads[0].as_mut().unwrap().steam.as_mut().unwrap();
        steam.gyro_watchdog.last_progress_at = now - GYRO_SENSOR_STALL_TIMEOUT - Duration::from_secs(1);
        steam.gyro_watchdog.retry_after = now - Duration::from_secs(1);
        thread.read();
        assert!(!thread.pads[0].as_ref().unwrap().steam.as_ref().unwrap().gyro_enabled);

        thread.api.sensor_enable_succeeds.set(true);
        let now = Instant::now();
        let steam = thread.pads[0].as_mut().unwrap().steam.as_mut().unwrap();
        steam.gyro_watchdog.last_progress_at = now - GYRO_SENSOR_STALL_TIMEOUT - Duration::from_secs(1);
        steam.gyro_watchdog.retry_after = now - Duration::from_secs(1);
        thread.read();
        assert!(thread.pads[0].as_ref().unwrap().steam.as_ref().unwrap().gyro_enabled);
    }

    #[test]
    fn fake_thread_reopens_gamepad_after_touchpad_failures_and_restores_sensors() {
        let backend = FakePadLifecycleBackend {
            listed: std::cell::Cell::new(true),
            connected: std::cell::Cell::new(true),
            steam_device: std::cell::Cell::new(true),
            sensor_available: std::cell::Cell::new(true),
            sensor_enable_succeeds: std::cell::Cell::new(true),
            ..FakePadLifecycleBackend::default()
        };
        let shared = Shared {
            pads: Mutex::new([None; PADS]),
            rumble: Mutex::new([None; PADS]),
        };
        let mut thread = Thread {
            api: backend,
            shared: &shared,
            pads: [const { None }; PADS],
            changes: [0; PADS],
            refused: Vec::new(),
            rumble_refused: false,
            steam_settings: super::super::steam::Settings::for_test(),
            sensor_watch_installed: true,
        };
        thread.plug();
        let first = thread.pads[0].as_ref().unwrap().gamepad;
        assert!(thread.pads[0].as_ref().unwrap().steam.as_ref().unwrap().accelerometer_enabled);

        let reopen_at = Instant::now() - TOUCHPAD_REOPEN_TIMEOUT - Duration::from_secs(1);
        let pad = thread.pads[0].as_mut().unwrap();
        pad.touchpad_reopen_after = Instant::now() - Duration::from_secs(1);
        for touchpad in &mut pad.touchpads {
            touchpad.failed_since = Some(reopen_at);
        }

        thread.read();

        let pad = thread.pads[0].as_ref().unwrap();
        assert_ne!(pad.gamepad, first, "sustained touchpad failures must replace the SDL handle");
        assert!(pad.steam.as_ref().unwrap().gyro_enabled);
        assert!(pad.steam.as_ref().unwrap().accelerometer_enabled);
        assert_eq!(thread.api.open_calls.get(), 2);
        let calls = thread.api.calls.borrow();
        assert!(calls.iter().any(|call| call == "sensor:102:2:true"), "gyro must be restored on the replacement handle");
        assert!(calls.iter().any(|call| call == "sensor:102:1:true"), "accelerometer must be restored on the replacement handle");
    }

}
