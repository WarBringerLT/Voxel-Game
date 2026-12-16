use super::body::AUGER_PIVOT;
use super::*;
use crate::mesh::build_mesh;
use voxel_bricks::{Aabb, VOXEL_SIZE_M, VoxelPos};

const DT: f32 = 1.0 / 60.0;

/// Flat ground at y = 0, optionally with a wall ahead on the right that
/// only the header is wide enough to hit.
struct Flat {
    wall: bool,
}

impl SolidWorld for Flat {
    fn box_hits_solid(&self, aabb: Aabb) -> bool {
        aabb.min[1] < 0.0
    }

    fn is_solid_at(&self, p: VoxelPos) -> bool {
        p.y < 0 || (self.wall && p.x >= 80 && (240..250).contains(&p.z) && p.y < 70)
    }
}

const OPEN: Flat = Flat { wall: false };

fn header(id: &str) -> &'static HeaderSpec {
    header_spec(id).expect("header id")
}

fn running(id: &str) -> Harvester {
    let mut h = Harvester::parked([0.0; 3], 0.0);
    h.fit_header(header(id)).expect("fits");
    h.state.engine_on = true;
    h
}

fn forward() -> DriveInput {
    DriveInput {
        forward: true,
        ..DriveInput::default()
    }
}

fn wait(h: &mut Harvester, ticks: usize) {
    for _ in 0..ticks {
        h.step(&DriveInput::default(), DT, &OPEN);
    }
}

fn drive(h: &mut Harvester, litres: f32) -> f32 {
    let mut total = 0.0;
    for _ in 0..90 {
        h.step(&forward(), DT, &OPEN);
        total += h.harvest(|_, _, _, _, crops| Some((crops[0], litres)));
    }
    total
}

#[test]
fn header_table_is_sane() {
    for (i, a) in HEADERS.iter().enumerate() {
        assert!(!a.crops.is_empty() && a.price_pence > 0, "{}", a.id);
        assert!(HEADERS[i + 1..].iter().all(|b| b.id != a.id));
        for crop in a.crops {
            assert!(voxel_field::liters_per_column(*crop).is_some());
        }
    }
    assert!(header_spec(STARTER_HEADER_ID).is_some());
}

#[test]
fn models_mesh_and_headers_have_their_width() {
    let body = harvester_parts();
    let mut lowest = i32::MAX;
    for part in &body.parts {
        let (lo, _) = part.model.frame_bounds().expect("part has cells");
        lowest = lowest.min(lo[1]);
        assert!(!build_mesh(&part.model).indices.is_empty(), "{}", part.name);
    }
    assert_eq!(lowest, 0);
    for spec in &HEADERS {
        let parts = header_parts(spec);
        for part in &parts.parts {
            assert!(!build_mesh(&part.model).indices.is_empty(), "{}", part.name);
        }
        let (lo, hi) = parts.parts[0].model.frame_bounds().expect("cells");
        assert_eq!(lo[1], 0, "{} stands on the ground", spec.id);
        let width = (hi[0] - lo[0]) as f32 * VOXEL_SIZE_M;
        assert!((width - spec.width_m).abs() < 0.1, "{} {width} m", spec.id);
    }
}

#[test]
fn underpowered_header_is_refused_with_the_numbers() {
    let mut h = Harvester::parked([0.0; 3], 0.0);
    let big = DetachedHeader::new(header("grain_7m"), [0.0, 0.0, MOUNT_Z], 0.0);
    let refused = Err(AttachError::Underpowered {
        required_kw: 200.0,
        engine_kw: 150.0,
    });
    assert_eq!(h.attach(&big), refused);
    assert_eq!(h.fit_header(big.spec), refused);
    assert_eq!(h.header(), None);
}

#[test]
fn detach_leaves_the_header_and_it_can_be_picked_up_again() {
    let mut h = running("grain_5m");
    let dropped = h.detach(&OPEN).expect("had a header");
    assert_eq!(dropped.pos, [0.0, 0.0, MOUNT_Z]);
    assert_eq!((h.header(), h.boxes().len()), (None, 3));
    assert_eq!(h.detach(&OPEN), None);
    let mut far = h.clone();
    far.state.pos[2] = -200.0;
    assert_eq!(far.attach(&dropped), Err(AttachError::NotLinedUp));
    let mut sideways = h.clone();
    sideways.state.yaw = 1.5;
    assert_eq!(sideways.attach(&dropped), Err(AttachError::NotLinedUp));
    assert_eq!(h.attach(&dropped), Ok(()));
    assert!(h.lowered(), "comes up off the ground");
    wait(&mut h, 90);
    assert_eq!(h.lower, 0.0);
    assert_eq!(h.attach(&dropped), Err(AttachError::AlreadyFitted));
}

#[test]
fn cuts_only_lowered_and_on_and_stops_at_a_full_tank() {
    let mut h = running("grain_5m");
    assert!(!h.toggle_header(), "raised");
    assert_eq!(drive(&mut h, 10.0), 0.0, "raised");
    h.toggle_lower();
    assert_eq!(drive(&mut h, 10.0), 0.0, "off");
    assert!(h.lowered());
    h.toggle_header();
    assert!(drive(&mut h, 10.0) > 0.0);
    assert_eq!(h.tank_crop(), Some(CropKind::Wheat));
    drive(&mut h, 1.0e9);
    assert_eq!(h.tank_l, HARVESTER_TANK_L);
    h.step(&forward(), DT, &OPEN);
    assert_eq!(h.harvest(|_, _, _, _, _| panic!("tank is full")), 0.0);
}

