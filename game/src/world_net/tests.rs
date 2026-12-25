use super::super::dev_menu::TeleportTarget;
use super::*;
use voxel_farms::Actor;

const HOST: &str = "Hosty";

fn reg() -> FarmRegistry {
    let mut r = FarmRegistry::new_world(HOST, 5_000_000, &[1, 2]);
    r.set_field_areas([(1, 10_000.0), (2, 10_000.0), (3, 5_000.0)]);
    r
}

fn run(r: &mut FarmRegistry, who: &str, host: bool, cmd: Command) {
    r.apply(Actor { name: who, host }, &cmd).expect("command");
}

fn vehicle(id: u32, owner: FarmId) -> VehicleInfo {
    VehicleInfo {
        id,
        key: "tractor:mid".into(),
        owner,
        feet: [0.0; 3],
        yaw: 0.0,
        remote: false,
    }
}

#[test]
fn seats_arbitrate_one_driver_per_vehicle() {
    let mut t = SeatTable::default();
    assert_eq!(t.occupy(1, 0), Ok(true));
    assert_eq!(t.occupy(1, 0), Ok(false));
    assert_eq!(t.occupy(1, 3), Err(0), "second driver loses the race");
    assert_eq!(t.occupy(2, 3), Ok(true));
    assert_eq!(t.occupy(1, 3), Err(0));
    // Switching vehicles frees the old seat.
    assert_eq!(t.occupy(5, 3), Ok(true));
    assert_eq!(t.holder(2), None);
    assert!(t.vacate(1, 0));
    assert!(!t.vacate(1, 0));
    assert!(t.drop_peer(3));
    assert!(t.list().is_empty());
}

#[test]
fn guest_table_copy_drops_duplicates() {
    let mut t = SeatTable::default();
    t.replace(&[(1, 2), (1, 3), (4, 2), (5, 6)]);
    assert_eq!(t.list(), vec![(1, 2), (5, 6)]);
}

#[test]
fn occupy_rules() {
    assert!(occupy_check(Some(1), Some(1)).is_ok());
    assert!(occupy_check(Some(1), Some(2)).is_err());
    assert!(occupy_check(Some(1), None).is_err());
    assert!(occupy_check(None, Some(1)).is_err());
}

#[test]
fn seat_plan_by_role() {
    let mut t = SeatTable::default();
    let host = plan_seat_events(NetRole::Host, &[SeatEvent::Entered(1)], &mut t, 0);
    assert!(host.changed && host.send.is_empty());
    t.occupy(2, 4).unwrap();
    let lost = plan_seat_events(NetRole::Host, &[SeatEvent::Entered(2)], &mut t, 0);
    assert_eq!(lost.refused, vec![(2, 4)]);
    let guest = plan_seat_events(
        NetRole::Guest,
        &[SeatEvent::Entered(7), SeatEvent::Left(7)],
        &mut t,
        4,
    );
    assert_eq!(
        guest.send,
        vec![
            GameMsg::Occupy { vehicle: 7 },
            GameMsg::Vacate { vehicle: 7 }
        ]
    );
    assert!(!guest.changed);
}

#[test]
fn seats_of_players_who_lost_the_farm_are_invalid() {
    let mut t = SeatTable::default();
    t.occupy(1, 0).unwrap();
    t.occupy(2, 3).unwrap();
    t.occupy(9, 4).unwrap();
    let bad = invalid_seats(
        &t,
        |v| (v != 9).then_some(1),
        |p| if p == 3 { None } else { Some(1) },
    );
    assert_eq!(bad, vec![(2, 3), (9, 4)]);
}

#[test]
fn blocked_vehicles_explain_why() {
    let vs = [vehicle(1, 1), vehicle(2, 2), vehicle(3, 1)];
    let mut seats = SeatTable::default();
    seats.occupy(3, 5).unwrap();
    let name = |p: PeerId| format!("P{p}");
    let farm = |f: FarmId| format!("F{f}");
    let b = blocked_vehicles(&vs, Some(1), 0, &seats, farm, name);
    assert_eq!(
        b,
        vec![
            (2, "Owned by [F2]".to_string()),
            (3, "P5 is driving this".to_string())
        ]
    );
    let visitor = blocked_vehicles(&vs, None, 0, &seats, farm, name);
    assert_eq!(visitor.len(), 3, "visitors may drive nothing");
    // My own seat does not block me.
    let mine = blocked_vehicles(&vs, Some(1), 5, &seats, farm, name);
    assert_eq!(mine.len(), 1);
}

