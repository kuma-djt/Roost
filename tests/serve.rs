mod common;

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::read;
use roost::serve::{Roost, is_pipe, listen, now_ms};
use roost::settings::{Settings, parse};
use serde_json::{Value, json};

const DEMO: &str = include_str!("../examples/demo.jsonl");

/// A settings path of its own for one test, with no file there yet.
fn path(test: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("roost-{}-{test}.json", std::process::id()));
    let _ = fs::remove_file(&path);
    path
}

fn ask(roost: &Roost, method: &str, path: &str, body: &str, s: u64) -> (&'static str, Value) {
    let a = roost.answer(method, path, body.as_bytes(), s * 1000);
    (a.status, serde_json::from_slice(&a.body).unwrap())
}

/// The demo, playing from now, answering on a port of its own.
fn served(test: &str) -> SocketAddr {
    let listener = listen(0).unwrap();
    let at = listener.local_addr().unwrap();
    let roost = Roost::recording(read(DEMO), path(test), now_ms()).unwrap();
    std::thread::spawn(move || roost.serve(&listener));
    at
}

fn wire(at: SocketAddr, request: String) -> String {
    let mut stream = TcpStream::connect(at).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

fn names(v: &Value, keep: impl Fn(&Value) -> bool) -> Vec<&str> {
    v["view"]["tracks"].as_array().unwrap().iter().filter(|t| keep(t)).filter_map(|t| t["name"].as_str()).collect()
}

#[test]
fn the_demo_plays_three_feeds_and_fades_the_boat_that_goes_silent() {
    let roost = Roost::recording(read(DEMO), path("demo"), 0).unwrap();
    let (_, start) = ask(&roost, "GET", "/api/view", "", 0);
    assert_eq!(start["view"]["feeds"].as_array().unwrap().len(), 3);
    assert_eq!(start["view"]["tracks"].as_array().unwrap().len(), 10);
    assert_eq!((&start["answered"], &start["source"]["recording"]["ended"]), (&json!(false), &json!(false)));
    // LADY ANNE is last heard 30 s in; the fade is 120 s.
    assert!(names(&ask(&roost, "GET", "/api/view", "", 150).1, |t| t["quiet"] == true).is_empty());
    let (_, later) = ask(&roost, "GET", "/api/view", "", 151);
    assert_eq!(names(&later, |t| t["quiet"] == true), ["LADY ANNE"]);
    assert_eq!(later["view"]["rejected"][0]["count"], 1);
    assert_eq!(ask(&roost, "GET", "/api/view", "", 180).1["source"]["recording"]["ended"], true);
}

#[test]
fn a_saved_file_gives_a_second_node_the_same_view() {
    let settings = json!({"roost": 1, "show": ["ais"], "center": {"lat_deg": 10, "lon_deg": -30}, "range_km": 10, "fade_after_s": 60});
    let (first, second) = (path("first-node"), path("second-node"));
    let roost = Roost::recording(read(DEMO), first.clone(), 0).unwrap();
    let (status, saved) = ask(&roost, "PUT", "/api/settings", &settings.to_string(), 5);
    assert_eq!((status, &saved["answered"]), ("200 OK", &json!(true)));
    fs::copy(&first, &second).unwrap();
    let other = Roost::recording(read(DEMO), second.clone(), 0).unwrap();
    let there = ask(&other, "GET", "/api/view", "", 5).1;
    assert_eq!((&there["view"], &there["settings"]), (&saved["view"], &saved["settings"]));
    fs::remove_file(first).unwrap();
    fs::remove_file(second).unwrap();
}

#[test]
fn refused_settings_change_nothing() {
    let file = path("refused");
    Settings::default().save(&file).unwrap();
    let roost = Roost::recording(read(DEMO), file.clone(), 0).unwrap();
    let (_, before) = ask(&roost, "GET", "/api/view", "", 5);
    for (method, to) in [("PUT", "/api/settings"), ("POST", "/api/view")] {
        let (status, answer) = ask(&roost, method, to, r#"{"roost": 1}"#, 5);
        assert_eq!((status, answer["problems"].as_array().unwrap().len()), ("422 Unprocessable Content", 4));
    }
    assert_eq!(ask(&roost, "GET", "/api/view", "", 5).1, before);
    assert_eq!(parse(&fs::read(&file).unwrap()), Ok(Settings::default()));
    fs::remove_file(file).unwrap();
}

#[test]
fn a_bad_file_on_disk_is_said_and_kept() {
    let file = path("bad");
    fs::write(&file, "{\"roost\": 1, \"sho\": \"all\"}").unwrap();
    let roost = Roost::recording(read(DEMO), file.clone(), 0).unwrap();
    let (_, v) = ask(&roost, "GET", "/api/view", "", 0);
    assert_eq!(v["answered"], false);
    assert!(v["refused"][0].as_str().unwrap().starts_with("sho: not a setting"));
    assert_eq!(fs::read(&file).unwrap(), b"{\"roost\": 1, \"sho\": \"all\"}");
    fs::remove_file(file).unwrap();
}

#[test]
fn only_this_machine_is_answered() {
    let at = served("wire");
    assert_eq!(at.ip(), Ipv4Addr::LOCALHOST);
    let send = |request| wire(at, request);
    let port = at.port();
    let page = send(format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"));
    assert!(page.starts_with("HTTP/1.1 200 OK") && page.contains("default-src 'self'"));
    // A page on another site: its own name as Host, or a form post, which cannot say JSON.
    let foreign = send(format!("GET /api/view HTTP/1.1\r\nHost: example.com:{port}\r\n\r\n"));
    assert!(foreign.starts_with("HTTP/1.1 400"));
    let form = send(format!(
        "PUT /api/settings HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\n{{}}"
    ));
    assert!(form.starts_with("HTTP/1.1 400"));
    let long = send(format!(
        "PUT /api/settings HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Type: application/json\r\nContent-Length: 9999999\r\n\r\n"
    ));
    assert!(long.starts_with("HTTP/1.1 400"));
}

#[test]
fn a_map_file_is_listed_and_read_in_pieces_and_nothing_else_is() {
    let folder = path("maps").with_extension("");
    let _ = fs::remove_dir_all(&folder);
    let roost = Roost::recording(read(DEMO), path("maps-settings"), 0).unwrap().maps_in(folder.clone());
    let maps = || ask(&roost, "GET", "/api/view", "", 0).1["maps"].clone();
    assert_eq!(maps(), json!([]));

    // Copied in while Roost runs, under a name with a space.
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("Oahu 200 km.pmtiles"), "0123456789").unwrap();
    fs::write(folder.join("notes.txt"), "private").unwrap();
    assert_eq!(maps(), json!([{"name": "Oahu 200 km.pmtiles", "path": "/maps/Oahu%20200%20km.pmtiles", "bytes": 10}]));
    let get = |path: &str| {
        let a = roost.answer("GET", path, b"", 0);
        (a.status, String::from_utf8(a.body).unwrap())
    };
    assert_eq!(get("/maps/Oahu%20200%20km.pmtiles/2/3"), ("200 OK", "234".into()));
    assert_eq!(get("/maps/Oahu%20200%20km.pmtiles/8/16384"), ("200 OK", "89".into()));
    for other in
        ["/maps/notes.txt/0/9", "/maps/../notes.txt/0/9", "/maps/%2E%2E%2Fnotes.txt/0/9", "/maps/x/-1/9", "/maps/"]
    {
        assert_eq!(get(other).0, "404 Not Found", "{other}");
    }
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_recording_given_as_a_live_feed_is_refused() {
    let why = is_pipe("examples/demo.jsonl".as_ref()).unwrap_err().to_string();
    assert!(why.contains("leave out --live"), "{why}");
}

#[test]
fn a_page_waiting_for_news_hears_a_change_at_once_and_otherwise_in_a_second() {
    let file = path("news");
    let at = served("news");
    let view = move |after: String| {
        let answer = wire(at, format!("GET /api/view{after} HTTP/1.1\r\nHost: localhost:{}\r\n\r\n", at.port()));
        serde_json::from_str::<Value>(answer.split_once("\r\n\r\n").unwrap().1).unwrap()
    };
    let began = Instant::now();
    let version = view(String::new())["version"].as_u64().unwrap();
    assert!(version > 0);
    view(format!("?after={}", version - 1));
    assert!(began.elapsed() < Duration::from_millis(500), "old news is answered at once");

    // The demo's next record is 10 s in, so nothing changes by itself.
    let began = Instant::now();
    assert_eq!(view(format!("?after={version}"))["version"], version);
    assert!((Duration::from_millis(900)..Duration::from_secs(2)).contains(&began.elapsed()));

    let began = Instant::now();
    let waiting = std::thread::spawn(move || view(format!("?after={version}")));
    std::thread::sleep(Duration::from_millis(100));
    let body = Settings::default().to_json().to_string();
    let head =
        format!("Host: localhost:{}\r\nContent-Type: application/json\r\nContent-Length: {}", at.port(), body.len());
    wire(at, format!("PUT /api/settings HTTP/1.1\r\n{head}\r\n\r\n{body}"));
    assert_eq!(waiting.join().unwrap()["answered"], true);
    assert!(began.elapsed() < Duration::from_millis(700), "{:?}", began.elapsed());
    fs::remove_file(file).unwrap();
}
