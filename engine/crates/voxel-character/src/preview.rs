//! Preview helper: all eight farmers in a slowly rotating grid, plus
//! per-entry access for the character-select screen
//! (`game/src/character_select.rs`).

use voxel_engine::app::RenderTarget;
use voxel_march::{CameraSnapshot, SceneLighting};

use crate::characters::CharacterCatalog;
use crate::draw::{CharacterDrawer, CharacterMeshes, character_instances};
use crate::humanoid::build_parts;
use crate::pose::CharacterPose;
use crate::rig::CharacterRig;

/// Grid spacing between preview characters (voxels).
const SPACING: f32 = 22.0;
/// Columns in the preview grid.
const COLUMNS: usize = 4;

/// One uploaded catalog character: its part meshes and rig.
pub struct Entry {
    /// The six part meshes, in [`crate::PartKind`] order.
    pub meshes: CharacterMeshes,
    /// The rig the meshes are posed on.
    pub rig: CharacterRig,
}

/// Uploads every catalog character once; draws them in a grid.
pub struct CharacterPreview {
    drawer: CharacterDrawer,
    entries: Vec<Entry>,
}

impl CharacterPreview {
    /// Uploads all [`CharacterCatalog::all`] bodies.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let mut drawer = CharacterDrawer::new(device, format);
        let entries = CharacterCatalog::all()
            .iter()
            .map(|def| {
                let meshes = drawer.add_parts(device, &build_parts(def));
                Entry {
                    meshes,
                    rig: CharacterRig::from_def(def),
                }
            })
            .collect();
        Self { drawer, entries }
    }

    /// The underlying drawer (for the game to draw its own characters).
    pub fn drawer(&self) -> &CharacterDrawer {
        &self.drawer
    }

    /// Meshes + rig for one catalog entry (index into
    /// [`CharacterCatalog::all`]); `None` when the index is out of range.
    pub fn entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index)
    }

    /// Number of catalog characters uploaded.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when no catalog characters have been uploaded.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Draws the grid centred on the world origin: each character walks in
    /// place while slowly turning, so every face is seen over time.
    /// `time_secs` drives the animation.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        target: &mut RenderTarget<'_>,
        color: &wgpu::TextureView,
        size: (u32, u32),
        depth: &wgpu::TextureView,
        camera: CameraSnapshot,
        fov_y: f32,
        lighting: &SceneLighting,
        time_secs: f32,
    ) {
        let mut instances = Vec::new();
        for (i, entry) in self.entries.iter().enumerate() {
            let col = i as f32 % COLUMNS as f32;
            let row = i as f32 / COLUMNS as f32;
            let x = (col - (COLUMNS as f32 - 1.0) / 2.0) * SPACING;
            let z = row * SPACING;
            let yaw = time_secs * 0.5 + i as f32 * 0.7;
            let world = glam::Mat4::from_translation(glam::Vec3::new(x, 0.0, z))
                * glam::Mat4::from_rotation_y(yaw);
            let pose = CharacterPose {
                walk_phase: time_secs * 6.0 + i as f32,
                swing_amplitude: 0.5,
                speed: 0.0,
                pitch_lean: 0.0,
                idle_sway: 0.0,
            };
            instances.extend(character_instances(
                &entry.meshes,
                world,
                &entry.rig,
                &pose,
                false,
            ));
        }
        self.drawer.draw(
            target, color, size, depth, camera, fov_y, lighting, &instances,
        );
    }
}
