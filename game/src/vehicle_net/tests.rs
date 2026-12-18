use super::*;
use crate::shop::Grant;
use voxel_field::Cover;
use voxel_vehicle::TractorKind;
use voxel_walkable_map::SpawnPose;

fn pose(x: f32) -> SpawnPose {
    SpawnPose {
        position_voxels: [x, 10.0, 0.0],
        yaw_radians: 0.0,
    }
}

fn farm() -> Machinery {
    Machinery::new(
        pose(0.0),
        &[pose(100.0), pose(200.0), pose(300.0)],
        &[pose(400.0), pose(500.0), pose(600.0)],
    )
}

fn field(n: i32) -> FieldMap {
    let mut f = FieldMap::from_builtin();
    for z in -n..n {
        for x in -n..n {
            f.register_column(x, z, CropKind::Wheat, Cover::Growing);
        }
    }
    f
}

fn same_cells(a: &FieldMap, b: &FieldMap, n: i32) {
    for z in -n..n {
        for x in -n..n {
            assert_eq!(a.cell(x, z), b.cell(x, z), "cell ({x},{z})");
        }
    }
}

#[test]
fn ids_are_stable_for_the_starter_set_and_grow_from_1000() {
    let (a, b) = (farm(), farm());
    let ids = |m: &Machinery| {
        vehicles(m)
            .iter()
            .map(|v| (v.id, v.key.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&a), ids(&b));
    let v = vehicles(&a);
    assert_eq!(v[0].id, TRACTOR_ID);
    assert_eq!(v[0].key, "tractor:mid");
    for (k, kind) in ImplementKind::ALL.iter().enumerate() {
        let e = v
            .iter()
            .find(|x| x.id == IMPLEMENT_BASE + k as u32)
            .unwrap();
        assert_eq!(e.key, implement_item_key(*kind));
        assert_eq!(e.owner, HOMESTEAD_FARM);
    }
    let mut m = farm();
    let t = spawn_for_farm(&mut m, Grant::Tractor(TractorKind::Classic), 5).unwrap();
    let i = spawn_for_farm(&mut m, Grant::Attachment(ImplementKind::Plough), 5).unwrap();
    assert_eq!((t, i), (1000, 1001));
    assert_eq!(owner(&m, t), Some(5));
    assert_eq!(owner(&m, 77), None);
    // The starter plough stays the homestead's.
    assert_eq!(
        m.farm_unit(ImplementKind::Plough).unwrap().state.pos,
        [100.0, 10.0, 0.0]
    );
    assert!(spawn_for_farm(&mut m, Grant::Seed(CropKind::Wheat), 5).is_none());
    assert!(remove_vehicle(&mut m, i));
    assert!(!remove_vehicle(&mut m, TRACTOR_ID));
    assert!(owner(&m, i).is_none());
}

#[test]
fn a_harvester_exists_once() {
    let mut m = farm();
    let id = spawn_for_farm(&mut m, Grant::Harvester, 3).unwrap();
    assert_eq!(id, COMBINE_ID);
    assert!(spawn_for_farm(&mut m, Grant::Harvester, 4).is_none());
    assert_eq!(owner(&m, COMBINE_ID), Some(3));
    assert!(spawn_for_farm(&mut m, Grant::Header("sunflower_4m"), 3).is_some());
    assert!(spawn_for_farm(&mut m, Grant::Header("sunflower_4m"), 3).is_none());
}

#[test]
fn parked_tractor_ids_follow_the_tractor_when_swapped() {
    let mut m = farm();
    let id = spawn_for_farm(&mut m, Grant::Tractor(TractorKind::Titan), 1).unwrap();
    assert!(m.take_parked(0));
    assert_eq!(m.net.tractor, id);
    assert_eq!(m.tractor.kind, TractorKind::Titan);
    // The old starter now parks under its own id.
    let v = vehicles(&m);
    assert_eq!(
        v.iter().find(|x| x.id == TRACTOR_ID).unwrap().key,
        "tractor:mid"
    );
}

#[test]
fn roster_roundtrip_makes_a_guest_match() {
    let mut host = farm();
    let t = spawn_for_farm(&mut host, Grant::Tractor(TractorKind::Classic), 4).unwrap();
    let p = spawn_for_farm(&mut host, Grant::Attachment(ImplementKind::Seeder), 4).unwrap();
    host.implements[0].state.condition = 0.5;
    host.implements[1].hopper_l = 123.0;
    set_owner(&mut host, IMPLEMENT_BASE, 2);
    let body = roster(&host);
    let mut guest = farm();
    // A stale local extra disappears.
    spawn_for_farm(&mut guest, Grant::Tractor(TractorKind::Titan), 9);
    assert!(apply_roster(&mut guest, &body));
    let key = |m: &Machinery| {
        let mut v: Vec<_> = vehicles(m)
            .into_iter()
            .map(|v| (v.id, v.key, v.owner, v.feet.map(|x| x as i32)))
            .collect();
        v.sort();
        v
    };
    assert_eq!(key(&host), key(&guest));
    assert_eq!(owner(&guest, t), Some(4));
    assert_eq!(owner(&guest, p), Some(4));
    assert_eq!(owner(&guest, IMPLEMENT_BASE), Some(2));
    assert_eq!(guest.implements[0].state.condition, 0.5);
    assert_eq!(guest.implements[1].hopper_l, 123.0);
    assert!(!apply_roster(&mut guest, &[1, 2, 3]));
    assert!(!apply_roster(&mut guest, &[]));
    // New ids on the guest never collide with the host's.
    let n = guest.net.alloc();
    assert!(n > p);
}

#[test]
fn train_capture_then_apply_places_the_parts_and_marks_them_remote() {
    let mut host = farm();
    host.tractor.occupied = true;
    host.tractor.state.pos = [500.0, 12.0, 700.0];
    host.tractor.state.yaw = 1.25;
    host.tractor.state.engine_on = true;
    host.hitch_in_place(0, 1.0);
    let t = capture_train(&host).unwrap();
    assert_eq!(t.vehicle, TRACTOR_ID);
    assert_eq!(t.parts.len(), 1);
    assert_eq!(t.parts[0].vehicle, IMPLEMENT_BASE);
    assert!(t.parts[0].fold > 0.99 && t.parts[0].flags & 1 != 0);
    // Over the wire.
    let wire = voxel_net::game_msg::decode_train(&voxel_net::game_msg::encode_train(&t)).unwrap();

    let mut guest = farm();
    apply_train(&mut guest, 1, &wire);
    let g = &guest.tractor.state;
    assert!((g.pos[0] - 500.0).abs() < 0.1 && (g.pos[2] - 700.0).abs() < 0.1);
    assert!((g.yaw - 1.25).abs() < 0.01 && g.engine_on);
    let plough = &guest.implements[0].state;
    assert!((plough.pos[0] - host.implements[0].state.pos[0]).abs() < 0.1);
    assert!(plough.fold > 0.99 && !plough.attached);
    let info = vehicles(&guest);
    assert!(info.iter().find(|v| v.id == TRACTOR_ID).unwrap().remote);
    assert!(info.iter().find(|v| v.id == IMPLEMENT_BASE).unwrap().remote);
    // The local player cannot get in; the notice says why.
    guest.tractor.enter();
    assert!(!guest.tractor.occupied);
    guest.tick_notices_for_test();
    assert!(guest.notice.is_some());
    // Gliding follows a moved target and does not run local physics.
    let mut moved = wire.clone();
    moved.pos[0] += 40.0;
    apply_train(&mut guest, 1, &moved);
    let before = guest.tractor.state.pos[0];
    tick_remote(&mut guest, 0.05);
    let mid = guest.tractor.state.pos[0];
    assert!(mid > before && mid < moved.pos[0]);
    for _ in 0..60 {
        tick_remote(&mut guest, 0.05);
    }
    assert!((guest.tractor.state.pos[0] - moved.pos[0]).abs() < 0.5);
    // A far jump snaps.
    let mut far = wire.clone();
    far.pos[0] += 5_000.0;
    apply_train(&mut guest, 1, &far);
    tick_remote(&mut guest, 0.05);
    assert!((guest.tractor.state.pos[0] - far.pos[0]).abs() < 0.5);
    // Leaving frees everything.
    clear_remote(&mut guest, 1);
    assert!(vehicles(&guest).iter().all(|v| !v.remote));
    guest.tractor.enter();
    assert!(guest.tractor.occupied);
}

#[test]
fn a_silent_remote_train_times_out() {
    let mut m = farm();
    let t = TrainState {
        vehicle: TRACTOR_ID,
        ..Default::default()
    };
    apply_train(&mut m, 2, &t);
    assert!(m.tractor_remote());
    for _ in 0..120 {
        tick_remote(&mut m, 0.05);
    }
    assert!(!m.tractor_remote());
    // Garbage is ignored.
    let mut bad = t.clone();
    bad.pos = [f32::NAN, 0.0, 0.0];
    apply_train(&mut m, 2, &bad);
    apply_train(
        &mut m,
        2,
        &TrainState {
            vehicle: 424_242,
            ..Default::default()
        },
    );
    assert!(!m.tractor_remote());
}

#[test]
fn blocked_vehicles_refuse_the_local_player_and_say_why() {
    let mut m = farm();
    set_blocked(&mut m, vec![(TRACTOR_ID, "Owned by Green Acres".into())]);
    m.tractor.enter();
    assert!(!m.tractor.occupied);
    m.tick_notices_for_test();
    assert_eq!(m.notice.as_ref().unwrap().0, "Owned by Green Acres");
    // A parked one is refused by `take_parked`.
    let id = spawn_for_farm(&mut m, Grant::Tractor(TractorKind::Classic), 2).unwrap();
    set_blocked(&mut m, vec![(id, "Joe is driving this".into())]);
    assert!(!m.take_parked(0));
    assert_eq!(m.notice.as_ref().unwrap().0, "Joe is driving this");
    set_blocked(&mut m, vec![]);
    assert!(m.take_parked(0));
    m.tractor.enter();
    assert!(m.tractor.occupied);
}

#[test]
fn seat_events_and_force_exit() {
    let mut m = farm();
    assert!(take_seat_events(&mut m).is_empty());
    m.tractor.enter();
    assert_eq!(driven(&m), Some(TRACTOR_ID));
    assert_eq!(
        take_seat_events(&mut m),
        vec![SeatEvent::Entered(TRACTOR_ID)]
    );
    assert!(take_seat_events(&mut m).is_empty());
    force_exit(&mut m, "Joe got there first");
    assert_eq!(driven(&m), None);
    assert_eq!(take_seat_events(&mut m), vec![SeatEvent::Left(TRACTOR_ID)]);
    assert_eq!(m.notice.as_ref().unwrap().0, "Joe got there first");
}

fn drive_ops(book: &mut NetBook, f: &mut FieldMap) {
    let mut z = -20.0;
    for step in [3.1, 7.55, 0.5, 11.0, 8.2] {
        let prev = [[-20.3, z], [20.7, z]];
        z += step;
        let cur = [[-20.3, z], [20.7, z]];
        work_bar(book, f, prev, cur, AttachmentKind::Plough, None, 0.37);
    }
    let mut x = -10.0;
    for _ in 0..4 {
        let prev = [[x, -15.0], [x, 12.0]];
        x += 4.3;
        let cur = [[x, -15.0], [x, 12.0]];
        work_bar(
            book,
            f,
            prev,
            cur,
            AttachmentKind::Seeder,
            Some(CropKind::Wheat),
            1.57,
        );
    }
    harvest_bar(
        book,
        f,
        [[-30.0, -30.0], [30.0, -30.0]],
        [[-30.0, 30.0], [30.0, 30.0]],
        0.0,
        10_000.0,
        &[CropKind::Wheat],
    );
}

#[test]
fn field_ops_capture_and_replay_give_identical_cells() {
    let mut m = farm();
    take_field_ops(&mut m);
    let mut driver = field(40);
    let mut other = field(40);
    drive_ops(&mut m.net, &mut driver);
    let ops = take_field_ops(&mut m);
    assert!(ops.len() >= 10);
    // Over the wire, in batches.
    let mut replayed = Vec::new();
    for chunk in ops.chunks(4) {
        let b = voxel_net::game_msg::encode_field_ops(chunk);
        replayed.extend(voxel_net::game_msg::decode_field_ops(&b).unwrap());
    }
    assert_eq!(replayed, ops);
    replay_field_ops(&mut other, &replayed);
    same_cells(&driver, &other, 40);
    assert!(
        driver.cell(0, 0).unwrap().cover != Cover::Growing,
        "something happened"
    );
    // Nothing is recorded until somebody asks.
    let mut quiet = farm();
    work_bar(
        &mut quiet.net,
        &mut field(5),
        [[0.0, 0.0], [4.0, 0.0]],
        [[0.0, 3.0], [4.0, 3.0]],
        AttachmentKind::Plough,
        None,
        0.0,
    );
    assert!(take_field_ops(&mut quiet).is_empty());
}

#[test]
fn work_rights_block_tools_and_say_so() {
    let mut m = farm();
    take_field_ops(&mut m);
    // Only x >= 0 belongs to the farm.
    set_work_rights(
        &mut m,
        Some(WorkRights {
            allowed: Box::new(|x, _| {
                if x >= 0 {
                    Ok(())
                } else {
                    Err("Not your land".to_string())
                }
            }),
        }),
    );
    let mut f = field(30);
    let w = work_bar(
        &mut m.net,
        &mut f,
        [[-25.0, 0.0], [-5.0, 0.0]],
        [[-25.0, 6.0], [-5.0, 6.0]],
        AttachmentKind::Plough,
        None,
        0.0,
    );
    assert_eq!(w.denied.as_deref(), Some("Not your land"));
    assert_eq!(w.report.converted, 0);
    assert_eq!(f.cover(-10, 3), Some(Cover::Growing));
    assert!(take_field_ops(&mut m).is_empty());
    // Mixed: only the owned half is worked.
    let w = work_bar(
        &mut m.net,
        &mut f,
        [[-20.0, 10.0], [20.0, 10.0]],
        [[-20.0, 16.0], [20.0, 16.0]],
        AttachmentKind::Plough,
        None,
        0.0,
    );
    assert!(w.report.converted > 0);
    assert_eq!(f.cover(-10, 13), Some(Cover::Growing));
    assert_eq!(f.cover(10, 13), Some(Cover::Ploughed));
    // Ground without a field is never refused (nothing to work there).
    let w = work_bar(
        &mut m.net,
        &mut f,
        [[-300.0, 0.0], [-290.0, 0.0]],
        [[-300.0, 5.0], [-290.0, 5.0]],
        AttachmentKind::Plough,
        None,
        0.0,
    );
    assert!(w.denied.is_none());
    // The notice is throttled.
    rights_notice(&mut m, "Not your land".into());
    assert!(m.notice.is_some());
    m.notice = None;
    rights_notice(&mut m, "again".into());
    assert!(m.notice.is_none());
    m.net.tick(2.5);
    rights_notice(&mut m, "again".into());
    assert!(m.notice.is_some());
    // The host refuses a guest's op on land the guest may not work.
    let rights = WorkRights {
        allowed: Box::new(|x, _| if x >= 0 { Ok(()) } else { Err("no".into()) }),
    };
    let mut host_map = field(30);
    let bad = FieldOp {
        kind: voxel_net::game_msg::OP_WORK_BAR,
        arg: 1,
        prev: [-25.0, 0.0, -5.0, 0.0],
        cur: [-25.0, 6.0, -5.0, 6.0],
        ..Default::default()
    };
    let good = FieldOp {
        prev: [5.0, 0.0, 25.0, 0.0],
        cur: [5.0, 6.0, 25.0, 6.0],
        ..bad.clone()
    };
    let huge = FieldOp {
        cur: [0.0, 1.0e9, 1.0, 1.0e9],
        ..good.clone()
    };
    assert_eq!(
        replay_field_ops_checked(&mut host_map, &[bad, good, huge], &rights),
        2
    );
    assert_eq!(host_map.cover(-10, 3), Some(Cover::Growing));
    assert_eq!(host_map.cover(10, 3), Some(Cover::Ploughed));
}

#[test]
fn extras_survive_a_save_and_load() {
    let mut host = farm();
    let t = spawn_for_farm(&mut host, Grant::Tractor(TractorKind::Titan), 6).unwrap();
    let i = spawn_for_farm(&mut host, Grant::Attachment(ImplementKind::GrassTrailer), 6).unwrap();
    set_owner(&mut host, IMPLEMENT_BASE + 1, 6);
    host.spawn_dev_tractor(TractorKind::Classic, [1.0, 2.0, 3.0], 0.0);
    let file = extras_of(&host);
    assert_eq!(file.entries.len(), 2, "dev spawns are not saved");
    let text = serde_json::to_string(&file).unwrap();
    let back: ExtrasFile = serde_json::from_str(&text).unwrap();
    let mut loaded = farm();
    merge_entries(&mut loaded, &back.entries, false);
    for (id, farm) in back.owners {
        loaded.net.owners.insert(id, farm);
    }
    assert_eq!(owner(&loaded, t), Some(6));
    assert_eq!(owner(&loaded, i), Some(6));
    assert_eq!(owner(&loaded, IMPLEMENT_BASE + 1), Some(6));
    assert_eq!(loaded.bought_tractors.len(), 1);
    assert_eq!(loaded.net.alloc(), i + 1);
}
