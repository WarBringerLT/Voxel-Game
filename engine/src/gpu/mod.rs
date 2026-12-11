//! GPU bring-up: Vulkan instance, adapter selection, device and queue.
//!
//! # One bring-up at a time
//!
//! All Vulkan instance creation and adapter enumeration in this process must
//! go through this module. [`GpuContext::new`] and [`list_adapters`] hold a
//! process-wide lock for their whole duration, so two bring-ups never overlap.
//! Do not call `wgpu::Instance::new` or `enumerate_adapters` anywhere else.
//!
//! Why: on the reference laptop (RTX 3060 + Radeon iGPU, NVIDIA 621.47, AMD
//! 26.5.2), two threads bringing up Vulkan at the same moment made one of them
//! see no adapters in roughly one run in three. One bring-up at a time never
//! failed there. See `engine/README.md`.

mod adapter;
pub mod self_test;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub use adapter::{
    AdapterPolicy, AdapterSelectError, AdapterSummary, NVIDIA_VENDOR_ID, select_adapter,
};

/// Vulkan only, per the stack lock in `docs/ux/SETTINGS.md`.
pub const BACKENDS: wgpu::Backends = wgpu::Backends::VULKAN;

/// Held across instance creation, adapter enumeration and device creation.
/// Not re-entrant: code that holds it must not call back into this module.
static BRING_UP: Mutex<()> = Mutex::new(());

fn bring_up_lock() -> MutexGuard<'static, ()> {
    // The lock guards no data, so a panic in another holder leaves nothing to repair.
    BRING_UP.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Clone, Default)]
pub struct GpuConfig {
    pub adapter: AdapterPolicy,
}

#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("this build has no Vulkan backend for the current platform")]
    VulkanBackendUnavailable,
    #[error(
        "Vulkan could not be initialised (no Vulkan loader, or no driver that works with it); \
         install or update the GPU driver. For wgpu's reason set RUST_LOG=wgpu_core=debug,wgpu_hal=debug"
    )]
    VulkanInitFailed,
    #[error(transparent)]
    AdapterSelect(#[from] AdapterSelectError),
    #[error("could not open a device on {adapter}: {source}")]
    RequestDevice {
        adapter: String,
        #[source]
        source: wgpu::RequestDeviceError,
    },
}

impl GpuError {
    /// True when the machine has no usable Vulkan at all: the instance could
    /// not be created, or it was created and lists no adapters.
    pub fn is_vulkan_missing(&self) -> bool {
        matches!(
            self,
            Self::VulkanInitFailed | Self::AdapterSelect(AdapterSelectError::NoAdapters)
        )
    }
}

/// An open wgpu device and the adapter it was opened on.
///
/// There is no surface yet (the window is WP-E04). When one exists, drop
/// adapters that fail [`wgpu::Adapter::is_surface_supported`] before ranking.
#[derive(Debug)]
pub struct GpuContext {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    summary: AdapterSummary,
}

impl GpuContext {
    /// Enumerates Vulkan adapters, logs them, picks one per `config` and opens
    /// a device on it. Blocks the calling thread, and waits for any other
    /// bring-up in this process to finish first.
    pub fn new(config: &GpuConfig) -> Result<Self, GpuError> {
        let _serial = bring_up_lock();

        let (instance, adapters) = instance_and_adapters()?;
        let summaries = summarize(&adapters);

        log::info!("Vulkan adapters found: {}", summaries.len());
        for (index, summary) in summaries.iter().enumerate() {
            log::info!("  [{index}] {summary}");
        }

        let index = select_adapter(&summaries, &config.adapter)?;
        let summary = summaries[index].clone();
        let adapter = adapters
            .into_iter()
            .nth(index)
            .expect("selected index comes from this list");

        log::info!("Selected adapter [{index}]: {summary}");
        if !summary.is_nvidia_discrete() {
            log::warn!(
                "Selected adapter is not a discrete NVIDIA GPU. The reference target is an RTX 3060; \
                 performance budgets do not apply on this adapter."
            );
        }

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("voxel_engine device"),
            ..Default::default()
        }))
        .map_err(|source| GpuError::RequestDevice {
            adapter: summary.name.clone(),
            source,
        })?;

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            summary,
        })
    }

    pub fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }

    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn adapter_summary(&self) -> &AdapterSummary {
        &self.summary
    }
}

/// Lists the Vulkan adapters visible to this process, in enumeration order.
/// Waits for any other bring-up in this process to finish first.
pub fn list_adapters() -> Result<Vec<AdapterSummary>, GpuError> {
    let _serial = bring_up_lock();
    let (_instance, adapters) = instance_and_adapters()?;
    Ok(summarize(&adapters))
}

/// Callers must hold [`BRING_UP`].
fn instance_and_adapters() -> Result<(wgpu::Instance, Vec<wgpu::Adapter>), GpuError> {
    // Instance::new panics when no compiled backend exists for the platform.
    if !wgpu::Instance::enabled_backend_features().contains(BACKENDS) {
        return Err(GpuError::VulkanBackendUnavailable);
    }
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = BACKENDS;
    let instance = wgpu::Instance::new(descriptor);

    // wgpu reports a failed Vulkan instance only as a debug log and then
    // enumerates nothing. Tell that apart from "Vulkan works, no adapters".
    //
    // SAFETY: the handle is only tested for presence and is not used.
    let vulkan_instance_exists = unsafe { instance.as_hal::<wgpu::hal::api::Vulkan>() }.is_some();
    if !vulkan_instance_exists {
        return Err(GpuError::VulkanInitFailed);
    }

    let adapters = pollster::block_on(instance.enumerate_adapters(BACKENDS));
    Ok((instance, adapters))
}

fn summarize(adapters: &[wgpu::Adapter]) -> Vec<AdapterSummary> {
    adapters
        .iter()
        .map(|adapter| AdapterSummary::from(&adapter.get_info()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_can_cross_threads() {
        // The locked thread model (docs/ux/SETTINGS.md) has a render thread
        // separate from main, so the context must be shareable.
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<GpuContext>();
    }

    #[test]
    fn missing_vulkan_covers_both_ways_of_having_no_gpu() {
        assert!(GpuError::VulkanInitFailed.is_vulkan_missing());
        assert!(GpuError::AdapterSelect(AdapterSelectError::NoAdapters).is_vulkan_missing());
        assert!(!GpuError::VulkanBackendUnavailable.is_vulkan_missing());
        let filtered_out = AdapterSelectError::NoNameMatch {
            filter: "geforce".to_owned(),
            available: vec!["llvmpipe".to_owned()],
        };
        assert!(!GpuError::AdapterSelect(filtered_out).is_vulkan_missing());
    }
}