#[test]
fn roster_signature_follows_structure() {
    let a = [vehicle(1, 1)];
    let mut b = [vehicle(1, 1)];
    assert_eq!(roster_signature(&a), roster_signature(&b));
    b[0].owner = 2;
    assert_ne!(roster_signature(&a), roster_signature(&b));
    b[0].owner = 1;
    b[0].feet = [5.0; 3];
    assert_eq!(
        roster_signature(&a),
        roster_signature(&b),
        "poses don't count"
    );
}

#[test]
fn dev_routes_and_permissions() {
    use DevAction::*;
    assert_eq!(
        dev_route(&Teleport(TeleportTarget {
            label: String::new(),
            x: 0.0,
            z: 0.0
        })),
        DevRoute::Local
    );
    assert_eq!(dev_route(&AddMoney(5)), DevRoute::Remote);
    assert_eq!(dev_route(&SpawnCombine), DevRoute::Remote);
    assert_eq!(dev_route(&AllowGuestDev(true)), DevRoute::Never);
    assert_eq!(dev_route(&ApplyTime), DevRoute::Never);
    // Switched off: everything is refused, even harmless actions.
    assert_eq!(host_accepts_dev(false, &AddDays(1)), Err(DEV_REFUSED));
    assert_eq!(
        host_accepts_dev(false, &AllowGuestDev(true)),
        Err(DEV_REFUSED)
    );
    // Switched on: remote-class actions only.
    assert!(host_accepts_dev(true, &AddDays(1)).is_ok());
    assert!(host_accepts_dev(true, &AllowGuestDev(true)).is_err());
    assert!(
        host_accepts_dev(
            true,
            &Teleport(TeleportTarget {
                label: String::new(),
                x: 0.0,
                z: 0.0
            })
        )
        .is_err()
    );
    assert!(host_accepts_dev(true, &ApplyTime).is_err());
}

#[test]
fn production_forces_guest_dev_off() {
    // R1.7 / D4: the host checkbox is forced off in production, so the
    // host never grants (allow_guests stays false) and the guest never
    // accepts (GuestLocked, actions refused).
    assert!(guest_dev_gate(true, false), "devbuild keeps the checkbox");
    assert!(!guest_dev_gate(true, true), "production kills the checkbox");
    assert!(!guest_dev_gate(false, true));
    let production_box = guest_dev_gate(true, true);
    assert_eq!(
        dev_access(Some(NetRole::Host), production_box),
        DevAccess::Host {
            allow_guests: false
        }
    );
    assert_eq!(
        dev_access(Some(NetRole::Guest), production_box),
        DevAccess::GuestLocked
    );
    assert!(
        host_accepts_dev(production_box, &DevAction::AddMoney(1)).is_err(),
        "the host never accepts guest dev actions in production"
    );
    // devbuild is untouched by the gate.
    assert_eq!(
        dev_access(Some(NetRole::Host), guest_dev_gate(true, false)),
        DevAccess::Host { allow_guests: true }
    );
    assert_eq!(
        dev_access(Some(NetRole::Guest), guest_dev_gate(true, false)),
        DevAccess::GuestAllowed
    );
}

#[test]
fn dev_access_by_role() {
    assert_eq!(dev_access(None, false), DevAccess::Full);
    assert_eq!(
        dev_access(Some(NetRole::Host), true),
        DevAccess::Host { allow_guests: true }
    );
    assert_eq!(
        dev_access(Some(NetRole::Guest), false),
        DevAccess::GuestLocked
    );
    assert_eq!(
        dev_access(Some(NetRole::Guest), true),
        DevAccess::GuestAllowed
    );
}

#[test]
fn apply_buttons_travel_with_their_draft() {
    let draft = super::super::dev_menu::TimeDraft {
        year: 3,
        month: 4,
        day: 5,
        hour: 6,
        minute: 7,
    };
    assert_eq!(
        guest_wire_action(DevAction::ApplyTime, &draft),
        DevAction::ApplyTimeOf { hour: 6, minute: 7 }
    );
    let wire = guest_wire_action(DevAction::ApplyDate, &draft);
    assert_eq!(dev_route(&wire), DevRoute::Remote);
    let bytes = super::super::dev_menu::encode_action(&wire).unwrap();
    assert_eq!(super::super::dev_menu::decode_action(&bytes), Some(wire));
}

