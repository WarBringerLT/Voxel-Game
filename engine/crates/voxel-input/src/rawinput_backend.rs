//! Windows Raw Input / HID fallback backend for Bluetooth PS5 pads.
//!
//! `gilrs` (WGI / XInput) does not enumerate some DualShock 4 and DualSense
//! pads connected over Bluetooth, leaving them "completely not recognized".
//! This backend reads the pad's raw HID input reports straight from the
//! Windows Raw Input API and is consulted only when `gilrs` sees no pad, so
//! it never competes with a pad the primary backend already handles.
//!
//! Device discovery, the message-only window and every Win32 call stay on one
//! worker thread; gameplay only clones a short, already-parsed snapshot.
//!
//! # Report layouts
//!
//! Verified against the authoritative DualSense / DS4 HID references
//! (gimx.fr, psdevwiki, dsremap). Sony pads send report ID `0x01`:
//!
//! | transport            | total len | sticks      | buttons byte | triggers |
//! |----------------------|-----------|-------------|--------------|----------|
//! | DualSense USB        | 64        | `[1..=4]`   | `[8]`,`[9]`  | `[5]`,`[6]` |
//! | DualSense Bluetooth | 10        | `[1..=4]`   | `[5]`,`[6]`  | `[8]`,`[9]` |
//! | DualShock 4         | 10        | `[1..=4]`   | `[5]`,`[6]`  | `[8]`,`[9]` |
//!
//! DS4 and DualSense-over-BT share the layout we need, so they are told apart
//! by report length (64 = USB, 10 = BT/DS4); the USB VID/PID is logged for
//! diagnostics but not required.
//!
//! # Sign convention
//!
//! Matches what `gilrs` reports through its Windows WGI backend (verified
//! against `gilrs-core`'s `windows_wgi` axis scaling and the gimx "0 = up"
//! stick direction), so the fallback behaves identically to a recognized pad:
//! stick-up is positive, stick-right is positive, triggers are `raw / 255`.

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, HRAWINPUT, RAWINPUT,
    RAWINPUTDEVICE, RAWINPUTDEVICELIST, RAWINPUTHEADER, RID_DEVICE_INFO, RID_INPUT,
    RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDI_DEVICEINFO, RIM_TYPEHID, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetWindowLongPtrW, HWND_MESSAGE, MSG, PM_REMOVE, PeekMessageW, PostQuitMessage,
    RegisterClassExW, SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_DESTROY, WM_INPUT,
    WM_INPUT_DEVICE_CHANGE, WM_QUIT, WNDCLASSEXW,
};
use windows::core::{Error, HRESULT, PCWSTR};

use crate::{DeviceKind, DeviceSnapshot, PadButton};

/// Sony VID; used only for diagnostics.
const SONY_VID: u32 = 0x054C;
/// DualShock 4 PID; used only for diagnostics.
const DS4_PID: u32 = 0x05C4;
/// DualSense PID; used only for diagnostics.
const DUALSENSE_PID: u32 = 0x0CE6;
/// Sony HID report ID that carries the input state.
const INPUT_REPORT_ID: u8 = 0x01;
/// DualSense USB input report length (report ID included).
const LEN_DUALSENSE_USB: usize = 64;
/// DualSense-over-Bluetooth / DS4 input report length (report ID included).
const LEN_BT: usize = 10;
/// Window class for the message-only Raw Input sink.
const CLASS_NAME: &str = "VxRawInputPad";
/// How often an unrecognized HID report may be logged (keeps logs readable).
const DIAG_INTERVAL: Duration = Duration::from_secs(2);

/// A parsed Bluetooth/USB PS pad, reduced to the channels the game consumes.
#[derive(Debug, Clone)]
pub struct RawInputPad {
    /// Product name inferred from the report layout (diagnostics / UI).
    pub name: String,
    /// Steering, `-1.0..=1.0` (left stick X).
    pub steer: f32,
    /// Left stick Y; positive is forward.
    pub walk_forward: f32,
    pub look_x: f32,
    pub look_y: f32,
    /// Right trigger, `0.0..=1.0`.
    pub throttle: f32,
    /// Left trigger, `0.0..=1.0`.
    pub brake: f32,
    /// Pressed face, shoulder, start and D-pad buttons.
    pub buttons: Vec<PadButton>,
}

