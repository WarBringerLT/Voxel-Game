//! Per-pass GPU times from hardware timestamps, fed to the F3 table.
//!
//! The engine owns the submit, so a frame's readback is mapped at the start
//! of the next frame; results arrive a few frames late and never stall.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use voxel_prof::Probe;

/// Start stamp plus one per pass.
const STAMPS: u32 = 8;
const BYTES: u64 = STAMPS as u64 * 8;
const RING: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Free,
    /// Copy recorded this frame; map once it has been submitted.
    Recorded,
    Mapping,
}

struct Readback {
    buffer: wgpu::Buffer,
    mapped: Arc<AtomicBool>,
    state: State,
    probes: Vec<Probe>,
}

pub struct GpuTimer {
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    ring: Vec<Readback>,
    /// Readback slot this frame writes to.
    current: Option<usize>,
    ns_per_tick: f32,
}

impl GpuTimer {
    /// `None` when the device has no timestamp support.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        let needed =
            wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        if !device.features().contains(needed) {
            log::info!("GPU timestamps not supported: F3 shows CPU times only");
            return None;
        }
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: BYTES,
                usage,
                mapped_at_creation: false,
            })
        };
        Some(Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("prof_queries"),
                ty: wgpu::QueryType::Timestamp,
                count: STAMPS,
            }),
            resolve: buffer(
                "prof_resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            ring: (0..RING)
                .map(|_| Readback {
                    buffer: buffer(
                        "prof_readback",
                        wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    ),
                    mapped: Arc::default(),
                    state: State::Free,
                    probes: Vec::new(),
                })
                .collect(),
            current: None,
            ns_per_tick: queue.get_timestamp_period(),
        })
    }

    /// Collects finished frames and, when `active`, stamps the frame start.
    pub fn begin(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        active: bool,
    ) {
        for slot in &mut self.ring {
            if slot.state == State::Recorded {
                let mapped = Arc::clone(&slot.mapped);
                slot.buffer
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |result| {
                        if result.is_ok() {
                            mapped.store(true, Ordering::Release);
                        }
                    });
                slot.state = State::Mapping;
            }
        }
        let _ = device.poll(wgpu::PollType::Poll);
        for slot in &mut self.ring {
            if slot.state == State::Mapping && slot.mapped.swap(false, Ordering::Acquire) {
                if let Ok(data) = slot.buffer.slice(..).get_mapped_range() {
                    let stamps: Vec<u64> = data
                        .chunks_exact(8)
                        .map(|c| u64::from_le_bytes(c.try_into().unwrap_or_default()))
                        .collect();
                    for (i, &probe) in slot.probes.iter().enumerate() {
                        let ticks = stamps[i + 1].saturating_sub(stamps[i]);
                        let ns = ticks as f64 * f64::from(self.ns_per_tick);
                        voxel_prof::record(probe, Duration::from_nanos(ns as u64));
                    }
                }
                slot.buffer.unmap();
                slot.state = State::Free;
            }
        }
        self.current = None;
        if active && let Some(i) = self.ring.iter().position(|s| s.state == State::Free) {
            self.ring[i].probes.clear();
            self.current = Some(i);
            encoder.write_timestamp(&self.queries, 0);
        }
    }

    /// Ends the pass that started at the previous stamp.
    pub fn mark(&mut self, encoder: &mut wgpu::CommandEncoder, probe: Probe) {
        let Some(i) = self.current else {
            return;
        };
        let probes = &mut self.ring[i].probes;
        if probes.len() + 1 < STAMPS as usize {
            probes.push(probe);
            encoder.write_timestamp(&self.queries, probes.len() as u32);
        }
    }

    /// Copies this frame's stamps out for reading.
    pub fn end(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some(i) = self.current.take() else {
            return;
        };
        let used = self.ring[i].probes.len() as u32 + 1;
        encoder.resolve_query_set(&self.queries, 0..used, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.ring[i].buffer, 0, BYTES);
        self.ring[i].state = State::Recorded;
    }
}
