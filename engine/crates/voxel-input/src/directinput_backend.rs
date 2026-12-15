//! Windows DirectInput wheel reader. Device discovery and all COM calls stay
//! on a worker thread; gameplay only clones short, already-polled snapshots.
//!
//! The custom optional-object format follows Microsoft's DIDATAFORMAT contract;
//! GLFW's zlib-licensed format is a useful reference:
//! https://github.com/glfw/glfw/blob/master/src/win32_joystick.c
//! No force-feedback effects are created by this module.

use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::core::{BOOL, GUID, IUnknown, Interface};

use crate::wheel::WheelState;

const OPTIONAL: u32 = 0x8000_0000; // DIDFT_OPTIONAL (not exported by windows-rs)
const AXIS_GUIDS: [&GUID; 8] = [
    &GUID_XAxis,
    &GUID_YAxis,
    &GUID_ZAxis,
    &GUID_RxAxis,
    &GUID_RyAxis,
    &GUID_RzAxis,
    &GUID_Slider,
    &GUID_Slider,
];
const AXIS_OFFSETS: [u32; 8] = [
    offset_of!(DIJOYSTATE2, lX) as u32,
    offset_of!(DIJOYSTATE2, lY) as u32,
    offset_of!(DIJOYSTATE2, lZ) as u32,
    offset_of!(DIJOYSTATE2, lRx) as u32,
    offset_of!(DIJOYSTATE2, lRy) as u32,
    offset_of!(DIJOYSTATE2, lRz) as u32,
    offset_of!(DIJOYSTATE2, rglSlider) as u32,
    (offset_of!(DIJOYSTATE2, rglSlider) + size_of::<i32>()) as u32,
];

struct Device {
    handle: IDirectInputDevice8W,
    instance: GUID,
    id: String,
    name: String,
    vendor_id: Option<u16>,
    product_id: Option<u16>,
    ranges: [Option<(i32, i32)>; 8],
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: the device belongs to the polling thread; no force effects exist.
        let _ = unsafe { self.handle.Unacquire() };
    }
}