impl RawInputPad {
    /// The default gamepad snapshot for this pad.
    pub fn snapshot(&self) -> DeviceSnapshot {
        DeviceSnapshot {
            kind: DeviceKind::Gamepad,
            name: self.name.clone(),
            steer: self.steer,
            walk_forward: self.walk_forward,
            look_x: self.look_x,
            look_y: self.look_y,
            throttle: self.throttle,
            brake: self.brake,
            clutch: 0.0,
            connected: true,
            buttons: self.buttons.clone(),
        }
    }
}

/// Owns the Raw Input worker and the latest parsed pad.
///
/// The worker runs a message-only window that receives `WM_INPUT` reports;
/// [`snapshot`](Self::snapshot) clones the most recent parsed pad. If Raw
/// Input cannot be initialized (no message window, registration failed), the
/// backend degrades to "no pad" instead of panicking.
pub struct RawInputBackend {
    latest: Arc<Mutex<Option<RawInputPad>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl RawInputBackend {
    /// Start the Raw Input worker. Returns a backend that reports no pad if
    /// Raw Input cannot initialize.
    pub fn new() -> Self {
        let latest = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let out = Arc::clone(&latest);
        let halt = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("vx-rawinput".into())
            .spawn(move || {
                if let Err(err) = worker(&out, &halt) {
                    log::warn!("Raw Input pad reader unavailable: {err}");
                }
            })
            .ok();
        Self {
            latest,
            stop,
            thread,
        }
    }

    /// The most recent parsed pad, if any.
    pub fn snapshot(&self) -> Option<RawInputPad> {
        self.latest.try_lock().ok().and_then(|g| g.clone())
    }
}

impl Drop for RawInputBackend {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Default for RawInputBackend {
    fn default() -> Self {
        Self::new()
    }
}

/// State the window procedure needs: the shared pad sink plus diagnostics
/// rate-limiting. Lives on the worker thread; the window procedure borrows it
/// through `GWLP_USERDATA`.
struct WindowState {
    latest: Arc<Mutex<Option<RawInputPad>>>,
    last_diag: Instant,
}

fn worker(
    latest: &Arc<Mutex<Option<RawInputPad>>>,
    stop: &AtomicBool,
) -> windows::core::Result<()> {
    // SAFETY: the module handle belongs to this running process.
    let hmodule = unsafe { GetModuleHandleW(None)? };

    // A message-only window is the Raw Input sink: it receives WM_INPUT without
    // ever appearing on screen or stealing focus.
    let class_name = encode_wide(CLASS_NAME);
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(rawinput_wnd_proc),
        hInstance: HINSTANCE(hmodule.0),
        lpszClassName: PCWSTR::from_raw(class_name.as_ptr()),
        ..Default::default()
    };
    // SAFETY: `wc` is a valid, fully-initialized class description; the class
    // name pointer stays valid for the call.
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        // SAFETY: `GetLastError` reads this thread's last-error code, which the
        // failed `RegisterClassExW` call just set.
        return Err(Error::from_hresult(HRESULT(
            unsafe { GetLastError() }.0 as i32,
        )));
    }

    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            PCWSTR::from_raw(class_name.as_ptr()),
            PCWSTR::null(),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hmodule.into()),
            None,
        )?
    };

    let state = Box::new(WindowState {
        latest: Arc::clone(latest),
        last_diag: Instant::now(),
    });
    // SAFETY: the boxed state outlives the window (it is freed after the loop);
    // the pointer is only read back by this window's procedure.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize) };

    // Register for HID gamepads and joysticks. RIDEV_INPUTSINK keeps reports
    // flowing even when the sink window is not foreground; RIDEV_DEVNOTIFY
    // delivers WM_INPUT_DEVICE_CHANGE so we can log arrivals/removals.
    let devices = [
        RAWINPUTDEVICE {
            usUsagePage: 0x01, // Generic Desktop
            usUsage: 0x05,     // Gamepad
            dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
            hwndTarget: hwnd,
        },
        RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x04, // Joystick (some BT pads enumerate here)
            dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
            hwndTarget: hwnd,
        },
    ];
    // SAFETY: `devices` is a valid array of RAWINPUTDEVICE; the call copies it.
    if let Err(err) =
        unsafe { RegisterRawInputDevices(&devices, size_of::<RAWINPUTDEVICE>() as u32) }
    {
        // SAFETY: `hwnd` was created above; failure here only leaks the window.
        let _ = unsafe { DestroyWindow(hwnd) };
        return Err(err);
    }

    log::info!("Raw Input pad reader started");
    let mut msg = MSG::default();
    // Poll rather than block on GetMessageW: the worker must notice the stop
    // flag (set by `Drop`) even while no input is arriving, otherwise `join`
    // would hang. A short sleep keeps the idle cost near zero.
    'message_loop: loop {
        if stop.load(Ordering::Acquire) {
            break;
        }
        // SAFETY: `msg` is valid storage; drain every pending message for this
        // thread's queue (WM_INPUT for the sink window, WM_QUIT, ...).
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                break 'message_loop;
            }
            unsafe { DispatchMessageW(&msg) };
        }
        thread::sleep(Duration::from_millis(4));
    }

    // Read the boxed state pointer while the window handle is still valid.
    // SAFETY: the pointer was set from `Box::into_raw` above.
    let state_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    // SAFETY: `hwnd` was created above; failure here only leaks the window.
    let _ = unsafe { DestroyWindow(hwnd) };
    if let Ok(mut pad) = latest.lock() {
        pad.take();
    }
    // SAFETY: the pointer came from `Box::into_raw` and is read exactly once
    // here, so no procedure can observe it afterwards.
    drop(unsafe { Box::from_raw(state_ptr as *mut WindowState) });
    Ok(())
}

