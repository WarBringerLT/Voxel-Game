//! Windows DirectInput wheel reader and force-feedback engine. Device
//! discovery, polling and all COM calls stay on a worker thread; gameplay
//! only clones short, already-polled snapshots.
//!
//! The custom optional-object format follows Microsoft's DIDATAFORMAT contract;
//! GLFW's zlib-licensed format is a useful reference:
//! https://github.com/glfw/glfw/blob/master/src/win32_joystick.c
//!
//! Force feedback: effects are created per device after a capability check
//! (`GetEffectInfo`). Spring / damper / friction use `DICONDITION`, rumble
//! uses `GUID_Sine` + `DIPERIODIC`, collision kicks use `GUID_ConstantForce`
//! with a finite duration. Every effect call stays on this thread; the sim
//! only publishes [`crate::ffb::FfbCommand`] snapshots.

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

use crate::ffb::{self, EffectPlan, effect_plan};
use crate::wheel::WheelState;

const OPTIONAL: u32 = 0x8000_0000; // DIDFT_OPTIONAL (not exported by windows-rs)
/// DI_FFNOMINALMAX: all effect magnitudes are scaled into `-10000..=10000`.
const FF_NOMINAL: f32 = 10_000.0;
/// INFINITE duration / iterations: play until explicitly stopped.
const FF_INFINITE: u32 = u32::MAX;
/// Collision kick length (microseconds).
const IMPACT_DURATION_US: u32 = 150_000;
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

/// Force-feedback effects for one wheel. All COM objects live on the worker
/// thread. Each COM call builds a DIEFFECT on the stack that points into the
/// parameter fields below; `CreateEffect`/`SetParameters` copy synchronously,
/// so those pointers only need to be valid for the duration of the call and
/// moving a `WheelEffects` between calls is safe.
struct WheelEffects {
    /// Steering axis (X) and its direction, shared by every effect.
    axes: [u32; 1],
    dirs: [i32; 1],
    spring: DICONDITION,
    damper: DICONDITION,
    friction: DICONDITION,
    periodic: DIPERIODIC,
    constant: DICONSTANTFORCE,
    spring_fx: Option<IDirectInputEffect>,
    damper_fx: Option<IDirectInputEffect>,
    friction_fx: Option<IDirectInputEffect>,
    rumble_fx: Option<IDirectInputEffect>,
    impact_fx: Option<IDirectInputEffect>,
    /// Rising-edge latch so one collision = one kick.
    impact_armed: bool,
    /// Whether the continuous condition effects are currently started.
    running: bool,
    /// Whether the rumble effect is currently started.
    rumble_running: bool,
}

impl WheelEffects {
    fn new() -> Self {
        Self {
            axes: [0],
            dirs: [1],
            spring: DICONDITION::default(),
            damper: DICONDITION::default(),
            friction: DICONDITION::default(),
            periodic: DIPERIODIC::default(),
            constant: DICONSTANTFORCE::default(),
            spring_fx: None,
            damper_fx: None,
            friction_fx: None,
            rumble_fx: None,
            impact_fx: None,
            impact_armed: false,
            running: false,
            rumble_running: false,
        }
    }

    /// Probe the device and create every effect it supports.
    fn setup(handle: &IDirectInputDevice8W) -> Self {
        let mut fx = Self::new();
        // Effects need an acquired device. Acquire is idempotent here: a
        // non-exclusive device that is already acquired returns DIERR_ACQUIRED,
        // which we ignore. Then clear anything a previous application left
        // running and make sure the actuators are on (SDL does the same before
        // its first rumble).
        // SAFETY: the device handle belongs to this worker thread.
        unsafe {
            let _ = handle.Acquire();
            let _ = handle.SendForceFeedbackCommand(DISFFC_RESET);
            let _ = handle.SendForceFeedbackCommand(DISFFC_SETACTUATORSON);
        }
        fx.spring_fx = create_condition(handle, &GUID_Spring, &fx.spring);
        fx.damper_fx = create_condition(handle, &GUID_Damper, &fx.damper);
        fx.friction_fx = create_condition(handle, &GUID_Friction, &fx.friction);
        fx.rumble_fx = create_periodic(handle, &fx.periodic);
        fx.impact_fx = create_constant(handle, &fx.constant);
        fx
    }