#[test]
fn time_and_weather_actions_trigger_a_broadcast() {
    assert!(changes_clock(&DevAction::AddHours(1)));
    assert!(changes_weather(&DevAction::AddHours(1)));
    assert!(changes_weather(&DevAction::Weather(100)));
    assert!(!changes_clock(&DevAction::Weather(100)));
    assert!(!changes_weather(&DevAction::AddMoney(1)));
}

#[test]
fn tag_range_follows_view_distance() {
    let m = |c: f32| c * VOXEL_SIZE_M;
    assert!((m(name_tag_range_cubes(144.0)) - 80.0).abs() < 0.01);
    assert!((m(name_tag_range_cubes(70.0)) - 24.0).abs() < 0.01, "floor");
    assert!((m(name_tag_range_cubes(10.0)) - 24.0).abs() < 0.01);
}

#[test]
fn tags_and_markers_use_farm_names_and_colours() {
    let mut r = reg();
    run(
        &mut r,
        "Ann",
        false,
        Command::CreateFarm {
            name: "Green Acres".into(),
        },
    );
    let peers = [
        PeerView {
            name: "Ann".into(),
            pos: [10.0, 5.0, 10.0],
            yaw: 1.0,
            driving: false,
            age_s: 0.2,
        },
        PeerView {
            name: "Vis".into(),
            pos: [0.0, 0.0, 0.0],
            yaw: 0.0,
            driving: true,
            age_s: 9.0,
        },
    ];
    let tags = name_tags(&peers, &[("Grandpa".into(), [1.0, 2.0, 3.0])], &r);
    assert_eq!(tags[0].text, "[Green Acres] Ann");
    assert_eq!(tags[1].text, "Vis");
    assert_eq!(tags[2].text, "Grandpa");
    assert!(
        tags[1].head[1] > tags[0].head[1] - 5.0 + 1.0,
        "drivers sit higher"
    );
    let marks = player_markers(&peers, &r);
    assert!(!marks[0].stale && marks[1].stale);
    assert_ne!(marks[0].colour, marks[1].colour);
}

#[test]
fn farms_view_for_visitor_and_leader() {
    let mut r = reg();
    run(
        &mut r,
        HOST,
        true,
        Command::Invite {
            player: "Vis".into(),
        },
    );
    let online = vec![HOST.to_string(), "Vis".to_string()];
    let v = build_farms_view("Vis", false, &r, &online, false);
    assert!(v.my_farm.is_none());
    assert_eq!(v.invites.len(), 1);
    assert_eq!(v.invites[0].from, HOST);
    assert_eq!(v.online.len(), 2);
    assert!(v.online.iter().all(|p| p.farm.is_none() || p.name == HOST));
    let h = build_farms_view(HOST, true, &r, &online, true);
    let farm = h.my_farm.clone().expect("homestead");
    assert!(farm.homestead && h.pending);
    assert_eq!(farm.fields, 2);
    assert_eq!(farm.outgoing, vec!["Vis".to_string()]);
    assert_eq!(farm.members[0].rank, Rank::Leader);
    assert!(farm.members[0].online);
    assert!((farm.area_ha - 2.0).abs() < 0.01);
    assert_eq!(h.my_rank(), Some(Rank::Leader));
}

#[test]
fn land_info_reasons() {
    let mut r = reg();
    run(
        &mut r,
        "Ann",
        false,
        Command::CreateFarm {
            name: "Green Acres".into(),
        },
    );
    // Free field, Ann is a Leader with £10,000.
    let free = build_land_info(&r, "Ann", 3).unwrap();
    assert!(free.owner.is_none());
    assert_eq!(free.price_pence, 1_200_000);
    assert!(!free.can_buy, "£10,000 < £12,000");
    assert!(free.reason.as_deref().unwrap().contains("needs"));
    let rich = build_land_info(&r, HOST, 3).unwrap();
    assert!(rich.can_buy && rich.reason.is_none());
    // Homestead field: permanent, never sold.
    let home = build_land_info(&r, HOST, 1).unwrap();
    assert!(home.permanent && home.mine && !home.can_sell && !home.can_buy);
    // Visitors can't buy.
    let vis = build_land_info(&r, "Vis", 3).unwrap();
    assert!(!vis.can_buy);
    // Bought land can be sold by Supervisor+ of the owner.
    run(&mut r, HOST, true, Command::BuyLand(3));
    let sold = build_land_info(&r, HOST, 3).unwrap();
    assert!(sold.mine && sold.can_sell);
    let other = build_land_info(&r, "Ann", 3).unwrap();
    assert!(!other.mine && !other.can_sell && other.owner.is_some());
    assert!(build_land_info(&r, HOST, 77).is_none());
}