unsafe extern "system" fn rawinput_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: GWLP_USERDATA holds a pointer to the WindowState boxed by the
    // worker; it is valid for the lifetime of the window. The worker thread
    // owns the box and is the only other accessor, and it runs no code while
    // this procedure executes.
    let state = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState).as_mut() };

    match msg {
        WM_INPUT => {
            let hrawinput = HRAWINPUT(wparam.0 as *mut c_void);
            match unsafe { read_raw_input(hrawinput) } {
                Some(pad) => {
                    if let Some(state) = state
                        && let Ok(mut latest) = state.latest.lock()
                    {
                        *latest = Some(pad);
                    }
                }
                None => {
                    // Diagnostics: a HID report arrived that we could not parse
                    // (unknown controller layout). Log it rate-limited so a new
                    // report can be added later.
                    if let Some(state) = state
                        && state.last_diag.elapsed() >= DIAG_INTERVAL
                    {
                        state.last_diag = Instant::now();
                        log::debug!("Raw Input: unrecognized HID report ignored");
                    }
                }
            }
            LRESULT(0)
        }
        WM_INPUT_DEVICE_CHANGE => {
            // Diagnostics only: log the device that arrived or was removed.
            log_device_change(wparam.0 as u32);
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Pull the HID report out of a `WM_INPUT` message and parse it.
///
/// # Safety
/// `hrawinput` must be the handle carried by a `WM_INPUT` message for this
/// thread; `GetRawInputData` copies the report synchronously.
unsafe fn read_raw_input(hrawinput: HRAWINPUT) -> Option<RawInputPad> {
    let mut size = 0u32;
    // First call: ask for the required buffer size.
    // SAFETY: `size` is valid storage; no data is written yet.
    unsafe {
        GetRawInputData(
            hrawinput,
            RID_INPUT,
            None,
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if size == 0 {
        return None;
    }
    let mut buffer = vec![0u8; size as usize];
    // SAFETY: `buffer` is large enough (size was just queried); the header size
    // matches the RAWINPUTHEADER the API expects.
    let copied = unsafe {
        GetRawInputData(
            hrawinput,
            RID_INPUT,
            Some(buffer.as_mut_ptr().cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if copied == 0 || size as usize > buffer.len() {
        return None;
    }
    // SAFETY: `buffer` holds a valid RAWINPUT of at least `size` bytes.
    let raw = unsafe { &*(buffer.as_ptr() as *const RAWINPUT) };
    if raw.header.dwType != RIM_TYPEHID.0 {
        return None;
    }
    // SAFETY: the union member matches dwType == RIM_TYPEHID. Take a reference
    // (not a copy) so `bRawData` still points into `buffer`.
    let hid = unsafe { &raw.data.hid };
    let report_len = hid.dwSizeHid as usize;
    let count = hid.dwCount as usize;
    if count == 0 || report_len == 0 {
        return None;
    }
    // `bRawData` is declared `[u8; 1]` but `dwSizeHid * dwCount` bytes are
    // contiguous and live within `buffer`.
    let data_ptr = hid.bRawData.as_ptr();
    let available = buffer
        .len()
        .saturating_sub(data_ptr as usize - buffer.as_ptr() as usize);
    let read_len = report_len.saturating_mul(count).min(available);
    if read_len == 0 {
        return None;
    }
    // SAFETY: `read_len` bytes are contiguous and live within `buffer`.
    let data = unsafe { std::slice::from_raw_parts(data_ptr, read_len) };
    parse_reports(data, report_len, count)
}

/// Parse one or more HID reports of `report_len` bytes each.
fn parse_reports(data: &[u8], report_len: usize, count: usize) -> Option<RawInputPad> {
    for i in 0..count {
        let start = i * report_len;
        let end = start + report_len;
        if end > data.len() {
            break;
        }
        let report = &data[start..end];
        if let Some(pad) = parse_report(report) {
            return Some(pad);
        }
    }
    None
}

/// Parse a single HID input report into a [`RawInputPad`].
///
/// Returns `None` for reports that are not a recognized Sony pad input report
/// (wrong report ID or unexpected length); callers log those for diagnostics.
fn parse_report(report: &[u8]) -> Option<RawInputPad> {
    if report.is_empty() || report[0] != INPUT_REPORT_ID {
        return None;
    }
    let body = &report[1..]; // drop the report ID byte
    let (name, steer, walk_forward, look_x, look_y, throttle, brake, buttons) = match report.len() {
        LEN_DUALSENSE_USB => {
            // Sticks at body[0..4] = LX, LY, RX, RY.
            let (lx, ly, rx, ry) = (body[0], body[1], body[2], body[3]);
            // L2 at body[4], R2 at body[5].
            let (l2, r2) = (body[4], body[5]);
            // D-pad + face at body[7], shoulders/system at body[8].
            let (hat_face, shoulders) = (body[7], body[8]);
            (
                "DualSense (USB)".to_string(),
                axis(lx),
                axis_up(ly),
                axis(rx),
                axis_up(ry),
                r2,
                l2,
                parse_face_dpad(hat_face)
                    .into_iter()
                    .chain(parse_shoulders(shoulders))
                    .collect(),
            )
        }
        LEN_BT => {
            // Sticks at body[0..4] = LX, LY, RX, RY.
            let (lx, ly, rx, ry) = (body[0], body[1], body[2], body[3]);
            // D-pad + face at body[4], shoulders/system at body[5].
            let (hat_face, shoulders) = (body[4], body[5]);
            // L2 at body[7], R2 at body[8].
            let (l2, r2) = (body[7], body[8]);
            (
                "DualShock / DualSense (BT)".to_string(),
                axis(lx),
                axis_up(ly),
                axis(rx),
                axis_up(ry),
                r2,
                l2,
                parse_face_dpad(hat_face)
                    .into_iter()
                    .chain(parse_shoulders(shoulders))
                    .collect(),
            )
        }
        _ => return None,
    };
    Some(RawInputPad {
        name,
        steer,
        walk_forward,
        look_x,
        look_y,
        throttle: trigger(throttle),
        brake: trigger(brake),
        buttons,
    })
}

/// Left stick X / right stick X: right is positive, `-1.0..=1.0`.
#[inline]
fn axis(raw: u8) -> f32 {
    (raw as f32 - 128.0) / 128.0
}

/// Stick Y: up is positive, `-1.0..=1.0` (gimx: "0 = up").
#[inline]
fn axis_up(raw: u8) -> f32 {
    (128.0 - raw as f32) / 128.0
}

/// Analog trigger: `0.0..=1.0`.
#[inline]
fn trigger(raw: u8) -> f32 {
    raw as f32 / 255.0
}

/// D-pad (hat) + face buttons, shared by the USB `[8]` and BT `[5]` bytes.
///
/// Bit layout: `0..3` = D-pad up/down/left/right, `4` = Square, `5` = Cross,
/// `6` = Circle, `7` = Triangle.
fn parse_face_dpad(b: u8) -> Vec<PadButton> {
    let mut out = Vec::new();
    if b & 0x01 != 0 {
        out.push(PadButton::DPadUp);
    }
    if b & 0x02 != 0 {
        out.push(PadButton::DPadDown);
    }
    if b & 0x04 != 0 {
        out.push(PadButton::DPadLeft);
    }
    if b & 0x08 != 0 {
        out.push(PadButton::DPadRight);
    }
    if b & 0x10 != 0 {
        out.push(PadButton::West); // Square
    }
    if b & 0x20 != 0 {
        out.push(PadButton::South); // Cross
    }
    if b & 0x40 != 0 {
        out.push(PadButton::East); // Circle
    }
    if b & 0x80 != 0 {
        out.push(PadButton::North); // Triangle
    }
    out
}

/// Shoulder / system byte, shared by the DualSense USB `[9]` and BT `[6]`
/// bytes (identical bit layout for the buttons we track).
///
/// Bit layout: `0` = L1, `1` = R1, `2` = L2, `3` = R2, `4` = Create/Share,
/// `5` = Options, `6` = L3, `7` = R3. L2/R2 are read as analog triggers, and
/// L3/R3 have no `PadButton`, so only bits 0, 1, 4 and 5 are mapped here.
fn parse_shoulders(b: u8) -> Vec<PadButton> {
    let mut out = Vec::new();
    if b & 0x01 != 0 {
        out.push(PadButton::LeftShoulder); // L1
    }
    if b & 0x02 != 0 {
        out.push(PadButton::RightShoulder); // R1
    }
    if b & 0x10 != 0 {
        out.push(PadButton::Select); // Create (USB / DualSense-BT) / Share (DS4)
    }
    if b & 0x20 != 0 {
        out.push(PadButton::Start); // Options
    }
    out
}

/// Diagnostics: log the VID/PID of the HID devices currently attached.
fn log_device_change(_change: u32) {
    let mut count = 0u32;
    // SAFETY: `count` is valid storage; first call only queries the size.
    unsafe { GetRawInputDeviceList(None, &mut count, size_of::<RAWINPUTDEVICELIST>() as u32) };
    if count == 0 {
        return;
    }
    let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
    // SAFETY: `list` has room for `count` entries.
    let copied = unsafe {
        GetRawInputDeviceList(
            Some(list.as_mut_ptr()),
            &mut count,
            size_of::<RAWINPUTDEVICELIST>() as u32,
        )
    };
    if copied == 0 {
        return;
    }
    for entry in list.iter().take(count as usize) {
        if entry.dwType != RIM_TYPEHID {
            continue;
        }
        let mut info = RID_DEVICE_INFO {
            cbSize: size_of::<RID_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        let mut info_size = info.cbSize;
        // SAFETY: `info` is valid storage with cbSize set; the API fills it.
        let got = unsafe {
            GetRawInputDeviceInfoW(
                Some(entry.hDevice),
                RIDI_DEVICEINFO,
                Some((&mut info as *mut RID_DEVICE_INFO).cast()),
                &mut info_size,
            )
        };
        if got == 0 {
            continue;
        }
        // SAFETY: the union member matches dwType == RIM_TYPEHID.
        let hid = unsafe { info.Anonymous.hid };
        let vid = hid.dwVendorId;
        let pid = hid.dwProductId;
        let known = match (vid, pid) {
            (SONY_VID, DS4_PID) => "DualShock 4",
            (SONY_VID, DUALSENSE_PID) => "DualSense",
            _ => "unknown HID",
        };
        log::info!(
            "Raw Input HID device: VID={vid:#06x} PID={pid:#06x} usage={:#06x}/{:#06x} ({known})",
            hid.usUsagePage,
            hid.usUsage
        );
    }
}

/// Encode a narrow string as null-terminated UTF-16 for the Win32 W APIs.
fn encode_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
