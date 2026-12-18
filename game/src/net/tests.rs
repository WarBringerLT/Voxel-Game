//! Loopback tests: embedded host (port 0) + join clients.

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::time::{Duration, Instant};

use super::*;

const T: Duration = Duration::from_secs(4);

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