    fn any_effect(&self) -> bool {
        self.spring_fx.is_some()
            || self.damper_fx.is_some()
            || self.friction_fx.is_some()
            || self.rumble_fx.is_some()
            || self.impact_fx.is_some()
    }

    /// Apply one tick's plan. `scale` is `max_torque / 100`.
    fn update(&mut self, plan: &EffectPlan, scale: f32) {
        let continuous = plan.spring.max(plan.damper).max(plan.friction);
        if continuous <= 0.0 && plan.rumble <= 0.0 && plan.impact <= 0.0 {
            self.stop_all();
            return;
        }
        // Condition coefficients are NEGATIVE so the force resists the axis
        // motion: a spring pulls back toward centre, a damper/friction oppose
        // movement. A positive coefficient would push the wheel further away
        // (Microsoft: "if positive values are given, the wheel will actually
        // accelerate in the direction it is being steered").
        let cond_coeff =
            |amount: f32| -((amount * scale * FF_NOMINAL).round().clamp(0.0, FF_NOMINAL)) as i32;
        let spring = cond_coeff(plan.spring);
        self.spring = DICONDITION {
            lPositiveCoefficient: spring,
            lNegativeCoefficient: spring,
            dwPositiveSaturation: FF_NOMINAL as u32,
            dwNegativeSaturation: FF_NOMINAL as u32,
            ..Default::default()
        };
        let damper = cond_coeff(plan.damper);
        self.damper = DICONDITION {
            lPositiveCoefficient: damper,
            lNegativeCoefficient: damper,
            dwPositiveSaturation: FF_NOMINAL as u32,
            dwNegativeSaturation: FF_NOMINAL as u32,
            ..Default::default()
        };
        let friction = cond_coeff(plan.friction);
        self.friction = DICONDITION {
            lPositiveCoefficient: friction,
            lNegativeCoefficient: friction,
            dwPositiveSaturation: FF_NOMINAL as u32,
            dwNegativeSaturation: FF_NOMINAL as u32,
            ..Default::default()
        };
        if let Some(fx) = &self.spring_fx {
            push_condition(fx, &self.axes, &self.dirs, &self.spring);
        }
        if let Some(fx) = &self.damper_fx {
            push_condition(fx, &self.axes, &self.dirs, &self.damper);
        }
        if let Some(fx) = &self.friction_fx {
            push_condition(fx, &self.axes, &self.dirs, &self.friction);
        }
        let want_running = continuous > 0.0;
        if want_running && !self.running {
            self.start_continuous();
        } else if !want_running && self.running {
            self.stop_continuous();
        }
        // Rumble: engine idle and plow shake share one periodic effect.
        if plan.rumble > 0.0 {
            self.periodic.dwMagnitude = (plan.rumble * scale * FF_NOMINAL)
                .round()
                .clamp(0.0, FF_NOMINAL) as u32;
            self.periodic.dwPeriod = (1_000_000.0 / plan.rumble_hz.max(1.0))
                .round()
                .clamp(1_000.0, 1_000_000.0) as u32;
            if let Some(fx) = &self.rumble_fx {
                push_periodic(fx, &self.axes, &self.dirs, &self.periodic);
                if !self.rumble_running {
                    // SAFETY: the effect belongs to this worker; Start plays
                    // the infinite-duration effect until stopped.
                    let _ = unsafe { fx.Start(1, 0) };
                    self.rumble_running = true;
                }
            }
        } else if self.rumble_running {
            if let Some(fx) = &self.rumble_fx {
                // SAFETY: the effect belongs to this worker.
                let _ = unsafe { fx.Stop() };
            }
            self.rumble_running = false;
        }
        // Collision kick: one-shot on the rising edge of the impulse. A brief
        // constant force reads as a jolt; the spring recentres afterwards.
        if plan.impact > 0.0 {
            if !self.impact_armed {
                self.impact_armed = true;
                self.constant.lMagnitude = (plan.impact * scale * FF_NOMINAL)
                    .round()
                    .clamp(0.0, FF_NOMINAL) as i32;
                if let Some(fx) = &self.impact_fx {
                    // SAFETY: the effect belongs to this worker; SetParameters
                    // copies the magnitude, then Start(1, 0) plays it once
                    // (dwDuration was fixed at creation) and it stops itself.
                    let mut dieffect = dieffect(
                        &self.axes,
                        &self.dirs,
                        IMPACT_DURATION_US,
                        size_of::<DICONSTANTFORCE>() as u32,
                        (&mut self.constant as *mut DICONSTANTFORCE).cast(),
                    );
                    let _ = unsafe { fx.SetParameters(&mut dieffect, DIEP_TYPESPECIFICPARAMS) };
                    let _ = unsafe { fx.Start(1, 0) };
                }
            }
        } else {
            self.impact_armed = false;
        }
    }

