//! Coarse macro-grid word upload (T2.3): the GPU silhouette tier.
//!
//! One `i32` per macro block — the block's max solid world Y,
//! `i32::MIN` where empty — in `side²` toroidal slots. The sim side
//! ([`voxel_stream::MacroWindow`]) drains changed words into a
//! [`MacroWordBatch`] and sends it over [`macro_channel`]; the render side
//! ([`voxel_march`]) applies batches inside its budgeted upload poll.
//!
//! Plain data only: this crate must not depend on `voxel-stream` (the
//! game wires the two), and the batch mirrors `MacroGridUpdate` field for
//! field.

use std::sync::mpsc::{self, Receiver, Sender};

/// A coarse-grid word update: whole-buffer rewrites after a grid
/// (re)configuration, dirty-slot batches otherwise.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MacroWordBatch {
    /// Toroidal grid side; slots = `side²`.
    pub side: u32,
    /// True: rewrite the whole buffer — `words` is the full `side²` grid
    /// (the side changed or the grid was configured for the first time).
    pub whole: bool,
    /// Dirty slot indices, sorted and deduplicated (ignored when `whole`).
    pub slots: Vec<u32>,
    /// One word per slot: the block's max solid world Y, `i32::MIN`
    /// where empty. With `whole`: the full row-major grid.
    pub words: Vec<i32>,
}

impl MacroWordBatch {
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Bytes the batch writes (4 per word).
    pub fn byte_len(&self) -> usize {
        self.words.len() * 4
    }
}

/// Creates an unbounded sim → render channel for [`MacroWordBatch`]
/// (mirrors [`crate::upload_channel`]; the coarse grid is tiny — whole
/// buffers are ≤ ~2 MiB and dirty slots are a handful per tick).
pub fn macro_channel() -> (Sender<MacroWordBatch>, Receiver<MacroWordBatch>) {
    mpsc::channel()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_round_trips_batches() {
        let (tx, rx) = macro_channel();
        tx.send(MacroWordBatch {
            side: 16,
            whole: false,
            slots: vec![3, 9],
            words: vec![i32::MIN, 42],
        })
        .unwrap();
        let batch = rx.recv().unwrap();
        assert_eq!(batch.side, 16);
        assert!(!batch.whole);
        assert_eq!(batch.slots, vec![3, 9]);
        assert_eq!(batch.words, vec![i32::MIN, 42]);
        assert_eq!(batch.byte_len(), 8);
        assert!(!batch.is_empty());
    }
}
