use super::*;
use voxel_time::{GameClock, GameDate, Season};

fn clock_on(year: i32, month: u8, day: u8, hour: u8) -> GameClock {
    GameClock::at(GameDate::new(year, month, day, hour, 0).unwrap())
}

/// Hourly samples over `hours`, advancing the clock with skips.
fn run(seed: u64, mut clock: GameClock, hours: u32) -> Vec<(GameDate, WeatherSample)> {
    let mut w = Weather::new(seed, &clock);
    let mut out = Vec::new();
    for _ in 0..hours {
        clock.add_hours(1);
        w.update(&clock);
        out.push((clock.date(), w.sample(&clock)));
    }
    out
}

#[test]
fn same_seed_same_weather() {
    let a = run(7, GameClock::default(), 24 * 36);
    let b = run(7, GameClock::default(), 24 * 36);
    assert_eq!(a, b);
    let c = run(8, GameClock::default(), 24 * 36);
    assert_ne!(a, c);
}

#[test]
fn step_size_does_not_change_the_weather() {
    let start = clock_on(2026, 11, 1, 6);
    let mut fine = start;
    let mut coarse = start;
    let mut wf = Weather::new(3, &fine);
    let mut wc = Weather::new(3, &coarse);
    // 4 days in 1-minute steps vs one skip.
    for _ in 0..(4 * 24 * 60) {
        fine.add_minutes(1);
        wf.update(&fine);
    }
    coarse.add_days(4);
    wc.update(&coarse);
    assert_eq!(fine.elapsed_game_seconds(), coarse.elapsed_game_seconds());
    assert_eq!(wf.current_event(), wc.current_event());
    let (sf, sc) = (wf.sample(&fine), wc.sample(&coarse));
    assert_eq!(sf.kind, sc.kind);
    assert!((sf.cloud - sc.cloud).abs() < 1e-4);
    // Integration steps differ slightly at the ends only.
    assert!((sf.wetness - sc.wetness).abs() < 0.03, "{sf:?} {sc:?}");
    assert!((sf.snow_depth_cm - sc.snow_depth_cm).abs() < 0.5);
}

#[test]
fn snow_only_when_cold_and_in_the_cold_months() {
    let samples = run(11, clock_on(2026, 1, 1, 0), 24 * 36 * 6);
    let mut snow_hours = 0;
    for (date, s) in &samples {
        if s.snow > 0.01 {
            snow_hours += 1;
            assert!(
                matches!(date.month, 11 | 12 | 1 | 2 | 3),
                "snow in month {}",
                date.month
            );
            assert!(s.temperature_c < RAIN_ALL_ABOVE_C, "snow at {s:?}");
        }
        if date.season() == Season::Summer {
            assert_eq!(s.snow, 0.0);
            assert!(s.snow_depth_cm == 0.0, "snow lying in summer {date}");
        }
    }
    assert!(snow_hours > 50, "winters should see snow ({snow_hours} h)");
}

#[test]
fn rain_is_likelier_in_spring_and_autumn_than_summer() {
    let samples = run(5, clock_on(2026, 1, 1, 0), 24 * 36 * 10);
    let share = |season: Season| {
        let all: Vec<_> = samples
            .iter()
            .filter(|(d, _)| d.season() == season)
            .collect();
        all.iter().filter(|(_, s)| s.rain > 0.05).count() as f32 / all.len() as f32
    };
    let (spring, summer, autumn) = (
        share(Season::Spring),
        share(Season::Summer),
        share(Season::Autumn),
    );
    assert!(spring > summer, "spring {spring} summer {summer}");
    assert!(autumn > summer, "autumn {autumn} summer {summer}");
    assert!(summer > 0.02, "summer still rains sometimes");
}

#[test]
fn temperature_follows_the_seasons_and_the_day() {
    let mean = |month: u8| {
        let mut sum = 0.0;
        for day in 1..=3 {
            for hour in 0..24 {
                let cal = GameDate::new(2026, month, day, hour, 0)
                    .unwrap()
                    .seconds_since_epoch();
                sum += temperature_at(1, cal, 0.5);
            }
        }
        sum / 72.0
    };
    assert!(mean(1) < 2.0, "January {}", mean(1));
    assert!(mean(7) > 14.0, "July {}", mean(7));
    assert!(mean(4) > mean(1) && mean(4) < mean(7));
    let at = |h: u8| {
        temperature_at(
            1,
            GameDate::new(2026, 7, 2, h, 0)
                .unwrap()
                .seconds_since_epoch(),
            0.0,
        )
    };
    assert!(at(15) > at(4) + 5.0, "day warmer than night");
    // Continuous: no jump at midnight.
    let cal = GameDate::new(2026, 7, 2, 0, 0)
        .unwrap()
        .seconds_since_epoch();
    assert!((temperature_at(1, cal - 1.0, 0.3) - temperature_at(1, cal, 0.3)).abs() < 0.05);
}

#[test]
fn transitions_ramp_without_pops() {
    let mut clock = clock_on(2026, 4, 1, 0);
    let mut w = Weather::new(21, &clock);
    let mut prev = w.sample(&clock);
    for _ in 0..(36 * 24 * 60 / 2) {
        clock.add_minutes(1);
        w.update(&clock);
        let s = w.sample(&clock);
        assert!((s.cloud - prev.cloud).abs() < 0.05, "{prev:?} -> {s:?}");
        assert!(
            (s.precipitation() - prev.precipitation()).abs() < 0.06,
            "{prev:?} -> {s:?}"
        );
        assert!((s.temperature_c - prev.temperature_c).abs() < 0.3);
        prev = s;
    }
}