#[test]
fn a_tank_holds_one_crop() {
    let mut h = running("sunflower_4m");
    h.toggle_lower();
    wait(&mut h, 90);
    h.toggle_header();
    assert!(drive(&mut h, 1.0) > 0.0);
    assert_eq!(h.tank_crop(), Some(CropKind::Sunflower));
    h.crop = Some(CropKind::Wheat);
    h.step(&forward(), DT, &OPEN);
    assert_eq!(h.harvest(|_, _, _, _, _| panic!("wrong crop")), 0.0);
    h.tank_l = 0.0;
    assert_eq!(h.tank_crop(), None);
}

#[test]
fn the_reel_spins_only_when_on() {
    let mut h = running("grain_3m");
    wait(&mut h, 30);
    assert_eq!(h.reel, 0.0);
    h.toggle_lower();
    wait(&mut h, 90);
    h.toggle_header();
    wait(&mut h, 30);
    assert!(h.reel > 0.0);
}

#[test]
fn auger_folds_along_the_body_and_swings_out_left() {
    let parts = harvester_parts();
    let i = parts
        .parts
        .iter()
        .position(|p| p.name == "auger_outer")
        .expect("auger");
    let mut h = running("grain_5m");
    let folded = parts.posed_point(i, SPOUT, h.pose());
    assert!((folded[0] + 58.0).abs() < 0.5, "{folded:?}");
    assert!(folded[2] < AUGER_PIVOT[2], "{folded:?}");
    h.toggle_auger();
    wait(&mut h, 200);
    assert!(h.auger_open());
    let open = parts.posed_point(i, SPOUT, h.pose());
    assert!((open[0] - SPOUT[0]).abs() < 0.1 && (open[2] - SPOUT[2]).abs() < 0.1);
}

#[test]
fn dumps_only_extended_switched_on_and_over_a_trailer() {
    let mut h = running("grain_5m");
    h.tank_l = 150.0;
    let under = ImplementState::parked(ImplementKind::GrassTrailer, [SPOUT[0], 0.0, SPOUT[2]], 0.0);
    let away = ImplementState::parked(ImplementKind::GrassTrailer, [300.0, 0.0, 0.0], 0.0);
    assert!(!h.toggle_dump(), "auger still folded");
    h.toggle_auger();
    wait(&mut h, 200);
    assert_eq!(h.unload(&under, 3500.0, 1.0), 0.0, "not switched on");
    assert!(h.toggle_dump());
    assert_eq!(h.unload(&away, 3500.0, 1.0), 0.0);
    assert_eq!(h.unload(&under, 3500.0, 1.0), HARVESTER_UNLOAD_LPS);
    h.state.engine_on = false;
    assert_eq!(h.unload(&under, 3500.0, 1.0), 0.0);
    h.state.engine_on = true;
    assert_eq!(h.unload(&under, 20.0, 1.0), 20.0);
    h.tank_l = 10.0;
    assert_eq!(h.unload(&under, 3500.0, 1.0), 10.0);
    assert_eq!(h.tank_l, 0.0);
    wait(&mut h, 1);
    assert!(!h.dumping, "stops when empty");
}

#[test]
fn rear_steer_swings_the_tail_out() {
    let mut h = running("grain_5m");
    let input = DriveInput {
        right: true,
        ..forward()
    };
    for _ in 0..90 {
        h.step(&input, DT, &OPEN);
    }
    assert!(h.state.yaw > 0.0, "turns right");
    assert!(h.state.pos[0] < 0.0, "tail goes left: {:?}", h.state.pos);
}

#[test]
fn the_header_is_stopped_by_a_wall() {
    let mut h = running("grain_5m");
    let world = Flat { wall: true };
    let mut bumped = false;
    for _ in 0..240 {
        h.step(&forward(), DT, &world);
        bumped |= h.state.bumped;
    }
    assert!(bumped);
    assert!(h.state.pos[2] + 206.0 < 241.0, "{:?}", h.state.pos);
}

#[test]
fn header_starts_only_lowered_and_stops_when_raised() {
    let mut h = Harvester::parked([0.0; 3], 0.0);
    h.fit_header(header_spec(STARTER_HEADER_ID).unwrap())
        .unwrap();
    assert!(!h.toggle_header() && !h.header_on);
    h.toggle_lower();
    h.lower = 1.0;
    assert!(h.toggle_header() && h.header_on);
    h.toggle_lower();
    assert!(!h.header_on && !h.header_down);
}

#[test]
fn faster_driving_uses_more_fuel_per_km() {
    let spec = harvester_spec();
    let per_km = |pedal: f32| {
        let mut h = Harvester::parked([0.0; 3], 0.0);
        h.state.engine_on = true;
        let top = spec.max_forward_ms * pedal;
        let load = pedal * (0.4 + 0.6 * pedal);
        h.state.speed = top;
        h.state.rpm = spec.idle_rpm + (spec.max_rpm - spec.idle_rpm) * load;
        let before = h.state.clone();
        h.burn_fuel(&before, &DriveInput::default(), 0.1);
        h.litres_per_km()
    };
    assert!(per_km(1.0) > per_km(0.5));
}