    fn start_continuous(&mut self) {
        // SAFETY: the effects belong to this worker; each was created with
        // infinite duration, so it plays until stopped.
        unsafe {
            if let Some(fx) = &self.spring_fx {
                let _ = fx.Start(1, 0);
            }
            if let Some(fx) = &self.damper_fx {
                let _ = fx.Start(1, 0);
            }
            if let Some(fx) = &self.friction_fx {
                let _ = fx.Start(1, 0);
            }
        }
        self.running = true;
    }

    fn stop_continuous(&mut self) {
        // SAFETY: the effects belong to this worker.
        unsafe {
            if let Some(fx) = &self.spring_fx {
                let _ = fx.Stop();
            }
            if let Some(fx) = &self.damper_fx {
                let _ = fx.Stop();
            }
            if let Some(fx) = &self.friction_fx {
                let _ = fx.Stop();
            }
        }
        self.running = false;
    }

    /// Stop everything (focus loss, device gone, quit).
    fn stop_all(&mut self) {
        self.stop_continuous();
        if self.rumble_running {
            // SAFETY: the effect belongs to this worker.
            unsafe {
                if let Some(fx) = &self.rumble_fx {
                    let _ = fx.Stop();
                }
            }
            self.rumble_running = false;
        }
        self.impact_armed = false;
    }
}

/// Build a DIEFFECT pointing at stable parameter storage.
fn dieffect(
    axes: &[u32],
    dirs: &[i32],
    duration_us: u32,
    cb_params: u32,
    params: *mut c_void,
) -> DIEFFECT {
    DIEFFECT {
        dwSize: size_of::<DIEFFECT>() as u32,
        dwFlags: DIEFF_OBJECTOFFSETS,
        dwDuration: duration_us,
        dwSamplePeriod: 0,
        dwGain: 0,
        dwTriggerButton: DIEB_NOTRIGGER,
        dwTriggerRepeatInterval: 0,
        cAxes: axes.len() as u32,
        rgdwAxes: axes.as_ptr().cast_mut(),
        rglDirection: dirs.as_ptr().cast_mut(),
        lpEnvelope: ptr::null_mut(),
        cbTypeSpecificParams: cb_params,
        lpvTypeSpecificParams: params,
        dwStartDelay: 0,
    }
}

/// Whether the device reports support for `guid` (capability check).
fn supports(handle: &IDirectInputDevice8W, guid: &GUID) -> bool {
    let mut info = DIEFFECTINFOW::default();
    // SAFETY: `info` is live zeroed storage on this thread's stack.
    unsafe { handle.GetEffectInfo(&mut info, guid).is_ok() && info.dwEffType != 0 }
}

fn create(
    handle: &IDirectInputDevice8W,
    guid: &GUID,
    mut dieffect: DIEFFECT,
) -> Option<IDirectInputEffect> {
    let mut fx = None;
    // SAFETY: `guid` is a standard effect GUID; `dieffect` points at live
    // storage on this thread; the returned effect is owned by this worker.
    unsafe {
        handle
            .CreateEffect(guid, &mut dieffect, &mut fx, None::<&IUnknown>)
            .ok()?;
        let fx = fx?;
        fx.Download().ok()?;
        Some(fx)
    }
}

fn create_condition(
    handle: &IDirectInputDevice8W,
    guid: &GUID,
    cond: &DICONDITION,
) -> Option<IDirectInputEffect> {
    if !supports(handle, guid) {
        return None;
    }
    let dieffect = dieffect(
        &[0],
        &[1],
        FF_INFINITE,
        size_of::<DICONDITION>() as u32,
        (cond as *const DICONDITION).cast_mut().cast(),
    );
    create(handle, guid, dieffect)
}

