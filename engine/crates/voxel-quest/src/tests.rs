use super::*;

/// A world in which every level condition holds.
fn everything_done() -> WorldStatus {
    let field = FieldStatus {
        mowed: 1.0,
        ploughed: 1.0,
        sown_wheat: 1.0,
        fertilized: 1.0,
        growth_stage: 4,
        growth_stages: 4,
        wheat_harvested: 1.0,
    };
    WorldStatus {
        seated_in_tractor: true,
        front_mower_hitched: true,
        front_mower_parked: false,
        has_grass_collector: true,
        has_grass_trailer: true,
        trailer_grass_l: 3_500.0,
        trailer_wheat_l: 0.0,
        trailer_capacity_l: 3_500.0,
        wheat_seed_aboard: true,
        harvester_tank_l: 0.0,
        harvester_capacity_l: 5_000.0,
        wallet_pence: WHEAT_CHAPTER_WALLET_PENCE,
        fields: [field; 2],
    }
}

fn at(active: QuestId) -> QuestLog {
    QuestLog {
        active,
        ..QuestLog::new()
    }
}

#[test]
fn new_game_waits_on_the_modal() {
    let mut log = QuestLog::new();
    let world = WorldStatus::default();
    assert!(log.step(&[], &world).is_empty());
    assert!(!log.alpha_modal_shown());

    let out = log.step(&[QuestEvent::AlphaModalOk], &world);
    assert_eq!(
        out,
        vec![
            QuestOutput::Completed(QuestId::Q01),
            QuestOutput::ChapterStarted(1),
        ]
    );
    assert!(log.alpha_modal_shown());
    assert_eq!(log.active(), QuestId::Q02);
}

#[test]
fn ids_are_in_chain_order() {
    for (i, id) in QuestId::ALL.iter().enumerate() {
        assert_eq!(*id as usize, i);
    }
}

#[test]
fn work_done_early_cascades_through_the_chain() {
    let mut log = QuestLog::new();
    let mut world = everything_done();
    log.step(&[QuestEvent::AlphaModalOk], &world);
    // Only Q06 (mower back in the barn) is outstanding.
    assert_eq!(log.active(), QuestId::Q06);

    world.front_mower_hitched = false;
    world.front_mower_parked = true;
    log.step(&[QuestEvent::GrassSold], &world);
    assert_eq!(log.active(), QuestId::Q17);

    world.trailer_wheat_l = 3_500.0;
    let out = log.step(&[QuestEvent::WheatSold], &world);
    assert!(out.contains(&QuestOutput::ExpansionUnlocked));
    assert_eq!(log.active(), QuestId::Expansion);
    assert!(log.step(&[], &world).is_empty());
}

#[test]
fn first_delivery_bonus_is_paid_once() {
    let mut log = QuestLog::new();
    let world = WorldStatus::default();
    let bonus = QuestOutput::PayBonus { pence: 25_000 };
    assert_eq!(log.step(&[QuestEvent::GrassSold], &world), vec![bonus]);
    assert!(log.step(&[QuestEvent::GrassSold], &world).is_empty());

    let saved = serde_json::to_string(&log).unwrap();
    let mut loaded: QuestLog = serde_json::from_str(&saved).unwrap();
    assert_eq!(loaded, log);
    assert!(loaded.step(&[QuestEvent::WheatSold], &world).is_empty());
}

#[test]
fn empty_save_data_loads_as_a_new_game() {
    let log: QuestLog = serde_json::from_str("{}").unwrap();
    assert_eq!(log, QuestLog::new());
}

#[test]
fn mowing_completes_at_95_percent_and_stays_after_regrowth() {
    let mut log = at(QuestId::Q05);
    let mut world = WorldStatus::default();
    world.fields[1].mowed = 0.63;
    assert!(log.step(&[], &world).is_empty());
    assert_eq!(log.view(&world).label, "63 %");

    world.fields[1].mowed = 0.95;
    log.step(&[], &world);
    assert_eq!(log.active(), QuestId::Q06);

    let mut early = at(QuestId::Q02);
    early.step(&[], &world);
    world.fields[1].mowed = 0.0;
    early.active = QuestId::Q05;
    early.step(&[], &world);
    assert_eq!(early.active(), QuestId::Q06);
}

#[test]
fn ploughing_early_does_not_softlock_the_grass_chapter() {
    let mut log = at(QuestId::Q04);
    let mut world = WorldStatus::default();
    for field in &mut world.fields {
        field.ploughed = 1.0;
    }
    log.step(&[], &world);
    assert_eq!(log.active(), QuestId::Q06);
    log.active = QuestId::Q07;
    log.step(&[], &world);
    assert_eq!(log.active(), QuestId::Q11);
}

#[test]
fn a_finished_harvest_completes_q16_without_a_full_tank() {
    let mut log = at(QuestId::Q16);
    let mut world = WorldStatus {
        harvester_capacity_l: 5_000.0,
        harvester_tank_l: 1_800.0,
        trailer_capacity_l: 3_500.0,
        ..WorldStatus::default()
    };
    for field in &mut world.fields {
        field.sown_wheat = 1.0;
    }
    world.fields[0].wheat_harvested = 1.0;
    log.step(&[], &world);
    assert_eq!(log.active(), QuestId::Q16);

    world.fields[1].wheat_harvested = 1.0;
    world.harvester_tank_l = 3_600.0;
    log.step(&[], &world);
    assert_eq!(log.active(), QuestId::Q17);

    // Trailer filled to the brim, a little left in the tank.
    world.trailer_wheat_l = 3_500.0;
    world.harvester_tank_l = 100.0;
    log.step(&[], &world);
    assert_eq!(log.active(), QuestId::Q18);
}

#[test]
fn view_reports_progress_in_range() {
    let world = everything_done();
    for id in QuestId::ALL {
        let view = at(id).view(&world);
        assert_eq!(view.id, id);
        assert!((0.0..=1.0).contains(&view.progress), "{id:?}");
        assert!(!view.title.is_empty() && !view.objective.is_empty());
    }
}