#[test]
fn work_rights_follow_the_farm() {
    let mut r = reg();
    run(
        &mut r,
        "Ann",
        false,
        Command::CreateFarm {
            name: "Green Acres".into(),
        },
    );
    let lookup = |x: i32, _z: i32| match x {
        0..=9 => Some(1u16),
        10..=19 => Some(3),
        _ => None,
    };
    let host = rights_from(lookup, &r, HOST);
    assert!((host.allowed)(5, 0).is_ok());
    assert!((host.allowed)(15, 0).is_err(), "unowned field");
    assert!((host.allowed)(50, 0).is_ok(), "roads and yards are free");
    let ann = rights_from(lookup, &r, "Ann");
    let why = (ann.allowed)(5, 0).unwrap_err();
    assert!(why.contains("Farm"), "{why}");
    let vis = rights_from(lookup, &r, "Vis");
    assert!((vis.allowed)(5, 0).unwrap_err().contains("Join or create"));
}

#[test]
fn clock_and_weather_round_trip() {
    let mut c = GameClock::default();
    c.add_days(3);
    c.set_time_scale(10.0);
    c.set_paused(true);
    let back = decode_clock(&encode_clock(&c)).unwrap();
    assert_eq!(back.seconds_since_epoch(), c.seconds_since_epoch());
    assert_eq!(back.time_scale(), 10.0);
    assert!(back.is_paused());
    assert!(decode_clock(&[1, 2]).is_none());
    let mut w = Weather::new(7, &c);
    w.set_locked(true);
    let wb = decode_weather(&encode_weather(&w)).unwrap();
    assert!(wb.is_locked());
    assert_eq!(wb.sample(&c), w.sample(&c));
}

#[test]
fn farm_events_notify_the_right_player() {
    let mut r = reg();
    let invite = FarmEvent::InviteSent {
        farm: 1,
        player: "Vis".into(),
    };
    let (who, text) = event_notice(&invite, &r).unwrap();
    assert_eq!(who, "Vis");
    assert!(text.contains("Farms"));
    run(
        &mut r,
        "Ann",
        false,
        Command::CreateFarm {
            name: "Green Acres".into(),
        },
    );
    assert!(event_notice(&FarmEvent::FarmCreated { farm: 2 }, &r).is_none());
}

#[derive(Default)]
struct Log(Vec<String>);

impl MsgSink for Log {
    fn econ_request(&mut self, from: PeerId, id: u16, _: Vec<u8>) {
        self.0.push(format!("econ_request {from} {id}"));
    }
    fn quest_event(&mut self, from: PeerId, _: Vec<u8>) {
        self.0.push(format!("quest_event {from}"));
    }
    fn dev_command(&mut self, from: PeerId, _: Vec<u8>) {
        self.0.push(format!("dev_command {from}"));
    }
    fn occupy(&mut self, from: PeerId, v: u32) {
        self.0.push(format!("occupy {from} {v}"));
    }
    fn vacate(&mut self, from: PeerId, v: u32) {
        self.0.push(format!("vacate {from} {v}"));
    }
    fn econ_reply(&mut self, id: u16, ok: bool, _: String) {
        self.0.push(format!("econ_reply {id} {ok}"));
    }
    fn econ_state(&mut self, _: Vec<u8>) {
        self.0.push("econ_state".into());
    }
    fn quest_state(&mut self, _: Vec<u8>) {
        self.0.push("quest_state".into());
    }
    fn clock(&mut self, _: Vec<u8>) {
        self.0.push("clock".into());
    }
    fn weather(&mut self, _: Vec<u8>) {
        self.0.push("weather".into());
    }
    fn dev_reply(&mut self, ok: bool, _: String) {
        self.0.push(format!("dev_reply {ok}"));
    }
    fn roster(&mut self, _: Vec<u8>) {
        self.0.push("roster".into());
    }
    fn occupancy(&mut self, seats: Vec<(u32, PeerId)>) {
        self.0.push(format!("occupancy {}", seats.len()));
    }
    fn forced_out(&mut self, v: u32) {
        self.0.push(format!("forced_out {v}"));
    }
    fn notice(&mut self, text: String) {
        self.0.push(format!("notice {text}"));
    }
    fn train(&mut self, from: PeerId, t: TrainState) {
        self.0.push(format!("train {from} {}", t.vehicle));
    }
    fn field_ops(&mut self, from: PeerId, ops: Vec<FieldOp>) {
        self.0.push(format!("field_ops {from} {}", ops.len()));
    }
}

