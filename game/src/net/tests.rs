//! Loopback tests: embedded host (port 0) + join clients.

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::time::{Duration, Instant};

use super::*;

/// Per-wait budget for [`wait`] / [`until`]. Loopback round trips need
/// milliseconds, but on a throttled CI runner the guest-writer, host-reader
/// and test threads can be starved for seconds while the suite runs in
/// parallel — the first CI execution of `many_field_ops_are_split_and_arrive_whole`
/// exhausted 4 s that way and passed untouched on rerun. Generous headroom
/// keeps the suite green; a real deadlock still fails, just slower.
const T: Duration = Duration::from_secs(30);

fn info() -> WorldInfo {
    WorldInfo {
        seed: 42,
        generator_version: 3,
        world_bounds: [-100, -100, 100, 100],
        spawn: [1.0, 2.0, 3.0],
        pregen_radius_cubes: 64,
        map_image_len: 0,
        map_image_hash: 0,
        game_seconds: 12.5,
    }
}

fn status() -> WorldStatus {
    WorldStatus {
        game_seconds: 99.0,
        fields: Vec::new(),
        layout_fields: Vec::new(),
        layout: Vec::new(),
    }
}

fn host(build: u32) -> NetHandle {
    NetHandle::host_with_build(
        HostConfig {
            port: 0,
            username: "HostPlayer".into(),
            character: 1,
            world_info: info(),
        },
        build,
    )
    .expect("bind")
}

fn addr(h: &NetHandle) -> SocketAddrV4 {
    SocketAddrV4::new(Ipv4Addr::LOCALHOST, h.local_port().unwrap())
}

fn guest(h: &NetHandle, name: &str, character: u8, build: u32) -> NetHandle {
    NetHandle::join_with_build(addr(h), name.into(), character, build)
}

