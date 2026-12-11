//! Adapter ranking and selection.
//!
//! Selection is a pure function over [`AdapterSummary`] values so it can be
//! tested without a GPU. The reference machine (RTX 3060 Laptop + Ryzen 5600H)
//! exposes both a discrete NVIDIA GPU and an integrated AMD GPU to Vulkan, so
//! taking the first enumerated adapter is not good enough.

use std::fmt;

/// PCI vendor ID of NVIDIA.
pub const NVIDIA_VENDOR_ID: u32 = 0x10DE;

/// The parts of [`wgpu::AdapterInfo`] that selection and logging use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterSummary {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub device_type: wgpu::DeviceType,
    pub backend: wgpu::Backend,
    pub driver: String,
    pub driver_info: String,
}

impl AdapterSummary {
    /// True for a discrete NVIDIA GPU, which is the reference target.
    pub fn is_nvidia_discrete(&self) -> bool {
        self.vendor == NVIDIA_VENDOR_ID && self.device_type == wgpu::DeviceType::DiscreteGpu
    }

    /// Lower is better. Device type decides first, then NVIDIA within a type.
    fn preference_rank(&self) -> (u8, u8) {
        let type_rank = match self.device_type {
            wgpu::DeviceType::DiscreteGpu => 0,
            wgpu::DeviceType::IntegratedGpu => 1,
            wgpu::DeviceType::VirtualGpu => 2,
            wgpu::DeviceType::Other => 3,
            wgpu::DeviceType::Cpu => 4,
        };
        let vendor_rank = if self.vendor == NVIDIA_VENDOR_ID {
            0
        } else {
            1
        };
        (type_rank, vendor_rank)
    }
}

impl From<&wgpu::AdapterInfo> for AdapterSummary {
    fn from(info: &wgpu::AdapterInfo) -> Self {
        Self {
            name: info.name.clone(),
            vendor: info.vendor,
            device: info.device,
            device_type: info.device_type,
            backend: info.backend,
            driver: info.driver.clone(),
            driver_info: info.driver_info.clone(),
        }
    }
}

impl fmt::Display for AdapterSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} [{:?}, {:?}, vendor 0x{:04X}, device 0x{:04X}, driver {} {}]",
            self.name,
            self.device_type,
            self.backend,
            self.vendor,
            self.device,
            self.driver,
            self.driver_info,
        )
    }
}

/// How to choose among the enumerated adapters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdapterPolicy {
    /// Only consider adapters whose name contains this text (case-insensitive).
    pub name_filter: Option<String>,
    /// Fail instead of falling back when the choice is not a discrete NVIDIA GPU.
    pub require_nvidia_discrete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AdapterSelectError {
    #[error(
        "no Vulkan adapter found; install or update the GPU driver (NVIDIA Game Ready or Studio on the reference PC)"
    )]
    NoAdapters,
    #[error("no adapter name contains {filter:?}; available: {available:?}")]
    NoNameMatch {
        filter: String,
        available: Vec<String>,
    },
    #[error(
        "a discrete NVIDIA GPU was required but the best match is {best:?}; available: {available:?}"
    )]
    NvidiaRequired {
        best: String,
        available: Vec<String>,
    },
}

