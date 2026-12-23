//! What the screen is told, from records Pidgin itself printed (tests/pidgin).

mod common;

use common::read;
use roost::read::Heard;
use roost::settings::{Center, Range, Settings, Show};
use roost::tracks::{Mark, Reading, Tracks, View};
use serde_json::{Value, json};

/// Every format Pidgin takes in, at the commit Cargo.toml pins.
const FEEDS: [&str; 10] =
    ["adsb", "ais", "cat048", "cat062", "cot", "klv", "mavlink", "meshcore", "remoteid", "sapient"];

/// What Pidgin's own pidgin-adapt printed for one of its fixtures.
fn pidgin(feed: &str, fixture: &str) -> Value {
    let path = format!("tests/pidgin/pidgin-adapt-{feed}.jsonl");
    let text = std::fs::read_to_string(path).unwrap();
    let lines = text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap());
    lines.into_iter().find(|l| l["input"].as_str().unwrap().contains(fixture)).unwrap()
}

fn tracks(lines: &[Value]) -> (Tracks, u64) {
    let text: Vec<String> = lines.iter().map(Value::to_string).collect();
    let events = read(&text.join("\n"));
    let mut tracks = Tracks::default();
    for e in &events {
        tracks.hear(e.at_ms, &e.heard);
    }
    (tracks, events.iter().map(|e| e.at_ms).max().unwrap())
}

fn view(lines: &[Value], settings: &Settings) -> View {
    let (tracks, now_ms) = tracks(lines);
    tracks.view(settings, now_ms, &[])
}

/// `line` as if the node received it `s` seconds later.
fn later(mut line: Value, s: u64) -> Value {
    let at = &mut line["outcomes"][0]["envelope"]["time"]["received_at"]["s"];
    *at = json!(at.as_u64().unwrap() + s);
    line
}

fn moved(mut line: Value, lat: f64, lon: f64) -> Value {
    line["outcomes"][0]["envelope"]["space"]["position"] = json!({"lat_deg": lat, "lon_deg": lon});
    line
}

fn around(lat_deg: f64, lon_deg: f64) -> Settings {
    Settings { center: Center::At { lat_deg, lon_deg }, ..Settings::default() }
}

