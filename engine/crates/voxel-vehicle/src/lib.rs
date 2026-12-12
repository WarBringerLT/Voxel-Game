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

mod articulated;
mod collide;
mod draw;
mod implements;
mod mesh;
mod model;
mod sim;
mod tractor;

pub use articulated::{Articulated, Joint, Motion, Part, PoseInput, Stage};
pub use collide::{WithVehicles, YawBox, implement_boxes, vehicle_boxes};
pub use draw::{
    MAX_VEHICLE_INSTANCES, MeshId, VehicleDrawer, VehicleInstance, articulated_instances,
};
pub use implements::{ImplementKind, ImplementSpec, ImplementState, ToolEffect, implement};
pub use mesh::{FACE_NORMALS, MeshVertex, VoxelMesh, build_mesh};
pub use model::{Mat, Material, Surface, VoxelModel};
pub use sim::{DriveInput, DriveSpec, FUEL_GAME_SCALE, Gear, TowLoad, VehicleState, ground_under};
pub use tractor::{
    TRACTOR_MASS_KG, TRACTOR_SIZE, tractor_hitch, tractor_model, tractor_parts, tractor_spec,
};
