//! Presenting to a window: which adapters can, and how the surface is
//! configured (WP-E04).
//!
//! The choices here are pure functions so they can be tested without a GPU.

use super::adapter::{AdapterPolicy, AdapterSelectError, AdapterSummary, select_adapter};

/// Picks the adapter to use for a window.
///
/// `can_present[i]` says whether `candidates[i]` can present to the window's
/// surface. Adapters that cannot are dropped first; the rest are ranked by
/// [`select_adapter`], so a discrete NVIDIA GPU still wins when it can
/// present. Returns an index into `candidates`.
///
/// On the reference laptop both the RTX 3060 and the integrated Radeon
/// enumerate under Vulkan. If the NVIDIA GPU could not present to the window,
/// this falls back to the Radeon, and `require_nvidia_discrete` turns that
/// fallback into an error.
pub fn select_presentable_adapter(
    candidates: &[AdapterSummary],
    can_present: &[bool],
    policy: &AdapterPolicy,
) -> Result<usize, PresentableSelectError> {
    assert_eq!(
        candidates.len(),
        can_present.len(),
        "one can_present flag per candidate"
    );
    if candidates.is_empty() {
        return Err(AdapterSelectError::NoAdapters.into());
    }

    let (indices, presentable): (Vec<usize>, Vec<AdapterSummary>) = candidates
        .iter()
        .enumerate()
        .filter(|(index, _)| can_present[*index])
        .map(|(index, candidate)| (index, candidate.clone()))
        .unzip();
    if presentable.is_empty() {
        return Err(PresentableSelectError::NoneCanPresent {
            available: candidates.iter().map(|c| c.name.clone()).collect(),
        });
    }

    let chosen = select_adapter(&presentable, policy)?;
    Ok(indices[chosen])
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PresentableSelectError {
    #[error("no Vulkan adapter can present to the window; adapters found: {available:?}")]
    NoneCanPresent { available: Vec<String> },
    /// The error applies to the adapters that can present to the window; the
    /// ones that cannot were logged and left out.
    #[error(transparent)]
    Select(#[from] AdapterSelectError),
}

/// Present mode for the VSync setting (`docs/ux/SETTINGS.md`: VSync → Present).
///
/// On: `Fifo`, which every surface supports. Off: `Mailbox` (no tearing) when
/// available, else `Immediate` (tearing), else `Fifo`.
pub fn choose_present_mode(supported: &[wgpu::PresentMode], vsync: bool) -> wgpu::PresentMode {
    if !vsync {
        for mode in [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate] {
            if supported.contains(&mode) {
                return mode;
            }
        }
    }
    wgpu::PresentMode::Fifo
}

/// Surface format: the first sRGB format the surface offers, else its first
/// format. With an sRGB surface, shaders and clear colours are in linear
/// space and the GPU encodes on write.
pub fn choose_surface_format(supported: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    supported
        .iter()
        .copied()
        .find(|format| format_is_srgb(*format))
        .or_else(|| supported.first().copied())
}

fn format_is_srgb(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Rgba8UnormSrgb
            | wgpu::TextureFormat::Bgra8UnormSrgb
            | wgpu::TextureFormat::Bc1RgbaUnormSrgb
            | wgpu::TextureFormat::Bc2RgbaUnormSrgb
            | wgpu::TextureFormat::Bc3RgbaUnormSrgb
            | wgpu::TextureFormat::Bc7RgbaUnormSrgb
            | wgpu::TextureFormat::Etc2Rgb8UnormSrgb
            | wgpu::TextureFormat::Etc2Rgb8A1UnormSrgb
            | wgpu::TextureFormat::Etc2Rgba8UnormSrgb
            | wgpu::TextureFormat::Astc {
                channel: wgpu::AstcChannel::UnormSrgb,
                ..
            }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::NVIDIA_VENDOR_ID;
    use wgpu::DeviceType::{Cpu, DiscreteGpu, IntegratedGpu};
    use wgpu::PresentMode::{Fifo, FifoRelaxed, Immediate, Mailbox};
    use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgba8UnormSrgb, Rgba16Float};

    const AMD: u32 = 0x1002;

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

    const RTX: &str = "NVIDIA GeForce RTX 3060 Laptop GPU";
    const RADEON: &str = "AMD Radeon(TM) Graphics";

    /// The reference laptop: integrated Radeon enumerated first.
    fn hybrid_laptop() -> [AdapterSummary; 2] {
        [
            adapter(RADEON, AMD, IntegratedGpu),
            adapter(RTX, NVIDIA_VENDOR_ID, DiscreteGpu),
        ]
    }

    #[test]
    fn hybrid_laptop_picks_nvidia_when_both_can_present() {
        let candidates = hybrid_laptop();
        let index =
            select_presentable_adapter(&candidates, &[true, true], &AdapterPolicy::default());
        assert_eq!(index, Ok(1));
    }

    #[test]
    fn hybrid_laptop_falls_back_to_integrated_when_nvidia_cannot_present() {
        let candidates = hybrid_laptop();
        let index =
            select_presentable_adapter(&candidates, &[true, false], &AdapterPolicy::default());
        assert_eq!(index, Ok(0));
    }

    #[test]
    fn require_nvidia_fails_when_nvidia_cannot_present() {
        let candidates = hybrid_laptop();
        let policy = AdapterPolicy {
            require_nvidia_discrete: true,
            ..AdapterPolicy::default()
        };
        assert_eq!(
            select_presentable_adapter(&candidates, &[true, false], &policy),
            Err(PresentableSelectError::Select(
                AdapterSelectError::NvidiaRequired {
                    best: RADEON.to_owned(),
                    available: vec![RADEON.to_owned()],
                }
            ))
        );
        assert_eq!(
            select_presentable_adapter(&candidates, &[true, true], &policy),
            Ok(1)
        );
    }

    #[test]
    fn returned_index_refers_to_the_unfiltered_list() {
        let candidates = [
            adapter("llvmpipe", 0x10005, Cpu),
            adapter(RTX, NVIDIA_VENDOR_ID, DiscreteGpu),
            adapter(RADEON, AMD, IntegratedGpu),
        ];
        assert_eq!(
            select_presentable_adapter(
                &candidates,
                &[false, false, true],
                &AdapterPolicy::default()
            ),
            Ok(2)
        );
    }

    #[test]
    fn name_filter_only_sees_presentable_adapters() {
        let candidates = hybrid_laptop();
        let policy = AdapterPolicy {
            name_filter: Some("rtx".to_owned()),
            ..AdapterPolicy::default()
        };
        assert_eq!(
            select_presentable_adapter(&candidates, &[true, false], &policy),
            Err(PresentableSelectError::Select(
                AdapterSelectError::NoNameMatch {
                    filter: "rtx".to_owned(),
                    available: vec![RADEON.to_owned()],
                }
            ))
        );
    }

    #[test]
    fn no_presentable_adapter_and_no_adapter_are_distinct_errors() {
        let candidates = hybrid_laptop();
        assert_eq!(
            select_presentable_adapter(&candidates, &[false, false], &AdapterPolicy::default()),
            Err(PresentableSelectError::NoneCanPresent {
                available: vec![RADEON.to_owned(), RTX.to_owned()],
            })
        );
        assert_eq!(
            select_presentable_adapter(&[], &[], &AdapterPolicy::default()),
            Err(PresentableSelectError::Select(
                AdapterSelectError::NoAdapters
            ))
        );
    }

    #[test]
    fn vsync_on_is_always_fifo() {
        assert_eq!(
            choose_present_mode(&[Immediate, Mailbox, Fifo, FifoRelaxed], true),
            Fifo
        );
        assert_eq!(choose_present_mode(&[], true), Fifo);
    }

    #[test]
    fn vsync_off_prefers_mailbox_then_immediate_then_fifo() {
        assert_eq!(
            choose_present_mode(&[Fifo, Immediate, Mailbox], false),
            Mailbox
        );
        assert_eq!(choose_present_mode(&[Fifo, Immediate], false), Immediate);
        assert_eq!(choose_present_mode(&[Fifo, FifoRelaxed], false), Fifo);
    }

    #[test]
    fn surface_format_prefers_srgb_and_falls_back_to_the_first() {
        assert_eq!(
            choose_surface_format(&[Bgra8Unorm, Bgra8UnormSrgb, Rgba8UnormSrgb]),
            Some(Bgra8UnormSrgb)
        );
        assert_eq!(
            choose_surface_format(&[Rgba16Float, Bgra8Unorm]),
            Some(Rgba16Float)
        );
        assert_eq!(choose_surface_format(&[]), None);
    }
}
