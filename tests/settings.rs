use std::fs;

use roost::settings::{Center, Range, Settings, Show, parse};
use serde_json::{Value, json};

fn good() -> Value {
    json!({"roost": 1, "show": ["adsb", "ais"], "center": {"lat_deg": 10.0, "lon_deg": -30.0}, "range_km": 20, "fade_after_s": 120})
}

fn check(v: &Value) -> Result<Settings, Vec<String>> {
    parse(v.to_string().as_bytes())
}

#[test]
fn every_kind_of_answer_reads_back_as_written() {
    assert_eq!(check(&good()).unwrap().range, Range::Km(20.0));
    for (show, center, range) in [
        (Show::All, Center::Middle, Range::Fit),
        (Show::Feeds(vec!["adsb".into()]), Center::Follow("ais:999000001".into()), Range::Km(1.0)),
        (Show::All, Center::At { lat_deg: -90.0, lon_deg: 180.0 }, Range::Km(500.0)),
    ] {
        let s = Settings { show, center, range, fade_after_s: 3600 };
        assert_eq!(check(&s.to_json()), Ok(s));
    }
}

#[test]
fn a_bad_setting_is_refused_by_name() {
    let bad = [
        ("roost", json!(2)),
        ("show", json!([])),
        ("show", json!("ais")),
        ("show", json!(["ais", 1])),
        ("center", json!({"lat_deg": 90.1, "lon_deg": 0})),
        ("center", json!({"lat_deg": 0, "lon_deg": -180.1})),
        ("center", json!({"lat_deg": 0})),
        ("center", json!({"follow": ""})),
        ("center", json!({"follow": "x", "lat_deg": 0})),
        ("range_km", json!(0)),
        ("range_km", json!(501)),
        ("range_km", json!("20")),
        ("fade_after_s", json!(9)),
        ("fade_after_s", json!(3601)),
        ("fade_after_s", json!(60.5)),
        ("fade_after_s", json!(null)),
    ];
    for (key, value) in bad {
        let mut file = good();
        file[key] = value.clone();
        let problems = check(&file).unwrap_err();
        assert!(problems.len() == 1 && problems[0].starts_with(key), "{key} {value}: {problems:?}");
    }
    for key in ["roost", "show", "center", "range_km", "fade_after_s"] {
        let mut file = good();
        file.as_object_mut().unwrap().remove(key);
        assert!(check(&file).unwrap_err()[0].starts_with(&format!("{key}: missing")));
    }
    let mut file = good();
    file["send_to"] = json!("10.0.0.1");
    assert!(check(&file).unwrap_err()[0].starts_with("send_to: not a setting"));
    assert!(parse(b"{").unwrap_err()[0].starts_with("not JSON"));
}

#[test]
fn a_save_that_fails_leaves_the_old_file() {
    let dir = std::env::temp_dir().join(format!("roost-save-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("roost.json");
    let old = check(&good()).unwrap();
    old.save(&path).unwrap();
    // A folder where the new file would be written first.
    fs::create_dir(dir.join("roost.json.new")).unwrap();
    assert!(Settings::default().save(&path).is_err());
    assert_eq!(parse(&fs::read(&path).unwrap()), Ok(old));
    fs::remove_dir_all(dir).unwrap();
}
