//! What the screen is told, from records Pidgin itself printed (tests/pidgin).

mod common;

use common::read;
use roost::read::Heard;
use roost::settings::{Center, Range, Settings, Show};
use roost::tracks::{Reading, Tracks, View};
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