#[test]
fn rain_wets_and_sun_dries() {
    let mut clock = clock_on(2026, 6, 2, 9);
    let mut w = Weather::new(1, &clock);
    w.set_weather_for(WeatherKind::Rain, 0.8, 3.0);
    clock.add_hours(2);
    w.update(&clock);
    let wet = w.sample(&clock).wetness;
    assert!(wet > 0.8, "wet after rain {wet}");
    w.set_weather_for(WeatherKind::Clear, 0.0, 12.0);
    clock.add_hours(5);
    w.update(&clock);
    let dry = w.sample(&clock).wetness;
    assert!(dry < wet - 0.4, "sun dries {wet} -> {dry}");
}

#[test]
fn snow_builds_when_cold_and_melts_when_warm() {
    let mut clock = clock_on(2027, 1, 2, 0);
    let mut w = Weather::new(1, &clock);
    w.set_weather_for(WeatherKind::Snow, 1.0, 6.0);
    clock.add_hours(5);
    w.update(&clock);
    let s = w.sample(&clock);
    assert!(s.snow > 0.5 && s.rain == 0.0, "{s:?}");
    assert!(s.snow_depth_cm > 4.0, "snow builds {s:?}");
    assert!(s.snow_cover() > 0.7);
    // A warm spell melts it.
    let mut w2 = w.clone();
    w2.set_weather_for(WeatherKind::Clear, 0.0, 48.0);
    let before = w2.snow_depth_cm();
    // Jump the calendar to June (no time passes), then a day goes by.
    let mut clock2 = clock;
    clock2.set_date(2027, 6, 2).unwrap();
    clock2.add_hours(24);
    w2.update(&clock2);
    assert!(
        w2.snow_depth_cm() < before * 0.2,
        "{} -> {}",
        before,
        w2.snow_depth_cm()
    );
}

#[test]
fn forecast_matches_what_happens() {
    let clock = clock_on(2026, 10, 1, 7);
    let mut w = Weather::new(99, &clock);
    let fc = w.forecast_hours(&clock, 72);
    assert_eq!(fc.len(), 72);
    let mut c = clock;
    for f in &fc {
        c.add_hours(1);
        w.update(&c);
        assert_eq!(f.sample, w.sample(&c));
        assert_eq!(f.date, c.date());
    }
    let days = Weather::new(99, &clock).forecast_days(&clock, 4);
    assert_eq!(days.len(), 4);
    assert_eq!((days[0].date.month, days[0].date.day), (10, 1));
    assert_eq!((days[1].date.month, days[1].date.day), (10, 2));
    assert_eq!((days[3].date.month, days[3].date.day), (11, 1));
    for d in &days {
        assert!(d.temp_min_c <= d.temp_max_c);
    }
}

#[test]
fn forced_weather_is_instant_and_lock_holds() {
    let mut clock = clock_on(2026, 6, 1, 12);
    let mut w = Weather::new(4, &clock);
    w.set_weather(WeatherKind::Storm, 1.0);
    let s = w.sample(&clock);
    assert_eq!(s.kind, WeatherKind::Storm);
    assert!(s.rain > 0.7);
    // Forced rain stays rain in the cold; forced snow stays snow.
    w.set_weather(WeatherKind::Snow, 0.8);
    assert!(w.sample(&clock).snow > 0.5);
    w.set_locked(true);
    clock.add_days(5);
    w.update(&clock);
    assert_eq!(w.current_event().kind, WeatherKind::Snow);
    w.set_locked(false);
    clock.add_days(1);
    w.update(&clock);
    assert!(!w.current_event().forced, "chain resumes after the lock");
    w.clear();
    assert_eq!(w.sample(&clock).kind, WeatherKind::Clear);
    w.set_snow_depth_cm(500.0);
    assert_eq!(w.snow_depth_cm(), MAX_SNOW_DEPTH_CM);
    w.set_wetness(f32::NAN);
    assert_eq!(w.wetness(), 0.0);
}

#[test]
fn saves_round_trip() {
    let mut clock = clock_on(2026, 12, 2, 3);
    let mut w = Weather::new(42, &clock);
    clock.add_days(3);
    w.update(&clock);
    let text = serde_json::to_string(&w).unwrap();
    let back: Weather = serde_json::from_str::<Weather>(&text).unwrap().sanitized();
    assert_eq!(back, w);
    // Continuing gives the same weather.
    let (mut a, mut b) = (w.clone(), back);
    clock.add_days(2);
    a.update(&clock);
    b.update(&clock);
    assert_eq!(a, b);
}

#[test]
fn kind_ids_parse() {
    for k in WeatherKind::ALL {
        assert_eq!(WeatherKind::parse(k.id()), Some(k));
    }
    assert_eq!(WeatherKind::parse(" Storm "), Some(WeatherKind::Storm));
    assert_eq!(WeatherKind::parse("hail"), None);
}

#[test]
fn clock_going_back_shifts_the_chain() {
    let mut clock = clock_on(2026, 6, 1, 8);
    let mut w = Weather::new(2, &clock);
    clock.add_days(2);
    w.update(&clock);
    let fresh = GameClock::default();
    w.update(&fresh);
    assert_eq!(w.time(), 0.0);
    assert!(w.current_event().end > 0.0);
    // Very long skips stay cheap and sane.
    let mut far = fresh;
    far.add_days(36 * 50);
    w.update(&far);
    assert_eq!(w.time(), far.elapsed_game_seconds());
    let s = w.sample(&far);
    assert!(s.temperature_c.is_finite());
}