pub struct DirectInputBackend {
    latest: Arc<Mutex<Vec<WheelState>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DirectInputBackend {
    /// The HWND is copied on the main thread; it remains valid until the
    /// simulation thread (and this worker) joins during application shutdown.
    pub fn new(hwnd: isize) -> Self {
        let latest = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let out = Arc::clone(&latest);
        let halt = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("vx-wheel".into())
            .spawn(move || {
                if let Err(err) = worker(hwnd, &out, &halt) {
                    log::warn!("DirectInput wheel reader unavailable: {err}");
                }
            })
            .ok();
        Self {
            latest,
            stop,
            thread,
        }
    }

    pub fn snapshots(&self) -> Option<Vec<WheelState>> {
        self.latest.try_lock().ok().map(|v| v.clone())
    }
}

impl Drop for DirectInputBackend {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn worker(
    hwnd: isize,
    latest: &Mutex<Vec<WheelState>>,
    stop: &AtomicBool,
) -> windows::core::Result<()> {
    // SAFETY: DirectInput interfaces and their callbacks remain on this thread;
    // the OS module and HWND belong to this running process.
    let hmodule = unsafe { GetModuleHandleW(None)? };
    let mut raw: *mut c_void = ptr::null_mut();
    unsafe {
        DirectInput8Create(
            HINSTANCE(hmodule.0),
            DIRECTINPUT_VERSION,
            &IDirectInput8W::IID,
            &mut raw,
            None::<&IUnknown>,
        )?;
    }
    // SAFETY: DirectInput8Create successfully returned an owned interface.
    let direct = unsafe { IDirectInput8W::from_raw(raw) };
    let mut devices: Vec<Device> = Vec::new();
    let mut last_scan = Instant::now() - Duration::from_secs(4);
    while !stop.load(Ordering::Acquire) {
        if last_scan.elapsed() >= Duration::from_secs(3) {
            // Enumerating and opening devices can block, but only this worker waits.
            let mut found: Vec<DIDEVICEINSTANCEW> = Vec::new();
            let enumeration = unsafe {
                direct.EnumDevices(
                    DI8DEVCLASS_GAMECTRL,
                    Some(enum_device),
                    (&mut found as *mut Vec<DIDEVICEINSTANCEW>).cast(),
                    DIEDFL_ATTACHEDONLY,
                )
            };
            if enumeration.is_ok() {
                devices.retain(|d| found.iter().any(|f| f.guidInstance == d.instance));
                for instance in &found {
                    if !is_wheel(instance)
                        || devices.iter().any(|d| d.instance == instance.guidInstance)
                    {
                        continue;
                    }
                    if let Some(device) = open_device(&direct, instance, hwnd)
                        && !devices.iter().any(|d| d.id == device.id)
                    {
                        devices.push(device);
                    }
                }
            } else if let Err(err) = enumeration {
                log::warn!("DirectInput wheel discovery failed; retrying: {err}");
            }
            last_scan = Instant::now();
        }
        let mut readings = Vec::new();
        devices.retain(|d| {
            if let Some(state) = read_device(d) {
                readings.push(state);
                true
            } else {
                false
            }
        });
        if let Ok(mut shared) = latest.lock() {
            *shared = readings;
        }
        thread::sleep(Duration::from_millis(16));
    }
    if let Ok(mut shared) = latest.lock() {
        shared.clear();
    }
    Ok(())
}

unsafe extern "system" fn enum_device(item: *mut DIDEVICEINSTANCEW, context: *mut c_void) -> BOOL {
    // SAFETY: EnumDevices invokes synchronously while `found` and the pointed
    // DIDEVICEINSTANCEW are live; both pointers were supplied by this worker.
    unsafe {
        (*(context as *mut Vec<DIDEVICEINSTANCEW>)).push(*item);
    }
    BOOL(DIENUM_CONTINUE as i32)
}

fn device_id(instance: &DIDEVICEINSTANCEW) -> String {
    format!("{:?}", instance.guidInstance)
}

fn is_wheel(instance: &DIDEVICEINSTANCEW) -> bool {
    let kind = instance.dwDevType & 0xff;
    if kind == DI8DEVTYPE_DRIVING {
        return true;
    }
    // Some drivers identify wheels as joysticks. Require *both* joystick
    // classification and a wheel-related product description; never accept a
    // gamepad by name alone (including Xbox wheel emulation).
    if kind != DI8DEVTYPE_JOYSTICK {
        return false;
    }
    let name = String::from_utf16_lossy(&instance.tszProductName)
        .trim_end_matches('\0')
        .to_lowercase();
    ["wheel", "racing", "g923", "g920", "g29", "moza", "fanatec"]
        .iter()
        .any(|word| name.contains(word))
}

fn open_device(
    direct: &IDirectInput8W,
    instance: &DIDEVICEINSTANCEW,
    hwnd: isize,
) -> Option<Device> {
    let mut handle = None;
    // SAFETY: device GUID comes from EnumDevices; all operations remain on
    // this thread and use the live HWND in foreground nonexclusive mode.
    unsafe {
        direct
            .CreateDevice(&instance.guidInstance, &mut handle, None::<&IUnknown>)
            .ok()?;
    }
    let handle = handle?;
    // Prefer the HID path (unique to each connected unit). An "IG_" path is
    // XInput's DirectInput mirror and must not be read twice via gilrs.
    let path = device_path(&handle);
    if path
        .as_deref()
        .is_some_and(|p| p.to_ascii_uppercase().contains("IG_"))
    {
        return None;
    }
    let mut format = data_format();
    unsafe {
        handle.SetDataFormat(&mut format.0).ok()?;
        handle
            .SetCooperativeLevel(
                HWND(hwnd as *mut c_void),
                DISCL_FOREGROUND | DISCL_NONEXCLUSIVE,
            )
            .ok()?;
    }
    let ranges = std::array::from_fn(|i| {
        let mut prop = DIPROPRANGE {
            diph: DIPROPHEADER {
                dwSize: size_of::<DIPROPRANGE>() as u32,
                dwHeaderSize: size_of::<DIPROPHEADER>() as u32,
                dwObj: AXIS_OFFSETS[i],
                dwHow: DIPH_BYOFFSET,
            },
            ..Default::default()
        };
        unsafe { handle.GetProperty(&DIPROP_RANGE, &mut prop.diph) }.ok()?;
        (prop.lMax > prop.lMin).then_some((prop.lMin, prop.lMax))
    });
    let packed = instance.guidProduct.data1;
    let (vendor_id, product_id) = if instance.guidProduct.data4[2..] == *b"PIDVID" {
        (Some(packed as u16), Some((packed >> 16) as u16))
    } else {
        (None, None)
    };
    Some(Device {
        handle,
        instance: instance.guidInstance,
        id: path.unwrap_or_else(|| device_id(instance)),
        name: String::from_utf16_lossy(&instance.tszProductName)
            .trim_end_matches('\0')
            .into(),
        vendor_id,
        product_id,
        ranges,
    })
}

fn device_path(handle: &IDirectInputDevice8W) -> Option<String> {
    let mut prop = DIPROPGUIDANDPATH {
        diph: DIPROPHEADER {
            dwSize: size_of::<DIPROPGUIDANDPATH>() as u32,
            dwHeaderSize: size_of::<DIPROPHEADER>() as u32,
            dwObj: 0,
            dwHow: DIPH_DEVICE,
        },
        ..Default::default()
    };
    unsafe { handle.GetProperty(&DIPROP_GUIDANDPATH, &mut prop.diph) }.ok()?;
    let end = prop
        .wszPath
        .iter()
        .position(|&v| v == 0)
        .unwrap_or(prop.wszPath.len());
    (end > 0).then(|| String::from_utf16_lossy(&prop.wszPath[..end]).to_lowercase())
}

fn data_format() -> (DIDATAFORMAT, Vec<DIOBJECTDATAFORMAT>) {
    let mut objects = Vec::with_capacity(8 + 4 + 128);
    for (i, guid) in AXIS_GUIDS.iter().enumerate() {
        objects.push(DIOBJECTDATAFORMAT {
            pguid: *guid,
            dwOfs: AXIS_OFFSETS[i],
            dwType: DIDFT_AXIS | DIDFT_ANYINSTANCE | OPTIONAL,
            dwFlags: DIDOI_ASPECTPOSITION,
        });
    }
    for i in 0..4 {
        objects.push(DIOBJECTDATAFORMAT {
            pguid: &GUID_POV,
            dwOfs: (offset_of!(DIJOYSTATE2, rgdwPOV) + i * size_of::<u32>()) as u32,
            dwType: DIDFT_POV | DIDFT_ANYINSTANCE | OPTIONAL,
            dwFlags: 0,
        });
    }
    for i in 0..128 {
        objects.push(DIOBJECTDATAFORMAT {
            pguid: ptr::null(),
            dwOfs: (offset_of!(DIJOYSTATE2, rgbButtons) + i) as u32,
            dwType: DIDFT_BUTTON | DIDFT_ANYINSTANCE | OPTIONAL,
            dwFlags: 0,
        });
    }
    let format = DIDATAFORMAT {
        dwSize: size_of::<DIDATAFORMAT>() as u32,
        dwObjSize: size_of::<DIOBJECTDATAFORMAT>() as u32,
        dwFlags: DIDF_ABSAXIS,
        dwDataSize: size_of::<DIJOYSTATE2>() as u32,
        dwNumObjs: objects.len() as u32,
        rgodf: objects.as_mut_ptr(),
    };
    (format, objects)
}

fn read_device(d: &Device) -> Option<WheelState> {
    // Optional POV objects absent from a device must not look like "north".
    let mut state = DIJOYSTATE2 {
        rgdwPOV: [u32::MAX; 4],
        ..Default::default()
    };
    unsafe {
        let _ = d.handle.Poll();
        if d.handle
            .GetDeviceState(
                size_of::<DIJOYSTATE2>() as u32,
                (&mut state as *mut DIJOYSTATE2).cast(),
            )
            .is_err()
        {
            d.handle.Acquire().ok()?;
            d.handle.Poll().ok()?;
            d.handle
                .GetDeviceState(
                    size_of::<DIJOYSTATE2>() as u32,
                    (&mut state as *mut DIJOYSTATE2).cast(),
                )
                .ok()?;
        }
    }
    let raw = [
        state.lX,
        state.lY,
        state.lZ,
        state.lRx,
        state.lRy,
        state.lRz,
        state.rglSlider[0],
        state.rglSlider[1],
    ];
    let axes = std::array::from_fn(|i| {
        d.ranges[i].map(|(min, max)| {
            ((f64::from(raw[i]) - f64::from(min)) / (f64::from(max) - f64::from(min)))
                .clamp(0.0, 1.0) as f32
        })
    });
    Some(WheelState {
        id: d.id.clone(),
        name: d.name.clone(),
        vendor_id: d.vendor_id,
        product_id: d.product_id,
        axes,
        buttons: state
            .rgbButtons
            .iter()
            .enumerate()
            .filter_map(|(i, b)| (b & 0x80 != 0).then_some(i as u8))
            .collect(),
        povs: state.rgdwPOV.map(|angle| {
            (angle != u32::MAX && angle <= 35999).then_some(((angle + 2250) / 4500 % 8) as u8)
        }),
    })
}