/// Returns the index of the adapter to use.
///
/// Order of preference: discrete NVIDIA, other discrete, integrated, virtual,
/// unknown, software. Ties keep enumeration order.
pub fn select_adapter(
    candidates: &[AdapterSummary],
    policy: &AdapterPolicy,
) -> Result<usize, AdapterSelectError> {
    if candidates.is_empty() {
        return Err(AdapterSelectError::NoAdapters);
    }
    let names = || {
        candidates
            .iter()
            .map(|c| c.name.clone())
            .collect::<Vec<_>>()
    };

    let filter = policy.name_filter.as_deref().map(str::to_lowercase);
    let best = candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| match &filter {
            Some(f) => c.name.to_lowercase().contains(f),
            None => true,
        })
        .min_by_key(|(_, c)| c.preference_rank())
        .map(|(index, _)| index);

    let Some(best) = best else {
        return Err(AdapterSelectError::NoNameMatch {
            filter: policy.name_filter.clone().unwrap_or_default(),
            available: names(),
        });
    };

    if policy.require_nvidia_discrete && !candidates[best].is_nvidia_discrete() {
        return Err(AdapterSelectError::NvidiaRequired {
            best: candidates[best].name.clone(),
            available: names(),
        });
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::DeviceType::{Cpu, DiscreteGpu, IntegratedGpu, Other, VirtualGpu};

    const AMD: u32 = 0x1002;
    const INTEL: u32 = 0x8086;
    const MESA: u32 = 0x10005;

    fn adapter(name: &str, vendor: u32, device_type: wgpu::DeviceType) -> AdapterSummary {
        AdapterSummary {
            name: name.to_owned(),
            vendor,
            device: 0,
            device_type,
            backend: wgpu::Backend::Vulkan,
            driver: String::new(),
            driver_info: String::new(),
        }
    }

    fn rtx3060() -> AdapterSummary {
        adapter(
            "NVIDIA GeForce RTX 3060 Laptop GPU",
            NVIDIA_VENDOR_ID,
            DiscreteGpu,
        )
    }

    fn ryzen_igpu() -> AdapterSummary {
        adapter("AMD Radeon(TM) Graphics", AMD, IntegratedGpu)
    }

    fn llvmpipe() -> AdapterSummary {
        adapter("llvmpipe (LLVM 20.1.2, 256 bits)", MESA, Cpu)
    }

    fn pick(candidates: &[AdapterSummary], policy: &AdapterPolicy) -> String {
        let index = select_adapter(candidates, policy).expect("an adapter should be selected");
        candidates[index].name.clone()
    }

    #[test]
    fn reference_laptop_picks_nvidia_in_either_enumeration_order() {
        let policy = AdapterPolicy::default();
        assert_eq!(
            pick(&[ryzen_igpu(), rtx3060()], &policy),
            "NVIDIA GeForce RTX 3060 Laptop GPU"
        );
        assert_eq!(
            pick(&[rtx3060(), ryzen_igpu()], &policy),
            "NVIDIA GeForce RTX 3060 Laptop GPU"
        );
    }

    #[test]
    fn nvidia_wins_among_discrete_gpus() {
        let candidates = [
            adapter("AMD Radeon RX 6600", AMD, DiscreteGpu),
            rtx3060(),
            adapter("Intel Arc A770", INTEL, DiscreteGpu),
        ];
        assert_eq!(
            pick(&candidates, &AdapterPolicy::default()),
            "NVIDIA GeForce RTX 3060 Laptop GPU"
        );
    }

    #[test]
    fn device_type_outranks_vendor() {
        let candidates = [
            adapter("NVIDIA virtual GPU", NVIDIA_VENDOR_ID, VirtualGpu),
            adapter("AMD Radeon RX 6600", AMD, DiscreteGpu),
        ];
        assert_eq!(
            pick(&candidates, &AdapterPolicy::default()),
            "AMD Radeon RX 6600"
        );
    }

    #[test]
    fn falls_back_in_documented_order_without_nvidia() {
        let policy = AdapterPolicy::default();
        let unknown = adapter("mystery", 0, Other);
        let virt = adapter("virtio", 0, VirtualGpu);
        assert_eq!(
            pick(
                &[llvmpipe(), unknown.clone(), virt.clone(), ryzen_igpu()],
                &policy
            ),
            "AMD Radeon(TM) Graphics"
        );
        assert_eq!(
            pick(&[llvmpipe(), unknown.clone(), virt], &policy),
            "virtio"
        );
        assert_eq!(pick(&[llvmpipe(), unknown], &policy), "mystery");
        assert_eq!(
            pick(&[llvmpipe()], &policy),
            "llvmpipe (LLVM 20.1.2, 256 bits)"
        );
    }

    #[test]
    fn ties_keep_enumeration_order() {
        let candidates = [
            adapter("first", AMD, IntegratedGpu),
            adapter("second", INTEL, IntegratedGpu),
        ];
        assert_eq!(pick(&candidates, &AdapterPolicy::default()), "first");
    }

    #[test]
    fn name_filter_overrides_ranking_and_ignores_case() {
        let policy = AdapterPolicy {
            name_filter: Some("radeon".to_owned()),
            ..AdapterPolicy::default()
        };
        assert_eq!(
            pick(&[rtx3060(), ryzen_igpu()], &policy),
            "AMD Radeon(TM) Graphics"
        );
    }

    #[test]
    fn name_filter_without_match_is_an_error_not_a_fallback() {
        let policy = AdapterPolicy {
            name_filter: Some("geforce".to_owned()),
            ..AdapterPolicy::default()
        };
        assert_eq!(
            select_adapter(&[ryzen_igpu(), llvmpipe()], &policy),
            Err(AdapterSelectError::NoNameMatch {
                filter: "geforce".to_owned(),
                available: vec![
                    "AMD Radeon(TM) Graphics".to_owned(),
                    "llvmpipe (LLVM 20.1.2, 256 bits)".to_owned(),
                ],
            })
        );
    }

    #[test]
    fn require_nvidia_rejects_fallbacks() {
        let policy = AdapterPolicy {
            require_nvidia_discrete: true,
            ..AdapterPolicy::default()
        };
        assert_eq!(
            pick(&[ryzen_igpu(), rtx3060()], &policy),
            "NVIDIA GeForce RTX 3060 Laptop GPU"
        );
        assert_eq!(
            select_adapter(&[ryzen_igpu(), llvmpipe()], &policy),
            Err(AdapterSelectError::NvidiaRequired {
                best: "AMD Radeon(TM) Graphics".to_owned(),
                available: vec![
                    "AMD Radeon(TM) Graphics".to_owned(),
                    "llvmpipe (LLVM 20.1.2, 256 bits)".to_owned(),
                ],
            })
        );
    }

    #[test]
    fn require_nvidia_applies_after_the_name_filter() {
        let policy = AdapterPolicy {
            name_filter: Some("radeon".to_owned()),
            require_nvidia_discrete: true,
        };
        assert!(matches!(
            select_adapter(&[rtx3060(), ryzen_igpu()], &policy),
            Err(AdapterSelectError::NvidiaRequired { .. })
        ));
    }

    #[test]
    fn empty_list_is_no_adapters() {
        assert_eq!(
            select_adapter(&[], &AdapterPolicy::default()),
            Err(AdapterSelectError::NoAdapters)
        );
    }

    #[test]
    fn nvidia_discrete_needs_both_vendor_and_type() {
        assert!(rtx3060().is_nvidia_discrete());
        assert!(!ryzen_igpu().is_nvidia_discrete());
        assert!(!adapter("NVIDIA virtual GPU", NVIDIA_VENDOR_ID, VirtualGpu).is_nvidia_discrete());
        assert!(!adapter("AMD Radeon RX 6600", AMD, DiscreteGpu).is_nvidia_discrete());
    }
}
