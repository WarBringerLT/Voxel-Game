//! Off-thread GPU record building, in submission order.
//!
//! Building a brick's GPU record (expanding and summarising 512 cells) was
//! the sim thread's largest streaming cost, so the window's fill rate was
//! capped by the sim tick. [`UploadBuilder`] takes copied bricks
//! ([`crate::OwnedBatch`]) and ready batches (edits) on one queue, builds
//! the records on its own thread plus the record pool, and forwards every
//! batch to the renderer in the order it was submitted, so an edit can
//! never be overtaken by an older streamed copy of the same brick.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};

use crate::batch::{BrickGpuUpdate, BrickUploadBatch, OwnedBatch};
use crate::stream::build_owned_parallel;

/// Bricks sent to the renderer and not applied yet (all builders).
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);

/// Bricks handed to the renderer's upload channel that it has not applied.
/// The sim uses this to hold back new window batches while the render
/// thread is behind (instead of queueing ever older ones).
pub fn bricks_in_flight() -> usize {
    IN_FLIGHT.load(Ordering::Relaxed)
}

/// The renderer applied `n` bricks from the upload channel.
// `fetch_update` is deprecated on newer toolchains in favour of `try_update`,
// but that is above our MSRV; keep the old name and silence the warning.
#[allow(deprecated)]
pub fn note_bricks_applied(n: usize) {
    let _ = IN_FLIGHT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
        Some(v.saturating_sub(n))
    });
}

enum Job {
    Ready(BrickUploadBatch),
    Build(OwnedBatch),
}

/// See the module docs. Dropping it lets the thread finish its queue and
/// exit.
pub struct UploadBuilder {
    jobs: Sender<Job>,
}

impl UploadBuilder {
    /// Starts the builder thread; finished batches go to `out`.
    pub fn new(out: Sender<BrickUploadBatch>) -> Self {
        let (jobs, rx) = channel::<Job>();
        let spawned = std::thread::Builder::new()
            .name("vx-upload-build".into())
            .spawn(move || {
                for job in rx {
                    let batch = match job {
                        Job::Ready(batch) => batch,
                        Job::Build(owned) => build(owned),
                    };
                    let n = batch.updates.len();
                    IN_FLIGHT.fetch_add(n, Ordering::Relaxed);
                    if out.send(batch).is_err() {
                        note_bricks_applied(n);
                        break;
                    }
                }
            });
        if let Err(error) = spawned {
            log::error!("upload builder thread failed to start: {error}");
        }
        Self { jobs }
    }

    /// Queues a batch whose records are built already (kept in order with
    /// the owned batches).
    pub fn send(&self, batch: BrickUploadBatch) {
        if !batch.is_empty() {
            let _ = self.jobs.send(Job::Ready(batch));
        }
    }

    /// Queues copied bricks to build.
    pub fn send_owned(&self, batch: OwnedBatch) {
        if !batch.updates.is_empty() || !batch.bricks.is_empty() {
            let _ = self.jobs.send(Job::Build(batch));
        }
    }
}

fn build(owned: OwnedBatch) -> BrickUploadBatch {
    let OwnedBatch {
        mut updates,
        bricks,
        hint,
    } = owned;
    let mut upload_bytes = 0u64;
    let records = build_owned_parallel(bricks);
    updates.reserve(records.len());
    for record in records {
        upload_bytes += record.payload_bytes();
        updates.push(BrickGpuUpdate {
            pos: record.pos,
            removed: false,
            record: Some(record),
        });
    }
    BrickUploadBatch {
        updates,
        upload_bytes,
        hint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BrickStreamer;
    use std::time::Duration;
    use voxel_bricks::{BrickMap, VoxelBox, VoxelPos};

    #[test]
    fn builder_matches_take_batch_and_keeps_order() {
        let mut map = BrickMap::new();
        map.fill(
            VoxelBox::new(
                VoxelPos::new(-1200, 0, -1200),
                VoxelPos::new(1200, 20, 1200),
            ),
            3,
        )
        .unwrap();
        let mut a = BrickStreamer::new(&map, [0.0, 10.0, 0.0], 2_000);
        let mut b = BrickStreamer::new(&map, [0.0, 10.0, 0.0], 2_000);
        let (tx, rx) = crate::upload_channel();
        let builder = UploadBuilder::new(tx);
        let mut direct = Vec::new();
        // Walk the window across the map so batches carry adds and removals.
        for step in 1..=10 {
            let feet = [step as f32 * 150.0 - 700.0, 10.0, step as f32 * 50.0];
            a.update(feet);
            b.update(feet);
            while let Some(batch) = a.take_batch(&map, 700) {
                direct.push(batch);
            }
            while let Some(owned) = b.take_batch_owned(&map, 700) {
                builder.send_owned(owned);
            }
        }
        // An edit sent last must arrive last.
        builder.send(BrickUploadBatch {
            updates: vec![BrickGpuUpdate {
                pos: voxel_bricks::BrickPos::new(0, 0, 0),
                removed: true,
                record: None,
            }],
            upload_bytes: 0,
            hint: Default::default(),
        });
        let mut built = Vec::new();
        for _ in 0..direct.len() + 1 {
            built.push(rx.recv_timeout(Duration::from_secs(30)).expect("batch"));
        }
        assert!(direct.len() > 2);
        for (d, b) in direct.iter().zip(&built) {
            assert_eq!(d.updates.len(), b.updates.len());
            assert_eq!(d.upload_bytes, b.upload_bytes);
            for (x, y) in d.updates.iter().zip(&b.updates) {
                assert_eq!(x.pos, y.pos);
                assert_eq!(x.removed, y.removed);
                let (rx_, ry) = (x.record.as_ref(), y.record.as_ref());
                assert_eq!(rx_.map(|r| r.summary), ry.map(|r| r.summary));
                assert_eq!(
                    rx_.and_then(|r| r.cells.as_deref().map(|c| c.to_vec())),
                    ry.and_then(|r| r.cells.as_deref().map(|c| c.to_vec()))
                );
            }
        }
        assert!(built.last().unwrap().updates[0].removed);
        assert!(bricks_in_flight() > 0);
        note_bricks_applied(usize::MAX);
        assert_eq!(bricks_in_flight(), 0);
    }
}