#[test]
fn every_outcome_pidgin_printed_is_a_record_or_a_named_rejection() {
    for feed in FEEDS {
        let text = std::fs::read_to_string(format!("tests/pidgin/pidgin-adapt-{feed}.jsonl")).unwrap();
        let events = read(&text);
        let records = events.iter().filter(|e| matches!(e.heard, Heard::Record(_))).count();
        assert_eq!(records, text.matches(r#""outcome":"accepted""#).count(), "{feed}");
        assert_eq!(events.len() - records, text.matches(r#""outcome":"quarantined""#).count(), "{feed}");
        for e in &events {
            if let Heard::Rejected { feed: f, code, detail } = &e.heard {
                assert!(f == feed && !code.is_empty() && !detail.is_empty() && code != "not given", "{e:?}");
            }
        }
    }
}

#[test]
fn lines_that_are_not_reports_are_shown_not_dropped() {
    let lines = [
        "{\"input\":\"udp\",\"dropped\":7,\"reason\":\"output fell behind\"}",
        "{\"input\":\"udp\",\"skipped_bytes\":3,\"reason\":\"no frame\"}",
        "half a li",
        "{\"adapter\":\"ais\"}",
    ];
    let codes: Vec<String> = read(&lines.join("\n"))
        .into_iter()
        .map(|e| match e.heard {
            Heard::Rejected { code, detail, .. } => format!("{code} {}", &detail[..2]),
            Heard::Record(_) => panic!("not a record"),
        })
        .collect();
    assert_eq!(codes, ["dropped 7:", "skipped_bytes 3:", "not_json ex", "no_outcomes a "]);
}

#[test]
fn a_record_changed_after_pidgin_checked_it_is_checked_again() {
    let v = view(&[moved(pidgin("ais", "type1-under-way"), 91.0, 0.0)], &Settings::default());
    assert!(v.tracks.is_empty());
    assert_eq!((v.rejected[0].feed.as_str(), v.rejected[0].code.as_str()), ("ais", "out_of_range"));
}

#[test]
fn an_unknown_position_is_counted_and_never_drawn() {
    // AIS says "not available" as latitude 91; Pidgin reads that as unknown.
    let v = view(&[pidgin("ais", "type1-not-available")], &Settings::default());
    assert_eq!((v.tracks.len(), v.no_position, v.center), (0, 1, None));
}

#[test]
fn a_height_says_whether_it_was_sent_known_or_held_back() {
    let height = |line: Value| view(&[line], &Settings::default()).tracks[0].height.clone();
    assert_eq!(height(pidgin("ais", "type1-under-way")), Reading::Absent);
    assert_eq!(height(pidgin("cot", "unknown-hae")), Reading::Unknown);
    let Reading::Known(h) = height(pidgin("mavlink", "v2-climbing")) else { panic!("known") };
    assert_eq!(h.reference.as_deref(), Some("MSL"));
    let mut held = pidgin("ais", "type1-under-way");
    held["outcomes"][0]["envelope"]["withheld"] = json!(["/space/altitude"]);
    assert_eq!(height(held), Reading::Withheld);
}

#[test]
fn a_ship_name_joins_the_position_sent_apart_from_it() {
    let position = pidgin("ais", "type1-under-way");
    let mut name = pidgin("ais", "type5-static");
    name["outcomes"][0]["envelope"]["identity"] = position["outcomes"][0]["envelope"]["identity"].clone();
    let sent = name["outcomes"][0]["envelope"]["payload"]["extensions"]["/msg/shipname"].as_str().unwrap().to_string();
    for lines in [[position.clone(), name.clone()], [name, position]] {
        let v = view(&lines, &Settings::default());
        assert_eq!(v.tracks.len(), 1);
        assert_eq!(v.tracks[0].name.as_deref(), Some(sent.trim_end_matches(['@', ' '])));
    }
}

#[test]
fn a_message_with_a_position_is_not_a_track() {
    let v = view(&[pidgin("cot", "tasking-event")], &Settings::default());
    assert_eq!((v.tracks.len(), v.not_tracks), (0, 1));
}

#[test]
fn a_track_fades_by_its_position_not_by_its_last_word() {
    let first = pidgin("ais", "type1-under-way");
    let mut silent = later(first.clone(), 121);
    silent["outcomes"][0]["envelope"]["space"]["position"] = json!({"$unknown": true});
    let v = view(&[first.clone(), silent], &Settings::default());
    assert!(v.tracks[0].quiet && v.tracks[0].age_s == 121 && v.feeds[0].hearing);
    let v = view(&[first.clone(), later(first, 120)], &Settings::default());
    assert!(!v.tracks[0].quiet && v.tracks[0].age_s == 0);
}

#[test]
fn a_track_silent_for_over_an_hour_is_counted_not_shown_until_it_is_heard_again() {
    let ship = pidgin("ais", "type1-under-way");
    let drone = |s| later(pidgin("mavlink", "v2-climbing"), s);
    let mut lines = vec![ship.clone(), drone(0)];
    let (_, start_ms) = tracks(&lines);
    let shown = |lines: &[Value], settings: &Settings, s: u64| {
        let v = tracks(lines).0.view(settings, start_ms + s * 1000, &[]);
        let ids: Vec<String> = v.tracks.iter().map(|t| t.feed.clone()).collect();
        (ids, v.gone, v.feeds.iter().map(|f| f.tracks).collect::<Vec<_>>())
    };
    let all = Settings::default();
    lines.push(drone(3000));
    let ship_ms = tracks(std::slice::from_ref(&ship)).1;
    let hour = 3600 - (start_ms - ship_ms) / 1000;
    assert_eq!(shown(&lines, &all, hour).0.len(), 2);
    assert_eq!(shown(&lines, &all, hour + 1), (vec!["mavlink".into()], 1, vec![0, 1]));
    // Not a feed that was asked for, so not counted either.
    let drones = Settings { show: Show::Feeds(vec!["mavlink".into()]), ..Settings::default() };
    assert_eq!(shown(&lines, &drones, hour + 1).1, 0);
    // The map is around the ship, so the ship stays on it.
    let id = ship["outcomes"][0]["envelope"]["identity"]["entity_id"].as_str().unwrap();
    let follow = Settings { center: Center::Follow(id.into()), ..Settings::default() };
    let (ids, gone, _) = shown(&lines, &follow, hour + 1);
    assert_eq!((ids.len(), gone), (2, 0));
    lines.push(later(ship, hour + 1));
    let (ids, gone, _) = shown(&lines, &all, hour + 1);
    assert_eq!((ids.len(), gone), (2, 0));
}

#[test]
fn a_feed_that_stopped_fades_at_once_and_no_other_does() {
    let lines = [pidgin("ais", "type1-under-way"), pidgin("mavlink", "v2-climbing")];
    let (tracks, now_ms) = tracks(&lines);
    let v = tracks.view(&Settings::default(), now_ms, &["ais".into()]);
    let mut quiet: Vec<_> = v.tracks.iter().map(|t| (t.feed.as_str(), t.quiet)).collect();
    quiet.sort();
    assert_eq!(quiet, [("ais", true), ("mavlink", false)]);
    assert!(v.feeds.iter().all(|f| f.hearing == (f.feed != "ais")));
}

#[test]
fn a_map_that_fits_everything_is_not_stretched_by_a_faded_track() {
    // The boat, last heard ten minutes before the drone, is about 1,100 km from it.
    let boat = moved(pidgin("ais", "type1-under-way"), 0.0, 0.0);
    let received = |l: &Value| l["outcomes"][0]["envelope"]["time"]["received_at"]["s"].as_i64().unwrap();
    let drone = moved(pidgin("mavlink", "v2-climbing"), 0.0, 10.0);
    let drone = later(drone.clone(), (received(&boat) + 600 - received(&drone)).try_into().unwrap());
    let (tracks, now_ms) = tracks(&[boat, drone]);
    let v = tracks.view(&Settings::default(), now_ms, &[]);
    assert_eq!((v.radius_km, v.tracks.len()), (1.0, 2), "the boat is still listed");
    let center = v.center.unwrap();
    assert!((center.lon_deg - 10.0).abs() < 0.01, "{center:?}");
    // Once nothing is heard, the map holds them all.
    let v = tracks.view(&Settings::default(), now_ms + 600_000, &[]);
    assert!(v.radius_km > 500.0, "{}", v.radius_km);
}

#[test]
fn a_silent_sensor_does_not_keep_the_map_from_holding_faded_tracks() {
    // They are thousands of kilometres apart, and both have long been silent.
    let sensor = pidgin("sapient", "radar-range-bearing-true");
    let (tracks, now_ms) = tracks(&[moved(pidgin("ais", "type1-under-way"), 0.0, 0.0), sensor]);
    let v = tracks.view(&Settings::default(), now_ms + 600_000, &[]);
    assert!(v.sensors[0].quiet && v.tracks[0].quiet);
    assert!(v.tracks[0].range_km.unwrap() <= v.radius_km, "{:?} {}", v.tracks[0].range_km, v.radius_km);
}

#[test]
fn range_and_bearing_match_values_worked_by_hand() {
    // One degree of a great circle on the mean sphere is 2 pi 6371.0088 / 360 = 111.195 km.
    let degree = 111.195;
    for (from, to, km, bearing) in [
        ((0.0, 0.0), (1.0, 0.0), degree, 0.0),
        ((0.0, 0.0), (0.0, 1.0), degree, 90.0),
        ((10.0, 20.0), (9.0, 20.0), degree, 180.0),
        ((0.0, 179.5), (0.0, -179.5), degree, 90.0),
        ((0.0, -179.5), (0.0, 179.5), degree, 270.0),
        ((0.0, 0.0), (90.0, 0.0), 90.0 * degree, 0.0),
    ] {
        let v = view(&[moved(pidgin("ais", "type1-under-way"), to.0, to.1)], &around(from.0, from.1));
        let t = &v.tracks[0];
        assert!((t.range_km.unwrap() - km).abs() < km * 1e-5, "{from:?} {to:?} {t:?}");
        assert!((t.bearing_deg.unwrap() - bearing).abs() < 1e-6, "{from:?} {to:?} {t:?}");
    }
}

#[test]
fn the_middle_of_tracks_across_the_180th_meridian_is_between_them() {
    let one = moved(pidgin("ais", "type1-under-way"), 0.0, 179.0);
    let mut other = moved(pidgin("ais", "type18-class-b"), 0.0, -179.0);
    other["outcomes"][0]["envelope"]["identity"]["entity_id"] = json!("ais:other");
    let v = view(&[one, other], &Settings::default());
    // One degree each way is 111.195 km, so the map reaches 150 km and its middle is within half a step.
    assert_eq!(v.radius_km, 150.0);
    assert!((v.center.unwrap().lon_deg.abs() - 180.0).abs() * 111.195 <= 150.0 / 16.0);
}

#[test]
fn the_middle_holds_still_while_tracks_move_a_little_then_steps() {
    let settings = Settings { range: Range::Km(80.0), ..Settings::default() };
    // The middle steps every 10 km. At the equator a degree is 111.195 km.
    let center = |km: f64| {
        let v = view(&[moved(pidgin("ais", "type1-under-way"), 0.0, km / 111.195)], &settings);
        v.center.unwrap().lon_deg * 111.195
    };
    for (km, middle) in [(0.0, 0.0), (4.0, 0.0), (-4.0, 0.0), (6.0, 10.0), (14.0, 10.0)] {
        assert!((center(km) - middle).abs() < 0.001, "{km}");
    }
}

#[test]
fn settings_choose_feeds_distance_and_the_track_to_follow() {
    let boat = moved(pidgin("ais", "type1-under-way"), 0.0, 0.0);
    let drone = moved(pidgin("mavlink", "v2-climbing"), 0.0, 1.0);
    let id = boat["outcomes"][0]["envelope"]["identity"]["entity_id"].as_str().unwrap().to_string();
    let lines = [boat, drone];
    let near = Settings { center: Center::Follow(id), range: Range::Km(50.0), ..Settings::default() };
    let inside: Vec<bool> = view(&lines, &near).tracks.iter().map(|t| t.inside).collect();
    assert_eq!(inside, [true, false]);

    let two = Settings { show: Show::Feeds(vec!["mavlink".into(), "adsb".into()]), ..Settings::default() };
    let v = view(&lines, &two);
    assert_eq!(v.tracks.iter().map(|t| t.feed.as_str()).collect::<Vec<_>>(), ["mavlink"]);
    let hearing: Vec<_> = v.feeds.iter().map(|f| (f.feed.as_str(), f.hearing)).collect();
    assert_eq!(hearing, [("adsb", false), ("ais", true), ("mavlink", true)]);

    let gone = Settings { center: Center::Follow("nobody".into()), ..Settings::default() };
    let v = view(&lines, &gone);
    assert!(v.center.is_none() && v.tracks.len() == 2 && v.tracks[0].range_km.is_none());
}

#[test]
fn a_detection_is_on_its_sensors_row_and_never_a_track() {
    let v = view(&[pidgin("sapient", "radar-range-bearing-true")], &Settings::default());
    assert_eq!((v.tracks.len(), v.no_position, v.not_tracks, v.sensors.len()), (0, 0, 0, 1));
    let s = &v.sensors[0];
    assert_eq!((s.radar, s.count, s.no_place, s.more, s.quiet), (true, 1, 0, false, false));
    let label = s.drawn[0].label.as_ref().unwrap();
    assert_eq!((label.text.as_str(), label.confidence), ("UAV", Some(0.8)));
    // Pidgin's fixture puts it 1,500 m from the sensor on 045, looking up 2 degrees: 1,499 m along the ground.
    let around_sensor = view(&[pidgin("sapient", "radar-range-bearing-true")], &around(21.3, -157.9));
    let Mark::At(at) = around_sensor.sensors[0].drawn[0].mark else { panic!("{around_sensor:?}") };
    assert!((at.range_km - 1.499).abs() < 1.499 * 0.006 && (at.bearing_deg - 45.0).abs() < 0.3, "{at:?}");
}

#[test]
fn a_detection_with_no_position_is_drawn_by_what_its_sensor_knows() {
    let toward = |azimuth: f64, error: f64| {
        let mut line = pidgin("sapient", "radar-bearing-only-true");
        let detection = &mut line["outcomes"][0]["envelope"]["detection"];
        detection["sensor"]["position"] = json!({"lat_deg": 0.0, "lon_deg": 0.0});
        detection["bearing"]["azimuth_deg"] = json!(azimuth);
        detection["bearing"]["error"]["value_deg"] = json!(error);
        let settings = Settings { range: Range::Km(100.0), ..around(0.0, 0.0) };
        let Mark::Between { ends, .. } = view(&[line], &settings).sensors[0].drawn[0].mark else {
            panic!("a direction")
        };
        ends
    };
    // From the middle of the map a direction keeps its bearing, four map reaches out.
    for (azimuth, error, left, right) in [(90.0, 0.0, 90.0, 90.0), (2.0, 5.0, 357.0, 7.0), (200.0, 1.5, 198.5, 201.5)] {
        for (end, bearing) in toward(azimuth, error).iter().zip([left, right]) {
            assert!((end.bearing_deg - bearing).abs() < 1e-6 && (end.range_km - 400.0).abs() < 1e-6, "{end:?}");
        }
    }
    let circle = view(&[pidgin("sapient", "radar-range-only")], &Settings::default());
    assert!(matches!(circle.sensors[0].drawn[0].mark, Mark::Away { km: 1.5, .. }));
    assert!(circle.radius_km >= 1.5, "a map that fits everything fits the circle");
    // A direction from an unnamed north is not one to draw, so what is left is the distance.
    let vague = view(&[pidgin("sapient", "radar-bearing-datum-unspecified")], &Settings::default());
    assert!(matches!(vague.sensors[0].drawn[0].mark, Mark::Away { km: 1.5, .. }));
}

#[test]
fn a_detection_stays_where_its_sensor_was_when_the_sensor_moves() {
    let from = |fixture: &str, id: &str, lat: f64| {
        let mut line = pidgin("sapient", fixture);
        let e = &mut line["outcomes"][0]["envelope"];
        e["identity"]["entity_id"] = json!(id);
        e["detection"]["sensor"]["position"] = json!({"lat_deg": lat, "lon_deg": 0.0});
        line
    };
    let lines = [
        from("radar-bearing-only-true", "a", 0.0),
        from("radar-range-only", "b", 0.0),
        from("radar-range-only", "c", 1.0),
    ];
    let v = view(&lines, &around(0.0, 0.0));
    let origins: Vec<f64> = v.sensors[0]
        .drawn
        .iter()
        .map(|d| match d.mark {
            Mark::Between { from, .. } | Mark::Away { from, .. } => from.range_km.round(),
            Mark::At(_) => panic!("no position was sent"),
        })
        .collect();
    // One degree of latitude is 111 km.
    assert_eq!((v.sensors[0].at.unwrap().range_km.round(), origins), (111.0, vec![111.0, 0.0, 0.0]));
}

#[test]
fn a_detection_from_a_sensor_with_no_place_is_counted_and_not_drawn() {
    let v = view(&[pidgin("cat048", "radar-without-a-site")], &Settings::default());
    let s = &v.sensors[0];
    assert_eq!((s.at, s.count, s.no_place, s.drawn.len()), (None, 1, 1, 0));
}

#[test]
fn detections_go_when_a_track_would_fade_and_their_sensor_stays() {
    let first = pidgin("sapient", "radar-range-bearing-true");
    let again = later(first.clone(), 30);
    let (tracks, now_ms) = tracks(&[first, again]);
    let at = |s: u64| tracks.view(&Settings::default(), now_ms + s * 1000, &[]);
    assert_eq!((at(120).sensors[0].count, at(120).sensors[0].quiet), (1, false), "one ID is one detection");
    assert_eq!((at(121).sensors[0].count, at(121).sensors[0].quiet, at(121).sensors[0].age_s), (0, true, 121));
}

#[test]
fn a_busy_radar_keeps_its_newest_detections_and_says_there_were_more() {
    let lines: Vec<Value> = (0..501)
        .map(|n| {
            let mut line = pidgin("sapient", "radar-range-bearing-true");
            let e = &mut line["outcomes"][0]["envelope"];
            e["identity"]["entity_id"] = json!(format!("plot/{n}"));
            e["detection"]["classes"][0]["label"] = json!(n.to_string());
            line
        })
        .collect();
    let v = view(&lines, &Settings::default());
    let s = &v.sensors[0];
    let label = |n: usize| s.drawn[n].label.as_ref().unwrap().text.clone();
    assert_eq!((s.count, s.more, label(0), label(499)), (500, true, "500".into(), "1".into()));
}

#[test]
fn a_map_of_sensors_alone_has_a_middle_and_leaves_out_what_is_past_its_reach() {
    let line = pidgin("sapient", "radar-range-bearing-true");
    let v = view(std::slice::from_ref(&line), &Settings::default());
    assert!(v.center.is_some() && v.radius_km >= 1.0);
    let settings = Settings { range: Range::Km(1.0), ..around(21.3, -157.9) };
    let v = view(&[line], &settings);
    assert_eq!((v.sensors[0].count, v.sensors[0].drawn.len()), (1, 0));
}

#[test]
fn a_view_says_how_far_its_detections_go_even_past_its_reach() {
    let line = pidgin("cat048", "plot-primary");
    let radar = &line["outcomes"][0]["envelope"]["detection"]["sensor"]["position"];
    let middle = around(radar["lat_deg"].as_f64().unwrap(), radar["lon_deg"].as_f64().unwrap());
    let v = view(&[line], &Settings { range: Range::Km(1.0), ..middle });
    assert_eq!(v.sensors[0].drawn.len(), 0);
    // The plot is 12.5 nautical miles out.
    assert!((v.sensed_km - 23.15).abs() < 0.25, "{}", v.sensed_km);
}
