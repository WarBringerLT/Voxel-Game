//! Drivable voxel vehicles (see the crate README).
//!
//! ```
//! use voxel_vehicle::{build_mesh, tractor_model, tractor_spec, VehicleState};
//! let spec = tractor_spec();
//! let state = VehicleState::parked(&spec, [0.0, 24.0, 0.0], 0.0);
//! assert!(!state.engine_on);
//! let mesh = build_mesh(&tractor_model());
//! assert!(!mesh.indices.is_empty());
//! ```

#![forbid(unsafe_code)]

mod collide;
mod draw;
mod mesh;
mod model;
mod sim;
mod tractor;

pub use collide::{WithVehicles, YawBox, vehicle_boxes};
pub use draw::{MAX_VEHICLE_INSTANCES, MeshId, VehicleDrawer, VehicleInstance};
pub use mesh::{FACE_NORMALS, MeshVertex, VoxelMesh, build_mesh};
pub use model::{Mat, Material, Surface, VoxelModel};
pub use sim::{DriveInput, DriveSpec, FUEL_GAME_SCALE, Gear, VehicleState, ground_under};
pub use tractor::{TRACTOR_SIZE, tractor_model, tractor_spec};