fn create_periodic(
    handle: &IDirectInputDevice8W,
    periodic: &DIPERIODIC,
) -> Option<IDirectInputEffect> {
    if !supports(handle, &GUID_Sine) {
        return None;
    }
    let dieffect = dieffect(
        &[0],
        &[1],
        FF_INFINITE,
        size_of::<DIPERIODIC>() as u32,
        (periodic as *const DIPERIODIC).cast_mut().cast(),
    );
    create(handle, &GUID_Sine, dieffect)
}

fn create_constant(
    handle: &IDirectInputDevice8W,
    constant: &DICONSTANTFORCE,
) -> Option<IDirectInputEffect> {
    if !supports(handle, &GUID_ConstantForce) {
        return None;
    }
    let dieffect = dieffect(
        &[0],
        &[1],
        IMPACT_DURATION_US,
        size_of::<DICONSTANTFORCE>() as u32,
        (constant as *const DICONSTANTFORCE).cast_mut().cast(),
    );
    create(handle, &GUID_ConstantForce, dieffect)
}

/// Push new condition coefficients to a running effect (live update).
fn push_condition(fx: &IDirectInputEffect, axes: &[u32], dirs: &[i32], cond: &DICONDITION) {
    let mut dieffect = dieffect(
        axes,
        dirs,
        FF_INFINITE,
        size_of::<DICONDITION>() as u32,
        (cond as *const DICONDITION).cast_mut().cast(),
    );
    // SAFETY: `cond`, `axes` and `dirs` are stable storage owned by this
    // worker; SetParameters copies synchronously.
    let _ = unsafe { fx.SetParameters(&mut dieffect, DIEP_TYPESPECIFICPARAMS) };
}

/// Push new rumble magnitude / period to a running effect (live update).
fn push_periodic(fx: &IDirectInputEffect, axes: &[u32], dirs: &[i32], periodic: &DIPERIODIC) {
    let mut dieffect = dieffect(
        axes,
        dirs,
        FF_INFINITE,
        size_of::<DIPERIODIC>() as u32,
        (periodic as *const DIPERIODIC).cast_mut().cast(),
    );
    // SAFETY: `periodic`, `axes` and `dirs` are stable storage owned by this
    // worker; SetParameters copies synchronously.
    let _ = unsafe { fx.SetParameters(&mut dieffect, DIEP_TYPESPECIFICPARAMS) };
}

struct Device {
    handle: IDirectInputDevice8W,
    instance: GUID,
    id: String,
    name: String,
    vendor_id: Option<u16>,
    product_id: Option<u16>,
    ranges: [Option<(i32, i32)>; 8],
    effects: WheelEffects,
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: the device belongs to the polling thread; stop any effects
        // before releasing the handle so the wheel never keeps a force.
        self.effects.stop_all();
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
    /// `ffb` is the command slot the simulation publishes into; the worker
    /// consumes it and owns every effect call.
    pub fn new(hwnd: isize, ffb: ffb::FfbSlot) -> Self {
        let latest = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let out = Arc::clone(&latest);
        let halt = Arc::clone(&stop);
        let command = Arc::clone(&ffb);
        let thread = thread::Builder::new()
            .name("vx-wheel".into())
            .spawn(move || {
                if let Err(err) = worker(hwnd, &out, &command, &halt) {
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
    ffb: &ffb::FfbSlot,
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
        // Force feedback: consume the latest simulation command. Only the
        // matching, active device runs effects; every other device is stopped
        // so no force lingers after focus loss, disconnect, or mode change.
        // A command the simulation stopped publishing (player left play) is
        // stale and also stops everything.
        let command = ffb.lock().ok().and_then(|c| c.clone());
        let command = command.filter(|c| c.published.elapsed() <= ffb::STALE_AFTER);
        for device in &mut devices {
            match command.as_ref() {
                Some(cmd)
                    if cmd.active && !cmd.device_id.is_empty() && cmd.device_id == device.id =>
                {
                    let plan = effect_plan(&cmd.state, &cmd.settings);
                    let scale = (cmd.settings.max_torque / 100.0).clamp(0.0, 1.0);
                    device.effects.update(&plan, scale);
                }
                _ => device.effects.stop_all(),
            }
        }
        thread::sleep(Duration::from_millis(16));
    }
    for device in &mut devices {
        device.effects.stop_all();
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
    // Force feedback is created after the cooperative level is set; devices
    // without FFB simply end up with no effects (any_effect() == false).
    let effects = WheelEffects::setup(&handle);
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
        effects,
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
        ffb: d.effects.any_effect(),
    })
}