fn every_message() -> Vec<GameMsg> {
    vec![
        GameMsg::EconRequest {
            id: 1,
            body: vec![],
        },
        GameMsg::EconReply {
            id: 1,
            ok: true,
            text: String::new(),
        },
        GameMsg::EconState { body: vec![] },
        GameMsg::QuestEvent { body: vec![] },
        GameMsg::QuestState { body: vec![] },
        GameMsg::Clock { body: vec![] },
        GameMsg::Weather { body: vec![] },
        GameMsg::DevCommand { body: vec![] },
        GameMsg::DevReply {
            ok: false,
            text: String::new(),
        },
        GameMsg::VehicleRoster { body: vec![] },
        GameMsg::Occupy { vehicle: 4 },
        GameMsg::Vacate { vehicle: 4 },
        GameMsg::Occupancy {
            seats: vec![(1, 2)],
        },
        GameMsg::Train(TrainState {
            vehicle: 9,
            ..Default::default()
        }),
        GameMsg::FieldOps(vec![]),
        GameMsg::Notice { text: "hi".into() },
    ]
}

fn run_role(role: NetRole) -> Vec<String> {
    let mut log = Log::default();
    for m in every_message() {
        dispatch(role, 3, m, &mut log);
    }
    log.0
}

#[test]
fn host_handles_requests_and_ignores_snapshots() {
    let got = run_role(NetRole::Host);
    assert_eq!(
        got,
        vec![
            "econ_request 3 1",
            "quest_event 3",
            "dev_command 3",
            "occupy 3 4",
            "vacate 3 4",
            "train 3 9",
            "field_ops 3 0",
        ]
    );
}

#[test]
fn guest_handles_snapshots_and_ignores_requests() {
    let got = run_role(NetRole::Guest);
    assert_eq!(
        got,
        vec![
            "econ_reply 1 true",
            "econ_state",
            "quest_state",
            "clock",
            "weather",
            "dev_reply false",
            "roster",
            "forced_out 4",
            "occupancy 1",
            "train 3 9",
            "field_ops 3 0",
            "notice hi",
        ]
    );
}

#[test]
fn open_world_fields_have_prices_and_can_be_worked_once_bought() {
    let frontier = FrontierLayout::new(42, 100);
    let plots = PlotLayout {
        width: 1,
        height: 1,
        ids: vec![0],
        plots: Vec::new(),
    };
    let areas = field_areas(&plots, &frontier);
    assert!(!areas.is_empty(), "the layout has fields");
    let field = frontier
        .fields()
        .iter()
        .find(|f| {
            let [x0, z0, x1, z1] = f.rect;
            !in_core((x0 + x1) / 2, (z0 + z1) / 2)
        })
        .expect("an open-world field");
    let mut r = FarmRegistry::new_world(HOST, 50_000_000, &[]);
    r.set_field_areas(areas);
    let info = build_land_info(&r, HOST, field.number).expect("area known");
    assert!(info.price_pence > 0 && info.can_buy, "{info:?}");
    assert!(!r.can_work_field(HOST, field.number));
    run(&mut r, HOST, true, Command::BuyLand(field.number));
    assert!(r.can_work_field(HOST, field.number));
    // The work-rights lookup finds the same number from a cube inside it.
    let [x0, z0, x1, z1] = field.rect;
    let (cx, cz) = ((x0 + x1) / 2, (z0 + z1) / 2);
    assert_eq!(field_number(&plots, &frontier, cx, cz), Some(field.number));
    let rights = rights_from(move |x, z| field_number(&plots, &frontier, x, z), &r, HOST);
    assert!((rights.allowed)(cx, cz).is_ok());
}
