//! GPU bring-up: Vulkan instance, adapter selection, device and queue.

mod adapter;
pub mod self_test;

pub use adapter::{
    AdapterPolicy, AdapterSelectError, AdapterSummary, NVIDIA_VENDOR_ID, select_adapter,
};

/// Vulkan only, per the stack lock in `docs/ux/SETTINGS.md`.
pub const BACKENDS: wgpu::Backends = wgpu::Backends::VULKAN;

#[derive(Debug, Clone, Default)]
pub struct GpuConfig {
    pub adapter: AdapterPolicy,
}

#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("this build has no Vulkan backend for the current platform")]
    VulkanBackendUnavailable,
    #[error(transparent)]
    AdapterSelect(#[from] AdapterSelectError),
    #[error("could not open a device on {adapter}: {source}")]
    RequestDevice {
        adapter: String,
        #[source]
        source: wgpu::RequestDeviceError,
    },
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
    /// a device on it. Blocks the calling thread.
    pub fn new(config: &GpuConfig) -> Result<Self, GpuError> {
        let instance = new_instance()?;
        let adapters = pollster::block_on(instance.enumerate_adapters(BACKENDS));
        let summaries: Vec<AdapterSummary> = adapters
            .iter()
            .map(|adapter| AdapterSummary::from(&adapter.get_info()))
            .collect();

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
pub fn list_adapters() -> Result<Vec<AdapterSummary>, GpuError> {
    let instance = new_instance()?;
    let adapters = pollster::block_on(instance.enumerate_adapters(BACKENDS));
    Ok(adapters
        .iter()
        .map(|adapter| AdapterSummary::from(&adapter.get_info()))
        .collect())
}

fn new_instance() -> Result<wgpu::Instance, GpuError> {
    // Instance::new panics when no compiled backend exists for the platform.
    if !wgpu::Instance::enabled_backend_features().contains(BACKENDS) {
        return Err(GpuError::VulkanBackendUnavailable);
    }
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = BACKENDS;
    Ok(wgpu::Instance::new(descriptor))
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
}
