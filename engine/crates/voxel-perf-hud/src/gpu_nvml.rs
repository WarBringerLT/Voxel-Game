//! Optional NVIDIA Management Library binding via runtime `dlopen`.
//!
//! On the owner's RTX 3060 laptop this reads GPU util % and VRAM. On the VM /
//! CI (software Vulkan only) the library is absent and every call returns
//! [`None`] — the panel shows **n/a**. A load or symbol failure never panics.

use std::os::raw::{c_char, c_int, c_uint};

const NVML_SUCCESS: c_int = 0;

#[repr(C)]
struct NvmlUtilization {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

type NvmlDevice = *mut std::ffi::c_void;

struct Api {
    // Keep the library alive for the function pointers.
    _lib: libloading::Library,
    init: unsafe extern "C" fn() -> c_int,
    shutdown: unsafe extern "C" fn() -> c_int,
    device_get_count: unsafe extern "C" fn(*mut c_uint) -> c_int,
    device_get_handle_by_index: unsafe extern "C" fn(c_uint, *mut NvmlDevice) -> c_int,
    device_get_utilization: unsafe extern "C" fn(NvmlDevice, *mut NvmlUtilization) -> c_int,
    device_get_memory_info: unsafe extern "C" fn(NvmlDevice, *mut NvmlMemory) -> c_int,
    #[allow(dead_code)]
    error_string: unsafe extern "C" fn(c_int) -> *const c_char,
}

#[derive(Debug, Clone, Copy)]
pub struct GpuSample {
    pub util_pct: Option<f32>,
    pub vram_used_mib: Option<f32>,
    pub vram_total_mib: Option<f32>,
}

pub struct NvmlHandle {
    api: Api,
    device: NvmlDevice,
}

impl NvmlHandle {
    /// Opens NVML and grabs device 0. Returns `None` when the library is
    /// missing, init fails, or there is no NVIDIA device.
    pub fn open() -> Option<Self> {
        let api = Api::load()?;
        let status = unsafe { (api.init)() };
        if status != NVML_SUCCESS {
            return None;
        }
        let mut count = 0u32;
        if unsafe { (api.device_get_count)(&mut count) } != NVML_SUCCESS || count == 0 {
            unsafe {
                let _ = (api.shutdown)();
            }
            return None;
        }
        let mut device: NvmlDevice = std::ptr::null_mut();
        if unsafe { (api.device_get_handle_by_index)(0, &mut device) } != NVML_SUCCESS
            || device.is_null()
        {
            unsafe {
                let _ = (api.shutdown)();
            }
            return None;
        }
        Some(Self { api, device })
    }

    pub fn sample(&self) -> Option<GpuSample> {
        let mut util = NvmlUtilization { gpu: 0, memory: 0 };
        let mut mem = NvmlMemory {
            total: 0,
            free: 0,
            used: 0,
        };
        let util_pct = if unsafe { (self.api.device_get_utilization)(self.device, &mut util) }
            == NVML_SUCCESS
        {
            Some(util.gpu as f32)
        } else {
            None
        };
        let (vram_used_mib, vram_total_mib) = if unsafe {
            (self.api.device_get_memory_info)(self.device, &mut mem)
        } == NVML_SUCCESS
        {
            (
                Some(mem.used as f32 / (1024.0 * 1024.0)),
                Some(mem.total as f32 / (1024.0 * 1024.0)),
            )
        } else {
            (None, None)
        };
        if util_pct.is_none() && vram_total_mib.is_none() {
            return None;
        }
        Some(GpuSample {
            util_pct,
            vram_used_mib,
            vram_total_mib,
        })
    }

    pub fn shutdown(self) {
        unsafe {
            let _ = (self.api.shutdown)();
        }
    }
}

impl Api {
    fn load() -> Option<Self> {
        let lib = load_library()?;
        unsafe {
            let init = lib
                .get(b"nvmlInit_v2\0")
                .ok()
                .or_else(|| lib.get(b"nvmlInit\0").ok())?;
            let device_get_count = lib
                .get(b"nvmlDeviceGetCount_v2\0")
                .ok()
                .or_else(|| lib.get(b"nvmlDeviceGetCount\0").ok())?;
            let device_get_handle_by_index = lib
                .get(b"nvmlDeviceGetHandleByIndex_v2\0")
                .ok()
                .or_else(|| lib.get(b"nvmlDeviceGetHandleByIndex\0").ok())?;
            Some(Self {
                init: *init,
                shutdown: *lib.get(b"nvmlShutdown\0").ok()?,
                device_get_count: *device_get_count,
                device_get_handle_by_index: *device_get_handle_by_index,
                device_get_utilization: *lib.get(b"nvmlDeviceGetUtilizationRates\0").ok()?,
                device_get_memory_info: *lib.get(b"nvmlDeviceGetMemoryInfo\0").ok()?,
                error_string: *lib.get(b"nvmlErrorString\0").ok()?,
                _lib: lib,
            })
        }
    }
}

fn load_library() -> Option<libloading::Library> {
    const CANDIDATES: &[&str] = &[
        // Windows (Game Ready / Studio driver).
        "nvml.dll",
        // Linux.
        "libnvidia-ml.so.1",
        "libnvidia-ml.so",
    ];
    for name in CANDIDATES {
        // SAFETY: NVML is a well-known C library; we only call documented symbols.
        if let Ok(lib) = unsafe { libloading::Library::new(name) } {
            return Some(lib);
        }
    }
    None
}