/// Polls `h` until `f` matches an event (re-running `tick` each round). Unmatched events stay
/// in the handle's backlog for later waits.
fn wait<R>(h: &NetHandle, mut tick: impl FnMut(), mut f: impl FnMut(&NetEvent) -> Option<R>) -> R {
    let end = Instant::now() + T;
    while Instant::now() < end {
        tick();
        let mut all: Vec<NetEvent> = std::mem::take(&mut *h.backlog.lock().unwrap());
        all.extend(h.poll());
        let mut hit = None;
        for (i, e) in all.iter().enumerate() {
            if let Some(r) = f(e) {
                hit = Some((i, r));
                break;
            }
        }
        if let Some((i, r)) = hit {
            all.drain(..=i);
            *h.backlog.lock().unwrap() = all;
            return r;
        }
        *h.backlog.lock().unwrap() = all;
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for event");
}

fn until(mut cond: impl FnMut() -> bool) {
    let end = Instant::now() + T;
    while !cond() {
        assert!(Instant::now() < end, "timed out waiting for condition");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn failed(h: &NetHandle) -> JoinError {
    wait(
        h,
        || {},
        |e| match e {
            NetEvent::Failed(err) => Some(err.clone()),
            _ => None,
        },
    )
}

fn connected(h: &NetHandle) -> PeerId {
    wait(
        h,
        || {},
        |e| match e {
            NetEvent::Connected { peer_id } => Some(*peer_id),
            NetEvent::Failed(err) => panic!("join failed: {err:?}"),
            _ => None,
        },
    )
}

fn pose(x: f32) -> Pose {
    Pose {
        feet: [x, 5.0, -3.5],
        yaw: 1.0,
        driving: false,
    }
}

#[test]
fn connect_world_info_and_roster() {
    let h = host(7);
    let g = guest(&h, "Guest0001", 2, 7);
    let mut got_info = None;
    let mut host_seen = false;
    let mut peer = None;
    wait(
        &g,
        || {},
        |e| {
            match e {
                NetEvent::Connected { peer_id } => peer = Some(*peer_id),
                NetEvent::WorldInfo(i) => got_info = Some(i.clone()),
                NetEvent::PlayerJoined { id: 0, name, .. } if name == "HostPlayer" => {
                    host_seen = true
                }
                NetEvent::Failed(err) => panic!("{err:?}"),
                _ => {}
            }
            (peer.is_some() && got_info.is_some() && host_seen).then_some(())
        },
    );
    assert_eq!(peer, Some(1));
    assert_eq!(got_info, Some(info()));
    // Host sees the guest and its default skin.
    let mut joined = false;
    let mut skin = false;
    wait(
        &h,
        || {},
        |e| {
            match e {
                NetEvent::PlayerJoined { id: 1, name, .. } if name == "Guest0001" => joined = true,
                NetEvent::SkinChanged {
                    id: 1,
                    character: 2,
                } => skin = true,
                _ => {}
            }
            (joined && skin).then_some(())
        },
    );
    assert_eq!(h.peer_count(), 1);
    assert_eq!(g.role(), NetRole::Guest);
    assert_eq!(h.role(), NetRole::Host);
    assert_eq!(g.remote_addr(), Some(addr(&h)));
}

#[test]
fn host_outdated_and_client_outdated() {
    let h = host(5);
    let g = guest(&h, "Guest0001", 1, 6);
    let e = failed(&g);
    assert_eq!(e, JoinError::HostOutdated { host_build: 5 });
    assert_eq!(e.message(), "Host/Server is outdated!");

    let h2 = host(9);
    let g2 = guest(&h2, "Guest0001", 1, 6);
    let e = failed(&g2);
    assert_eq!(e, JoinError::ClientOutdated { host_build: 9 });
    assert_eq!(
        e.message(),
        "Your client is outdated! Please update and try again!"
    );
    // Nobody was announced.
    assert!(
        h2.poll()
            .iter()
            .all(|e| !matches!(e, NetEvent::PlayerJoined { .. }))
    );
    assert_eq!(h2.peer_count(), 0);
}

#[test]
fn name_taken_bad_name_and_refused() {
    let h = host(1);
    let a = guest(&h, "Guest0001", 1, 1);
    connected(&a);
    assert_eq!(failed(&guest(&h, "guest0001", 1, 1)), JoinError::NameTaken);
    assert_eq!(failed(&guest(&h, "hostplayer", 1, 1)), JoinError::NameTaken);
    assert_eq!(failed(&guest(&h, "ab", 1, 1)), JoinError::BadName);
    // Nothing listening.
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let g = NetHandle::join(
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
        "Guest0002".into(),
        1,
    );
    assert_eq!(failed(&g), JoinError::Refused);
}

#[test]
fn four_player_cap() {
    let h = host(1);
    let gs: Vec<_> = (1..=3)
        .map(|i| {
            let g = guest(&h, &format!("Guest000{i}"), 1, 1);
            connected(&g);
            g
        })
        .collect();
    assert_eq!(failed(&guest(&h, "Guest0004", 1, 1)), JoinError::Full);
    assert_eq!(h.peer_count(), 3);
    // The third guest learns about the other guests.
    let mut seen = std::collections::BTreeSet::new();
    wait(
        &gs[2],
        || {},
        |e| {
            if let NetEvent::PlayerJoined { id, .. } = e {
                seen.insert(*id);
            }
            (seen.len() == 3).then_some(())
        },
    );
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), vec![0, 1, 2]);
}

#[test]
fn poses_relay_both_ways() {
    let h = host(1);
    let a = guest(&h, "Guest0001", 1, 1);
    connected(&a);
    let b = guest(&h, "Guest0002", 1, 1);
    connected(&b);
    // Wait until the host has both.
    until(|| h.peer_count() == 2);
    // Guest A -> host and guest B.
    let on_host = wait(
        &h,
        || a.send_pose(pose(10.0)),
        |e| match e {
            NetEvent::Poses(p) => p.iter().find(|(id, _)| *id == 1).map(|(_, p)| *p),
            _ => None,
        },
    );
    assert!((on_host.feet[0] - 10.0).abs() < 0.04);
    assert!((on_host.yaw - 1.0).abs() < 0.001);
    let on_b = wait(
        &b,
        || a.send_pose(pose(10.0)),
        |e| match e {
            NetEvent::Poses(p) => p.iter().find(|(id, _)| *id == 1).map(|(_, p)| *p),
            _ => None,
        },
    );
    assert!((on_b.feet[2] + 3.5).abs() < 0.04);
    // Host -> guests, driving flag survives, own pose never echoed.
    let mut hp = pose(-4.0);
    hp.driving = true;
    let on_a = wait(
        &a,
        || {
            h.send_pose(hp);
            b.send_pose(pose(1.0));
        },
        |e| match e {
            NetEvent::Poses(p) => {
                assert!(p.iter().all(|(id, _)| *id != 1), "own pose echoed");
                p.iter().find(|(id, _)| *id == 0).map(|(_, p)| *p)
            }
            _ => None,
        },
    );
    assert!(on_a.driving);
    assert!((on_a.feet[0] + 4.0).abs() < 0.04);
}

#[test]
fn skin_relay() {
    let h = host(1);
    let a = guest(&h, "Guest0001", 1, 1);
    connected(&a);
    let b = guest(&h, "Guest0002", 1, 1);
    connected(&b);
    until(|| h.peer_count() == 2);
    a.set_skin(3);
    wait(
        &b,
        || {},
        |e| {
            matches!(
                e,
                NetEvent::SkinChanged {
                    id: 1,
                    character: 3
                }
            )
            .then_some(())
        },
    );
    wait(
        &h,
        || {},
        |e| {
            matches!(
                e,
                NetEvent::SkinChanged {
                    id: 1,
                    character: 3
                }
            )
            .then_some(())
        },
    );
    h.set_skin(4);
    wait(
        &a,
        || {},
        |e| {
            matches!(
                e,
                NetEvent::SkinChanged {
                    id: 0,
                    character: 4
                }
            )
            .then_some(())
        },
    );
}

#[test]
fn world_status_served_after_publish_and_cached() {
    let h = host(1);
    let g = guest(&h, "Guest0001", 1, 1);
    connected(&g);
    g.world_ready(64);
    wait(&h, || {}, |_| h.wants_world_status().then_some(()));
    h.publish_world_status(status());
    let got = wait(
        &g,
        || {},
        |e| match e {
            NetEvent::WorldStatus(s) => Some(s.game_seconds),
            _ => None,
        },
    );
    assert_eq!(got, 99.0);
    // A second joiner is served from the cache at once.
    assert!(!h.wants_world_status());
    let g2 = guest(&h, "Guest0002", 1, 1);
    connected(&g2);
    g2.world_ready(64);
    wait(
        &g2,
        || {},
        |e| matches!(e, NetEvent::WorldStatus(_)).then_some(()),
    );
}

#[test]
fn host_drop_closes_guests_quickly() {
    let h = host(1);
    let g = guest(&h, "Guest0001", 1, 1);
    connected(&g);
    until(|| h.peer_count() == 1);
    let t = Instant::now();
    drop(h);
    assert!(t.elapsed() < Duration::from_secs(2));
    assert_eq!(failed(&g), JoinError::Closed);
}

#[test]
fn guest_leaving_is_announced() {
    let h = host(1);
    let a = guest(&h, "Guest0001", 1, 1);
    let a_id = connected(&a);
    let b = guest(&h, "Guest0002", 1, 1);
    connected(&b);
    until(|| h.peer_count() == 2);
    drop(a);
    wait(
        &b,
        || {},
        |e| matches!(e, NetEvent::PlayerLeft { id } if *id == a_id).then_some(()),
    );
    wait(
        &h,
        || {},
        |e| matches!(e, NetEvent::PlayerLeft { id } if *id == a_id).then_some(()),
    );
    assert_eq!(h.peer_count(), 1);
}

#[test]
fn garbage_does_not_hurt_the_host() {
    let h = host(1);
    let mut s = TcpStream::connect(addr(&h)).unwrap();
    s.write_all(b"GET / HTTP/1.1\r\n\r\nxxxxxxxxxxxxxxxxxxxxxxxxxxxx")
        .unwrap();
    drop(s);
    let g = guest(&h, "Guest0001", 1, 1);
    connected(&g);
}

#[test]
fn join_error_messages() {
    assert_eq!(
        JoinError::HostOutdated { host_build: 1 }.message(),
        "Host/Server is outdated!"
    );
    for e in [
        JoinError::Refused,
        JoinError::Timeout,
        JoinError::Full,
        JoinError::NameTaken,
        JoinError::BadName,
        JoinError::Closed,
    ] {
        assert!(!e.message().is_empty());
    }
}

// --- gameplay messages (Farms / sync) ----------------------------------------

fn two_guests() -> (NetHandle, NetHandle, NetHandle, PeerId, PeerId) {
    let h = host(1);
    let a = guest(&h, "Guest0001", 1, 1);
    let a_id = connected(&a);
    let b = guest(&h, "Guest0002", 1, 1);
    let b_id = connected(&b);
    until(|| h.peer_count() == 2);
    // Everyone knows everyone before messages fly.
    wait(
        &a,
        || {},
        |e| matches!(e, NetEvent::PlayerJoined { id, .. } if *id == b_id).then_some(()),
    );
    (h, a, b, a_id, b_id)
}

fn msg_of(h: &NetHandle, pred: impl Fn(&GameMsg) -> bool) -> (PeerId, GameMsg) {
    wait(
        h,
        || {},
        |e| match e {
            NetEvent::Msg { from, msg } if pred(msg) => Some((*from, msg.clone())),
            _ => None,
        },
    )
}

fn no_msg(h: &NetHandle) -> bool {
    std::thread::sleep(Duration::from_millis(150));
    let mut all: Vec<NetEvent> = std::mem::take(&mut *h.backlog.lock().unwrap());
    all.extend(h.poll());
    let none = all.iter().all(|e| !matches!(e, NetEvent::Msg { .. }));
    *h.backlog.lock().unwrap() = all;
    none
}

fn train() -> voxel_net::game_msg::TrainState {
    voxel_net::game_msg::TrainState {
        vehicle: 3,
        pos: [10.0, 20.0, 30.5],
        yaw: 1.0,
        speed: 2.0,
        flags: 1,
        parts: vec![voxel_net::game_msg::TrainPart {
            vehicle: 12,
            fold: 1.0,
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn ids_and_names() {
    let (h, a, b, a_id, b_id) = two_guests();
    assert_eq!((h.my_id(), a.my_id(), b.my_id()), (0, a_id, b_id));
    let mut names = h.names();
    names.sort();
    assert_eq!(
        names,
        vec![
            (0, "HostPlayer".into()),
            (a_id, "Guest0001".into()),
            (b_id, "Guest0002".into())
        ]
    );
    until(|| a.names().len() == 3);
    let mut names = a.names();
    names.sort();
    assert_eq!(names, {
        let mut n = h.names();
        n.sort();
        n
    });
    drop(b);
    until(|| a.names().len() == 2 && h.names().len() == 2);
}

#[test]
fn guest_requests_reach_only_the_host() {
    let (h, a, b, a_id, _) = two_guests();
    a.send(GameMsg::EconRequest {
        id: 7,
        body: vec![1, 2, 3],
    });
    a.send(GameMsg::Occupy { vehicle: 1000 });
    a.send(GameMsg::Vacate { vehicle: 1000 });
    a.send(GameMsg::QuestEvent { body: vec![9] });
    a.send(GameMsg::DevCommand { body: vec![8] });
    let (from, m) = msg_of(&h, |m| matches!(m, GameMsg::EconRequest { .. }));
    assert_eq!(from, a_id);
    assert_eq!(
        m,
        GameMsg::EconRequest {
            id: 7,
            body: vec![1, 2, 3]
        }
    );
    msg_of(&h, |m| matches!(m, GameMsg::Occupy { vehicle: 1000 }));
    msg_of(&h, |m| matches!(m, GameMsg::Vacate { vehicle: 1000 }));
    msg_of(&h, |m| matches!(m, GameMsg::QuestEvent { .. }));
    msg_of(&h, |m| matches!(m, GameMsg::DevCommand { .. }));
    assert!(no_msg(&b), "requests are not relayed");
}

#[test]
fn train_is_relayed_and_field_ops_wait_for_the_host_sim() {
    let (h, a, b, a_id, _) = two_guests();
    let ops = vec![voxel_net::game_msg::FieldOp {
        kind: 1,
        arg: 2,
        prev: [1.0, 2.0, 3.0, 4.0],
        cur: [1.5, 2.5, 3.5, 4.5],
        yaw: voxel_net::game_msg::snap_yaw(0.5),
        extra: 0.0,
    }];
    a.send(GameMsg::Train(train()));
    a.send(GameMsg::FieldOps(ops.clone()));
    let (from, t) = msg_of(&h, |m| matches!(m, GameMsg::Train(_)));
    assert_eq!(from, a_id);
    let GameMsg::Train(t) = t else { unreachable!() };
    assert_eq!((t.vehicle, t.parts.len(), t.parts[0].vehicle), (3, 1, 12));
    let (from, m) = msg_of(&h, |m| matches!(m, GameMsg::FieldOps(_)));
    assert_eq!((from, m), (a_id, GameMsg::FieldOps(ops.clone())));
    // The other guest gets the train, tagged with the driver's id; field
    // ops only when the host sim relays what it accepted; the driver none.
    let (from, _) = msg_of(&b, |m| matches!(m, GameMsg::Train(_)));
    assert_eq!(from, a_id);
    assert!(no_msg(&b), "the net layer does not relay field ops itself");
    h.relay(a_id, a_id, GameMsg::FieldOps(ops.clone()));
    let (from, m) = msg_of(&b, |m| matches!(m, GameMsg::FieldOps(_)));
    assert_eq!((from, m), (a_id, GameMsg::FieldOps(ops)));
    assert!(no_msg(&a));
}

#[test]
fn host_send_broadcasts_and_send_to_targets() {
    let (h, a, b, a_id, _) = two_guests();
    h.send(GameMsg::Notice { text: "hi".into() });
    h.send(GameMsg::Occupancy {
        seats: vec![(1, 0), (1001, 2)],
    });
    for g in [&a, &b] {
        let (from, m) = msg_of(g, |m| matches!(m, GameMsg::Notice { .. }));
        assert_eq!((from, m), (0, GameMsg::Notice { text: "hi".into() }));
        let (_, m) = msg_of(g, |m| matches!(m, GameMsg::Occupancy { .. }));
        assert_eq!(
            m,
            GameMsg::Occupancy {
                seats: vec![(1, 0), (1001, 2)]
            }
        );
    }
    h.send_to(
        a_id,
        GameMsg::EconReply {
            id: 4,
            ok: false,
            text: "No money".into(),
        },
    );
    h.send_to(
        a_id,
        GameMsg::DevReply {
            ok: true,
            text: "ok".into(),
        },
    );
    msg_of(&a, |m| {
        matches!(
            m,
            GameMsg::EconReply {
                id: 4,
                ok: false,
                ..
            }
        )
    });
    msg_of(&a, |m| matches!(m, GameMsg::DevReply { ok: true, .. }));
    assert!(no_msg(&b));
    // The host's own driving reaches guests as sender 0.
    h.send(GameMsg::Train(train()));
    h.send(GameMsg::FieldOps(vec![Default::default()]));
    assert_eq!(msg_of(&a, |m| matches!(m, GameMsg::Train(_))).0, 0);
    assert_eq!(msg_of(&b, |m| matches!(m, GameMsg::FieldOps(_))).0, 0);
    // A guest cannot send to a guest.
    a.send_to(2, GameMsg::Notice { text: "x".into() });
    assert!(no_msg(&b));
}

#[test]
fn snapshots_and_big_bodies_survive_chunking() {
    let (h, a, _b, _, _) = two_guests();
    let big: Vec<u8> = (0..1_500_000u32).map(|i| (i * 31) as u8).collect();
    h.send_to(1, GameMsg::EconState { body: big.clone() });
    h.send_to(1, GameMsg::Clock { body: vec![5; 10] });
    h.send_to(
        1,
        GameMsg::VehicleRoster {
            body: vec![6; 250_000],
        },
    );
    h.send_to(1, GameMsg::Weather { body: Vec::new() });
    h.send_to(1, GameMsg::QuestState { body: vec![1] });
    let (_, m) = msg_of(&a, |m| matches!(m, GameMsg::EconState { .. }));
    assert_eq!(m, GameMsg::EconState { body: big });
    msg_of(
        &a,
        |m| matches!(m, GameMsg::Clock { body } if body == &[5; 10]),
    );
    msg_of(
        &a,
        |m| matches!(m, GameMsg::VehicleRoster { body } if body.len() == 250_000),
    );
    msg_of(
        &a,
        |m| matches!(m, GameMsg::Weather { body } if body.is_empty()),
    );
    msg_of(&a, |m| matches!(m, GameMsg::QuestState { .. }));
    // Guest → host up to the guest cap, chunked too.
    a.send(GameMsg::DevCommand {
        body: vec![3; 200_000],
    });
    msg_of(
        &h,
        |m| matches!(m, GameMsg::DevCommand { body } if body.len() == 200_000),
    );
}

#[test]
fn many_field_ops_are_split_and_arrive_whole() {
    let (h, a, _b, _, _) = two_guests();
    let ops: Vec<_> = (0..1300)
        .map(|i| voxel_net::game_msg::FieldOp {
            kind: 1,
            arg: (i % 200) as u8,
            ..Default::default()
        })
        .collect();
    a.send(GameMsg::FieldOps(ops));
    let mut total = 0;
    wait(
        &h,
        || {},
        |e| {
            if let NetEvent::Msg {
                msg: GameMsg::FieldOps(o),
                ..
            } = e
            {
                total += o.len();
            }
            (total == 1300).then_some(())
        },
    );
}

#[test]
fn a_corrupt_gameplay_frame_drops_that_guest_only() {
    let h = host(1);
    let ok = guest(&h, "Guest0001", 1, 1);
    connected(&ok);
    // A raw client that handshakes, then sends a Train with a wrong length.
    let admitted = voxel_net::hello(addr(&h), "Raw00001").unwrap();
    let mut s = admitted.stream;
    let version = voxel_net::encode_frame(
        voxel_net::Opcode::ClientVersion as u16,
        &voxel_net::game_msg::encode_client_version(1),
        0,
        admitted.session_id,
        1,
        voxel_net::PROTO_MAJOR,
        voxel_net::PROTO_MINOR,
    )
    .unwrap();
    s.write_all(&version).unwrap();
    until(|| h.peer_count() == 2);
    let bad = voxel_net::encode_frame(
        voxel_net::Opcode::Train as u16,
        &[1, 2, 3],
        0,
        admitted.session_id,
        2,
        voxel_net::PROTO_MAJOR,
        voxel_net::PROTO_MINOR,
    )
    .unwrap();
    s.write_all(&bad).unwrap();
    until(|| h.peer_count() == 1);
    ok.send(GameMsg::Occupy { vehicle: 5 });
    msg_of(&h, |m| matches!(m, GameMsg::Occupy { vehicle: 5 }));
}

#[test]
fn host_only_opcodes_from_a_guest_are_ignored() {
    let (h, a, b, _, _) = two_guests();
    // A guest may not forge host messages: they are not delivered anywhere.
    a.send(GameMsg::EconState { body: vec![1] });
    a.send(GameMsg::Notice {
        text: "forged".into(),
    });
    assert!(no_msg(&h));
    assert!(no_msg(&b));
    a.send(GameMsg::Occupy { vehicle: 9 });
    msg_of(&h, |m| matches!(m, GameMsg::Occupy { vehicle: 9 }));
}
